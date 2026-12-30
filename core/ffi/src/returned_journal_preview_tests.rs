//! Protected contract for a pure returned-PLNJ preview; no Core or recovery calls.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use plinth_library::model::{OutputDevice, PlayEvent, Playlist, PlaylistKind};
use plinth_sync::journal::{Journal, Op};
use plinth_types::{CoreError, DeviceId, EntityId, Timestamp, TrackId};

use crate::{ReturnedJournalFile, ReturnedJournalInput, ReturnedJournalPreview, ReturnedJournalSummary};

#[derive(Clone)]
struct Captured {
    source: String,
    files: Vec<(String, Vec<u8>)>,
}

impl Captured {
    fn input(&self) -> ReturnedJournalInput {
        ReturnedJournalInput {
            source_id: self.source.clone(),
            files: self
                .files
                .iter()
                .map(|(name, content)| ReturnedJournalFile { name: name.clone(), content: content.clone() })
                .collect(),
        }
    }

    fn bytes(&self, name: &str) -> &[u8] {
        &self.files.iter().find(|(found, _)| found == name).unwrap().1
    }

    fn bytes_mut(&mut self, name: &str) -> &mut Vec<u8> {
        &mut self.files.iter_mut().find(|(found, _)| found == name).unwrap().1
    }

    fn without_tail(&self) -> Self {
        let mut result = self.clone();
        result.files.retain(|(name, _)| name != "tail");
        result
    }
}

struct Directory {
    path: PathBuf,
    permissions: Vec<(PathBuf, fs::Permissions)>,
}

