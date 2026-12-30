//! Р1.4 (`docs/work/r1-4.md`, ревью v0.2, находка 4): снимок журнала, который
//! не читается, больше не запирает ядро. Он ложится рядом копией, журнал
//! начинается заново с тем пользовательским, что показывала база, а у
//! установки новое имя: копия в папке, записанная до порчи, становится чужой —
//! её не перезапишут, и из неё можно восстановиться.

use std::fs;
use std::path::PathBuf;

use plinth_sync::journal::Journal;
use plinth_types::{CoreError, DeviceId, TrackId};

use crate::session::{Core, DATABASE, DEVICE, JOURNAL};
use crate::testing::Scratch;

fn snapshot(dir: &Scratch) -> PathBuf {
    dir.0.join(JOURNAL).join("snapshot")
}

/// Сворачивает журнал ядра в снимок: всё пользовательское — в файле
/// `snapshot`, хвост пуст. Так выглядит журнал, проживший не один сеанс.
fn compact(dir: &Scratch) {
    let device: DeviceId = fs::read_to_string(dir.0.join(DEVICE)).unwrap().trim().parse().unwrap();
    Journal::open(&dir.0.join(JOURNAL), device).unwrap().compact().unwrap();
}

/// Последний байт снимка другой — сумма не сходится. Испорченные байты.
fn damage(dir: &Scratch) -> Vec<u8> {
    let path = snapshot(dir);
    let mut bytes = fs::read(&path).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 0xFF;
    fs::write(&path, &bytes).unwrap();
    bytes
}

/// Отложенные в сторону снимки.
pub(crate) fn aside(dir: &Scratch) -> Vec<String> {
    fs::read_dir(dir.0.join(JOURNAL).join("aside"))
        .into_iter()
        .flatten()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("snapshot.damaged-"))
        .collect()
}

fn remove_database(dir: &Scratch) {
    for suffix in ["", "-wal", "-shm"] {
        let _ = fs::remove_file(dir.0.join(format!("{DATABASE}{suffix}")));
    }
}

/// Порча снимка не запирает ядро: лайк и плейлист переходят в новый журнал из
/// базы, испорченный файл лежит рядом байт в байт.
#[test]
fn a_damaged_journal_snapshot_no_longer_locks_the_core() {
    let dir = Scratch::new();
    let track = TrackId::new();
    let road = {
        let core = Core::open(dir.path()).unwrap();
        core.like(track).unwrap();
        let road = core.create_playlist("Road".to_owned()).unwrap();
        core.add_to_playlist(road.id, track, None).unwrap();
        road
    };
    compact(&dir);
    let damaged = damage(&dir);

    let opened = Core::open(dir.path());

    assert!(opened.is_ok(), "the core is locked out: {:?}", opened.as_ref().err());
    let core = opened.unwrap();
    assert!(core.user_data(track).unwrap().liked, "the like came over from the database");
    assert_eq!(core.playlists().unwrap(), vec![road.clone()]);
    assert_eq!(core.playlist_items(road.id).unwrap().len(), 1);
    let kept = aside(&dir);
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(fs::read(dir.0.join(JOURNAL).join("aside").join(&kept[0])).unwrap(), damaged);
}

/// Копия в папке, записанная до порчи, этой установке больше не своя: новые
/// копии идут под новым именем, а старая читается как чужая — её не
/// перезапишут, и из неё можно вернуть недостающее.
#[test]
fn the_folder_copy_made_before_the_damage_is_read_and_not_overwritten() {
    let dir = Scratch::new();
    let before = {
        let core = Core::open(dir.path()).unwrap();
        core.like(TrackId::new()).unwrap();
        core.mirror_copy().unwrap()
    };
    compact(&dir);
    damage(&dir);

    let opened = Core::open(dir.path());

    assert!(opened.is_ok(), "the core is locked out: {:?}", opened.as_ref().err());
    let core = opened.unwrap();
    assert_ne!(core.mirror_copy().unwrap().name, before.name, "new copies go to a new file");
    let found = core.inspect_mirror(vec![before]).unwrap();
    assert_eq!(found.likes, 1, "the copy made before the damage is read, not skipped as this installation's own");
}

