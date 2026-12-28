//! Защита чистого API из journal-startup-guard; production API пока отсутствует.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use plinth_library::db::JournalMark;
use plinth_library::db::startup_probe::{ProjectionTable as T, ProjectionValue as V, StartupProjection};
use plinth_library::model::{
    BlockEntry, BlockTarget, DecidedBy, IdentityBasis, MergeDecision, OutputDevice, PlayEvent, Playlist, PlaylistEntry,
    PlaylistKind, Rating, Setting, Subscription, TrackPair, TrackPassport, Verdict, VersionPreference,
};
use plinth_types::{EntityId, Position, Timestamp, TrackId};
use yrs::updates::decoder::Decode;
use yrs::updates::encoder::Encode;
use yrs::{Any, Array, Doc, Map, ReadTxn, StateVector, Transact, Update};

use super::doc::{JournalState, Roots};
use super::inspect::{InspectError, JournalInput, JournalInspection, JournalLayout, inspect_journal};
use super::{OP_SCHEMA, Op, OpMeta};

const JOURNAL: i64 = 73;
const HEADER: usize = 22;

fn id<I: EntityId>(n: u8) -> I {
    I::from_bytes([n; 16])
}

fn at(n: i64) -> Timestamp {
    Timestamp::from_millis(n)
}

fn blob(n: u8) -> V {
    V::Blob(vec![n; 16])
}

fn text(value: &str) -> V {
    V::Text(value.into())
}

// Независимое оформление PLNJ: не Store, не Journal::open и не tolerant-load.
fn header(kind: u8, seq: u64) -> Vec<u8> {
    let mut bytes = b"PLNJ".to_vec();
    bytes.extend_from_slice(&[1, kind]);
    bytes.extend_from_slice(&JOURNAL.to_le_bytes());
    bytes.extend_from_slice(&seq.to_le_bytes());
    bytes
}

fn snapshot(seq: u64, payload: &[u8]) -> Vec<u8> {
    let mut bytes = header(b'S', seq);
    bytes.extend_from_slice(&crc32fast::hash(payload).to_le_bytes());
    bytes.extend_from_slice(payload);
    bytes
}

fn tail(seq: u64, updates: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = header(b'T', seq);
    for update in updates {
        bytes.extend_from_slice(&u32::try_from(update.len()).unwrap().to_le_bytes());
        bytes.extend_from_slice(&crc32fast::hash(update).to_le_bytes());
        bytes.extend_from_slice(update);
    }
    bytes
}

fn encoded(doc: &Doc) -> Vec<u8> {
    doc.transact().encode_state_as_update_v2(&StateVector::default())
}

fn write(doc: &Doc, roots: &Roots, ops: &[Op], time: i64) -> Vec<u8> {
    let mut txn = doc.transact_mut();
    roots.write_all(&mut txn, ops, &OpMeta { device: id(90), at: at(time), schema: OP_SCHEMA }).unwrap();
    txn.encode_update_v1()
}

struct Fixture {
    doc: Doc,
    empty: Vec<u8>,
    updates: Vec<Vec<u8>>,
    expected: JournalState,
}

