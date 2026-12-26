//! Самостоятельные входы и точный отказ без записи для второго этапа.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use plinth_library::db::JournalMark;
use plinth_library::model::{Playlist, PlaylistEntry, Rating, SyncedSettings, TrackUserData};
use plinth_sync::journal::Journal;
use plinth_types::{CoreError, DeviceId, PlaylistId, TrackId};

use crate::Core;

// Контракт планируемого барьера: существующий тип ошибки, без путей.
const AMBIGUOUS_INPUTS: &str =
    "Невозможно определить актуальные данные библиотеки. Доступные исходные файлы сохранены.";
use crate::session::{DATABASE, DEVICE, JOURNAL};
use crate::testing::Scratch;

#[derive(Debug, Clone, PartialEq, Eq)]
struct View {
    users: Vec<TrackUserData>,
    all_users: Vec<TrackUserData>,
    playlists: Vec<Playlist>,
    entries: Vec<PlaylistEntry>,
    settings: SyncedSettings,
}

impl View {
    fn capture(core: &Core, tracks: &[TrackId], playlist: PlaylistId) -> Result<Self, CoreError> {
        Ok(Self {
            users: tracks.iter().map(|track| core.user_data(*track)).collect::<Result<_, _>>()?,
            all_users: core.with(|state| state.db.all_user_data())?,
            playlists: core.playlists()?,
            entries: core.with(|state| state.db.entries(playlist))?,
            settings: core.synced_settings()?,
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Inputs {
    directories: BTreeSet<PathBuf>,
    files: BTreeMap<PathBuf, Vec<u8>>,
}

impl Inputs {
    fn capture(root: &Path) -> io::Result<Self> {
        let mut inputs = Self { directories: BTreeSet::new(), files: BTreeMap::new() };
        inputs.visit(root, Path::new(""))?;
        Ok(inputs)
    }

    fn visit(&mut self, root: &Path, relative: &Path) -> io::Result<()> {
        for entry in fs::read_dir(root.join(relative))? {
            let entry = entry?;
            let path = relative.join(entry.file_name());
            // Единственное исключение — служебный замок, не источник данных.
            if path == Path::new("lock") {
                continue;
            }
            if entry.file_type()?.is_dir() {
                self.directories.insert(path.clone());
                self.visit(root, &path)?;
            } else {
                self.files.insert(path.clone(), fs::read(root.join(path))?);
            }
        }
        Ok(())
    }

    fn compare(&self, actual: &Self, prefix: &str, failures: &mut Vec<String>) {
        if self.directories != actual.directories {
            failures.push(format!(
                "{prefix}: data directories changed: before={:?}, after={:?}",
                self.directories, actual.directories
            ));
        }
        for (path, expected) in &self.files {
            match actual.files.get(path) {
                Some(found) if found == expected => {}
                Some(found) => {
                    let offset = expected.iter().zip(found).position(|(a, b)| a != b);
                    failures.push(format!(
                        "{prefix}: input {} changed: {} -> {} bytes, first difference={offset:?}",
                        path.display(),
                        expected.len(),
                        found.len()
                    ));
                }
                None => failures.push(format!("{prefix}: input {} disappeared", path.display())),
            }
        }
        for path in actual.files.keys().filter(|path| !self.files.contains_key(*path)) {
            failures.push(format!("{prefix}: new data file {}", path.display()));
        }
    }
}

pub(super) struct Fixture {
    dir: Scratch,
    pub(super) tracks: [TrackId; 3],
    playlist: PlaylistId,
    expected: View,
    mark: JournalMark,
}

impl Fixture {
    pub(super) fn seed() -> Self {
        let dir = Scratch::new();
        assert!(!dir.0.exists());
        let tracks = [TrackId::new(), TrackId::new(), TrackId::new()];
        let core = Core::open(dir.path()).unwrap();
        core.like(tracks[0]).unwrap();
        core.rate(tracks[0], Some(Rating::new(4).unwrap())).unwrap();
        let playlist = core.create_playlist("Последний плейлист 🎧".to_owned()).unwrap().id;
        core.add_to_playlist(playlist, tracks[0], None).unwrap();
        let expected = View::capture(&core, &tracks, playlist).unwrap();
        assert!(expected.users[0].liked);
        assert_eq!(expected.entries.len(), 1);
        let mark = core.with(|state| state.db.journal_mark()).unwrap().unwrap();
        assert!(mark.seq > 0);
        drop(core);
        let fixture = Self { dir, tracks, playlist, expected, mark };
        fixture.compact();
        fixture.database();
        fixture
    }

    pub(super) fn fork(&self) -> Self {
        let dir = Scratch::new();
        assert!(!dir.0.exists());
        fs::create_dir(&dir.0).unwrap();
        let inputs = Inputs::capture(&self.dir.0).unwrap();
        for directory in &inputs.directories {
            fs::create_dir_all(dir.0.join(directory)).unwrap();
        }
        for (path, bytes) in inputs.files {
            fs::write(dir.0.join(path), bytes).unwrap();
        }
        let fixture = Self {
            dir,
            tracks: self.tracks,
            playlist: self.playlist,
            expected: self.expected.clone(),
            mark: self.mark,
        };
        assert_eq!(fixture.database(), self.database());
        fixture
    }

    pub(super) fn edit(&mut self, work: impl FnOnce(&Core)) {
        let core = Core::open(self.dir.path()).unwrap();
        work(&core);
        self.expected = View::capture(&core, &self.tracks, self.playlist).unwrap();
        self.mark = core.with(|state| state.db.journal_mark()).unwrap().unwrap();
        drop(core);
        self.database();
    }

    pub(super) fn delete_last_data(&mut self) {
        let track = self.tracks[0];
        let playlist = self.playlist;
        let entry = self.expected.entries[0].id;
        self.edit(|core| {
            core.unlike(track).unwrap();
            core.rate(track, None).unwrap();
            core.remove_from_playlist(entry).unwrap();
            core.delete_playlist(playlist).unwrap();
        });
        assert_eq!(self.expected.users, self.tracks.map(TrackUserData::empty));
        assert!(self.expected.all_users.is_empty());
        assert!(self.expected.playlists.is_empty());
        assert!(self.expected.entries.is_empty());
        assert_eq!(self.expected.settings, SyncedSettings::default());
        assert!(self.mark.seq > 0, "пустая проекция имеет историю");
    }

    pub(super) fn compact(&self) {
        let device: DeviceId = fs::read_to_string(self.dir.0.join(DEVICE)).unwrap().trim().parse().unwrap();
        Journal::open(&self.dir.0.join(JOURNAL), device).unwrap().compact().unwrap();
    }

    pub(super) fn database(&self) -> Vec<u8> {
        for suffix in ["-wal", "-shm"] {
            assert!(!self.dir.0.join(format!("{DATABASE}{suffix}")).exists(), "нужна закрытая SQLite");
        }
        self.bytes(DATABASE)
    }

    pub(super) fn bytes(&self, path: &str) -> Vec<u8> {
        fs::read(self.dir.0.join(path)).unwrap()
    }

    pub(super) fn mark(&self) -> JournalMark {
        self.mark
    }

    pub(super) fn replace(&self, path: &str, bytes: &[u8]) {
        fs::write(self.dir.0.join(path), bytes).unwrap();
        assert_eq!(self.bytes(path), bytes);
    }

    pub(super) fn damage_snapshot(&self) {
        let mut bytes = self.bytes("journal/snapshot");
        *bytes.last_mut().unwrap() ^= 0xff;
        self.replace("journal/snapshot", &bytes);
    }

    pub(super) fn withhold_journal(&self) {
        fs::rename(self.dir.0.join(JOURNAL), self.dir.0.join("withheld-by-test")).unwrap();
        assert!(!self.dir.0.join(JOURNAL).exists());
    }

    pub(super) fn assert_equal_marks_but_divergent(&self, other: &Self) {
        assert_eq!(self.mark, other.mark);
        assert_eq!(self.bytes(DEVICE), other.bytes(DEVICE));
        assert_eq!(self.bytes("journal/snapshot"), other.bytes("journal/snapshot"));
        assert_ne!(self.bytes("journal/tail"), other.bytes("journal/tail"));
        assert_ne!(self.expected, other.expected);
        eprintln!("same mark {:?}, different tails and exact projections", self.mark);
    }

    pub(super) fn verify_locked_twice(&self) {
        let held = Core::open(self.dir.path()).unwrap();
        let original = Inputs::capture(&self.dir.0).unwrap();
        let mut failures = Vec::new();
        for index in 1..=2 {
            let prefix = format!("locked open #{index}");
            match Core::open(self.dir.path()) {
                Err(CoreError::Unavailable { message }) if message == "core: the data dir is already open" => {
                    eprintln!("{prefix}: exact lock refusal received");
                }
                Err(error) => failures.push(format!("{prefix}: wrong error: {error:?}")),
                Ok(core) => {
                    drop(core);
                    failures.push(format!("{prefix}: the second writer was accepted"));
                }
            }
            match Inputs::capture(&self.dir.0) {
                Ok(actual) => original.compare(&actual, &prefix, &mut failures),
                Err(error) => failures.push(format!("{prefix}: input inventory failed: {error}")),
            }
        }
        drop(held);
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    pub(super) fn verify_twice(&self, expect_refusal: bool) {
        let original = Inputs::capture(&self.dir.0).unwrap();
        assert!(original.files.contains_key(Path::new(DATABASE)));
        assert!(original.files.contains_key(Path::new(DEVICE)));
        let mut failures = Vec::new();
        for index in 1..=2 {
            let prefix = format!("open #{index}");
            match Core::open(self.dir.path()) {
                Ok(core) => {
                    let observed = View::capture(&core, &self.tracks, self.playlist);
                    eprintln!(
                        "{prefix}: report={:?}, exact={}",
                        core.startup_report(),
                        matches!(&observed, Ok(found) if found == &self.expected)
                    );
                    if expect_refusal {
                        failures.push(format!("{prefix}: ambiguous inputs opened as an ordinary Core"));
                        // Эти данные — диагностика воспроизведения, не разрешение продолжать запуск.
                        if let Ok(found) = &observed
                            && found != &self.expected
                        {
                            eprintln!("{prefix}: projection changed: expected {:?}; actual {found:?}", self.expected);
                        }
                    } else {
                        match observed {
                            Ok(found) if found == self.expected => {}
                            Ok(found) => failures.push(format!(
                                "{prefix}: projection changed: expected {:?}; actual {found:?}",
                                self.expected
                            )),
                            Err(error) => failures.push(format!("{prefix}: reading projection failed: {error:?}")),
                        }
                    }
                    match core.with(|state| state.db.integrity_problems()) {
                        Ok(problems) if problems.is_empty() => {}
                        result => failures.push(format!("{prefix}: integrity_check: {result:?}")),
                    }
                    // Дескрипторы закрыты перед проверкой каждого активного источника.
                    drop(core);
                }
                Err(CoreError::Unavailable { message }) if expect_refusal && message == AMBIGUOUS_INPUTS => {
                    eprintln!("{prefix}: exact ambiguity refusal received");
                }
                Err(error) => failures.push(format!("{prefix}: wrong open error: {error:?}")),
            }
            if expect_refusal {
                match Inputs::capture(&self.dir.0) {
                    Ok(actual) => original.compare(&actual, &prefix, &mut failures),
                    Err(error) => failures.push(format!("{prefix}: input inventory failed: {error}")),
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}