/// Пропала и база — переносить нечего, журнал начат пустым. Всё возвращает
/// копия из папки.
#[test]
fn with_the_database_gone_too_the_folder_copy_brings_everything_back() {
    let dir = Scratch::new();
    let track = TrackId::new();
    let copy = {
        let core = Core::open(dir.path()).unwrap();
        core.like(track).unwrap();
        let road = core.create_playlist("Road".to_owned()).unwrap();
        core.add_to_playlist(road.id, track, None).unwrap();
        core.mirror_copy().unwrap()
    };
    compact(&dir);
    damage(&dir);
    remove_database(&dir);

    let opened = Core::open(dir.path());

    assert!(opened.is_ok(), "the core is locked out: {:?}", opened.as_ref().err());
    let core = opened.unwrap();
    assert!(!core.user_data(track).unwrap().liked, "nothing to carry over: the database was gone");
    let restored = core.restore_mirror(vec![copy]).unwrap();
    assert_eq!(restored.merged, 1);
    assert!(core.user_data(track).unwrap().liked);
    assert_eq!(core.playlists().unwrap().len(), 1);
}

/// Страж: журнал более новой версии приложения не испорчен. Ядро, как и
/// прежде, не открывается и ничего не трогает — ни снимок, ни имя установки.
#[test]
fn a_journal_from_a_newer_app_still_stops_the_core_and_stays_untouched() {
    let dir = Scratch::new();
    Core::open(dir.path()).unwrap().like(TrackId::new()).unwrap();
    compact(&dir);
    let path = snapshot(&dir);
    let mut bytes = fs::read(&path).unwrap();
    bytes[4] += 1;
    fs::write(&path, &bytes).unwrap();
    let device = fs::read_to_string(dir.0.join(DEVICE)).unwrap();

    let opened = Core::open(dir.path());

    assert!(matches!(opened, Err(CoreError::Storage { .. })), "{:?}", opened.as_ref().err());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(fs::read_to_string(dir.0.join(DEVICE)).unwrap(), device);
    assert!(aside(&dir).is_empty());
}

/// Отчёт о запуске говорит, что журнал начат заново и что из базы было что
/// перенести. Следующее открытие — обычное: ничего не восстанавливает и новых
/// копий не откладывает.
#[test]
fn after_starting_over_the_next_open_is_ordinary() {
    let dir = Scratch::new();
    let track = TrackId::new();
    Core::open(dir.path()).unwrap().like(track).unwrap();
    compact(&dir);
    damage(&dir);
    let report = Core::open(dir.path()).unwrap().startup_report().unwrap();
    assert!(report.journal_started_over);
    assert!(report.restored_from_journal, "the like came over from the database");
    assert!(!report.database_recovered);

    let core = Core::open(dir.path()).unwrap();

    let report = core.startup_report().unwrap();
    assert!(!report.journal_started_over);
    assert!(!report.restored_from_journal);
    assert!(core.user_data(track).unwrap().liked);
    assert_eq!(aside(&dir).len(), 1);
}

/// Базы не было — журнал начат заново пустым, и отчёт это различает: вернуть
/// данные может только копия в папке.
#[test]
fn a_journal_started_over_with_nothing_to_carry_says_so() {
    let dir = Scratch::new();
    Core::open(dir.path()).unwrap().like(TrackId::new()).unwrap();
    compact(&dir);
    damage(&dir);
    remove_database(&dir);

    let report = Core::open(dir.path()).unwrap().startup_report().unwrap();

    assert!(report.journal_started_over);
    assert!(!report.restored_from_journal, "nothing came over: only the folder copy can bring the data back");
}