fn fixture() -> Fixture {
    let doc = Doc::with_client_id(17);
    let roots = Roots::new(&doc);
    let empty = snapshot(0, &encoded(&doc));
    let playlist = Playlist { id: id(10), name: "Evening".into(), kind: PlaylistKind::Manual, created_at: at(100) };
    let entry =
        PlaylistEntry { id: id(11), playlist: id(10), track: id(1), position: Position::first(), added_at: at(110) };
    let passport = TrackPassport {
        track: id(1),
        title: "One".into(),
        artist: "Artist".into(),
        album: Some("Album".into()),
        duration: Some(Duration::from_secs(120)),
        mbid: None,
        sources: vec![],
    };
    let retired = TrackPassport { track: id(2), title: "Retired".into(), ..passport.clone() };
    let play = PlayEvent {
        id: id(20),
        track: id(1),
        version: Some(id(21)),
        source: Some(id(22)),
        started_at: at(200),
        utc_offset_minutes: 300,
        listened: Duration::from_secs(60),
        track_length: Some(Duration::from_secs(120)),
        skipped_at: None,
        output: OutputDevice::Headphones,
        previous_track: Some(id(2)),
    };
    let short = PlayEvent {
        id: id(23),
        track: id(2),
        version: None,
        source: None,
        started_at: at(300),
        utc_offset_minutes: -60,
        listened: Duration::from_secs(10),
        track_length: Some(Duration::from_secs(20)),
        skipped_at: Some(Duration::from_secs(10)),
        output: OutputDevice::Unknown,
        previous_track: None,
    };
    let decision = MergeDecision {
        id: id(30),
        pair: TrackPair::new(id(1), id(2)).unwrap(),
        verdict: Verdict::Split,
        by: DecidedBy::Auto { basis: IdentityBasis::Fingerprint, confidence: 0.625 },
        decided_at: at(400),
    };
    let subscription = Subscription { artist: id(40), since: at(500) };
    let block = BlockEntry { target: BlockTarget::Track(id(2)), since: at(600) };
    let first = write(
        &doc,
        &roots,
        &[
            Op::Like { track: id(2) },
            Op::Describe(retired),
            Op::CreatePlaylist(Playlist { id: id(12), name: "Deleted".into(), ..playlist.clone() }),
            Op::AddEntry(PlaylistEntry { id: id(13), playlist: id(12), ..entry.clone() }),
        ],
        1,
    );
    let second = write(
        &doc,
        &roots,
        &[
            Op::Like { track: id(1) },
            Op::Rate { track: id(2), rating: Rating::new(4).ok() },
            Op::Unlike { track: id(2) },
            Op::Retire { track: id(2) },
            Op::DeletePlaylist { playlist: id(12) },
            Op::CreatePlaylist(playlist.clone()),
            Op::AddEntry(entry.clone()),
            Op::Play(play),
            Op::Play(short),
            Op::Decide(decision),
            Op::Subscribe(subscription),
            Op::Block(block),
            Op::Set(Setting::VersionPreference(VersionPreference::Clean)),
            Op::Describe(passport.clone()),
            Op::Supersede { device: id(80) },
        ],
        2,
    );
    // Повтор ID обязан остаться в истории CRDT, но не удвоить SQL-счётчик.
    let third = write(&doc, &roots, &[Op::Play(play)], 3);
    let expected = JournalState {
        likes: vec![id(1)],
        ratings: vec![(id(2), Rating::new(4).unwrap())],
        playlists: vec![playlist],
        entries: vec![entry],
        plays: vec![play, short, play],
        decisions: vec![decision],
        subscriptions: vec![subscription],
        blocklist: vec![block],
        settings: vec![Setting::VersionPreference(VersionPreference::Clean)],
        passports: vec![passport],
        superseded: vec![id(80)],
        unreadable: 0,
    };
    Fixture { doc, empty, updates: vec![first, second, third], expected }
}

