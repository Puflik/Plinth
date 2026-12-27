//! Независимые входы для startup-preflight через существующий Core::open.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use plinth_library::db::JournalMark;
use plinth_library::model::{
    BlockEntry, BlockTarget, DecidedBy, IdentityBasis, MergeDecision, OutputDevice, PlayEvent, Playlist, PlaylistEntry,
    Rating, Setting, Subscription, SyncedSettings, TrackPair, TrackPassport, TrackUserData, Verdict, VersionPreference,
};
use plinth_sync::journal::{Journal, Op};
use plinth_types::{
    ArtistId, CoreError, DeviceId, MergeDecisionId, PlayEventId, PlaylistId, Position, Timestamp, TrackId,
};

use crate::Core;
use crate::session::{DATABASE, DEVICE, JOURNAL};
use crate::testing::Scratch;

pub(super) const CHOICE: &str = "Требуется выбрать копию для восстановления библиотеки.";
pub(super) const AMBIGUOUS: &str =
    "Невозможно определить актуальные данные библиотеки. Доступные исходные файлы сохранены.";

#[derive(Debug, Clone, Copy)]
pub(super) enum Domain {
    TrackUser,
    Playlist,
    PlaylistEntry,
    PlayEvent,
    MergeDecision,
    Subscription,
    BlockEntry,
    Setting,
}

#[derive(Debug, Clone, PartialEq)]
struct View {
    users: Vec<TrackUserData>,
    playlists: Vec<Playlist>,
    entries: Vec<PlaylistEntry>,
    plays: Vec<PlayEvent>,
    decisions: Vec<MergeDecision>,
    subscriptions: Vec<Subscription>,
    blocklist: Vec<BlockEntry>,
    settings: SyncedSettings,
}

impl View {
    fn capture(core: &Core, playlist: PlaylistId) -> Result<Self, CoreError> {
        core.with(|state| {
            Ok(Self {
                users: state.db.all_user_data()?,
                playlists: state.db.playlists()?,
                entries: state.db.entries(playlist)?,
                plays: state.db.recent_plays(u32::MAX)?,
                decisions: state.db.merge_decisions()?,
                subscriptions: state.db.subscriptions()?,
                blocklist: state.db.blocklist()?,
                settings: state.db.synced_settings()?,
            })
        })
    }

    fn assert_only_field_differs(&self, other: &Self, domain: Domain) {
        // Независимое ожидание: названное поле различается, все остальные
        // значения восьми таблиц совпадают. Startup comparer не вызывается.
        let mut normalized = other.clone();
        match domain {
            Domain::TrackUser => {
                assert_ne!(self.users[0].rating, other.users[0].rating);
                normalized.users[0].rating = self.users[0].rating;
            }
            Domain::Playlist => {
                assert_ne!(self.playlists[0].name, other.playlists[0].name);
                normalized.playlists[0].name.clone_from(&self.playlists[0].name);
            }
            Domain::PlaylistEntry => {
                assert_ne!(self.entries[0].position, other.entries[0].position);
                normalized.entries[0].position = self.entries[0].position.clone();
            }
            Domain::PlayEvent => {
                assert_ne!(self.plays[0].utc_offset_minutes, other.plays[0].utc_offset_minutes);
                normalized.plays[0].utc_offset_minutes = self.plays[0].utc_offset_minutes;
            }
            Domain::MergeDecision => {
                let last = self.decisions.len() - 1;
                assert_ne!(self.decisions[last].by, other.decisions[last].by);
                normalized.decisions[last].by = self.decisions[last].by;
            }
            Domain::Subscription => {
                let changed = self
                    .subscriptions
                    .iter()
                    .zip(&other.subscriptions)
                    .position(|(left, right)| left.since != right.since)
                    .unwrap();
                assert_eq!(self.subscriptions[changed].since, at(20));
                assert_eq!(other.subscriptions[changed].since, at(30));
                normalized.subscriptions[changed].since = self.subscriptions[changed].since;
            }
            Domain::BlockEntry => {
                let changed = self
                    .blocklist
                    .iter()
                    .zip(&other.blocklist)
                    .position(|(left, right)| left.since != right.since)
                    .unwrap();
                assert_eq!(self.blocklist[changed].since, at(20));
                assert_eq!(other.blocklist[changed].since, at(30));
                normalized.blocklist[changed].since = self.blocklist[changed].since;
            }
            Domain::Setting => {
                assert_ne!(self.settings.version_preference, other.settings.version_preference);
                normalized.settings.version_preference = self.settings.version_preference;
            }
        }
        assert_eq!(*self, normalized, "{domain:?}: изменилось что-то кроме выбранного поля");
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
                "{prefix}: directories changed: before={:?}, after={:?}",
                self.directories, actual.directories
            ));
        }
        for (path, expected) in &self.files {
            match actual.files.get(path) {
                Some(found) if found == expected => {}
                Some(found) => failures.push(format!(
                    "{prefix}: {} changed: {} -> {} bytes, first difference={:?}",
                    path.display(),
                    expected.len(),
                    found.len(),
                    expected.iter().zip(found).position(|(a, b)| a != b)
                )),
                None => failures.push(format!("{prefix}: {} disappeared", path.display())),
            }
        }
        for path in actual.files.keys().filter(|path| !self.files.contains_key(*path)) {
            failures.push(format!("{prefix}: new file {}", path.display()));
        }
    }
}