// Shared test-only materialization and independent eight-domain oracle for E01–E20.
use plinth_library::db::{Database, IntegrityCheck};
use plinth_library::model::{
    BlockEntry, BlockTarget, DecidedBy, MergeDecision, OutputDevice, PlayEvent, Playlist, PlaylistEntry, PlaylistKind,
    Rating, Setting, Subscription, SyncedSettings, TrackPair, TrackUserData, Verdict, VersionPreference,
};
use plinth_sync::journal::{Op, rebuild, start_over};
use plinth_types::{ArtistId, MergeDecisionId, PlayEventId, PlaylistEntryId, PlaylistId, Timestamp};
use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Projection {
    users: Vec<TrackUserData>,
    playlists: Vec<Playlist>,
    entries: Vec<PlaylistEntry>,
    plays: Vec<PlayEvent>,
    decisions: Vec<MergeDecision>,
    subscriptions: Vec<Subscription>,
    blocks: Vec<BlockEntry>,
    settings: SyncedSettings,
}
impl Projection {
    fn from_db(db: &Database) -> Self {
        let playlists = db.playlists().unwrap();
        let entries = playlists.iter().flat_map(|p| db.entries(p.id).unwrap()).collect();
        let mut view = Self {
            users: db.all_user_data().unwrap(),
            playlists,
            entries,
            plays: db.recent_plays(u32::MAX).unwrap(),
            decisions: db.merge_decisions().unwrap(),
            subscriptions: db.subscriptions().unwrap(),
            blocks: db.blocklist().unwrap(),
            settings: db.synced_settings().unwrap(),
        };
        view.sort();
        view
    }
    fn sort(&mut self) {
        self.users.sort_by_key(|r| r.track);
        self.playlists.sort_by_key(|r| r.id);
        self.entries.sort_by_key(|r| r.id);
        self.plays.sort_by_key(|r| r.id);
        self.decisions.sort_by_key(|r| r.id);
        self.subscriptions.sort_by_key(|r| r.artist);
        self.blocks.sort_by_key(|r| format!("{:?}", r.target));
    }
    pub(crate) fn read(core: &Core) -> Self {
        core.with(|s| Ok(Self::from_db(&s.db))).unwrap()
    }
    pub(crate) fn assert_on(&self, core: &Core) {
        assert_eq!(Self::read(core), *self);
    }
    pub(crate) fn after_deletions(&self, road: PlaylistId, kino: TrackId, queen: TrackId) -> Self {
        let mut expected = self.clone();
        expected.playlists.retain(|p| p.id != road);
        expected.entries.retain(|p| p.playlist != road);
        expected.users.iter_mut().find(|u| u.track == kino).unwrap().liked = false;
        expected.users.iter_mut().find(|u| u.track == queen).unwrap().rating = None;
        expected.rebuilt()
    }
    pub(crate) fn without_playlist(&self, road: PlaylistId) -> Self {
        let mut expected = self.clone();
        expected.playlists.retain(|p| p.id != road);
        expected.entries.retain(|p| p.playlist != road);
        expected
    }
    pub(crate) fn without_rating(&self, track: TrackId) -> Self {
        let mut expected = self.clone();
        expected.users.iter_mut().find(|u| u.track == track).unwrap().rating = None;
        expected.rebuilt()
    }
    pub(crate) fn rebuilt(&self) -> Self {
        let mut expected = self.clone();
        expected.users.retain(|u| u.liked || u.rating.is_some() || u.play_count > 0 || u.last_played_at.is_some());
        expected
    }
    pub(crate) fn relinked(&self, old: TrackId, new: TrackId) -> Self {
        let mut expected = self.rebuilt();
        expected.users.iter_mut().find(|u| u.track == old).unwrap().track = new;
        expected.sort();
        expected
    }
    pub(crate) fn plus(&self, other: &Self) -> Self {
        let mut expected = self.clone();
        expected.users.extend(other.users.clone());
        expected.playlists.extend(other.playlists.clone());
        expected.entries.extend(other.entries.clone());
        expected.plays.extend(other.plays.clone());
        expected.decisions.extend(other.decisions.clone());
        expected.subscriptions.extend(other.subscriptions.clone());
        expected.blocks.extend(other.blocks.clone());
        if other.settings != SyncedSettings::default() {
            expected.settings = other.settings.clone();
        }
        expected.sort();
        expected
    }
}