impl Directory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("plinth-returned-preview-{}", DeviceId::new()));
        assert!(!path.exists());
        Self { path, permissions: vec![] }
    }

    fn capture(&self) -> Captured {
        Captured {
            source: self.path.to_string_lossy().into_owned(),
            files: ["snapshot", "tail"]
                .into_iter()
                .map(|name| (name.to_owned(), fs::read(self.path.join(name)).unwrap()))
                .collect(),
        }
    }

    fn make_read_only(&mut self) {
        let mut paths = vec![self.path.clone()];
        paths.extend(inventory(&self.path).keys().map(|relative| self.path.join(relative)));
        for path in paths {
            let original = fs::metadata(&path).unwrap().permissions();
            let mut read_only = original.clone();
            read_only.set_readonly(true);
            self.permissions.push((path.clone(), original));
            fs::set_permissions(path, read_only).unwrap();
        }
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        for (path, permissions) in &self.permissions {
            let _ = fs::set_permissions(path, permissions.clone());
        }
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Entry {
    Directory(bool),
    File(Vec<u8>, bool),
}

// No exclusions: lock, SQLite, device, tmp and aside files would all be visible.
fn inventory(root: &Path) -> BTreeMap<PathBuf, Entry> {
    fn visit(root: &Path, relative: &Path, result: &mut BTreeMap<PathBuf, Entry>) {
        for entry in fs::read_dir(root.join(relative)).unwrap() {
            let entry = entry.unwrap();
            let path = relative.join(entry.file_name());
            let metadata = entry.metadata().unwrap();
            let read_only = metadata.permissions().readonly();
            if metadata.is_dir() {
                result.insert(path.clone(), Entry::Directory(read_only));
                visit(root, &path, result);
            } else {
                result.insert(path.clone(), Entry::File(fs::read(root.join(path)).unwrap(), read_only));
            }
        }
    }
    let mut result = BTreeMap::new();
    visit(root, Path::new(""), &mut result);
    result
}

fn id<I: EntityId>(n: u8) -> I {
    I::from_bytes([n; 16])
}

fn play(n: u8) -> PlayEvent {
    PlayEvent {
        id: id(n),
        track: id(1),
        version: None,
        source: None,
        started_at: Timestamp::from_millis(i64::from(n) * 1000),
        utc_offset_minutes: 300,
        listened: Duration::from_secs(60),
        track_length: Some(Duration::from_secs(120)),
        skipped_at: None,
        output: OutputDevice::Headphones,
        previous_track: None,
    }
}

struct Fixture {
    directory: Directory,
    initial: Captured,
    ordinary: Captured,
    compacted: Captured,
    absorbed: Captured,
}

impl Fixture {
    fn new(label: &str) -> Self {
        let directory = Directory::new();
        let mut journal = Journal::open(&directory.path, id(90)).unwrap();
        journal
            .record_all_at(
                &[
                    Op::Like { track: id(1) },
                    Op::CreatePlaylist(Playlist {
                        id: id(10),
                        name: label.into(),
                        kind: PlaylistKind::Manual,
                        created_at: Timestamp::from_millis(100),
                    }),
                    Op::Play(play(20)),
                ],
                Timestamp::from_millis(1000),
            )
            .unwrap();
        journal.compact().unwrap();
        let initial = directory.capture();
        journal.record_all_at(&[Op::Like { track: id(2) }, Op::Play(play(21))], Timestamp::from_millis(2000)).unwrap();
        let ordinary = directory.capture();
        journal.compact().unwrap();
        drop(journal);
        let compacted = directory.capture();
        let mut absorbed = compacted.clone();
        *absorbed.bytes_mut("tail") = ordinary.bytes("tail").to_vec();
        assert_ne!(ordinary.bytes("snapshot"), compacted.bytes("snapshot"));
        assert_eq!(&absorbed.bytes("snapshot")[6..14], &absorbed.bytes("tail")[6..14]);
        assert!(
            u64::from_le_bytes(absorbed.bytes("snapshot")[14..22].try_into().unwrap())
                > u64::from_le_bytes(absorbed.bytes("tail")[14..22].try_into().unwrap())
        );
        Self { directory, initial, ordinary, compacted, absorbed }
    }
}

fn summary(value: ReturnedJournalSummary) -> (u64, u64, u64, bool) {
    (value.likes, value.playlists, value.plays, value.latest_changes_may_be_missing)
}

fn assert_summary(preview: &ReturnedJournalPreview, expected: (u64, u64, u64)) {
    assert_eq!(summary(preview.summary().unwrap()), (expected.0, expected.1, expected.2, true));
}

fn error<T>(result: Result<T, CoreError>, category: &str) -> String {
    let error = result.err().expect("preview must reject this captured input");
    let (actual, message) = match error {
        CoreError::Parse { message } => ("Parse", message),
        CoreError::Storage { message } => ("Storage", message),
        CoreError::Unavailable { message } => ("Unavailable", message),
        CoreError::Network { message } => ("Network", message),
        CoreError::Internal { message } => ("Internal", message),
    };
    assert_eq!(actual, category);
    assert!(!message.trim().is_empty(), "the reason must be visible");
    message
}

fn assert_rejected_unchanged(
    preview: &ReturnedJournalPreview,
    original: &Captured,
    rejected: &Captured,
    category: &str,
) -> String {
    let reason = error(preview.recheck(rejected.input()), category);
    assert_summary(preview, (2, 1, 2));
    assert!(preview.recheck(original.input()).unwrap());
    reason
}

#[test]
fn actual_ffi_reads_snapshot_and_tail_with_independent_counts() {
    let f = Fixture::new("Returned 🎧");
    let preview = ReturnedJournalPreview::inspect(f.ordinary.input()).unwrap();
    assert_summary(&preview, (2, 1, 2));
    let initial = ReturnedJournalPreview::inspect(f.initial.without_tail().input()).unwrap();
    assert_summary(&initial, (1, 1, 1));
}

#[test]
fn snapshot_only_and_proven_absorbed_old_tail_are_read_without_repair() {
    let f = Fixture::new("Returned 🎧");
    let before = inventory(&f.directory.path);
    for captured in [&f.compacted.without_tail(), &f.absorbed] {
        let preview = ReturnedJournalPreview::inspect(captured.input()).unwrap();
        assert_summary(&preview, (2, 1, 2));
        assert!(preview.recheck(captured.input()).unwrap());
    }
    assert_eq!(inventory(&f.directory.path), before);
}

#[test]
fn sequence_zero_empty_snapshot_is_a_valid_preview() {
    let directory = Directory::new();
    drop(Journal::open(&directory.path, id(90)).unwrap());
    let captured = directory.capture().without_tail();
    assert_eq!(&captured.bytes("snapshot")[14..22], &0_u64.to_le_bytes());
    let preview = ReturnedJournalPreview::inspect(captured.input()).unwrap();
    assert_summary(&preview, (0, 0, 0));
    assert!(preview.recheck(captured.input()).unwrap());
}

#[test]
fn empty_after_deleting_every_like_remains_valid_with_nonzero_history() {
    let directory = Directory::new();
    let mut journal = Journal::open(&directory.path, id(90)).unwrap();
    journal.record(&Op::Like { track: id::<TrackId>(1) }).unwrap();
    journal.record(&Op::Unlike { track: id::<TrackId>(1) }).unwrap();
    journal.compact().unwrap();
    drop(journal);
    let captured = directory.capture();
    assert_ne!(&captured.bytes("snapshot")[14..22], &0_u64.to_le_bytes());
    let before = inventory(&directory.path);
    let preview = ReturnedJournalPreview::inspect(captured.input()).unwrap();
    assert_summary(&preview, (0, 0, 0));
    assert_eq!(inventory(&directory.path), before);
}

#[test]
fn preview_works_after_the_fixture_directory_has_disappeared() {
    let captured = { Fixture::new("Detached").ordinary.clone() };
    assert!(!Path::new(&captured.source).exists());
    let preview = ReturnedJournalPreview::inspect(captured.input()).unwrap();
    assert_summary(&preview, (2, 1, 2));
    assert!(preview.recheck(captured.input()).unwrap());
    assert!(!Path::new(&captured.source).exists());
}

#[test]
fn read_only_source_keeps_every_file_byte_and_permission_across_new_objects() {
    let mut f = Fixture::new("Read only");
    f.directory.make_read_only();
    let before = inventory(&f.directory.path);
    assert_eq!(before.len(), 2, "fixture contains only snapshot and tail");
    for _ in 0..2 {
        let preview = ReturnedJournalPreview::inspect(f.compacted.input()).unwrap();
        assert_summary(&preview, (2, 1, 2));
        assert!(preview.recheck(f.compacted.input()).unwrap());
        assert_eq!(inventory(&f.directory.path), before);
        assert!(fs::metadata(&f.directory.path).unwrap().permissions().readonly());
    }
}

#[test]
fn repeated_recheck_and_file_permutation_keep_original_summary() {
    let f = Fixture::new("Repeated");
    let preview = ReturnedJournalPreview::inspect(f.ordinary.input()).unwrap();
    let mut reversed = f.ordinary.clone();
    reversed.files.reverse();
    for _ in 0..2 {
        assert!(preview.recheck(reversed.input()).unwrap());
        assert!(preview.recheck(f.ordinary.input()).unwrap());
        assert_summary(&preview, (2, 1, 2));
    }
}

#[test]
fn identical_bytes_from_another_source_are_a_different_choice() {
    let f = Fixture::new("Source");
    let preview = ReturnedJournalPreview::inspect(f.ordinary.input()).unwrap();
    let mut other = f.ordinary.clone();
    other.source = "content://returned/tree/B".into();
    assert!(!preview.recheck(other.input()).unwrap());
    assert!(preview.recheck(f.ordinary.input()).unwrap());
    assert_summary(&preview, (2, 1, 2));
}

#[test]
fn changed_valid_snapshot_with_same_mark_and_counts_is_not_identical() {
    let a = Fixture::new("AAAA");
    let b = Fixture::new("BBBB");
    let original = a.compacted.without_tail();
    let mut other = b.compacted.without_tail();
    other.source = original.source.clone();
    other.bytes_mut("snapshot")[6..22].copy_from_slice(&original.bytes("snapshot")[6..22]);
    assert_ne!(original.bytes("snapshot"), other.bytes("snapshot"));
    assert_eq!(&original.bytes("snapshot")[6..22], &other.bytes("snapshot")[6..22]);
    let other_preview = ReturnedJournalPreview::inspect(other.input()).unwrap();
    assert_summary(&other_preview, (2, 1, 2));
    let preview = ReturnedJournalPreview::inspect(original.input()).unwrap();
    assert!(!preview.recheck(other.input()).unwrap());
    assert_summary(&preview, (2, 1, 2));
    assert!(preview.recheck(original.input()).unwrap());
}

#[test]
fn changed_valid_tail_with_same_mark_and_summary_is_not_identical() {
    let f = Fixture::new("Original");
    let mut other = f.ordinary.clone();
    // Start from the exact initial snapshot, then append one different valid frame.
    let directory = Directory::new();
    fs::create_dir(&directory.path).unwrap();
    fs::write(directory.path.join("snapshot"), f.initial.bytes("snapshot")).unwrap();
    fs::write(directory.path.join("tail"), f.initial.bytes("tail")).unwrap();
    let mut journal = Journal::open(&directory.path, id(90)).unwrap();
    journal.record_all_at(&[Op::Like { track: id(3) }, Op::Play(play(22))], Timestamp::from_millis(2000)).unwrap();
    drop(journal);
    *other.bytes_mut("tail") = fs::read(directory.path.join("tail")).unwrap();
    assert_eq!(&other.bytes("tail")[6..22], &f.ordinary.bytes("tail")[6..22]);
    assert_ne!(other.bytes("tail"), f.ordinary.bytes("tail"));
    assert_summary(&ReturnedJournalPreview::inspect(other.input()).unwrap(), (2, 1, 2));
    let preview = ReturnedJournalPreview::inspect(f.ordinary.input()).unwrap();
    assert!(!preview.recheck(other.input()).unwrap());
    assert!(preview.recheck(f.ordinary.input()).unwrap());
}

#[test]
fn adding_or_removing_a_valid_empty_tail_changes_the_selected_file_set() {
    let f = Fixture::new("Tail set");
    let snapshot_only = f.compacted.without_tail();
    let preview = ReturnedJournalPreview::inspect(f.compacted.input()).unwrap();
    assert!(!preview.recheck(snapshot_only.input()).unwrap());
    let without = ReturnedJournalPreview::inspect(snapshot_only.input()).unwrap();
    assert!(!without.recheck(f.compacted.input()).unwrap());
    assert!(preview.recheck(f.compacted.input()).unwrap());
    assert!(without.recheck(snapshot_only.input()).unwrap());
    assert_summary(&preview, (2, 1, 2));
    assert_summary(&without, (2, 1, 2));
}

#[test]
fn same_state_in_a_compacted_layout_does_not_replace_original_bytes() {
    let f = Fixture::new("Original bytes");
    let preview = ReturnedJournalPreview::inspect(f.ordinary.input()).unwrap();
    assert_summary(&ReturnedJournalPreview::inspect(f.compacted.input()).unwrap(), (2, 1, 2));
    assert!(!preview.recheck(f.compacted.input()).unwrap());
    assert!(!preview.recheck(f.absorbed.input()).unwrap());
    assert!(preview.recheck(f.ordinary.input()).unwrap());
    assert_summary(&preview, (2, 1, 2));
}

#[test]
fn missing_snapshot_is_incomplete_and_never_a_successful_empty_summary() {
    let f = Fixture::new("Incomplete");
    let mut missing = f.ordinary.clone();
    missing.files.retain(|(name, _)| name != "snapshot");
    error(ReturnedJournalPreview::inspect(missing.input()), "Unavailable");
    missing.files.clear();
    error(ReturnedJournalPreview::inspect(missing.input()), "Unavailable");
    let preview = ReturnedJournalPreview::inspect(f.ordinary.input()).unwrap();
    assert_rejected_unchanged(&preview, &f.ordinary, &missing, "Unavailable");
}

#[test]
fn strict_inspector_rejects_truncation_crc_damage_and_foreign_tail_without_fallback() {
    let f = Fixture::new("Strict");
    let before = inventory(&f.directory.path);
    let preview = ReturnedJournalPreview::inspect(f.ordinary.input()).unwrap();
    let mut truncated = f.ordinary.clone();
    let tail = truncated.bytes_mut("tail");
    tail.truncate(tail.len() - 1);
    let incomplete = error(ReturnedJournalPreview::inspect(truncated.input()), "Unavailable");
    assert_rejected_unchanged(&preview, &f.ordinary, &truncated, "Unavailable");
    let mut damaged = f.ordinary.clone();
    damaged.bytes_mut("tail")[26] ^= 1; // First frame CRC, not the header.
    let malformed = error(ReturnedJournalPreview::inspect(damaged.input()), "Unavailable");
    assert_ne!(malformed, incomplete, "Malformed and Incomplete need distinguishable reasons");
    assert_rejected_unchanged(&preview, &f.ordinary, &damaged, "Unavailable");
    let mut foreign = f.ordinary.clone();
    foreign.bytes_mut("tail")[6] ^= 1;
    error(ReturnedJournalPreview::inspect(foreign.input()), "Unavailable");
    assert_rejected_unchanged(&preview, &f.ordinary, &foreign, "Unavailable");
    let mut damaged_snapshot = f.ordinary.clone();
    damaged_snapshot.bytes_mut("snapshot")[22] ^= 1;
    error(ReturnedJournalPreview::inspect(damaged_snapshot.input()), "Unavailable");
    assert_rejected_unchanged(&preview, &f.ordinary, &damaged_snapshot, "Unavailable");
    assert_eq!(inventory(&f.directory.path), before);
}

#[test]
fn plnm_and_newer_plnj_are_rejected_with_their_exact_categories() {
    let f = Fixture::new("Formats");
    let preview = ReturnedJournalPreview::inspect(f.ordinary.input()).unwrap();
    let mut mirror = f.ordinary.clone();
    mirror.bytes_mut("snapshot")[..4].copy_from_slice(b"PLNM");
    error(ReturnedJournalPreview::inspect(mirror.input()), "Unavailable");
    assert_rejected_unchanged(&preview, &f.ordinary, &mirror, "Unavailable");
    for name in ["snapshot", "tail"] {
        let mut newer = f.ordinary.clone();
        newer.bytes_mut(name)[4] = 2;
        error(ReturnedJournalPreview::inspect(newer.input()), "Storage");
        assert_rejected_unchanged(&preview, &f.ordinary, &newer, "Storage");
    }
}

#[test]
fn invalid_capture_is_strictly_inspected_before_source_identity_can_return_false() {
    let f = Fixture::new("New invalid source");
    let preview = ReturnedJournalPreview::inspect(f.ordinary.input()).unwrap();
    let mut invalid = f.ordinary.clone();
    invalid.source = "content://returned/tree/B".into();
    invalid.bytes_mut("tail")[26] ^= 1;
    assert_rejected_unchanged(&preview, &f.ordinary, &invalid, "Unavailable");
}

#[test]
fn malformed_names_duplicates_paths_and_empty_source_are_parse_errors() {
    let f = Fixture::new("Shape");
    let preview = ReturnedJournalPreview::inspect(f.ordinary.input()).unwrap();
    for name in ["renamed", "../snapshot", "folder/snapshot", "/snapshot", "folder\\snapshot", "", "Snapshot"] {
        let mut invalid = f.ordinary.clone();
        invalid.files[0].0 = name.into();
        error(ReturnedJournalPreview::inspect(invalid.input()), "Parse");
        assert_rejected_unchanged(&preview, &f.ordinary, &invalid, "Parse");
    }
    let mut duplicate = f.ordinary.clone();
    duplicate.files = vec![duplicate.files[0].clone(), duplicate.files[0].clone()];
    error(ReturnedJournalPreview::inspect(duplicate.input()), "Parse");
    assert_rejected_unchanged(&preview, &f.ordinary, &duplicate, "Parse");
    let mut extra = f.compacted.without_tail();
    extra.files.push(("unexpected".into(), vec![]));
    error(ReturnedJournalPreview::inspect(extra.input()), "Parse");
    assert_rejected_unchanged(&preview, &f.ordinary, &extra, "Parse");
    let mut empty_source = f.ordinary.clone();
    empty_source.source.clear();
    error(ReturnedJournalPreview::inspect(empty_source.input()), "Parse");
    assert_rejected_unchanged(&preview, &f.ordinary, &empty_source, "Parse");
}

#[test]
fn too_many_files_take_storage_limit_priority_over_malformed_input() {
    let f = Fixture::new("Limit first");
    let preview = ReturnedJournalPreview::inspect(f.ordinary.input()).unwrap();
    let mut too_many = f.ordinary.clone();
    too_many.source.clear();
    too_many.files = vec![("../snapshot".into(), vec![]); 3];
    error(ReturnedJournalPreview::inspect(too_many.input()), "Storage");
    assert_rejected_unchanged(&preview, &f.ordinary, &too_many, "Storage");
}

#[test]
fn input_string_budget_is_utf8_bytes_includes_names_and_precedes_shape_validation() {
    let f = Fixture::new("String limit");
    let preview = ReturnedJournalPreview::inspect(f.ordinary.input()).unwrap();
    let mut boundary = f.compacted.without_tail();
    boundary.source = "é".repeat((4096 - "snapshot".len()) / 2);
    assert_eq!(boundary.source.len() + "snapshot".len(), 4096);
    assert_summary(&ReturnedJournalPreview::inspect(boundary.input()).unwrap(), (2, 1, 2));
    boundary.source.push('x');
    error(ReturnedJournalPreview::inspect(boundary.input()), "Storage");
    assert_rejected_unchanged(&preview, &f.ordinary, &boundary, "Storage");
    let mut names_over = f.compacted.without_tail();
    names_over.source.clear();
    names_over.files[0].0 = "é".repeat(2049);
    error(ReturnedJournalPreview::inspect(names_over.input()), "Storage");
    assert_rejected_unchanged(&preview, &f.ordinary, &names_over, "Storage");
}

#[test]
fn small_oversized_frame_exercises_resource_limit_without_large_allocation() {
    let f = Fixture::new("Resource limit");
    let preview = ReturnedJournalPreview::inspect(f.ordinary.input()).unwrap();
    let mut limited = f.initial.clone();
    let tail = limited.bytes_mut("tail");
    tail.truncate(22);
    tail.extend_from_slice(&(256_u32 * 1024 * 1024 + 1).to_le_bytes());
    tail.extend_from_slice(&0_u32.to_le_bytes());
    assert_eq!(tail.len(), 30);
    let resource = error(ReturnedJournalPreview::inspect(limited.input()), "Storage");
    assert_rejected_unchanged(&preview, &f.ordinary, &limited, "Storage");
    let mut newer = f.ordinary.clone();
    newer.bytes_mut("snapshot")[4] = 2;
    let unsupported = error(ReturnedJournalPreview::inspect(newer.input()), "Storage");
    assert_ne!(resource, unsupported, "ResourceLimit and Unsupported need distinguishable reasons");
}