pub(super) struct Fixture {
    dir: Scratch,
    track: TrackId,
    other_track: TrackId,
    playlist: PlaylistId,
    artist: ArtistId,
    other_artist: ArtistId,
    play: PlayEventId,
    decision: MergeDecisionId,
    view: View,
    mark: JournalMark,
}

impl Fixture {
    pub(super) fn seed() -> Self {
        let dir = Scratch::new();
        assert!(!dir.0.exists());
        let track = TrackId::new();
        let other_track = TrackId::new();
        let artist = ArtistId::new();
        let core = Core::open(dir.path()).unwrap();
        core.like(track).unwrap();
        core.rate(track, Some(Rating::new(3).unwrap())).unwrap();
        let playlist = core.create_playlist("Сохранённый плейлист 🎧".to_owned()).unwrap().id;
        core.add_to_playlist(playlist, track, None).unwrap();
        core.record(&Op::Play(play(PlayEventId::new(), track, at(10), 180))).unwrap();
        core.record(&Op::Decide(MergeDecision {
            id: MergeDecisionId::new(),
            pair: TrackPair::new(track, other_track).unwrap(),
            verdict: Verdict::Split,
            by: DecidedBy::User,
            decided_at: at(10),
        }))
        .unwrap();
        core.record(&Op::Subscribe(Subscription { artist, since: at(10) })).unwrap();
        core.record(&Op::Block(BlockEntry { target: BlockTarget::Track(track), since: at(10) })).unwrap();
        core.set_version_preference(VersionPreference::Any).unwrap();
        core.record(&Op::Describe(TrackPassport {
            track,
            title: "Сохранённый трек".to_owned(),
            artist: "Исполнитель".to_owned(),
            album: Some("Альбом".to_owned()),
            duration: Some(Duration::from_secs(240)),
            mbid: None,
            sources: Vec::new(),
        }))
        .unwrap();
        core.with(|state| state.journal.compact()).unwrap();
        // После снимка есть настоящий применённый tail, а не только заголовок.
        core.rate(track, Some(Rating::new(4).unwrap())).unwrap();
        let view = View::capture(&core, playlist).unwrap();
        assert_eq!(view.users.len(), 1);
        assert!(view.users[0].liked);
        assert_eq!(view.users[0].rating, Some(Rating::new(4).unwrap()));
        assert_eq!(view.users[0].play_count, 0);
        assert_eq!(view.playlists.len(), 1);
        assert_eq!(view.entries.len(), 1);
        assert_eq!(view.plays.len(), 1);
        assert_eq!(view.decisions.len(), 1);
        assert_eq!(view.subscriptions.len(), 1);
        assert_eq!(view.blocklist.len(), 1);
        assert_eq!(view.settings.version_preference, VersionPreference::Any);
        let mark = core.with(|state| state.db.journal_mark()).unwrap().unwrap();
        assert!(mark.seq > 0);
        drop(core);
        let fixture = Self {
            dir,
            track,
            other_track,
            playlist,
            artist,
            other_artist: ArtistId::new(),
            play: PlayEventId::new(),
            decision: MergeDecisionId::new(),
            view,
            mark,
        };
        fixture.assert_closed();
        fixture.assert_readable_journal();
        fixture
    }