fn projection() -> StartupProjection {
    // Все значения заданы вручную; rebuild/comparer/SQL здесь не вызываются.
    StartupProjection {
        tables: BTreeMap::from([
            (
                T::TrackUser,
                vec![
                    vec![blob(1), V::Integer(1), V::Null, V::Integer(1), V::Integer(200)],
                    vec![blob(2), V::Integer(0), V::Integer(4), V::Integer(0), V::Null],
                ],
            ),
            (T::Playlist, vec![vec![blob(10), text("Evening"), text("manual"), V::Integer(100)]]),
            (
                T::PlaylistEntry,
                vec![vec![blob(11), blob(10), blob(1), text(&Position::first().to_string()), V::Integer(110)]],
            ),
            (
                T::PlayEvent,
                vec![
                    vec![
                        blob(20),
                        blob(1),
                        blob(21),
                        blob(22),
                        V::Integer(200),
                        V::Integer(300),
                        V::Integer(60_000),
                        V::Integer(120_000),
                        V::Null,
                        text("headphones"),
                        blob(2),
                    ],
                    vec![
                        blob(23),
                        blob(2),
                        V::Null,
                        V::Null,
                        V::Integer(300),
                        V::Integer(-60),
                        V::Integer(10_000),
                        V::Integer(20_000),
                        V::Integer(10_000),
                        text("unknown"),
                        V::Null,
                    ],
                ],
            ),
            (
                T::MergeDecision,
                vec![vec![
                    blob(30),
                    blob(1),
                    blob(2),
                    text("split"),
                    V::Integer(0),
                    text("fingerprint"),
                    V::RealBits(0.625_f64.to_bits()),
                    V::Integer(400),
                ]],
            ),
            (T::Subscription, vec![vec![blob(40), V::Integer(500)]]),
            (T::BlockEntry, vec![vec![text("track"), blob(2), V::Integer(600)]]),
            (T::Setting, vec![vec![text("version_preference"), text("clean")]]),
        ]),
    }
}

fn inspect(snapshot: Option<&[u8]>, tail: Option<&[u8]>) -> JournalInspection {
    match inspect_journal(JournalInput { snapshot, tail }) {
        Ok(result) => result,
        Err(_) => panic!("a complete supported fixture must be accepted"),
    }
}

fn assert_complete(result: &JournalInspection, fixture: &Fixture, frames: u64) {
    assert_eq!(result.mark, JournalMark { journal: JOURNAL, seq: 3 });
    assert_eq!(result.projection, projection());
    assert_eq!(result.state, fixture.expected);
    assert_eq!(result.decoded_frames, frames);
    assert_eq!(
        (result.skipped_frames, result.unreadable_records, result.pending_updates, result.pending_deletes),
        (0, 0, 0, 0)
    );
    assert_eq!(result.state_vector, fixture.doc.transact().state_vector().encode_v1());
    let roundtrip = Doc::new();
    let roots = Roots::new(&roundtrip);
    roundtrip.transact_mut().apply_update(Update::decode_v2(&result.snapshot_v2).unwrap()).unwrap();
    assert_eq!(roots.state(&roundtrip.transact()), fixture.expected);
    // Snapshot включает delete set: одинаковой видимой проекции недостаточно.
    assert_eq!(roundtrip.transact().snapshot(), fixture.doc.transact().snapshot());
}

fn error_name(error: &InspectError) -> &'static str {
    match error {
        InspectError::Unsupported => "Unsupported",
        InspectError::Malformed => "Malformed",
        InspectError::Incomplete => "Incomplete",
        InspectError::ResourceLimit => "ResourceLimit",
    }
}

fn rejects(snapshot: Option<&[u8]>, tail: Option<&[u8]>, expected: &str) {
    let before = (snapshot.map(<[u8]>::to_vec), tail.map(<[u8]>::to_vec));
    let mut outcomes = Vec::new();
    for _ in 0..2 {
        outcomes.push(match inspect_journal(JournalInput { snapshot, tail }) {
            Err(error) => error_name(&error),
            Ok(_) => "Ok",
        });
        assert_eq!((snapshot.map(<[u8]>::to_vec), tail.map(<[u8]>::to_vec)), before);
    }
    assert_eq!(outcomes, [expected, expected]);
}

#[test]
fn ordinary_snapshot_and_tail_preserve_every_domain_and_history() {
    let f = fixture();
    let tail = tail(0, &f.updates);
    let before = (f.empty.clone(), tail.clone());
    for _ in 0..2 {
        let result = inspect(Some(&f.empty), Some(&tail));
        assert!(matches!(result.layout, JournalLayout::Ordinary));
        assert_complete(&result, &f, 3);
        assert_eq!((&f.empty, &tail), (&before.0, &before.1));
    }
}

