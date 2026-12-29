//! Static, independently specified schema/WAL inputs; no SQL dependency in FFI.
use crate::{Core, testing::Scratch};
use plinth_library::{
    db::JournalMark,
    model::{
        BlockEntry, BlockTarget, DecidedBy, IdentityBasis, MergeDecision, OutputDevice, PlayEvent, Playlist,
        PlaylistEntry, PlaylistKind, Rating, Setting, Subscription, SyncedSettings, TrackPair, TrackUserData, Verdict,
        VersionPreference,
    },
};
use plinth_sync::journal::{Journal, JournalState};
use plinth_types::{CoreError, DeviceId, EntityId, Timestamp};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

const CHOICE: &str = "Невозможно определить актуальные данные библиотеки. Доступные исходные файлы сохранены.";
fn id<T: EntityId>(last: u8) -> T {
    let mut bytes = [0; 16];
    bytes[15] = last;
    T::from_bytes(bytes)
}
fn at(ms: i64) -> Timestamp {
    Timestamp::from_millis(ms)
}
fn corpus() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/startup_schema_pairs")
}
fn expected_mark() -> JournalMark {
    let mut parts = include_str!("../tests/fixtures/startup_schema_pairs/marks.txt").split_whitespace();
    let mark =
        JournalMark { journal: parts.next().unwrap().parse().unwrap(), seq: parts.next().unwrap().parse().unwrap() };
    assert!(parts.next().is_none());
    assert!(mark.seq > 0);
    mark
}

