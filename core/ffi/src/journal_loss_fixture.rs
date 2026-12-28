//! Искусственные данные и наблюдения для journal-loss; production не меняется.

use std::collections::BTreeMap;
use std::fmt::Debug;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use plinth_library::model::{
    OutputDevice, PlayEvent, Playlist, PlaylistEntry, Rating, SyncedSettings, TrackUserData, VersionPreference,
};
use plinth_sync::journal::Journal;
use plinth_types::{CoreError, DeviceId, PlaylistId, Timestamp, TrackId};

use crate::session::{DATABASE, DEVICE, JOURNAL};
use crate::testing::Scratch;
use crate::{Core, NewPlay, PlaylistItem, StartupReport};

type Read<T> = Result<T, String>;

fn read<T>(result: Result<T, CoreError>) -> Read<T> {
    result.map_err(|error| format!("{error:?}"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Snapshot {
    users: Vec<Read<TrackUserData>>,
    all_users: Read<Vec<TrackUserData>>,
    playlists: Read<Vec<Playlist>>,
    items: Vec<Read<Vec<PlaylistItem>>>,
    entries: Vec<Read<Vec<PlaylistEntry>>>,
    plays: Read<Vec<PlayEvent>>,
    settings: Read<SyncedSettings>,
}

impl Snapshot {
    fn capture(core: &Core, tracks: &[TrackId], playlists: &[PlaylistId]) -> Self {
        // Каждый запрос исполняется даже после ошибки другого запроса.
        Self {
            users: tracks.iter().map(|track| read(core.user_data(*track))).collect(),
            all_users: read(core.with(|state| state.db.all_user_data())),
            playlists: read(core.playlists()),
            items: playlists.iter().map(|id| read(core.playlist_items(*id))).collect(),
            entries: playlists.iter().map(|id| read(core.with(|state| state.db.entries(*id)))).collect(),
            plays: read(core.recent_plays(u32::MAX)),
            settings: read(core.synced_settings()),
        }
    }

    fn validate(&self) {
        for value in &self.users {
            value.as_ref().unwrap();
        }
        self.all_users.as_ref().unwrap();
        self.playlists.as_ref().unwrap();
        for value in &self.items {
            value.as_ref().unwrap();
        }
        for value in &self.entries {
            value.as_ref().unwrap();
        }
        self.plays.as_ref().unwrap();
        self.settings.as_ref().unwrap();
    }

    fn compare(&self, expected: &Self, prefix: &str, failures: &mut Vec<String>) {
        check(&self.users, &expected.users, &format!("{prefix}: user_data"), failures);
        check(&self.all_users, &expected.all_users, &format!("{prefix}: all_user_data"), failures);
        check(&self.playlists, &expected.playlists, &format!("{prefix}: playlists"), failures);
        check(&self.items, &expected.items, &format!("{prefix}: playlist_items"), failures);
        check(&self.entries, &expected.entries, &format!("{prefix}: entries/positions"), failures);
        check(&self.plays, &expected.plays, &format!("{prefix}: recent_plays"), failures);
        check(&self.settings, &expected.settings, &format!("{prefix}: synced_settings"), failures);
    }
}

fn check<T: Debug + PartialEq>(actual: &T, expected: &T, label: &str, failures: &mut Vec<String>) {
    if actual != expected {
        failures.push(format!("{label}: expected {expected:?}; actual {actual:?}"));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Compact {
    BeforeLatest,
    AfterLatest,
    Never,
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Fault {
    None,
    MissingDirectory,
    EmptyDirectory,
    MissingSnapshot,
    MissingTail,
    DamagedSnapshot,
}

#[derive(PartialEq, Eq)]
struct InputInventory(BTreeMap<PathBuf, InputEntry>);

#[derive(PartialEq, Eq)]
enum InputEntry {
    Directory,
    File(Vec<u8>),
    Symlink(PathBuf),
    Other(fs::FileType),
}

impl InputInventory {
    fn capture(root: &Path) -> io::Result<Self> {
        let mut inventory = Self(BTreeMap::new());
        inventory.visit(root, Path::new(""))?;
        Ok(inventory)
    }

    fn visit(&mut self, root: &Path, relative: &Path) -> io::Result<()> {
        let path = if relative.as_os_str().is_empty() { root.to_path_buf() } else { root.join(relative) };
        let kind = fs::symlink_metadata(&path)?.file_type();
        // Исключение относится только к обычному lock в самом корне.
        if relative == Path::new("lock") && kind.is_file() {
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

pub(super) struct Fixture {
    dir: Scratch,
    tracks: [TrackId; 3],
    playlists: Vec<PlaylistId>,
    expected: Snapshot,
    stale_database: Vec<u8>,
    saved_files: Vec<(PathBuf, Vec<u8>)>,
    damaged: Option<Vec<u8>>,
}

impl Fixture {
    pub(super) fn populated(compact: Compact, deletions: bool) -> Self {
        let dir = Scratch::new();
        assert!(!dir.0.exists(), "данные теста должны быть новыми");
        let tracks = [TrackId::new(), TrackId::new(), TrackId::new()];
        let core = Core::open(dir.path()).unwrap();
        core.like(tracks[0]).unwrap();
        core.like(tracks[1]).unwrap();
        core.rate(tracks[0], Some(Rating::new(4).unwrap())).unwrap();
        core.rate(tracks[1], Some(Rating::new(2).unwrap())).unwrap();
        let road = core.create_playlist("Road 10".to_owned()).unwrap();
        let removed = core.create_playlist("Road 2".to_owned()).unwrap();
        let mut ids = Vec::new();
        for track in [tracks[0], tracks[1], tracks[0], tracks[2]] {
            ids.push(core.add_to_playlist(road.id, track, None).unwrap());
        }
        core.add_to_playlist(removed.id, tracks[1], None).unwrap();
        drop(core);
        if compact == Compact::BeforeLatest {
            compact_journal(&dir);
        }
        let stale_database = closed_database(&dir);

        let core = Core::open(dir.path()).unwrap();
        core.move_in_playlist(road.id, ids[2], 0).unwrap();
        let inserted = core.add_to_playlist(road.id, tracks[2], Some(1)).unwrap();
        core.rename_playlist(road.id, "Маршрут 10 🎧".to_owned()).unwrap();
        core.like(tracks[2]).unwrap();
        core.rate(tracks[0], Some(Rating::new(5).unwrap())).unwrap();
        core.set_version_preference(VersionPreference::Clean).unwrap();
        let first = core.record_play(play(tracks[0], 1, false, None)).unwrap();
        let skipped = core.record_play(play(tracks[1], 2, true, Some(tracks[0]))).unwrap();
        let last = core.record_play(play(tracks[0], 3, false, Some(tracks[1]))).unwrap();
        let mut order = vec![ids[2], inserted, ids[0], ids[1], ids[3]];
        if deletions {
            core.unlike(tracks[1]).unwrap();
            core.rate(tracks[1], None).unwrap();
            core.remove_from_playlist(ids[1]).unwrap();
            core.delete_playlist(removed.id).unwrap();
            order.retain(|id| *id != ids[1]);
        }
        let playlists = vec![road.id, removed.id];
        let expected = Snapshot::capture(&core, &tracks, &playlists);
        expected.validate();
        // Независимые проверки фикстуры: точные ID, дубли трека и порядок.
        assert_eq!(expected.items[0].as_ref().unwrap().iter().map(|item| item.id).collect::<Vec<_>>(), order);
        assert_eq!(
            expected.plays.as_ref().unwrap().iter().map(|event| event.id).collect::<Vec<_>>(),
            [last, skipped, first]
        );
        assert_eq!(expected.users[0].as_ref().unwrap().play_count, 2);
        assert_eq!(expected.users[0].as_ref().unwrap().last_played_at, Some(at(3)));
        assert_eq!(expected.users[1].as_ref().unwrap().play_count, 0);
        assert_eq!(expected.users[1].as_ref().unwrap().last_played_at, None);
        assert_eq!(expected.users[1].as_ref().unwrap().liked, !deletions);
        assert_eq!(expected.playlists.as_ref().unwrap().len(), if deletions { 1 } else { 2 });
        if deletions {
            assert!(expected.items[1].as_ref().unwrap().is_empty());
            assert!(expected.all_users.as_ref().unwrap().iter().all(|user| user.track != tracks[1]));
        }
        drop(core);
        if compact == Compact::AfterLatest {
            compact_journal(&dir);
        }
        let latest_database = closed_database(&dir);
        assert_ne!(latest_database, stale_database, "база содержит поздние операции");
        Self { dir, tracks, playlists, expected, stale_database, saved_files: Vec::new(), damaged: None }
    }

    pub(super) fn empty() -> Self {
        let dir = Scratch::new();
        assert!(!dir.0.exists());
        let tracks = [TrackId::new(), TrackId::new(), TrackId::new()];
        let core = Core::open(dir.path()).unwrap();
        assert_eq!(core.startup_report().unwrap(), ordinary_report());
        assert!(!core.restore_pending().unwrap());
        let expected = Snapshot::capture(&core, &tracks, &[]);
        expected.validate();
        assert!(expected.all_users.as_ref().unwrap().is_empty());
        assert!(expected.playlists.as_ref().unwrap().is_empty());
        assert!(expected.plays.as_ref().unwrap().is_empty());
        assert!(
            expected
                .users
                .iter()
                .zip(tracks)
                .all(|(user, track)| user.as_ref().unwrap() == &TrackUserData::empty(track))
        );
        drop(core);
        let stale_database = closed_database(&dir);
        Self { dir, tracks, playlists: Vec::new(), expected, stale_database, saved_files: Vec::new(), damaged: None }
    }

    pub(super) fn fault(&mut self, fault: Fault) {
        let before = closed_database(&self.dir);
        let journal = self.dir.0.join(JOURNAL);
        match fault {
            Fault::None => {}
            Fault::MissingDirectory | Fault::EmptyDirectory => {
                let saved = self.dir.0.join("journal-saved-by-test");
                fs::rename(&journal, &saved).unwrap();
                self.saved_files = files(&saved).unwrap();
                assert!(!self.saved_files.is_empty());
                if matches!(fault, Fault::EmptyDirectory) {
                    fs::create_dir(&journal).unwrap();
                    assert_eq!(fs::read_dir(&journal).unwrap().count(), 0);
                }
            }
            Fault::MissingSnapshot | Fault::MissingTail => {
                let name = if matches!(fault, Fault::MissingSnapshot) { "snapshot" } else { "tail" };
                let saved = self.dir.0.join(format!("{name}-saved-by-test"));
                let bytes = fs::read(journal.join(name)).unwrap();
                assert!(!bytes.is_empty(), "удаляется существующий файл");
                fs::rename(journal.join(name), &saved).unwrap();
                self.saved_files.push((saved, bytes));
                assert!(!journal.join(name).exists());
            }
            Fault::DamagedSnapshot => {
                let path = journal.join("snapshot");
                let mut bytes = fs::read(&path).unwrap();
                *bytes.last_mut().unwrap() ^= 0xff;
                fs::write(path, &bytes).unwrap();
                self.damaged = Some(bytes);
            }
        }
        assert_eq!(closed_database(&self.dir), before, "подготовка сбоя не меняет SQLite");
    }

    pub(super) fn rewind_database(&self) {
        assert_ne!(closed_database(&self.dir), self.stale_database);
        fs::write(self.dir.0.join(DATABASE), &self.stale_database).unwrap();
        assert_eq!(closed_database(&self.dir), self.stale_database);
    }

    pub(super) fn verify_refusal_twice(&self) {
        const MESSAGE: &str = "Невозможно определить актуальные данные библиотеки. Доступные исходные файлы сохранены.";
        // Только чтение bytes: fault/rewind уже завершены, все writer закрыты.
        closed_database(&self.dir);
        let expected = InputInventory::capture(&self.dir.0).expect("initial input inventory must be readable");
        let mut failures = Vec::new();
        for index in 0..2 {
            let prefix = format!("open #{}", index + 1);
            let outcome = match Core::open(self.dir.path()) {
                Err(CoreError::Unavailable { message }) => {
                    check(&message.as_str(), &MESSAGE, &format!("{prefix}: refusal message"), &mut failures);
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
            match InputInventory::capture(&self.dir.0) {
                Ok(actual) => {
                    eprintln!("{prefix}: {outcome}, inventory_exact={}", actual == expected);
                    actual.compare(&expected, &prefix, &mut failures);
                }
                Err(error) => failures.push(format!("{prefix}: input inventory unreadable: {error}")),
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    pub(super) fn verify_twice(&self, reports: Option<[StartupReport; 2]>) {
        let mut failures = Vec::new();
        // Ни первое расхождение, ни ошибка open/read не пропускает второй запуск.
        for index in 0..2 {
            let prefix = format!("open #{}", index + 1);
            match Core::open(self.dir.path()) {
                Ok(core) => {
                    let report = read(core.startup_report());
                    let pending = read(core.restore_pending());
                    let integrity = read(core.with(|state| state.db.integrity_problems()));
                    let observed = Snapshot::capture(&core, &self.tracks, &self.playlists);
                    eprintln!("{prefix}: report={report:?}, pending={pending:?}, exact={}", observed == self.expected);
                    observed.compare(&self.expected, &prefix, &mut failures);
                    check(&integrity, &Ok(Vec::new()), &format!("{prefix}: integrity_check"), &mut failures);
                    if let Some(expected) = reports {
                        check(&report, &Ok(expected[index]), &format!("{prefix}: startup_report"), &mut failures);
                    } else if let Err(error) = report {
                        failures.push(format!("{prefix}: startup_report: {error}"));
                    }
                    if let Err(error) = pending {
                        failures.push(format!("{prefix}: restore_pending: {error}"));
                    }
                }
                Err(error) => failures.push(format!("{prefix}: Core::open failed: {error:?}")),
            }
            for (path, expected) in &self.saved_files {
                check(
                    &fs::read(path).map_err(|error| error.to_string()),
                    &Ok(expected.clone()),
                    &format!("{prefix}: saved input {}", path.display()),
                    &mut failures,
                );
            }
            if let Some(damaged) = &self.damaged {
                let preserved = files(&self.dir.0.join(JOURNAL))
                    .map(|found| found.iter().any(|(_, bytes)| bytes == damaged))
                    .map_err(|error| error.to_string());
                check(&preserved, &Ok(true), &format!("{prefix}: damaged source preserved"), &mut failures);
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}

fn at(sequence: i64) -> Timestamp {
    Timestamp::from_millis(1_797_800_000_000 + sequence * 1_000)
}

fn play(track: TrackId, sequence: i64, skipped: bool, previous_track: Option<TrackId>) -> NewPlay {
    NewPlay {
        track,
        version: None,
        source: None,
        started_at: at(sequence),
        utc_offset_minutes: 300,
        listened: Duration::from_secs(if skipped { 5 } else { 30 }),
        track_length: Some(Duration::from_secs(40)),
        skipped_at: skipped.then_some(Duration::from_secs(7)),
        output: if skipped { OutputDevice::Bluetooth } else { OutputDevice::Headphones },
        previous_track,
    }
}

fn compact_journal(dir: &Scratch) {
    let device: DeviceId = fs::read_to_string(dir.0.join(DEVICE)).unwrap().trim().parse().unwrap();
    Journal::open(&dir.0.join(JOURNAL), device).unwrap().compact().unwrap();
}

fn closed_database(dir: &Scratch) -> Vec<u8> {
    for suffix in ["-wal", "-shm"] {
        assert!(
            !dir.0.join(format!("{DATABASE}{suffix}")).exists(),
            "SQLite должна быть закрыта и checkpoint завершён"
        );
    }
    fs::read(dir.0.join(DATABASE)).unwrap()
}

fn files(dir: &Path) -> io::Result<Vec<(PathBuf, Vec<u8>)>> {
    let mut result = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            result.extend(files(&path)?);
        } else {
            let bytes = fs::read(&path)?;
            result.push((path, bytes));
        }
    }
    Ok(result)
}

pub(super) fn ordinary_report() -> StartupReport {
    StartupReport { database_recovered: false, restored_from_journal: false, journal_started_over: false }
}