#[test]
fn snapshot_only_retains_deletions_passports_and_superseded() {
    let f = fixture();
    let snapshot = snapshot(3, &encoded(&f.doc));
    let before = snapshot.clone();
    for _ in 0..2 {
        let result = inspect(Some(&snapshot), None);
        assert!(matches!(result.layout, JournalLayout::SnapshotOnly));
        assert_complete(&result, &f, 0);
        assert_eq!(snapshot, before);
    }
}

#[test]
fn an_old_tail_is_accepted_only_when_its_full_history_is_absorbed() {
    let f = fixture();
    let snapshot = snapshot(3, &encoded(&f.doc));
    let tail = tail(0, &f.updates);
    let before = (snapshot.clone(), tail.clone());
    for _ in 0..2 {
        let result = inspect(Some(&snapshot), Some(&tail));
        assert!(matches!(result.layout, JournalLayout::AbsorbedOldTail));
        assert_complete(&result, &f, 3);
        assert_eq!((&snapshot, &tail), (&before.0, &before.1));
    }
}

#[test]
fn a_known_empty_snapshot_is_distinct_from_missing_input() {
    let empty = snapshot(0, &[]);
    let result = inspect(Some(&empty), None);
    assert_eq!(result.mark, JournalMark { journal: JOURNAL, seq: 0 });
    assert_eq!(result.state, JournalState::default());
    assert!(matches!(result.layout, JournalLayout::SnapshotOnly));
    let mut expected = projection();
    for rows in expected.tables.values_mut() {
        rows.clear();
    }
    expected.tables.insert(T::Setting, vec![vec![text("version_preference"), text("original")]]);
    assert_eq!(result.projection, expected);
    assert_eq!(
        (
            result.decoded_frames,
            result.skipped_frames,
            result.unreadable_records,
            result.pending_updates,
            result.pending_deletes
        ),
        (0, 0, 0, 0, 0)
    );
    rejects(None, None, "Incomplete");
    rejects(None, Some(&tail(0, &[vec![0, 0]])), "Incomplete");
}

#[test]
fn unsupported_format_is_never_repaired_or_skipped() {
    let f = fixture();
    let mut snapshot = f.empty.clone();
    snapshot[4] = 2;
    rejects(Some(&snapshot), None, "Unsupported");
    let mut tail = tail(0, &f.updates);
    tail[4] = 2;
    rejects(Some(&f.empty), Some(&tail), "Unsupported");
}

#[test]
fn invalid_magic_kind_and_crc_are_malformed() {
    let f = fixture();
    for index in [0, 5, HEADER] {
        let mut snapshot = f.empty.clone();
        snapshot[index] ^= 0x20;
        rejects(Some(&snapshot), None, "Malformed");
    }
    for index in [0, 5, HEADER + 4] {
        let mut tail = tail(0, &f.updates);
        tail[index] ^= 0x20;
        rejects(Some(&f.empty), Some(&tail), "Malformed");
    }
}

#[test]
fn truncated_headers_and_frames_are_incomplete() {
    let f = fixture();
    for len in [0, 4, HEADER - 1, HEADER + 3] {
        rejects(Some(&f.empty[..len]), None, "Incomplete");
    }
    let tail = tail(0, &f.updates);
    for len in [0, HEADER - 1, HEADER + 3, HEADER + 7, tail.len() - 1] {
        rejects(Some(&f.empty), Some(&tail[..len]), "Incomplete");
    }
}

#[test]
fn foreign_future_and_nonabsorbed_old_tails_are_incomplete() {
    let f = fixture();
    let mut foreign = tail(0, &f.updates);
    foreign[6] ^= 1;
    rejects(Some(&f.empty), Some(&foreign), "Incomplete");
    rejects(Some(&f.empty), Some(&tail(1, &f.updates)), "Incomplete");
    let old_snapshot = snapshot(3, &encoded(&Doc::new()));
    rejects(Some(&old_snapshot), Some(&tail(0, &f.updates)), "Incomplete");
}

