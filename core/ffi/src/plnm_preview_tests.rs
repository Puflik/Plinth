//! Protected UniFFI contract for an immutable, whole-capture PLNM preview.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use plinth_library::model::{OutputDevice, PlayEvent, Playlist, PlaylistKind};
use plinth_sync::journal::{Journal, Op};
use plinth_sync::mirror::encode;
use plinth_types::{CoreError, DeviceId, EntityId, Timestamp};

use crate::{PlnmFile, PlnmInput, PlnmPreview, PlnmPreviewLimits, PlnmRelation, PlnmSummary};

#[derive(Clone)]
struct Captured {
    source: String,
    files: Vec<(String, Vec<u8>)>,
}

impl Captured {
    fn input(&self) -> PlnmInput {
        PlnmInput {
            source_id: self.source.clone(),
            files: self
                .files
                .iter()
                .map(|(name, bytes)| PlnmFile { name: name.clone(), content: bytes.clone() })
                .collect(),
        }
    }

    fn limits(&self) -> PlnmPreviewLimits {
        PlnmPreviewLimits {
            max_files: self.files.len() as u64,
            max_total_bytes: self.files.iter().map(|(_, bytes)| bytes.len() as u64).sum(),
            max_total_name_bytes: self.files.iter().map(|(name, _)| name.len() as u64).sum(),
            max_source_id_bytes: self.source.len() as u64,
        }
    }
}

fn generous() -> PlnmPreviewLimits {
    PlnmPreviewLimits {
        max_files: u64::MAX,
        max_total_bytes: u64::MAX,
        max_total_name_bytes: u64::MAX,
        max_source_id_bytes: u64::MAX,
    }
}

fn id<I: EntityId>(n: u8) -> I {
    I::from_bytes([n; 16])
}

fn play() -> PlayEvent {
    PlayEvent {
        id: id(20),
        track: id(1),
        version: None,
        source: None,
        started_at: Timestamp::from_millis(100),
        utc_offset_minutes: 300,
        listened: Duration::from_secs(60),
        track_length: None,
        skipped_at: None,
        output: OutputDevice::Headphones,
        previous_track: None,
    }
}