/// Every expected field below is a literal recipe, not a result of rebuild/comparison.
pub(crate) fn seed_neighbors(core: &Core) -> Projection {
    let mut expected = Projection::read(core);
    let (a, b) = (TrackId::new(), TrackId::new());
    let at = |n: i64| Timestamp::from_millis(1_800_000_000_000 + n);
    let playlist =
        Playlist { id: PlaylistId::new(), name: "Neighbor 🎧".into(), kind: PlaylistKind::Manual, created_at: at(0) };
    let first = PlaylistEntry {
        id: PlaylistEntryId::new(),
        playlist: playlist.id,
        track: a,
        position: "80".parse().unwrap(),
        added_at: at(1),
    };
    // Same track twice, distinct IDs and positions: no set-like oracle is sufficient.
    let second = PlaylistEntry {
        id: PlaylistEntryId::new(),
        position: "8180".parse().unwrap(),
        added_at: at(2),
        ..first.clone()
    };
    let play = PlayEvent {
        id: PlayEventId::new(),
        track: a,
        version: None,
        source: None,
        started_at: at(3),
        utc_offset_minutes: 330,
        listened: Duration::from_secs(120),
        track_length: Some(Duration::from_secs(240)),
        skipped_at: None,
        output: OutputDevice::Headphones,
        previous_track: Some(b),
    };
    let decision = MergeDecision {
        id: MergeDecisionId::new(),
        pair: TrackPair::new(a, b).unwrap(),
        verdict: Verdict::Split,
        by: DecidedBy::User,
        decided_at: at(4),
    };
    let subscription = Subscription { artist: ArtistId::new(), since: at(5) };
    let block = BlockEntry { target: BlockTarget::Track(b), since: at(6) };
    for op in [
        Op::Like { track: a },
        Op::Rate { track: b, rating: Some(Rating::new(4).unwrap()) },
        Op::CreatePlaylist(playlist.clone()),
        Op::AddEntry(first.clone()),
        Op::AddEntry(second.clone()),
        Op::Play(play.clone()),
        Op::Decide(decision.clone()),
        Op::Subscribe(subscription.clone()),
        Op::Block(block.clone()),
        Op::Set(Setting::VersionPreference(VersionPreference::Clean)),
    ] {
        core.record(&op).unwrap();
    }
    expected.users.extend([
        TrackUserData { track: a, liked: true, rating: None, play_count: 1, last_played_at: Some(at(3)) },
        TrackUserData {
            track: b,
            liked: false,
            rating: Some(Rating::new(4).unwrap()),
            play_count: 0,
            last_played_at: None,
        },
    ]);
    expected.playlists.push(playlist);
    expected.entries.extend([first, second]);
    expected.plays.push(play);
    expected.decisions.push(decision);
    expected.subscriptions.push(subscription);
    expected.blocks.push(block);
    expected.settings = SyncedSettings { version_preference: VersionPreference::Clean };
    expected.sort();
    expected.assert_on(core);
    expected
}
pub(crate) fn seed_or_read(dir: &Scratch, seeded: bool) -> Projection {
    let core = Core::open(dir.path()).unwrap();
    ordinary(&core);
    if seeded { seed_neighbors(&core) } else { Projection::read(&core) }
}
pub(crate) fn ordinary(core: &Core) {
    let r = core.startup_report().unwrap();
    assert!(!r.database_recovered && !r.restored_from_journal && !r.journal_started_over, "{r:?}");
}
pub(crate) fn assert_reopens(dir: &Scratch, expected: &Projection) {
    for _ in 0..2 {
        let core = Core::open(dir.path()).unwrap();
        ordinary(&core);
        expected.assert_on(&core);
    }
}