#[test]
fn equal_visible_data_does_not_prove_passport_or_superseded_absorption() {
    for op in [
        Op::Describe(TrackPassport {
            track: id(1),
            title: "Hidden passport".into(),
            artist: "Artist".into(),
            album: None,
            duration: None,
            mbid: None,
            sources: vec![],
        }),
        Op::Supersede { device: id(80) },
    ] {
        let doc = Doc::with_client_id(19);
        let roots = Roots::new(&doc);
        let update = write(&doc, &roots, &[op], 1);
        let empty_snapshot = snapshot(1, &encoded(&Doc::new()));
        rejects(Some(&empty_snapshot), Some(&tail(0, &[update])), "Incomplete");
    }
}

#[test]
fn equal_visible_data_does_not_prove_delete_set_absorption() {
    let doc = Doc::with_client_id(20);
    let roots = Roots::new(&doc);
    let add = write(&doc, &roots, &[Op::Like { track: id(1) }], 1);
    let remove = write(&doc, &roots, &[Op::Unlike { track: id(1) }], 2);
    let empty_snapshot = snapshot(2, &encoded(&Doc::new()));
    rejects(Some(&empty_snapshot), Some(&tail(0, &[add, remove])), "Incomplete");
}

#[test]
fn sequence_overflow_is_malformed() {
    let f = fixture();
    let last = u64::try_from(i64::MAX).unwrap();
    rejects(Some(&snapshot(last, &encoded(&Doc::new()))), Some(&tail(last, &f.updates[..1])), "Malformed");
    rejects(Some(&snapshot(last + 1, &encoded(&Doc::new()))), None, "Malformed");
}

#[test]
fn whole_crc_valid_frames_that_are_not_yrs_updates_are_malformed() {
    let f = fixture();
    rejects(Some(&f.empty), Some(&tail(0, &[vec![255; 8]])), "Malformed");
    rejects(Some(&snapshot(0, &[255; 8])), None, "Malformed");
}

#[test]
fn unreadable_records_in_every_root_are_malformed() {
    for root in [
        "likes",
        "ratings",
        "playlists",
        "entries",
        "subscriptions",
        "blocks",
        "settings",
        "passports",
        "superseded",
        "plays",
        "decisions",
    ] {
        let doc = Doc::with_client_id(21);
        let _roots = Roots::new(&doc);
        let raw = Any::Buffer(Arc::from(vec![0_u8]));
        let update = if matches!(root, "plays" | "decisions") {
            let array = doc.get_or_insert_array(root);
            let mut txn = doc.transact_mut();
            array.push_back(&mut txn, raw);
            txn.encode_update_v1()
        } else {
            let map = doc.get_or_insert_map(root);
            let mut txn = doc.transact_mut();
            map.insert(&mut txn, id::<TrackId>(1).to_string(), raw);
            txn.encode_update_v1()
        };
        let empty_snapshot = snapshot(0, &[]);
        rejects(Some(&empty_snapshot), Some(&tail(0, &[update])), "Malformed");
        rejects(Some(&snapshot(1, &encoded(&doc))), None, "Malformed");
    }
}

#[test]
fn unapplied_insert_dependencies_are_incomplete() {
    let source = Doc::with_client_id(22);
    let source_roots = Roots::new(&source);
    let missing = write(&source, &source_roots, &[Op::Rate { track: id(1), rating: Some(Rating::new(1).unwrap()) }], 1);
    let replica = Doc::with_client_id(24);
    let replica_roots = Roots::new(&replica);
    replica.transact_mut().apply_update(Update::decode_v1(&missing).unwrap()).unwrap();
    let dependent =
        write(&replica, &replica_roots, &[Op::Rate { track: id(1), rating: Some(Rating::new(3).unwrap()) }], 2);
    let check = Doc::new();
    check.transact_mut().apply_update(Update::decode_v1(&dependent).unwrap()).unwrap();
    assert!(check.transact().store().pending_update().is_some(), "fixture must actually have a missing insertion");
    rejects(Some(&snapshot(0, &[])), Some(&tail(0, &[dependent])), "Incomplete");
    rejects(Some(&snapshot(1, &encoded(&check))), None, "Incomplete");
}

