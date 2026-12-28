//! Р1.12 (`docs/work/r1-12.md`): ядро открывается, не дожидаясь проверки
//! целостности; проверка идёт после открытия, сохраняет чтение лайков
//! и создаёт метку для двух следующих отказов без изменения источников.

use std::fs;
use std::io::{Seek, SeekFrom, Write};

use plinth_library::db::{Database, IntegrityCheck};
use plinth_library::scan::{FoundFile, ScannedFile, Tags, write};
use plinth_types::{Format, Timestamp, TrackId};

use crate::session::{Core, DATABASE};
use crate::testing::Scratch;
use crate::types::IntegrityOutcome;

fn scanned(i: usize) -> ScannedFile {
    ScannedFile {
        file: FoundFile {
            uri: format!("/storage/emulated/0/Music/Album {}/{i:05} Track {i}.mp3", i % 100),
            folder: format!("Music/Album {}/", i % 100),
            format: Format::Mp3,
            modified_at: Timestamp::from_millis(1_700_000_000_000 + i64::try_from(i).unwrap()),
            size: 4_000_000,
        },
        known: None,
        tags: Tags {
            title: Some(format!("Track {i}")),
            artist: Some(format!("Artist {}", i % 40)),
            artists: vec![format!("Artist {}", i % 40)],
            album: Some(format!("Album {}", i % 100)),
            ..Tags::default()
        },
        readable: true,
    }
}

/// Ядро с лайком и каталогом в 2 000 треков; следующее открытие — двадцатый
/// запуск, очередь плановой проверки. `damaged` — три страницы ближе к концу
/// файла становятся мусором: открытие их не читает, найти порчу может только
/// полная проверка.
fn before_the_twentieth_launch(dir: &Scratch, track: TrackId, damaged: bool) {
    Core::open(dir.path()).unwrap().like(track).unwrap();
    let db = dir.0.join(DATABASE);
    {
        let opened = Database::open(&db, IntegrityCheck::Skip).unwrap();
        let files: Vec<ScannedFile> = (0..2_000).map(scanned).collect();
        for batch in files.chunks(200) {
            opened.db.in_transaction(|d| write(d, batch, Timestamp::from_millis(1_700_000_000_000))).unwrap();
        }
    }
    for _ in 3..20 {
        drop(Database::open(&db, IntegrityCheck::Skip).unwrap());
    }
    if damaged {
        assert!(!dir.0.join(format!("{DATABASE}-wal")).exists(), "the file must hold every page");
        let length = fs::metadata(&db).unwrap().len();
        let mut file = fs::OpenOptions::new().write(true).open(&db).unwrap();
        file.seek(SeekFrom::Start(length - 4096 * 6)).unwrap();
        file.write_all(&[0xFF; 4096 * 3]).unwrap();
    }
}

/// Двадцатый запуск — очередь проверки, но ядро открывается, не дожидаясь её:
/// порчу, которую открытие не читает, на открытии никто не ищет.
#[test]
fn the_core_opens_without_waiting_for_the_check() {
    let dir = Scratch::new();
    let track = TrackId::new();
    before_the_twentieth_launch(&dir, track, true);

    let core = Core::open(dir.path()).unwrap();

    assert!(!core.startup_report().unwrap().database_recovered, "the check ran on the open path");
    assert!(core.user_data(track).unwrap().liked);
}

/// Порча после здорового открытия находится настоящим детектором;
/// тот же открытый Core продолжает читать исходный лайк.
#[test]
fn damage_detected_after_a_healthy_open_keeps_reads_working() {
    let dir = Scratch::new();
    let track = TrackId::new();
    detect_damage_after_healthy_open(&dir, track);
}