struct Fixture {
    root: PathBuf,
    capture: Captured,
    permissions: Vec<(PathBuf, fs::Permissions)>,
}

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("plinth-plnm-preview-{}", DeviceId::new()));
        let source = root.join("originals-источник");
        fs::create_dir_all(&source).unwrap();
        // Journal is only a fixture writer; it is dropped before any preview call.
        let mut old = Journal::open(&root.join("prepare-old"), id(1)).unwrap();
        old.record_all_at(
            &[
                Op::Like { track: id(1) },
                Op::CreatePlaylist(Playlist {
                    id: id(10),
                    name: "Road".into(),
                    kind: PlaylistKind::Manual,
                    created_at: Timestamp::from_millis(100),
                }),
                Op::Play(play()),
            ],
            Timestamp::from_millis(100),
        )
        .unwrap();
        let ancestor = old.snapshot();
        old.record_all_at(&[Op::Unlike { track: id(1) }, Op::Like { track: id(2) }], Timestamp::from_millis(200))
            .unwrap();
        let held = old.snapshot();
        drop(old);
        let mut marker = Journal::open(&root.join("prepare-marker"), id(2)).unwrap();
        marker
            .record_all_at(
                &[
                    Op::Supersede { device: id(9) },
                    Op::Supersede { device: id(1) },
                    Op::Supersede { device: id(4) },
                    Op::Like { track: id(3) },
                    Op::Like { track: id(4) },
                ],
                Timestamp::from_millis(300),
            )
            .unwrap();
        let markers = marker.snapshot();
        drop(marker);
        let mut live = Journal::open(&root.join("prepare-live"), id(3)).unwrap();
        live.record(&Op::Like { track: id(5) }).unwrap();
        let independent = live.snapshot();
        drop(live);
        let files = vec![
            ("z-маркер".into(), encode(&markers, Timestamp::from_millis(i64::MAX))),
            (format!("{}.journal (1)", id::<DeviceId>(1)), encode(&held, Timestamp::from_millis(i64::MIN))),
            (" ../Прошлое/\0copy ".into(), encode(&ancestor, Timestamp::from_millis(-1))),
            ("A.journal".into(), encode(&independent, Timestamp::from_millis(73))),
        ];
        for (index, (_, bytes)) in files.iter().enumerate() {
            fs::write(source.join(format!("{index}.original")), bytes).unwrap();
        }
        fs::create_dir(source.join("nested")).unwrap();
        fs::write(source.join("nested/sentinel"), b"preserve all originals").unwrap();
        let capture = Captured { source: source.to_string_lossy().into_owned(), files };
        Self { root, capture, permissions: vec![] }
    }

    fn freeze(&mut self) {
        let source = PathBuf::from(&self.capture.source);
        let mut paths: Vec<_> = inventory(&source).into_keys().map(|name| source.join(name)).collect();
        paths.push(source);
        for path in paths {
            let original = fs::metadata(&path).unwrap().permissions();
            let mut readonly = original.clone();
            readonly.set_readonly(true);
            self.permissions.push((path.clone(), original));
            fs::set_permissions(path, readonly).unwrap();
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        for (path, permissions) in &self.permissions {
            let _ = fs::set_permissions(path, permissions.clone());
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Entry {
    Directory(bool),
    File(Vec<u8>, bool),
}

fn inventory(root: &Path) -> BTreeMap<PathBuf, Entry> {
    fn visit(root: &Path, relative: &Path, entries: &mut BTreeMap<PathBuf, Entry>) {
        for found in fs::read_dir(root.join(relative)).unwrap() {
            let found = found.unwrap();
            let name = relative.join(found.file_name());
            let metadata = found.metadata().unwrap();
            if metadata.is_dir() {
                entries.insert(name.clone(), Entry::Directory(metadata.permissions().readonly()));
                visit(root, &name, entries);
            } else {
                entries.insert(
                    name.clone(),
                    Entry::File(fs::read(root.join(name)).unwrap(), metadata.permissions().readonly()),
                );
            }
        }
    }
    let mut entries = BTreeMap::new();
    visit(root, Path::new(""), &mut entries);
    entries
}

type Row = (String, i64, u64, u64, u64, &'static str);

fn view(summary: PlnmSummary) -> (Vec<Row>, Vec<String>) {
    let rows = summary
        .files
        .into_iter()
        .map(|file| {
            let relation = match file.relation {
                PlnmRelation::NamedSuperseded => "named",
                PlnmRelation::ContainedInNamedSuperseded => "contained",
                PlnmRelation::Unclassified => "unclassified",
            };
            (file.name, file.written_at_millis, file.likes, file.playlists, file.plays, relation)
        })
        .collect();
    (rows, summary.superseded)
}

fn rejects<T>(result: Result<T, CoreError>, expected: &str) {
    let error = result.err().expect("the entire captured set must be rejected");
    let (category, message) = match error {
        CoreError::Storage { message } => ("Storage", message),
        CoreError::Unavailable { message } => ("Unavailable", message),
        CoreError::Parse { message } => ("Parse", message),
        other => panic!("unexpected error category: {other:?}"),
    };
    assert_eq!(category, expected);
    assert!(!message.trim().is_empty());
}

#[test]
fn reports_every_copy_its_own_counts_signed_millis_and_all_relations() {
    let fixture = Fixture::new();
    let preview = PlnmPreview::inspect(fixture.capture.input(), generous()).unwrap();
    let mut expected = vec![
        ("z-маркер".into(), i64::MAX, 2, 0, 0, "unclassified"),
        (format!("{}.journal (1)", id::<DeviceId>(1)), i64::MIN, 1, 1, 1, "named"),
        (" ../Прошлое/\0copy ".into(), -1, 1, 1, 1, "contained"),
        ("A.journal".into(), 73, 1, 0, 0, "unclassified"),
    ];
    expected.sort_by(|left, right| left.0.cmp(&right.0));
    assert_eq!(
        view(preview.summary().unwrap()),
        (expected, vec![id::<DeviceId>(1).to_string(), id::<DeviceId>(4).to_string(), id::<DeviceId>(9).to_string()])
    );
}

#[test]
fn repeats_and_permutations_preserve_the_full_proposal() {
    let fixture = Fixture::new();
    let preview = PlnmPreview::inspect(fixture.capture.input(), generous()).unwrap();
    let before = view(preview.summary().unwrap());
    let mut current = fixture.capture.clone();
    for _ in 0..current.files.len() * 2 {
        current.files.rotate_left(1);
        assert!(preview.recheck(current.input()).unwrap());
        assert_eq!(view(PlnmPreview::inspect(current.input(), generous()).unwrap().summary().unwrap()), before);
        assert_eq!(view(preview.summary().unwrap()), before);
    }
    current.files.reverse();
    assert!(preview.recheck(current.input()).unwrap());
}

#[test]
fn source_and_names_are_opaque_literal_utf8_without_normalization() {
    let fixture = Fixture::new();
    let bytes = fixture.capture.files[3].1.clone();
    let names = ["a", "A", "é", "e\u{301}", " ../A ", "opaque/\0?copy"];
    let capture = Captured {
        source: " content://opaque/\0?folder ".into(),
        files: names.iter().map(|name| ((*name).into(), bytes.clone())).collect(),
    };
    let preview = PlnmPreview::inspect(capture.input(), capture.limits()).unwrap();
    let mut expected: Vec<_> = names.into_iter().map(String::from).collect();
    expected.sort();
    assert_eq!(view(preview.summary().unwrap()).0.into_iter().map(|row| row.0).collect::<Vec<_>>(), expected);
    assert!(preview.recheck(capture.input()).unwrap());
}

#[test]
fn recheck_rejects_valid_changes_to_any_bytes_name_source_or_set() {
    let fixture = Fixture::new();
    let preview = PlnmPreview::inspect(fixture.capture.input(), generous()).unwrap();
    let original = view(preview.summary().unwrap());
    let mut changes = vec![];
    let mut changed = fixture.capture.clone();
    changed.source.push(' ');
    changes.push(changed);
    let mut changed = fixture.capture.clone();
    changed.files[0].0.push(' ');
    changes.push(changed);
    // PLNM written_at is outside payload CRC: same state/counts, different bytes.
    for index in 0..fixture.capture.files.len() {
        let mut changed = fixture.capture.clone();
        changed.files[index].1[5] ^= 1;
        changes.push(changed);
    }
    let mut changed = fixture.capture.clone();
    // The marker is an unselected copy, yet its disappearance changes the set.
    changed.files.remove(0);
    changes.push(changed);
    let mut changed = fixture.capture.clone();
    changed.files.push(("extra".into(), changed.files[3].1.clone()));
    changes.push(changed);
    let mut changed = fixture.capture.clone();
    changed.files[0].1 = changed.files[3].1.clone();
    changes.push(changed);
    for changed in changes {
        assert!(!preview.recheck(changed.input()).unwrap());
        assert_eq!(view(preview.summary().unwrap()), original);
        assert!(preview.recheck(fixture.capture.input()).unwrap());
    }
    let mut detached = preview.summary().unwrap();
    detached.files.clear();
    detached.superseded.clear();
    assert_eq!(view(preview.summary().unwrap()), original);
}

#[test]
fn invalid_unselected_copies_error_instead_of_partial_success_or_false() {
    let fixture = Fixture::new();
    let preview = PlnmPreview::inspect(fixture.capture.input(), generous()).unwrap();
    let original = view(preview.summary().unwrap());
    let bytes = &fixture.capture.files[0].1;
    let mut bad_crc = bytes.clone();
    *bad_crc.last_mut().unwrap() ^= 1;
    let mut unsupported = bytes.clone();
    unsupported[4] = 2;
    for (invalid, category) in [
        (bad_crc, "Unavailable"),
        (unsupported, "Storage"),
        (bytes[..10].to_vec(), "Unavailable"),
        (encode(b"not a complete Yrs v2 snapshot", Timestamp::from_millis(1)), "Unavailable"),
    ] {
        let mut changed = fixture.capture.clone();
        changed.files[0].1 = invalid;
        for _ in 0..2 {
            rejects(PlnmPreview::inspect(changed.input(), generous()), category);
            rejects(preview.recheck(changed.input()), category);
            assert_eq!(view(preview.summary().unwrap()), original);
            changed.files.reverse();
        }
    }
}

#[test]
fn empty_sets_sources_names_and_duplicate_names_never_become_previews() {
    let fixture = Fixture::new();
    let preview = PlnmPreview::inspect(fixture.capture.input(), generous()).unwrap();
    let mut malformed = vec![];
    let mut changed = fixture.capture.clone();
    changed.source.clear();
    malformed.push((changed, "Parse"));
    let mut changed = fixture.capture.clone();
    changed.files.clear();
    malformed.push((changed, "Unavailable"));
    let mut changed = fixture.capture.clone();
    changed.files[0].0.clear();
    malformed.push((changed, "Unavailable"));
    let mut changed = fixture.capture.clone();
    changed.files.push(changed.files[0].clone());
    malformed.push((changed, "Unavailable"));
    for (changed, category) in malformed {
        rejects(PlnmPreview::inspect(changed.input(), generous()), category);
        rejects(preview.recheck(changed.input()), category);
    }
    assert!(preview.recheck(fixture.capture.input()).unwrap());
}

#[test]
fn explicit_aggregate_budgets_are_inclusive_utf8_based_and_checked_before_parsing() {
    let fixture = Fixture::new();
    let capture = &fixture.capture;
    let preview = PlnmPreview::inspect(capture.input(), capture.limits()).unwrap();
    assert!(preview.recheck(capture.input()).unwrap());
    for which in 0..4 {
        let mut limits = capture.limits();
        match which {
            0 => limits.max_files -= 1,
            1 => limits.max_total_bytes -= 1,
            2 => limits.max_total_name_bytes -= 1,
            3 => limits.max_source_id_bytes -= 1,
            _ => unreachable!(),
        }
        rejects(PlnmPreview::inspect(capture.input(), limits), "Storage");
        let mut broken = capture.clone();
        // Bad magic does not change size: preflight must still win.
        broken.files[0].1[0] = b'X';
        let mut limits = capture.limits();
        match which {
            0 => limits.max_files -= 1,
            1 => limits.max_total_bytes -= 1,
            2 => limits.max_total_name_bytes -= 1,
            3 => limits.max_source_id_bytes -= 1,
            _ => unreachable!(),
        }
        rejects(PlnmPreview::inspect(broken.input(), limits), "Storage");
    }
    let mut longer_source = capture.clone();
    longer_source.source.push('я');
    rejects(preview.recheck(longer_source.input()), "Storage");
    let mut longer_name = capture.clone();
    longer_name.files[0].0.push('я');
    rejects(preview.recheck(longer_name.input()), "Storage");
    let mut larger_content = capture.clone();
    larger_content.files[0].1.push(0);
    rejects(preview.recheck(larger_content.input()), "Storage");
    let mut extra = capture.clone();
    extra.files.push(("extra".into(), extra.files[3].1.clone()));
    rejects(preview.recheck(extra.input()), "Storage");
    assert!(preview.recheck(capture.input()).unwrap());
}

#[test]
fn readonly_originals_and_absent_opaque_source_paths_are_never_written() {
    let mut fixture = Fixture::new();
    fixture.freeze();
    let before = inventory(&fixture.root);
    let preview = PlnmPreview::inspect(fixture.capture.input(), generous()).unwrap();
    let expected = view(preview.summary().unwrap());
    assert!(preview.recheck(fixture.capture.input()).unwrap());
    let absent = fixture.root.join("must-not-be-created");
    let mut opaque = fixture.capture.clone();
    opaque.source = absent.to_string_lossy().into_owned();
    assert_eq!(view(PlnmPreview::inspect(opaque.input(), generous()).unwrap().summary().unwrap()), expected);
    assert!(!preview.recheck(opaque.input()).unwrap());
    opaque.files[0].1.clear();
    rejects(preview.recheck(opaque.input()), "Unavailable");
    assert!(!absent.exists());
    assert_eq!(inventory(&fixture.root), before);
    assert_eq!(view(preview.summary().unwrap()), expected);
}