#[derive(Debug, Clone, PartialEq)]
struct View {
    users: Vec<TrackUserData>,
    playlists: Vec<Playlist>,
    entries: Vec<PlaylistEntry>,
    plays: Vec<PlayEvent>,
    decisions: Vec<MergeDecision>,
    subscriptions: Vec<Subscription>,
    blocks: Vec<BlockEntry>,
    settings: SyncedSettings,
}
impl View {
    // All fields are fixed by the logical recipe, never copied from a live Core.
    fn expected() -> Self {
        Self {
            users: vec![
                TrackUserData {
                    track: id(1),
                    liked: true,
                    rating: None,
                    play_count: 1,
                    last_played_at: Some(at(1_800_000_002_000)),
                },
                TrackUserData {
                    track: id(2),
                    liked: false,
                    rating: Some(Rating::new(4).unwrap()),
                    play_count: 0,
                    last_played_at: None,
                },
            ],
            playlists: vec![Playlist {
                id: id(3),
                name: "Schema pair 🎧".into(),
                kind: PlaylistKind::Manual,
                created_at: at(1_800_000_000_000),
            }],
            entries: vec![
                PlaylistEntry {
                    id: id(4),
                    playlist: id(3),
                    track: id(1),
                    position: "80".parse().unwrap(),
                    added_at: at(1_800_000_000_000),
                },
                PlaylistEntry {
                    id: id(5),
                    playlist: id(3),
                    track: id(2),
                    position: "8180".parse().unwrap(),
                    added_at: at(1_800_000_001_000),
                },
            ],
            plays: vec![PlayEvent {
                id: id(6),
                track: id(1),
                version: None,
                source: None,
                started_at: at(1_800_000_002_000),
                utc_offset_minutes: 330,
                listened: Duration::from_secs(120),
                track_length: Some(Duration::from_secs(240)),
                skipped_at: None,
                output: OutputDevice::Headphones,
                previous_track: Some(id(2)),
            }],
            decisions: vec![MergeDecision {
                id: id(7),
                pair: TrackPair::new(id(1), id(2)).unwrap(),
                verdict: Verdict::Split,
                by: DecidedBy::Auto { basis: IdentityBasis::Fingerprint, confidence: 0.625 },
                decided_at: at(1_800_000_003_000),
            }],
            subscriptions: vec![Subscription { artist: id(8), since: at(1_800_000_004_000) }],
            blocks: vec![BlockEntry { target: BlockTarget::Track(id(2)), since: at(1_800_000_005_000) }],
            settings: SyncedSettings { version_preference: VersionPreference::Clean },
        }
    }
    fn read(core: &Core) -> Result<Self, CoreError> {
        core.with(|s| {
            Ok(Self {
                users: s.db.all_user_data()?,
                playlists: s.db.playlists()?,
                entries: s.db.entries(id(3))?,
                plays: s.db.recent_plays(u32::MAX)?,
                decisions: s.db.merge_decisions()?,
                subscriptions: s.db.subscriptions()?,
                blocks: s.db.blocklist()?,
                settings: s.db.synced_settings()?,
            })
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Inventory {
    directories: BTreeSet<PathBuf>,
    files: BTreeMap<PathBuf, Vec<u8>>,
}
impl Inventory {
    fn read(root: &Path) -> Self {
        fn visit(root: &Path, rel: &Path, out: &mut Inventory) {
            for entry in fs::read_dir(root.join(rel)).unwrap() {
                let entry = entry.unwrap();
                let path = rel.join(entry.file_name());
                let kind = entry.file_type().unwrap();
                // Only the existing temporary file lock contract is exempt.
                if path == Path::new("lock") && kind.is_file() {
                    continue;
                }
                if kind.is_dir() {
                    out.directories.insert(path.clone());
                    visit(root, &path, out);
                } else {
                    assert!(kind.is_file());
                    out.files.insert(path.clone(), fs::read(root.join(path)).unwrap());
                }
            }
        }
        let mut out = Self { directories: BTreeSet::new(), files: BTreeMap::new() };
        visit(root, Path::new(""), &mut out);
        out
    }
    fn differences(&self, other: &Self) -> Vec<String> {
        let mut errors = Vec::new();
        if self.directories != other.directories {
            errors.push(format!("directory inventory differs: {:?} -> {:?}", self.directories, other.directories));
        }
        let names: BTreeSet<_> = self.files.keys().chain(other.files.keys()).collect();
        for path in names {
            match (self.files.get(path), other.files.get(path)) {
                (Some(a), Some(b)) if a == b => {}
                (Some(a), Some(b)) => errors.push(format!(
                    "{} bytes changed: {} -> {}; first difference {:?}",
                    path.display(),
                    a.len(),
                    b.len(),
                    a.iter().zip(b).position(|(a, b)| a != b)
                )),
                (Some(_), None) => errors.push(format!("{} disappeared", path.display())),
                _ => errors.push(format!("{} appeared", path.display())),
            }
        }
        errors
    }
}
fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}
fn fixture(name: &str) -> Scratch {
    let dir = Scratch::new();
    copy_tree(&corpus().join(name), &dir.0);
    dir
}

pub(super) fn healthy_twice(name: &str, version: i64) {
    let dir = fixture(name);
    let before = Inventory::read(&dir.0);
    let initial = include_str!("../tests/fixtures/startup_schema_pairs/initial-launches.txt")
        .lines()
        .find_map(|line| {
            let (v, n) = line.split_once(' ')?;
            (v.parse::<i64>().ok()? == version).then(|| n.parse::<i64>().unwrap())
        })
        .unwrap();
    for attempt in 1..=2 {
        let core = Core::open(dir.path()).unwrap();
        assert_eq!(View::read(&core).unwrap(), View::expected(), "{name} attempt {attempt}");
        core.with(|s| {
            assert_eq!(s.db.schema_version()?, 4);
            assert_eq!(s.db.journal_mark()?, Some(expected_mark()));
            assert_eq!(s.db.launches()?, initial + attempt);
            Ok(())
        })
        .unwrap();
        let report = core.startup_report().unwrap();
        assert!(
            !report.database_recovered && !report.restored_from_journal && !report.journal_started_over,
            "{report:?}"
        );
        drop(core);
        let after = Inventory::read(&dir.0);
        for path in ["device", "journal/snapshot", "journal/tail"] {
            assert_eq!(before.files[Path::new(path)], after.files[Path::new(path)], "{name} attempt {attempt} {path}");
        }
        assert!(!dir.0.join("restore-pending").exists());
        assert!(!dir.0.join("backup").exists());
    }
}

pub(super) fn tampered_twice(name: &str) {
    let dir = fixture(name);
    // Deliberately NO SQLite open between this byte snapshot and either Core call.
    let before = Inventory::read(&dir.0);
    let mut errors = Vec::new();
    for attempt in 1..=2 {
        match Core::open(dir.path()) {
            Err(CoreError::Unavailable { message }) if message == CHOICE => {}
            Err(other) => {
                errors.push(format!("{name} #{attempt}: expected exact Unavailable({CHOICE:?}), got {other:?}"))
            }
            Ok(core) => {
                drop(core);
                errors.push(format!("{name} #{attempt}: expected exact Unavailable({CHOICE:?}), got Ok(Core)"));
            }
        }
        for difference in before.differences(&Inventory::read(&dir.0)) {
            errors.push(format!("{name} #{attempt}: {difference}"));
        }
    }
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}

pub(super) fn independent_journal_oracle() {
    let view = View::expected();
    let expected = JournalState {
        likes: vec![id(1)],
        ratings: vec![(id(2), Rating::new(4).unwrap())],
        playlists: view.playlists.clone(),
        entries: view.entries.clone(),
        plays: view.plays.clone(),
        decisions: view.decisions.clone(),
        subscriptions: view.subscriptions.clone(),
        blocklist: view.blocks.clone(),
        settings: vec![Setting::VersionPreference(VersionPreference::Clean)],
        passports: Vec::new(),
        superseded: Vec::new(),
        unreadable: 0,
    };
    let mut common = None;
    for name in [
        "v1-healthy",
        "v1-tampered",
        "v2-healthy",
        "v2-tampered",
        "v3-healthy",
        "v3-tampered",
        "v4-healthy",
        "v4-tampered",
        "wal-healthy",
        "wal-tampered",
    ] {
        let dir = fixture(name);
        let before = Inventory::read(&dir.0);
        let device: DeviceId = fs::read_to_string(dir.0.join("device")).unwrap().trim().parse().unwrap();
        assert_eq!(device, id(9));
        let journal = Journal::open(&dir.0.join("journal"), device).unwrap();
        assert_eq!(journal.mark(), expected_mark());
        assert_eq!(journal.state(), expected, "{name}");
        drop(journal);
        assert!(before.differences(&Inventory::read(&dir.0)).is_empty());
        let bytes = ["device", "journal/snapshot", "journal/tail"].map(|p| before.files[Path::new(p)].clone());
        if let Some(ref common) = common {
            assert_eq!(&bytes, common);
        } else {
            common = Some(bytes);
        }
    }
    // Snapshot alone is the independently known first batch; tail supplies the rest.
    let dir = fixture("v1-healthy");
    fs::remove_file(dir.0.join("journal/tail")).unwrap();
    let journal = Journal::open(&dir.0.join("journal"), id(9)).unwrap();
    let snapshot_expected = JournalState {
        likes: vec![id(1)],
        ratings: Vec::new(),
        playlists: view.playlists,
        entries: view.entries,
        plays: Vec::new(),
        decisions: Vec::new(),
        subscriptions: Vec::new(),
        blocklist: Vec::new(),
        settings: Vec::new(),
        passports: Vec::new(),
        superseded: Vec::new(),
        unreadable: 0,
    };
    assert_eq!(journal.state(), snapshot_expected);
    assert!(journal.mark().seq < expected_mark().seq);
}