pub(crate) fn save_mirror(dir: &Scratch, label: &str, name: &str, content: &[u8]) -> PathBuf {
    let folder = dir.0.join("saved-by-test").join(label);
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join(name);
    fs::write(&path, content).unwrap();
    path
}
pub(crate) fn assert_mirror(path: &Path, name: &str, content: &[u8]) {
    assert_eq!(path.file_name().unwrap().to_str().unwrap(), name);
    assert_eq!(fs::read(path).unwrap(), content);
}
pub(crate) fn complete_start_over(dir: &Scratch) -> usize {
    let old: DeviceId = fs::read_to_string(dir.0.join(DEVICE)).unwrap().trim().parse().unwrap();
    let new = DeviceId::new();
    fs::write(dir.0.join(DEVICE), new.to_string()).unwrap();
    complete_with_device(dir, old, new)
}
/// H only: explicit lower materialization; never called by the A oracle.
pub(crate) fn complete_with_device(dir: &Scratch, old: DeviceId, new: DeviceId) -> usize {
    let damaged = fs::read(snapshot(dir)).unwrap();
    let previous = aside(dir);
    let opened = Database::open(&dir.0.join(DATABASE), IntegrityCheck::Skip).unwrap();
    assert!(opened.recovery.is_none());
    let db = opened.db;
    let carried = start_over(&dir.0.join(JOURNAL), new, &db, old).unwrap();
    let journal = Journal::open(&dir.0.join(JOURNAL), new).unwrap();
    if carried > 0 {
        assert!(journal.superseded().contains(&old));
    }
    rebuild(&journal, &db).unwrap();
    assert_eq!(db.journal_mark().unwrap(), Some(journal.mark()));
    drop(journal);
    drop(db);
    let kept = aside(dir);
    assert_eq!(kept.len(), previous.len() + 1);
    let added: Vec<_> = kept.iter().filter(|n| !previous.contains(n)).collect();
    assert_eq!(added.len(), 1);
    assert_eq!(fs::read(dir.0.join(JOURNAL).join("aside").join(added[0])).unwrap(), damaged);
    carried
}
pub(crate) fn explicit_pending(dir: &Scratch) {
    fs::write(dir.0.join("restore-pending"), b"1").unwrap();
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct InputInventory(BTreeMap<PathBuf, InputEntry>);
#[derive(Debug, PartialEq, Eq)]
enum InputEntry {
    Directory,
    File(Vec<u8>),
    Symlink(PathBuf),
    Other(fs::FileType),
}
impl InputInventory {
    pub(crate) fn capture(root: &Path) -> io::Result<Self> {
        fn visit(root: &Path, dir: &Path, entries: &mut BTreeMap<PathBuf, InputEntry>) -> io::Result<()> {
            for entry in fs::read_dir(dir)? {
                let entry = entry?;
                let path = entry.path();
                let metadata = fs::symlink_metadata(&path)?;
                let rel = path.strip_prefix(root).unwrap().to_owned();
                let kind = metadata.file_type();
                if rel == Path::new("lock") && kind.is_file() {
                    continue;
                }
                let data = if kind.is_symlink() {
                    InputEntry::Symlink(fs::read_link(&path)?)
                } else if kind.is_dir() {
                    InputEntry::Directory
                } else if kind.is_file() {
                    InputEntry::File(fs::read(&path)?)
                } else {
                    InputEntry::Other(kind)
                };
                entries.insert(rel, data);
                if kind.is_dir() {
                    visit(root, &path, entries)?;
                }
            }
            Ok(())
        }
        let mut entries = BTreeMap::new();
        visit(root, root, &mut entries)?;
        Ok(Self(entries))
    }
    fn compare(&self, actual: &Self, label: &str, failures: &mut Vec<String>) {
        for path in self.0.keys().chain(actual.0.keys()) {
            if self.0.get(path) != actual.0.get(path) {
                failures.push(format!("{label}: changed input {path:?}"));
            }
        }
    }
}
pub(crate) fn refuses_twice(dir: &Scratch) {
    let expected = InputInventory::capture(&dir.0).expect("initial inventory must be readable");
    let mut failures = Vec::new();
    for attempt in 1..=2 {
        let label = format!("open #{attempt}");
        let outcome = match Core::open(dir.path()) {
            Err(CoreError::Unavailable { message }) if message == crate::startup_preflight_fixture::AMBIGUOUS => {
                "exact A".to_owned()
            }
            Err(error) => {
                failures.push(format!("{label}: expected exact A, got {error:?}"));
                format!("{error:?}")
            }
            Ok(core) => {
                drop(core);
                failures.push(format!("{label}: expected exact A, got Ok(Core), closed"));
                "Ok(Core), closed".into()
            }
        };
        match InputInventory::capture(&dir.0) {
            Ok(actual) => {
                eprintln!("{label}: {outcome}, inventory_exact={}", actual == expected);
                expected.compare(&actual, &label, &mut failures);
            }
            Err(error) => {
                failures.push(format!("{label}: inventory unreadable: {error}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn explicit_start_over_keeps_like_road_entry_and_damaged_snapshot() {
    for seeded in [false, true] {
        let dir = Scratch::new();
        let track = TrackId::new();
        let road = {
            let core = Core::open(dir.path()).unwrap();
            core.like(track).unwrap();
            let road = core.create_playlist("Road".into()).unwrap();
            core.add_to_playlist(road.id, track, None).unwrap();
            road
        };
        let expected = seed_or_read(&dir, seeded);
        compact(&dir);
        let damaged = damage(&dir);
        assert!(complete_start_over(&dir) > 0);
        let core = Core::open(dir.path()).unwrap();
        ordinary(&core);
        expected.assert_on(&core);
        assert!(core.user_data(track).unwrap().liked, "the like came over from the database");
        if !seeded {
            assert_eq!(core.playlists().unwrap(), vec![road.clone()]);
        }
        assert_eq!(core.playlist_items(road.id).unwrap().len(), 1);
        let kept = aside(&dir);
        assert_eq!(kept.len(), 1, "{kept:?}");
        assert_eq!(fs::read(dir.0.join(JOURNAL).join("aside").join(&kept[0])).unwrap(), damaged);
        core.like(track).unwrap();
        expected.assert_on(&core);
        drop(core);
        assert_reopens(&dir, &expected);
        assert_eq!(aside(&dir), kept);
    }
}
#[test]
fn completed_start_over_keeps_old_mirror_readable_under_its_old_name() {
    for seeded in [false, true] {
        let dir = Scratch::new();
        let before = {
            let core = Core::open(dir.path()).unwrap();
            core.like(TrackId::new()).unwrap();
            core.mirror_copy().unwrap()
        };
        let saved = save_mirror(&dir, "before", &before.name, &before.content);
        let expected = seed_or_read(&dir, seeded);
        compact(&dir);
        damage(&dir);
        assert!(complete_start_over(&dir) > 0);
        let core = Core::open(dir.path()).unwrap();
        ordinary(&core);
        expected.assert_on(&core);
        assert_ne!(core.mirror_copy().unwrap().name, before.name, "new copies go to a new file");
        for _ in 0..2 {
            let found = core
                .inspect_mirror(vec![{
                    let mut copy = core.mirror_copy().unwrap();
                    copy.name = before.name.clone();
                    copy.content = before.content.clone();
                    copy
                }])
                .unwrap();
            assert_eq!(
                found.likes, 1,
                "the copy made before the damage is read, not skipped as this installation's own"
            );
            expected.assert_on(&core);
            assert_mirror(&saved, &before.name, &before.content);
        }
        drop(core);
        assert_reopens(&dir, &expected);
        assert_mirror(&saved, &before.name, &before.content);
    }
}
#[test]
fn explicit_restore_on_empty_core_brings_like_and_playlist_back_once() {
    for seeded in [false, true] {
        let source = Scratch::new();
        let track = TrackId::new();
        let (road, copy, source_view) = {
            let core = Core::open(source.path()).unwrap();
            core.like(track).unwrap();
            let road = core.create_playlist("Road".into()).unwrap();
            core.add_to_playlist(road.id, track, None).unwrap();
            (road, core.mirror_copy().unwrap(), Projection::read(&core))
        };
        let saved = save_mirror(&source, "copy", &copy.name, &copy.content);
        let dir = Scratch::new();
        let neighbors = seed_or_read(&dir, seeded);
        let core = Core::open(dir.path()).unwrap();
        ordinary(&core);
        assert!(!core.user_data(track).unwrap().liked, "nothing to carry over: the database was gone");
        let restored = core
            .restore_mirror(vec![{
                let mut duplicate = core.mirror_copy().unwrap();
                duplicate.name = copy.name.clone();
                duplicate.content = copy.content.clone();
                duplicate
            }])
            .unwrap();
        assert_eq!(restored.merged, 1);
        assert!(core.user_data(track).unwrap().liked);
        if !seeded {
            assert_eq!(core.playlists().unwrap().len(), 1);
        }
        assert_eq!(core.playlist_items(road.id).unwrap().len(), 1);
        let expected = neighbors.plus(&source_view);
        expected.assert_on(&core);
        assert_eq!(
            core.restore_mirror(vec![{
                let mut duplicate = core.mirror_copy().unwrap();
                duplicate.name = copy.name.clone();
                duplicate.content = copy.content.clone();
                duplicate
            }])
            .unwrap()
            .merged,
            0
        );
        expected.assert_on(&core);
        assert_mirror(&saved, &copy.name, &copy.content);
        drop(core);
        assert_reopens(&dir, &expected);
        assert_mirror(&saved, &copy.name, &copy.content);
    }
}
#[test]
fn completed_start_over_opens_ordinary_twice_with_the_carried_like() {
    for seeded in [false, true] {
        let dir = Scratch::new();
        let track = TrackId::new();
        Core::open(dir.path()).unwrap().like(track).unwrap();
        let expected = seed_or_read(&dir, seeded);
        compact(&dir);
        damage(&dir);
        assert!(complete_start_over(&dir) > 0);
        for _ in 0..2 {
            let core = Core::open(dir.path()).unwrap();
            ordinary(&core);
            expected.assert_on(&core);
            assert!(core.user_data(track).unwrap().liked);
            assert_eq!(aside(&dir).len(), 1);
            core.like(track).unwrap();
            expected.assert_on(&core);
        }
    }
}
#[test]
fn explicit_empty_start_over_carries_nothing_and_opens_ordinary() {
    for seeded in [false, true] {
        let dir = Scratch::new();
        let expected = seed_or_read(&dir, seeded);
        compact(&dir);
        damage(&dir);
        let carried = complete_start_over(&dir);
        if seeded {
            assert!(carried > 0, "only explicit neighbors were carried");
        } else {
            assert_eq!(carried, 0);
        }
        assert_reopens(&dir, &expected);
        assert!(!dir.0.join("restore-pending").exists());
    }
}