    fn fork(&self) -> Self {
        let dir = Scratch::new();
        fs::create_dir(&dir.0).unwrap();
        let inputs = Inputs::capture(&self.dir.0).unwrap();
        for directory in &inputs.directories {
            fs::create_dir_all(dir.0.join(directory)).unwrap();
        }
        for (path, bytes) in &inputs.files {
            fs::write(dir.0.join(path), bytes).unwrap();
        }
        assert_eq!(Inputs::capture(&dir.0).unwrap(), inputs);
        Self {
            dir,
            track: self.track,
            other_track: self.other_track,
            playlist: self.playlist,
            artist: self.artist,
            other_artist: self.other_artist,
            play: self.play,
            decision: self.decision,
            view: self.view.clone(),
            mark: self.mark,
        }
    }

    fn branch(&mut self, domain: Domain, right: bool) {
        let core = Core::open(self.dir.path()).unwrap();
        let op = match domain {
            Domain::TrackUser => {
                Op::Rate { track: self.track, rating: Some(Rating::new(if right { 5 } else { 2 }).unwrap()) }
            }
            Domain::Playlist => Op::RenamePlaylist {
                playlist: self.playlist,
                name: if right { "Правая 🎵" } else { "Левая 🎧" }.to_owned(),
            },
            Domain::PlaylistEntry => Op::MoveEntry {
                entry: self.view.entries[0].id,
                position: if right {
                    Position::after(&Position::first())
                } else {
                    Position::before(&Position::first())
                },
            },
            Domain::PlayEvent => Op::Play(play(self.play, self.track, at(20), if right { -240 } else { 330 })),
            Domain::MergeDecision => Op::Decide(MergeDecision {
                id: self.decision,
                pair: TrackPair::new(self.track, self.other_track).unwrap(),
                verdict: Verdict::Merge,
                by: DecidedBy::Auto { basis: IdentityBasis::Fingerprint, confidence: if right { 0.75 } else { 0.25 } },
                decided_at: at(20),
            }),
            Domain::Subscription => {
                Op::Subscribe(Subscription { artist: self.other_artist, since: at(if right { 30 } else { 20 }) })
            }
            Domain::BlockEntry => Op::Block(BlockEntry {
                target: BlockTarget::Track(self.other_track),
                since: at(if right { 30 } else { 20 }),
            }),
            Domain::Setting => Op::Set(Setting::VersionPreference(if right {
                VersionPreference::Clean
            } else {
                VersionPreference::Original
            })),
        };
        core.record(&op).unwrap();
        let mark = core.with(|state| state.db.journal_mark()).unwrap().unwrap();
        assert_eq!(mark.journal, self.mark.journal);
        assert_eq!(mark.seq, self.mark.seq + 1, "ветка содержит ровно одну операцию");
        self.mark = mark;
        self.view = View::capture(&core, self.playlist).unwrap();
        drop(core);
        self.assert_closed();
        self.assert_readable_journal();
    }

    fn assert_closed(&self) {
        for suffix in ["-wal", "-shm"] {
            assert!(!self.dir.0.join(format!("{DATABASE}{suffix}")).exists(), "нужна закрытая SQLite");
        }
    }

    fn bytes(&self, path: &str) -> Vec<u8> {
        fs::read(self.dir.0.join(path)).unwrap()
    }

    fn assert_readable_journal(&self) {
        let before = Inputs::capture(&self.dir.0).unwrap();
        let device: DeviceId = fs::read_to_string(self.dir.0.join(DEVICE)).unwrap().trim().parse().unwrap();
        let journal = Journal::open(&self.dir.0.join(JOURNAL), device).unwrap();
        assert_eq!(journal.mark(), self.mark);
        assert_eq!(journal.state().unreadable, 0);
        assert_eq!(journal.state().passports.len(), 1);
        drop(journal);
        assert_eq!(Inputs::capture(&self.dir.0).unwrap(), before, "исходный журнал цел и не требует ремонта");
    }

