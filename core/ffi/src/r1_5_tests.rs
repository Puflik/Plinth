//! E44: ложный user_version текущей схемы запрещает startup без изменения входов.
//! Исправная совместимая схема отдельно сохраняет подтверждённый лайк.

use std::fs;
use std::io::{Seek, SeekFrom, Write};

use plinth_types::TrackId;

use crate::session::{Core, DATABASE};
use crate::testing::Scratch;

/// Реальная схема уже последняя: меняется лишь заявленная версия в заголовке.
/// Ни миграция, ни карантин не вправе менять этот набор при двух отказах.
#[test]
fn inconsistent_schema_header_refuses_without_migration_or_quarantine_twice() {
    let dir = Scratch::new();
    let track = TrackId::new();
    prepare_confirmed_like(&dir, track);
    let database = dir.0.join(DATABASE);
    let before = fs::read(&database).unwrap();
    let original_version = u32::from_be_bytes(before[60..64].try_into().unwrap());
    assert_ne!(original_version, 1, "the real initial schema is not version 1");
    let mut file = fs::OpenOptions::new().write(true).open(&database).unwrap();
    file.seek(SeekFrom::Start(60)).unwrap();
    file.write_all(&1_u32.to_be_bytes()).unwrap();
    drop(file);
    let after = fs::read(&database).unwrap();
    assert_eq!(after.len(), before.len());
    assert_eq!(&after[..60], &before[..60]);
    assert_eq!(&after[60..64], &1_u32.to_be_bytes());
    assert_eq!(&after[64..], &before[64..]);
    println!(
        "fault=[60,64) original_user_version={original_version} new_user_version=1 sql_bytes={} unchanged_elsewhere=true",
        before.len()
    );

    // После fault до этих двух попыток хранилища больше не открываются.
    let expected = InputInventory::capture(&dir.0).expect("initial input inventory must be readable");
    expected.print("after header fault, before first open");
    const MESSAGE: &str = "Невозможно определить актуальные данные библиотеки. Доступные исходные файлы сохранены.";
    let mut failures = Vec::new();
    for index in 1..=2 {
        let prefix = format!("open #{index}");
        let outcome = match Core::open(dir.path()) {
            Err(plinth_types::CoreError::Unavailable { message }) => {
                if message != MESSAGE {
                    failures.push(format!("{prefix}: expected refusal message {MESSAGE:?}, actual {message:?}"));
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
                eprintln!("{prefix}: {outcome}, inventory_exact={}", actual == expected);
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

/// Самостоятельный исправный контроль не использует повреждённые входы A.
#[test]
fn healthy_compatible_schema_keeps_the_confirmed_like() {
    let dir = Scratch::new();
    let track = TrackId::new();
    prepare_confirmed_like(&dir, track);
    let before = fs::read(dir.0.join(DATABASE)).unwrap();
    let version = u32::from_be_bytes(before[60..64].try_into().unwrap());
    assert_ne!(version, 1);
    let core = Core::open(dir.path()).unwrap();
    let report = core.startup_report().unwrap();
    let flags = (report.database_recovered, report.restored_from_journal, report.journal_started_over);
    let liked = core.user_data(track).unwrap().liked;
    println!("healthy_reopen user_version={version} startup_flags={flags:?} liked={liked}");
    assert_eq!(flags, (false, false, false));
    assert!(liked);
    drop(core);
    assert_no_migration_aside(&dir);
}

fn prepare_confirmed_like(dir: &Scratch, track: TrackId) {
    let core = Core::open(dir.path()).unwrap();
    core.like(track).unwrap();
    let liked = core.user_data(track).unwrap().liked;
    println!("scratch={} track={track} confirmed_like={liked}", dir.0.display());
    assert!(liked);
    drop(core);
    // Закрытый штатный Core оставляет актуальный заголовок без WAL-перекрытия.
    assert!(!dir.0.join(format!("{DATABASE}-wal")).exists());
    assert_no_migration_aside(dir);
}

fn assert_no_migration_aside(dir: &Scratch) {
    let prefix = format!("{DATABASE}.migration-failed-");
    let aside: Vec<_> = fs::read_dir(&dir.0)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(&prefix))
        .collect();
    assert!(aside.is_empty(), "unexpected migration quarantine: {aside:?}");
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
        let path = if relative.as_os_str().is_empty() { root.to_path_buf() } else { root.join(relative) };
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
                InputEntry::File(bytes) if path == std::path::Path::new(DATABASE) && bytes.len() >= 64 => {
                    let version = u32::from_be_bytes(bytes[60..64].try_into().unwrap());
                    format!("file bytes={} user_version={version}", bytes.len())
                }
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
                    failures.push(format!("{prefix}: input type, bytes or link changed: {}", path.display()));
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
