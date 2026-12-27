//! Дополнение I1/I3: равная проекция не доказывает поглощение истории.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use plinth_library::db::JournalMark;
use plinth_library::db::startup_probe::{ProjectionTable as T, ProjectionValue as V, StartupProjection};
use plinth_types::{DeviceId, EntityId, TrackId};
use yrs::updates::decoder::Decode;
use yrs::updates::encoder::Encode;
use yrs::{Doc, ReadTxn, StateVector, Transact, Update};

use super::doc::{JournalState, Roots};
use super::inspect::{InspectError, JournalInput, JournalInspection, JournalLayout, inspect_journal};
use super::{Journal, Op};

const JOURNAL: i64 = 73;
const TRACK: u8 = 9;

struct Dir(PathBuf);

impl Dir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("plinth-inspect-history-{}", DeviceId::new()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn installation(&self, name: &str, device: u8) -> Journal {
        let path = self.0.join(name);
        fs::create_dir(&path).unwrap();
        Journal::open(&path, DeviceId::from_bytes([device; 16])).unwrap()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn inventory(path: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    fn visit(root: &Path, path: &Path, out: &mut BTreeMap<PathBuf, Option<Vec<u8>>>) {
        for entry in fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            let name = path.strip_prefix(root).unwrap().to_path_buf();
            if path.is_dir() {
                out.insert(name, None);
                visit(root, &path, out);
            } else {
                out.insert(name, Some(fs::read(path).unwrap()));
            }
        }
    }
    let mut out = BTreeMap::new();
    visit(path, path, &mut out);
    out
}

fn header(kind: u8, seq: u64) -> Vec<u8> {
    let mut bytes = b"PLNJ".to_vec();
    bytes.extend_from_slice(&[1, kind]);
    bytes.extend_from_slice(&JOURNAL.to_le_bytes());
    bytes.extend_from_slice(&seq.to_le_bytes());
    bytes
}

fn snapshot(seq: u64, update: &[u8]) -> Vec<u8> {
    let mut bytes = header(b'S', seq);
    bytes.extend_from_slice(&crc32fast::hash(update).to_le_bytes());
    bytes.extend_from_slice(update);
    bytes
}

fn tail(base: u64, updates: &[&[u8]]) -> Vec<u8> {
    let mut bytes = header(b'T', base);
    for update in updates {
        bytes.extend_from_slice(&u32::try_from(update.len()).unwrap().to_le_bytes());
        bytes.extend_from_slice(&crc32fast::hash(update).to_le_bytes());
        bytes.extend_from_slice(update);
    }
    bytes
}

fn document(snapshot: &[u8]) -> Doc {
    let doc = Doc::new();
    Roots::new(&doc);
    doc.transact_mut().apply_update(Update::decode_v2(snapshot).unwrap()).unwrap();
    doc
}

fn apply(doc: &Doc, update: &[u8]) {
    doc.transact_mut().apply_update(Update::decode_v1(update).unwrap()).unwrap();
}

fn state(doc: &Doc) -> JournalState {
    Roots::new(doc).state(&doc.transact())
}

fn complete(doc: &Doc) {
    let roots = Roots::new(doc);
    let txn = doc.transact();
    assert!(txn.store().pending_update().is_none());
    assert!(txn.store().pending_ds().is_none());
    assert_eq!(roots.state(&txn).unreadable, 0);
}

fn projection(liked: bool) -> StartupProjection {
    StartupProjection {
        tables: BTreeMap::from([
            (
                T::TrackUser,
                if liked {
                    vec![vec![V::Blob(vec![TRACK; 16]), V::Integer(1), V::Null, V::Integer(0), V::Null]]
                } else {
                    vec![]
                },
            ),
            (T::PlayEvent, vec![]),
            (T::Playlist, vec![]),
            (T::PlaylistEntry, vec![]),
            (T::MergeDecision, vec![]),
            (T::Subscription, vec![]),
            (T::BlockEntry, vec![]),
            (T::Setting, vec![vec![V::Text("version_preference".into()), V::Text("original".into())]]),
        ]),
    }
}

// Сохраняются результаты обеих попыток, включая неожиданный Ok отказного случая.
fn inspect_twice(root: &Dir, snapshot: Vec<u8>, tail: Vec<u8>) -> Vec<Result<JournalInspection, InspectError>> {
    let source = root.0.join("source");
    fs::create_dir(&source).unwrap();
    fs::create_dir(source.join("sentinel-directory")).unwrap();
    fs::write(source.join("snapshot"), &snapshot).unwrap();
    fs::write(source.join("tail"), &tail).unwrap();
    let before = inventory(&root.0);
    let bytes = (snapshot.clone(), tail.clone());
    let mut outcomes = Vec::new();
    for _ in 0..2 {
        outcomes.push(inspect_journal(JournalInput { snapshot: Some(&snapshot), tail: Some(&tail) }));
        assert_eq!(inventory(&root.0), before);
        assert_eq!((&snapshot, &tail), (&bytes.0, &bytes.1));
    }
    outcomes
}

fn assert_result(result: &JournalInspection, doc: &Doc, seq: i64, frames: u64, liked: bool) {
    assert_eq!(result.mark, JournalMark { journal: JOURNAL, seq });
    assert_eq!(
        result.state,
        JournalState {
            likes: if liked { vec![TrackId::from_bytes([TRACK; 16])] } else { vec![] },
            ..JournalState::default()
        }
    );
    assert_eq!(result.state, state(doc));
    assert_eq!(result.projection, projection(liked));
    assert_eq!(result.decoded_frames, frames);
    assert_eq!(
        (result.skipped_frames, result.unreadable_records, result.pending_updates, result.pending_deletes),
        (0, 0, 0, 0)
    );
    assert_eq!(StateVector::decode_v1(&result.state_vector).unwrap(), doc.transact().state_vector());
    let roundtrip = document(&result.snapshot_v2);
    complete(&roundtrip);
    assert_eq!(state(&roundtrip), state(doc));
    assert_eq!(roundtrip.transact().snapshot(), doc.transact().snapshot());
}

struct History {
    root: Dir,
    before: Vec<u8>,
    after: Vec<u8>,
    delete_a: Vec<u8>,
    delete_b: Vec<u8>,
}

fn two_installations() -> History {
    let root = Dir::new();
    let mut a = root.installation("A", 1);
    let mut b = root.installation("B", 2);
    let track = TrackId::from_bytes([TRACK; 16]);
    for journal in [&mut a, &mut b] {
        assert!(journal.record(&Op::Like { track }).unwrap().is_some());
    }
    let combined = document(&a.snapshot());
    combined.transact_mut().apply_update(Update::decode_v2(&b.snapshot()).unwrap()).unwrap();
    let before = combined.transact().encode_state_as_update_v2(&StateVector::default());
    let vector = combined.transact().state_vector().encode_v1();
    let first = combined.transact().snapshot();
    assert!(a.record(&Op::Unlike { track }).unwrap().is_some());
    let delete_a = a.updates_since(&vector).unwrap();
    apply(&combined, &delete_a);
    let stale = document(&before);
    complete(&stale);
    complete(&combined);
    assert_eq!(state(&stale), JournalState { likes: vec![track], ..JournalState::default() });
    assert_eq!(state(&combined), state(&stale));
    assert_eq!(StateVector::decode_v1(&vector).unwrap(), combined.transact().state_vector());
    assert_ne!(first.delete_set, combined.transact().snapshot().delete_set);
    let after = combined.transact().encode_state_as_update_v2(&StateVector::default());
    apply(&combined, &delete_a);
    assert_eq!(combined.transact().snapshot(), document(&after).transact().snapshot());
    assert!(b.record(&Op::Unlike { track }).unwrap().is_some());
    let delete_b = b.updates_since(&vector).unwrap();
    apply(&combined, &delete_b);
    apply(&stale, &delete_b);
    complete(&combined);
    complete(&stale);
    assert!(state(&combined).likes.is_empty(), "с сохранённым удалением A снятие на B убирает лайк");
    assert_eq!(state(&stale).likes, vec![track], "потерянное удаление A возвращает лайк после снятия на B");
    History { root, before, after, delete_a, delete_b }
}

#[test]
fn equal_projection_and_decoded_vectors_do_not_absorb_a_new_delete_set() {
    let f = two_installations();
    let outcomes = inspect_twice(&f.root, snapshot(3, &f.before), tail(2, &[&f.delete_a]));
    for outcome in outcomes {
        assert!(matches!(outcome, Err(InspectError::Incomplete)), "новый delete set требует точного Incomplete");
    }
}

#[test]
fn the_same_delete_is_absorbed_only_after_its_history_is_in_the_snapshot() {
    let f = two_installations();
    let expected = document(&f.after);
    let outcomes = inspect_twice(&f.root, snapshot(3, &f.after), tail(2, &[&f.delete_a]));
    for outcome in outcomes {
        let result = match outcome {
            Ok(result) => result,
            Err(_) => panic!("повтор уже поглощённого удаления должен быть принят"),
        };
        assert!(matches!(result.layout, JournalLayout::AbsorbedOldTail));
        assert_result(&result, &expected, 3, 1, true);
        let continued = document(&result.snapshot_v2);
        apply(&continued, &f.delete_b);
        complete(&continued);
        assert_eq!(state(&continued), JournalState::default());
    }
}

#[test]
fn a_delete_dependency_resolved_by_a_later_frame_is_complete() {
    let root = Dir::new();
    let mut journal = root.installation("A", 1);
    let track = TrackId::from_bytes([TRACK; 16]);
    assert!(journal.record(&Op::Like { track }).unwrap().is_some());
    let add = journal.updates_since(&[0]).unwrap();
    let vector = journal.state_vector();
    assert!(journal.record(&Op::Unlike { track }).unwrap().is_some());
    let delete = journal.updates_since(&vector).unwrap();
    let expected = document(&journal.snapshot());
    let reversed = Doc::new();
    Roots::new(&reversed);
    apply(&reversed, &delete);
    assert!(reversed.transact().store().pending_ds().is_some(), "первый кадр действительно ожидает вставку");
    apply(&reversed, &add);
    complete(&reversed);
    assert_eq!(state(&reversed), JournalState::default());
    assert_eq!(reversed.transact().snapshot(), expected.transact().snapshot());
    drop(journal);
    let outcomes = inspect_twice(&root, snapshot(0, &[]), tail(0, &[&delete, &add]));
    for outcome in outcomes {
        let result = match outcome {
            Ok(result) => result,
            Err(_) => panic!("полный набор разрешает временную зависимость"),
        };
        assert!(matches!(result.layout, JournalLayout::Ordinary));
        assert_result(&result, &expected, 2, 2, false);
    }
}