    pub(super) fn healthy_twice(&self) {
        for attempt in 1..=2 {
            let core = Core::open(self.dir.path()).unwrap();
            assert_eq!(View::capture(&core, self.playlist).unwrap(), self.view, "healthy open #{attempt}");
            assert_eq!(core.with(|state| state.db.journal_mark()).unwrap(), Some(self.mark));
            drop(core);
        }
    }

    pub(super) fn returned_journal_requires_choice_twice(&self) {
        let returned = Scratch::new();
        fs::create_dir_all(returned.0.join(JOURNAL)).unwrap();
        for path in ["journal/snapshot", "journal/tail"] {
            let bytes = self.bytes(path);
            assert!(!bytes.is_empty());
            fs::write(returned.0.join(path), bytes).unwrap();
        }
        let before = Inputs::capture(&returned.0).unwrap();
        assert_eq!(before.directories, BTreeSet::from([PathBuf::from(JOURNAL)]));
        assert_eq!(
            before.files.keys().cloned().collect::<BTreeSet<_>>(),
            BTreeSet::from([PathBuf::from("journal/snapshot"), PathBuf::from("journal/tail"),])
        );
        assert!(!returned.0.join(DATABASE).exists());
        assert!(!returned.0.join(DEVICE).exists());
        verify_refusal_twice(&returned, CHOICE);
    }
}

pub(super) fn divergent_twice(domain: Domain, right_sql: bool) {
    let common = Fixture::seed();
    let mut left = common.fork();
    let mut right = common.fork();
    left.branch(domain, false);
    right.branch(domain, true);
    // В каждой ветке исправная согласованная пара. До подмены доказаны
    // равные id/seq и единственное различающееся пользовательское поле.
    assert_eq!(left.mark, right.mark);
    assert_eq!(left.bytes(DEVICE), right.bytes(DEVICE));
    assert_eq!(left.bytes("journal/snapshot"), right.bytes("journal/snapshot"));
    assert_ne!(left.bytes("journal/tail"), right.bytes("journal/tail"));
    left.view.assert_only_field_differs(&right.view, domain);
    let (sql, journal) = if right_sql { (&right, &left) } else { (&left, &right) };
    let sql_bytes = sql.bytes(DATABASE);
    let foreign_tail = journal.bytes("journal/tail");
    fs::write(sql.dir.0.join("journal/tail"), &foreign_tail).unwrap();
    assert_eq!(sql.bytes("journal/tail"), foreign_tail);
    assert_eq!(sql.bytes(DATABASE), sql_bytes);
    eprintln!("{domain:?}, right_sql={right_sql}: same mark {:?}, only the selected field differs", sql.mark);
    verify_refusal_twice(&sql.dir, AMBIGUOUS);
}

fn verify_refusal_twice(dir: &Scratch, message: &str) {
    let original = Inputs::capture(&dir.0).unwrap();
    let mut failures = Vec::new();
    for attempt in 1..=2 {
        let prefix = format!("Core::open #{attempt}");
        match Core::open(dir.path()) {
            Err(CoreError::Unavailable { message: actual }) if actual == message => {
                eprintln!("{prefix}: exact refusal received");
            }
            Err(error) => failures.push(format!("{prefix}: expected Unavailable({message:?}), got {error:?}")),
            Ok(core) => {
                drop(core);
                failures.push(format!("{prefix}: expected Unavailable({message:?}), got Ok(Core)"));
            }
        }
        // Не паниковать после первой попытки: всегда снять обе описи.
        match Inputs::capture(&dir.0) {
            Ok(actual) => original.compare(&actual, &prefix, &mut failures),
            Err(error) => failures.push(format!("{prefix}: inventory failed: {error}")),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_millis(1_790_307_000_000 + seconds * 1_000)
}

fn play(id: PlayEventId, track: TrackId, started_at: Timestamp, utc_offset_minutes: i16) -> PlayEvent {
    PlayEvent {
        id,
        track,
        version: None,
        source: None,
        started_at,
        utc_offset_minutes,
        listened: Duration::from_secs(10),
        track_length: Some(Duration::from_secs(240)),
        skipped_at: Some(Duration::from_secs(10)),
        output: OutputDevice::Headphones,
        previous_track: None,
    }
}