#[test]
fn unapplied_delete_dependencies_are_incomplete() {
    let doc = Doc::with_client_id(23);
    let roots = Roots::new(&doc);
    let _missing = write(&doc, &roots, &[Op::Like { track: id(1) }], 1);
    let deletion = write(&doc, &roots, &[Op::Unlike { track: id(1) }], 2);
    let check = Doc::new();
    check.transact_mut().apply_update(Update::decode_v1(&deletion).unwrap()).unwrap();
    assert!(check.transact().store().pending_ds().is_some(), "fixture must actually have a missing delete target");
    rejects(Some(&snapshot(0, &[])), Some(&tail(0, &[deletion])), "Incomplete");
    rejects(Some(&snapshot(1, &encoded(&check))), None, "Incomplete");
}

#[test]
fn sequence_components_in_known_map_roots_in_snapshot_v2_are_malformed() {
    let mut outcomes = Vec::new();
    for root in
        ["likes", "ratings", "playlists", "entries", "subscriptions", "blocks", "settings", "passports", "superseded"]
    {
        let doc = Doc::with_client_id(125);
        let opposite = doc.get_or_insert_array(root);
        let update = {
            let mut txn = doc.transact_mut();
            opposite.push_back(&mut txn, Any::Buffer(Arc::from(vec![0_u8])));
            txn.encode_update_v1()
        };
        let payload = encoded(&doc);
        let decoded = Update::decode_v2(&payload).unwrap();
        assert!(!update.is_empty());
        let independent = Doc::with_client_id(126);
        let domain = Roots::new(&independent);
        independent.transact_mut().apply_update(decoded).unwrap();
        let map = independent.get_or_insert_map(root);
        let array = independent.get_or_insert_array(root);
        {
            let txn = independent.transact();
            assert_eq!(array.len(&txn), 1, "the opposite sequence component is visible: {root}");
            assert_eq!(map.len(&txn), 0, "the selected map component is empty: {root}");
            assert!(txn.store().pending_update().is_none());
            assert!(txn.store().pending_ds().is_none());
            assert_eq!(domain.state(&txn), JournalState::default(), "tolerant domain reading misses the component");
        }
        let snapshot_bytes = snapshot(1, &payload);
        assert_eq!(&snapshot_bytes[..HEADER], &header(b'S', 1));
        assert_eq!(&snapshot_bytes[HEADER..HEADER + 4], &crc32fast::hash(&payload).to_le_bytes());
        let before = snapshot_bytes.clone();
        for attempt in 0..2 {
            let outcome = inspect_journal(JournalInput { snapshot: Some(&snapshot_bytes), tail: None });
            assert_eq!(snapshot_bytes, before);
            let actual = match outcome {
                Ok(inspection) => {
                    assert_eq!(inspection.state, JournalState::default());
                    assert_eq!(
                        (inspection.unreadable_records, inspection.pending_updates, inspection.pending_deletes),
                        (0, 0, 0)
                    );
                    "Ok"
                }
                Err(error) => error_name(&error),
            };
            eprintln!("root={root}, attempt={attempt}, actual={actual}");
            outcomes.push((root, attempt, actual));
        }
    }
    for (root, attempt, actual) in outcomes {
        assert_eq!(actual, "Malformed", "known root {root} has an unread component, attempt={attempt}");
    }
}