/// Созданная детектором метка запрещает оба следующих открытия;
/// каждый отказ обязан сохранить один и тот же исходный набор побайтово.
#[test]
fn detected_damage_mark_refuses_next_open_without_repair_twice() {
    let dir = Scratch::new();
    let track = TrackId::new();
    let expected = detect_damage_after_healthy_open(&dir, track);
    const MESSAGE: &str =
        "Невозможно определить актуальные данные библиотеки. Доступные исходные файлы сохранены.";
    let mut failures = Vec::new();
    for index in 1..=2 {
        let prefix = format!("open #{index}");
        let outcome = match Core::open(dir.path()) {
            Err(plinth_types::CoreError::Unavailable { message }) => {
                if message != MESSAGE {
                    failures.push(format!(
                        "{prefix}: expected refusal message {MESSAGE:?}, actual {message:?}"
                    ));
                }
                format!("Unavailable({message:?})")
            }
            Err(error) => {
                failures.push(format!("{prefix}: expected Unavailable, actual {error:?}"));
                format!("{error:?}")
            }
            Ok(core) => {
                drop(core);
                failures.push(format!("{prefix}: expected Unavailable, actual Ok(Core)"));
                "Ok(Core), closed".to_owned()
            }
        };
        match InputInventory::capture(&dir.0) {
            Ok(actual) => {
                eprintln!(
                    "{prefix}: {outcome}, inventory_exact={}",
                    actual == expected
                );
                actual.print(&format!("after {prefix}"));
                actual.compare(&expected, &prefix, &mut failures);
            }
            Err(error) => {
                eprintln!("{prefix}: {outcome}, input inventory unreadable: {error}");
                failures.push(format!("{prefix}: input inventory unreadable: {error}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn detect_damage_after_healthy_open(dir: &Scratch, track: TrackId) -> InputInventory {
    before_the_twentieth_launch(dir, track, false);
    let core = Core::open(dir.path()).unwrap();
    let report = core.startup_report().unwrap();
    let flags = (
        report.database_recovered,
        report.restored_from_journal,
        report.journal_started_over,
    );
    let liked_before = core.user_data(track).unwrap().liked;
    let database = dir.0.join(DATABASE);
    let marker = dir.0.join(format!("{DATABASE}.damaged"));
    println!("scratch={} track={track}", dir.0.display());
    println!(
        "startup_flags={flags:?} liked_before={liked_before} marker_before={}",
        marker.exists()
    );
    assert_eq!(flags, (false, false, false));
    assert!(liked_before);
    assert!(!marker.exists());

    let length = fs::metadata(&database).unwrap().len();
    let offset = length.checked_sub(4096 * 6).unwrap();
    let end = offset + 4096 * 3;
    println!(
        "fault length={length} offset={offset} end_exclusive={end} bytes={}",
        4096 * 3
    );
    {
        let mut file = fs::OpenOptions::new().write(true).open(&database).unwrap();
        file.seek(SeekFrom::Start(offset)).unwrap();
        file.write_all(&[0xFF; 4096 * 3]).unwrap();
    }
    assert_eq!(fs::metadata(&database).unwrap().len(), length);

    let outcome = core.check_integrity();
    println!("check_integrity={outcome:?}");
    assert_eq!(outcome.unwrap(), IntegrityOutcome::Damaged);
    let liked_after = core.user_data(track).unwrap().liked;
    println!("liked_after={liked_after}");
    assert!(liked_after, "the same open core keeps the original like");
    let metadata = fs::symlink_metadata(&marker).unwrap();
    assert!(metadata.file_type().is_file());
    assert!(metadata.len() > 0);
    let marker_bytes = fs::read(&marker).unwrap();
    println!(
        "detector_marker_bytes={} hex={marker_bytes:02x?}",
        marker_bytes.len()
    );
    drop(core);

    assert!(fs::symlink_metadata(&marker).unwrap().file_type().is_file());
    assert_eq!(fs::read(&marker).unwrap(), marker_bytes);
    let inventory =
        InputInventory::capture(&dir.0).expect("initial input inventory must be readable");
    inventory.print("after detector/drop, before next open");
    inventory
}

#[derive(PartialEq, Eq)]
struct InputInventory(std::collections::BTreeMap<std::path::PathBuf, InputEntry>);

#[derive(PartialEq, Eq)]
enum InputEntry {
    Directory,
    File(Vec<u8>),
    Symlink(std::path::PathBuf),
    Other(fs::FileType),
}

impl InputInventory {
    fn capture(root: &std::path::Path) -> std::io::Result<Self> {
        let mut inventory = Self(std::collections::BTreeMap::new());
        inventory.visit(root, std::path::Path::new(""))?;
        Ok(inventory)
    }

    fn visit(&mut self, root: &std::path::Path, relative: &std::path::Path) -> std::io::Result<()> {
        let path = if relative.as_os_str().is_empty() {
            root.to_path_buf()
        } else {
            root.join(relative)
        };
        let kind = fs::symlink_metadata(&path)?.file_type();
        // Исключается лишь обычный lock непосредственно в корне.
        if relative == std::path::Path::new("lock") && kind.is_file() {
            return Ok(());
        }
        let entry = if kind.is_symlink() {
            InputEntry::Symlink(fs::read_link(&path)?)
        } else if kind.is_dir() {
            InputEntry::Directory
        } else if kind.is_file() {
            InputEntry::File(fs::read(&path)?)
        } else {
            InputEntry::Other(kind)
        };
        self.0.insert(relative.to_path_buf(), entry);
        if kind.is_dir() {
            for child in fs::read_dir(&path)? {
                self.visit(root, &relative.join(child?.file_name()))?;
            }
        }
        Ok(())
    }

    fn print(&self, label: &str) {
        println!("inventory {label}:");
        for (path, entry) in &self.0 {
            let description = match entry {
                InputEntry::Directory => "directory".to_owned(),
                InputEntry::File(bytes) => format!("file bytes={}", bytes.len()),
                InputEntry::Symlink(target) => format!("symlink target={}", target.display()),
                InputEntry::Other(kind) => format!("other type={kind:?}"),
            };
            println!("  {}: {description}", path.display());
        }
    }

    fn compare(&self, expected: &Self, prefix: &str, failures: &mut Vec<String>) {
        for (path, entry) in &expected.0 {
            match self.0.get(path) {
                None => failures.push(format!("{prefix}: missing input {}", path.display())),
                Some(actual) if actual != entry => {
                    failures.push(format!(
                        "{prefix}: input type, bytes or link changed: {}",
                        path.display()
                    ));
                }
                Some(_) => {}
            }
        }
        for path in self.0.keys() {
            if !expected.0.contains_key(path) {
                failures.push(format!("{prefix}: unexpected input {}", path.display()));
            }
        }
    }
}

/// Проверка — только в свою очередь и раз за запуск; цела — `Healthy`, метки нет.
#[test]
fn the_check_runs_only_when_due_and_once() {
    let dir = Scratch::new();
    before_the_twentieth_launch(&dir, TrackId::new(), false);
    let core = Core::open(dir.path()).unwrap();

    let first = core.check_integrity().unwrap();
    let second = core.check_integrity().unwrap();

    assert_eq!(first, IntegrityOutcome::Healthy);
    assert_eq!(second, IntegrityOutcome::NotDue, "once per launch");
    drop(core);
    let core = Core::open(dir.path()).unwrap();
    assert_eq!(core.check_integrity().unwrap(), IntegrityOutcome::NotDue, "launch 21 is not due");
    assert!(!dir.0.join(format!("{DATABASE}.damaged")).exists());
}