#[test]
fn sequence_components_in_known_map_roots_in_tail_v1_are_malformed() {
    let mut outcomes = Vec::new();
    for root in
        ["likes", "ratings", "playlists", "entries", "subscriptions", "blocks", "settings", "passports", "superseded"]
    {
        let doc = Doc::with_client_id(125);
        let opposite = doc.get_or_insert_array(root);
        let update = {
            let mut txn = doc.transact_mut();
            opposite.push_back(&mut txn, Any::Buffer(Arc::from(vec![0_u8])));
            txn.encode_update_v1()
        };
        let decoded = Update::decode_v1(&update).unwrap();
        let independent = Doc::with_client_id(126);
        let domain = Roots::new(&independent);
        independent.transact_mut().apply_update(decoded).unwrap();
        let map = independent.get_or_insert_map(root);
        let array = independent.get_or_insert_array(root);
        {
            let txn = independent.transact();
            assert_eq!(array.len(&txn), 1, "the opposite sequence component is visible: {root}");
            assert_eq!(map.len(&txn), 0, "the selected map component is empty: {root}");
            assert!(txn.store().pending_update().is_none());
            assert!(txn.store().pending_ds().is_none());
            assert_eq!(domain.state(&txn), JournalState::default(), "tolerant domain reading misses the component");
        }
        let snapshot_bytes = snapshot(0, &encoded(&Doc::new()));
        let tail_bytes = tail(0, std::slice::from_ref(&update));
        assert_eq!(&tail_bytes[..HEADER], &header(b'T', 0));
        assert_eq!(&tail_bytes[HEADER..HEADER + 4], &u32::try_from(update.len()).unwrap().to_le_bytes());
        assert_eq!(&tail_bytes[HEADER + 4..HEADER + 8], &crc32fast::hash(&update).to_le_bytes());
        let before = (snapshot_bytes.clone(), tail_bytes.clone());
        for attempt in 0..2 {
            let outcome = inspect_journal(JournalInput { snapshot: Some(&snapshot_bytes), tail: Some(&tail_bytes) });
            assert_eq!((&snapshot_bytes, &tail_bytes), (&before.0, &before.1));
            let actual = match outcome {
                Ok(inspection) => {
                    assert_eq!(inspection.state, JournalState::default());
                    assert_eq!(
                        (inspection.unreadable_records, inspection.pending_updates, inspection.pending_deletes),
                        (0, 0, 0)
                    );
                    "Ok"
                }
                Err(error) => error_name(&error),
            };
            eprintln!("root={root}, attempt={attempt}, actual={actual}");
            outcomes.push((root, attempt, actual));
        }
    }
    for (root, attempt, actual) in outcomes {
        assert_eq!(actual, "Malformed", "known root {root} has an unread component, attempt={attempt}");
    }
}

#[test]
fn map_components_in_known_array_roots_in_snapshot_v2_are_malformed() {
    let mut outcomes = Vec::new();
    for root in ["plays", "decisions"] {
        let doc = Doc::with_client_id(125);
        let opposite = doc.get_or_insert_map(root);
        let update = {
            let mut txn = doc.transact_mut();
            opposite.insert(&mut txn, "misplaced", Any::Buffer(Arc::from(vec![0_u8])));
            txn.encode_update_v1()
        };
        let payload = encoded(&doc);
        let decoded = Update::decode_v2(&payload).unwrap();
        assert!(!update.is_empty());
        let independent = Doc::with_client_id(126);
        let domain = Roots::new(&independent);
        independent.transact_mut().apply_update(decoded).unwrap();
        let map = independent.get_or_insert_map(root);
        let array = independent.get_or_insert_array(root);
        {
            let txn = independent.transact();
            assert_eq!(map.len(&txn), 1, "the opposite map component is visible: {root}");
            assert_eq!(array.len(&txn), 0, "the selected sequence component is empty: {root}");
            assert!(txn.store().pending_update().is_none());
            assert!(txn.store().pending_ds().is_none());
            assert_eq!(domain.state(&txn), JournalState::default(), "tolerant domain reading misses the component");
        }
        let snapshot_bytes = snapshot(1, &payload);
        assert_eq!(&snapshot_bytes[..HEADER], &header(b'S', 1));
        assert_eq!(&snapshot_bytes[HEADER..HEADER + 4], &crc32fast::hash(&payload).to_le_bytes());
        let before = snapshot_bytes.clone();
        for attempt in 0..2 {
            let outcome = inspect_journal(JournalInput { snapshot: Some(&snapshot_bytes), tail: None });
            assert_eq!(snapshot_bytes, before);
            let actual = match outcome {
                Ok(inspection) => {
                    assert_eq!(inspection.state, JournalState::default());
                    assert_eq!(
                        (inspection.unreadable_records, inspection.pending_updates, inspection.pending_deletes),
                        (0, 0, 0)
                    );
                    "Ok"
                }
                Err(error) => error_name(&error),
            };
            eprintln!("root={root}, attempt={attempt}, actual={actual}");
            outcomes.push((root, attempt, actual));
        }
    }
    for (root, attempt, actual) in outcomes {
        assert_eq!(actual, "Malformed", "known root {root} has an unread component, attempt={attempt}");
    }
}

#[test]
fn map_components_in_known_array_roots_in_tail_v1_are_malformed() {
    let mut outcomes = Vec::new();
    for root in ["plays", "decisions"] {
        let doc = Doc::with_client_id(125);
        let opposite = doc.get_or_insert_map(root);
        let update = {
            let mut txn = doc.transact_mut();
            opposite.insert(&mut txn, "misplaced", Any::Buffer(Arc::from(vec![0_u8])));
            txn.encode_update_v1()
        };
        let decoded = Update::decode_v1(&update).unwrap();
        let independent = Doc::with_client_id(126);
        let domain = Roots::new(&independent);
        independent.transact_mut().apply_update(decoded).unwrap();
        let map = independent.get_or_insert_map(root);
        let array = independent.get_or_insert_array(root);
        {
            let txn = independent.transact();
            assert_eq!(map.len(&txn), 1, "the opposite map component is visible: {root}");
            assert_eq!(array.len(&txn), 0, "the selected sequence component is empty: {root}");
            assert!(txn.store().pending_update().is_none());
            assert!(txn.store().pending_ds().is_none());
            assert_eq!(domain.state(&txn), JournalState::default(), "tolerant domain reading misses the component");
        }
        let snapshot_bytes = snapshot(0, &encoded(&Doc::new()));
        let tail_bytes = tail(0, std::slice::from_ref(&update));
        assert_eq!(&tail_bytes[..HEADER], &header(b'T', 0));
        assert_eq!(&tail_bytes[HEADER..HEADER + 4], &u32::try_from(update.len()).unwrap().to_le_bytes());
        assert_eq!(&tail_bytes[HEADER + 4..HEADER + 8], &crc32fast::hash(&update).to_le_bytes());
        let before = (snapshot_bytes.clone(), tail_bytes.clone());
        for attempt in 0..2 {
            let outcome = inspect_journal(JournalInput { snapshot: Some(&snapshot_bytes), tail: Some(&tail_bytes) });
            assert_eq!((&snapshot_bytes, &tail_bytes), (&before.0, &before.1));
            let actual = match outcome {
                Ok(inspection) => {
                    assert_eq!(inspection.state, JournalState::default());
                    assert_eq!(
                        (inspection.unreadable_records, inspection.pending_updates, inspection.pending_deletes),
                        (0, 0, 0)
                    );
                    "Ok"
                }
                Err(error) => error_name(&error),
            };
            eprintln!("root={root}, attempt={attempt}, actual={actual}");
            outcomes.push((root, attempt, actual));
        }
    }
    for (root, attempt, actual) in outcomes {
        assert_eq!(actual, "Malformed", "known root {root} has an unread component, attempt={attempt}");
    }
}

#[test]
fn a_healthy_domain_format_is_complete_in_snapshot_v2_and_tail_v1() {
    let f = fixture();
    let snapshot_bytes = snapshot(3, &encoded(&f.doc));
    let tail_bytes = tail(0, &f.updates);
    let before = (snapshot_bytes.clone(), f.empty.clone(), tail_bytes.clone());
    for _ in 0..2 {
        let snapshot_result = inspect(Some(&snapshot_bytes), None);
        assert_complete(&snapshot_result, &f, 0);
        let tail_result = inspect(Some(&f.empty), Some(&tail_bytes));
        assert_complete(&tail_result, &f, 3);
        assert_eq!((&snapshot_bytes, &f.empty, &tail_bytes), (&before.0, &before.1, &before.2));
    }
}
