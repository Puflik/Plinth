//! Protected contract for the pure, whole-set PLNM inspector; no recovery authority.

mod common;

use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::time::Duration;

use common::{Scratch, play, playlist};
use plinth_library::model::{Rating, TrackPassport};
use plinth_sync::journal::inspect::InspectError;
use plinth_sync::journal::{Journal, Op, state_of};
use plinth_sync::mirror::strict::{NamedPlnm, PlnmLimits, PlnmRelation, PlnmSetInspection, inspect_plnm};
use plinth_sync::mirror::{decode, encode};
use plinth_types::{DeviceId, EntityId, Timestamp, TrackId};
use yrs::updates::decoder::Decode;
use yrs::updates::encoder::Encode;
use yrs::{Any, Array, Doc, Map, ReadTxn, StateVector, Transact, Update};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;
const AT: Timestamp = Timestamp::from_millis(73);
const HEADER: usize = 17;
const HARD_BYTES: usize = 256 * 1024 * 1024;
const MAP_ROOTS: [&str; 9] =
    ["likes", "ratings", "playlists", "entries", "subscriptions", "blocks", "settings", "passports", "superseded"];

fn device(n: u8) -> DeviceId {
    DeviceId::from_bytes([n; 16])
}

fn track(n: u8) -> TrackId {
    TrackId::from_bytes([n; 16])
}

fn unlimited() -> PlnmLimits {
    PlnmLimits { max_files: usize::MAX, max_total_bytes: usize::MAX, max_total_name_bytes: usize::MAX }
}

fn inspect<'a>(files: &[NamedPlnm<'a>]) -> TestResult<PlnmSetInspection<'a>> {
    inspect_plnm(files, unlimited()).map_err(|error| format!("unexpected inspection error: {error:?}").into())
}

fn rejects(files: &[NamedPlnm<'_>], limits: PlnmLimits, error: InspectError) {
    assert_eq!(inspect_plnm(files, limits).err(), Some(error));
}

fn snapshot(doc: &Doc) -> Vec<u8> {
    doc.transact().encode_state_as_update_v2(&StateVector::default())
}

fn document(bytes: &[u8]) -> TestResult<Doc> {
    let doc = Doc::new();
    doc.transact_mut().apply_update(Update::decode_v2(bytes)?)?;
    Ok(doc)
}

// Journal is used only while preparing fixture bytes, before inspection.
fn recorded(author: u8, ops: &[Op]) -> TestResult<Vec<u8>> {
    let dir = Scratch::new();
    let mut journal = Journal::open(&dir.journal(), device(author))?;
    for op in ops {
        journal.record_at(op, AT)?;
    }
    let bytes = journal.snapshot();
    drop(journal);
    Ok(bytes)
}

fn empty() -> Vec<u8> {
    encode(&snapshot(&Doc::new()), AT)
}

fn rows(result: &PlnmSetInspection<'_>) -> Vec<(String, Timestamp, usize, usize, usize, PlnmRelation)> {
    result.files.iter().map(|f| (f.name.to_owned(), f.written_at, f.likes, f.playlists, f.plays, f.relation)).collect()
}

fn relation(result: &PlnmSetInspection<'_>, name: &str) -> Option<PlnmRelation> {
    result.files.iter().find(|f| f.name == name).map(|f| f.relation)
}

// Every damaged input is checked alone, alongside a valid copy, and reordered.
fn rejects_copy(bytes: &[u8], error: InspectError) {
    let good = empty();
    let before = bytes.to_vec();
    for _ in 0..2 {
        rejects(&[NamedPlnm { name: "broken", bytes }], unlimited(), error);
        rejects(
            &[NamedPlnm { name: "good.journal", bytes: &good }, NamedPlnm { name: "broken", bytes }],
            unlimited(),
            error,
        );
        rejects(
            &[NamedPlnm { name: "broken", bytes }, NamedPlnm { name: "good.journal", bytes: &good }],
            unlimited(),
            error,
        );
        assert_eq!(bytes, before);
    }
}

#[test]
fn one_and_several_copies_report_their_own_counts_and_signed_times() -> TestResult {
    let first = encode(
        &recorded(
            1,
            &[Op::Like { track: track(1) }, Op::CreatePlaylist(playlist("Road")), Op::Play(play(track(1), 1, 3, None))],
        )?,
        Timestamp::from_millis(i64::MIN),
    );
    let second = encode(
        &recorded(2, &[Op::Like { track: track(2) }, Op::Like { track: track(3) }])?,
        Timestamp::from_millis(i64::MAX),
    );
    let single = inspect(&[NamedPlnm { name: "z", bytes: &first }])?;
    assert_eq!(
        rows(&single),
        vec![("z".into(), Timestamp::from_millis(i64::MIN), 1, 1, 1, PlnmRelation::Unclassified)]
    );
    let result = inspect(&[NamedPlnm { name: "z", bytes: &first }, NamedPlnm { name: "a", bytes: &second }])?;
    assert_eq!(
        rows(&result),
        vec![
            ("a".into(), Timestamp::from_millis(i64::MAX), 2, 0, 0, PlnmRelation::Unclassified),
            ("z".into(), Timestamp::from_millis(i64::MIN), 1, 1, 1, PlnmRelation::Unclassified),
        ]
    );
    assert!(result.superseded.is_empty());
    Ok(())
}

#[test]
fn repetition_and_permutation_preserve_all_rows_names_and_source_bytes() -> TestResult {
    let a = encode(&recorded(1, &[Op::Supersede { device: device(8) }, Op::Like { track: track(1) }])?, AT);
    let b = empty();
    let before = (a.clone(), b.clone());
    let names = ["任意の名前".to_owned(), "plain".to_owned()];
    let original_names = names.clone();
    let first = [NamedPlnm { name: &names[0], bytes: &a }, NamedPlnm { name: &names[1], bytes: &b }];
    let expected = inspect(&first)?;
    for files in [
        &first[..],
        &first[..],
        &[NamedPlnm { name: &names[1], bytes: &b }, NamedPlnm { name: &names[0], bytes: &a }][..],
    ] {
        let result = inspect(files)?;
        assert_eq!(rows(&result), rows(&expected));
        assert_eq!(result.superseded, expected.superseded);
    }
    assert_eq!((a, b), before);
    assert_eq!(names, original_names);
    Ok(())
}

#[test]
fn empty_document_and_document_after_deletions_are_valid_unclassified_rows() -> TestResult {
    let deleted = encode(&recorded(1, &[Op::Like { track: track(1) }, Op::Unlike { track: track(1) }])?, AT);
    let blank = empty();
    assert_ne!(decode(&deleted)?.snapshot, decode(&blank)?.snapshot);
    for bytes in [&blank, &deleted] {
        let result = inspect(&[NamedPlnm { name: "arbitrary", bytes }])?;
        assert_eq!(rows(&result), vec![("arbitrary".into(), AT, 0, 0, 0, PlnmRelation::Unclassified)]);
        assert!(result.superseded.is_empty());
    }
    Ok(())
}

#[test]
fn empty_set_empty_name_and_even_identical_duplicate_names_are_rejected() {
    rejects(&[], unlimited(), InspectError::Incomplete);
    let bytes = empty();
    rejects(&[NamedPlnm { name: "", bytes: &bytes }], unlimited(), InspectError::Malformed);
    rejects(
        &[NamedPlnm { name: "same", bytes: &bytes }, NamedPlnm { name: "same", bytes: &bytes }],
        unlimited(),
        InspectError::Malformed,
    );
}

#[test]
fn names_are_literal_unique_strings_without_basename_case_or_whitespace_normalization() -> TestResult {
    let bytes = empty();
    let names = [" name ", "NAME", "name", "left/copy", "right/copy", " ", "без-расширения"];
    let files: Vec<_> = names.iter().map(|name| NamedPlnm { name, bytes: &bytes }).collect();
    let result = inspect(&files)?;
    let mut expected = names.to_vec();
    expected.sort();
    assert_eq!(result.files.iter().map(|f| f.name).collect::<Vec<_>>(), expected);
    assert!(result.files.iter().all(|f| f.relation == PlnmRelation::Unclassified));
    Ok(())
}

#[test]
fn each_incomplete_header_and_absent_payload_is_incomplete() {
    let bytes = empty();
    for len in 0..HEADER {
        rejects_copy(&bytes[..len], InspectError::Incomplete);
    }
    rejects_copy(&encode(&[], AT), InspectError::Incomplete);
}

#[test]
fn corruption_magic_versions_and_internal_yrs_errors_keep_exact_categories() {
    let good = empty();
    let mut crc = good.clone();
    crc[13] ^= 1;
    rejects_copy(&crc, InspectError::Malformed);
    let mut magic = good.clone();
    magic[..4].copy_from_slice(b"PLNJ");
    rejects_copy(&magic, InspectError::Malformed);
    let mut old = good.clone();
    old[4] = 0;
    assert!(decode(&old).is_ok(), "the existing tolerant decoder still accepts version zero");
    rejects_copy(&old, InspectError::Malformed);
    let mut future = good;
    future[4] = 2;
    rejects_copy(&future, InspectError::Unsupported);
    // encode recomputes CRC, so the inner decoder must reject these.
    rejects_copy(&encode(&[255; 8], AT), InspectError::Malformed);
    let mut payload = snapshot(&Doc::new());
    payload.extend_from_slice(&[0x42, 0x11]);
    rejects_copy(&encode(&payload, AT), InspectError::Malformed);
}

#[test]
fn whole_file_truncation_with_original_crc_is_rejected() -> TestResult {
    let bytes = encode(&recorded(1, &[Op::Like { track: track(1) }])?, AT);
    rejects_copy(&bytes[..bytes.len() - 1], InspectError::Malformed);
    Ok(())
}

#[test]
fn errors_are_deterministic_in_literal_name_order() {
    let mut future = empty();
    future[4] = 2;
    for files in [
        [NamedPlnm { name: "z", bytes: b"" }, NamedPlnm { name: "a", bytes: &future }],
        [NamedPlnm { name: "a", bytes: &future }, NamedPlnm { name: "z", bytes: b"" }],
    ] {
        rejects(&files, unlimited(), InspectError::Unsupported);
    }
}

#[test]
fn caller_limits_accept_exact_boundaries_and_reject_one_byte_or_file_less() -> TestResult {
    let bytes = empty();
    let files = [NamedPlnm { name: "я", bytes: &bytes }, NamedPlnm { name: "x", bytes: &bytes }];
    let total = bytes.len() * 2;
    let name_bytes = "я".len() + "x".len();
    let exact = || PlnmLimits { max_files: 2, max_total_bytes: total, max_total_name_bytes: name_bytes };
    let result = inspect_plnm(&files, exact()).map_err(|e| format!("boundary: {e:?}"))?;
    assert_eq!(result.files.len(), 2);
    rejects(&files, PlnmLimits { max_files: 1, ..exact() }, InspectError::ResourceLimit);
    rejects(&files, PlnmLimits { max_total_bytes: total - 1, ..exact() }, InspectError::ResourceLimit);
    rejects(&files, PlnmLimits { max_total_name_bytes: name_bytes - 1, ..exact() }, InspectError::ResourceLimit);
    Ok(())
}

#[test]
fn all_caller_limits_are_checked_before_names_crc_or_yrs() {
    let files = [NamedPlnm { name: "a", bytes: b"bad" }, NamedPlnm { name: "a", bytes: b"bad" }];
    for limits in [
        PlnmLimits { max_files: 1, ..unlimited() },
        PlnmLimits { max_total_bytes: 5, ..unlimited() },
        PlnmLimits { max_total_name_bytes: 1, ..unlimited() },
    ] {
        rejects(&files, limits, InspectError::ResourceLimit);
    }
}

#[test]
fn absolute_aggregate_limit_counts_whole_files_even_with_unbounded_caller_limits() {
    // Only 64 KiB of payload memory, reused through borrowed slices.
    let mut buffer = vec![0; 64 * 1024];
    buffer[..4].copy_from_slice(b"PLNM");
    buffer[4] = 2;
    let count = HARD_BYTES / buffer.len();
    let names: Vec<_> = (0..=count).map(|i| format!("copy-{i:05}")).collect();
    let files: Vec<_> = names.iter().map(|name| NamedPlnm { name, bytes: &buffer }).collect();
    assert_eq!(files[..count].iter().map(|f| f.bytes.len()).sum::<usize>(), HARD_BYTES);
    rejects(&files[..count], unlimited(), InspectError::Unsupported);
    let mut over: Vec<_> = names[..count].iter().map(|name| NamedPlnm { name, bytes: &buffer }).collect();
    over.push(NamedPlnm { name: &names[count], bytes: &buffer[..1] });
    rejects(&over, unlimited(), InspectError::ResourceLimit);
}

#[test]
fn missing_insert_and_delete_dependencies_are_not_healed_by_a_neighbor() -> TestResult {
    for deletion in [false, true] {
        let dir = Scratch::new();
        let mut journal = Journal::open(&dir.journal(), device(1))?;
        if deletion {
            journal.record_at(&Op::Like { track: track(1) }, AT)?;
        } else {
            journal.record_at(&Op::Rate { track: track(1), rating: Some(Rating::new(1)?) }, AT)?;
        }
        let base = journal.snapshot();
        let vector = document(&base)?.transact().state_vector().encode_v1();
        let op = if deletion {
            Op::Unlike { track: track(1) }
        } else {
            Op::Rate { track: track(1), rating: Some(Rating::new(3)?) }
        };
        journal.record_at(&op, Timestamp::from_millis(74))?;
        let delta = Update::decode_v1(&journal.updates_since(&vector)?)?.encode_v2();
        drop(journal);
        let partial = document(&delta)?;
        let txn = partial.transact();
        if deletion {
            assert!(txn.store().pending_ds().is_some());
        } else {
            assert!(txn.store().pending_update().is_some());
        }
        drop(txn);
        let bad = encode(&delta, AT);
        let valid = encode(&base, AT);
        rejects_copy(&bad, InspectError::Incomplete);
        for files in [
            [NamedPlnm { name: "a-base", bytes: &valid }, NamedPlnm { name: "z-delta", bytes: &bad }],
            [NamedPlnm { name: "z-delta", bytes: &bad }, NamedPlnm { name: "a-base", bytes: &valid }],
        ] {
            rejects(&files, unlimited(), InspectError::Incomplete);
        }
    }
    Ok(())
}

#[test]
fn unreadable_records_in_every_known_root_are_malformed() {
    for root in MAP_ROOTS.into_iter().chain(["plays", "decisions"]) {
        let doc = Doc::with_client_id(12);
        let value = Any::Buffer(Arc::from(vec![0_u8]));
        if matches!(root, "plays" | "decisions") {
            let array = doc.get_or_insert_array(root);
            array.push_back(&mut doc.transact_mut(), value);
        } else {
            let map = doc.get_or_insert_map(root);
            map.insert(&mut doc.transact_mut(), track(1).to_string(), value);
        }
        rejects_copy(&encode(&snapshot(&doc), AT), InspectError::Malformed);
    }
}

#[test]
fn wrong_components_in_all_known_roots_are_not_hidden_by_zero_counts() -> TestResult {
    for root in MAP_ROOTS.into_iter().chain(["plays", "decisions"]) {
        let doc = Doc::with_client_id(13);
        if matches!(root, "plays" | "decisions") {
            let map = doc.get_or_insert_map(root);
            map.insert(&mut doc.transact_mut(), "hidden", "value");
        } else {
            let array = doc.get_or_insert_array(root);
            array.push_back(&mut doc.transact_mut(), "hidden");
        }
        let raw = snapshot(&doc);
        let tolerant = state_of(&[&raw])?;
        assert_eq!(
            (tolerant.likes.len(), tolerant.playlists.len(), tolerant.plays.len(), tolerant.unreadable),
            (0, 0, 0, 0)
        );
        rejects_copy(&encode(&raw, AT), InspectError::Malformed);
    }
    Ok(())
}

#[test]
fn projection_overflow_is_malformed_even_with_valid_yrs_and_crc() -> TestResult {
    let mut event = play(track(1), 1, 1, None);
    event.listened = Duration::from_millis((i64::MAX as u64) + 1);
    let raw = recorded(1, &[Op::Play(event)])?;
    assert_eq!(state_of(&[&raw])?.plays.len(), 1);
    rejects_copy(&encode(&raw, AT), InspectError::Malformed);
    Ok(())
}

#[test]
fn crc_valid_corrupted_v2_is_malformed_without_unwinding() -> TestResult {
    // The existing corruption regression uses these bytes as damaged Yrs v2.
    // This checks the real public path, without claiming an apply-panic corpus.
    let raw_v2 = [255; 8];
    let bytes = encode(&raw_v2, AT);
    let decoded = decode(&bytes).map_err(|error| format!("fixture PLNM: {error:?}"))?;
    assert_eq!(decoded.snapshot, raw_v2, "outer PLNM and CRC must decode successfully");
    assert_eq!(decoded.written_at, AT);
    let good = empty();
    for files in [
        vec![NamedPlnm { name: "broken", bytes: &bytes }],
        vec![NamedPlnm { name: "good.journal", bytes: &good }, NamedPlnm { name: "broken", bytes: &bytes }],
        vec![NamedPlnm { name: "broken", bytes: &bytes }, NamedPlnm { name: "good.journal", bytes: &good }],
    ] {
        let before: Vec<_> = files.iter().map(|file| (file.name.to_owned(), file.bytes.to_vec())).collect();
        let result = catch_unwind(AssertUnwindSafe(|| inspect_plnm(&files, unlimited()).err()));
        assert!(result.is_ok(), "a corrupted v2 must not unwind out of the public inspector");
        assert_eq!(result.ok(), Some(Some(InspectError::Malformed)));
        let after: Vec<_> = files.iter().map(|file| (file.name.to_owned(), file.bytes.to_vec())).collect();
        assert_eq!(after, before, "inspection must preserve every source name and byte");
    }
    Ok(())
}

#[test]
fn superseded_union_includes_old_copies_and_two_replacement_links() -> TestResult {
    let a = encode(
        &recorded(1, &[Op::Like { track: track(1) }, Op::Supersede { device: device(9) }])?,
        Timestamp::from_millis(999),
    );
    let b = encode(&recorded(2, &[Op::Supersede { device: device(1) }])?, Timestamp::from_millis(500));
    let c = encode(&recorded(3, &[Op::Supersede { device: device(2) }])?, Timestamp::from_millis(-1));
    let names = [format!("{}.journal", device(1)), format!("{}.journal", device(2)), format!("{}.journal", device(3))];
    for order in [[0, 1, 2], [2, 0, 1], [1, 2, 0]] {
        let bytes = [&a, &b, &c];
        let files: Vec<_> = order.iter().map(|&i| NamedPlnm { name: &names[i], bytes: bytes[i] }).collect();
        let result = inspect(&files)?;
        assert_eq!(result.superseded, BTreeSet::from([device(1), device(2), device(9)]));
        assert_eq!(relation(&result, &names[0]), Some(PlnmRelation::NamedSuperseded));
        assert_eq!(relation(&result, &names[1]), Some(PlnmRelation::NamedSuperseded));
        assert_eq!(relation(&result, &names[2]), Some(PlnmRelation::Unclassified));
        assert_eq!(result.files.len(), 3);
    }
    Ok(())
}

#[test]
fn canonical_starts_with_accepts_provider_suffix_but_not_unrelated_prefix_or_case() -> TestResult {
    let prior = device(0xab);
    let marker = encode(&recorded(1, &[Op::Supersede { device: prior }])?, AT);
    let named = encode(&recorded(2, &[Op::Like { track: track(1) }])?, AT);
    let other = encode(&recorded(3, &[Op::Like { track: track(2) }])?, AT);
    let suffix = format!("{prior}.journal (provider 2)");
    let prefix = format!("prefix-{prior}.journal");
    let upper = prior.to_string().to_uppercase();
    let result = inspect(&[
        NamedPlnm { name: &suffix, bytes: &named },
        NamedPlnm { name: &prefix, bytes: &other },
        NamedPlnm { name: &upper, bytes: &other },
        NamedPlnm { name: "marker", bytes: &marker },
    ])?;
    assert_eq!(relation(&result, &suffix), Some(PlnmRelation::NamedSuperseded));
    assert_eq!(relation(&result, &prefix), Some(PlnmRelation::Unclassified));
    assert_eq!(relation(&result, &upper), Some(PlnmRelation::Unclassified));
    Ok(())
}

#[test]
fn ancestors_are_contained_only_by_the_full_union_of_directly_named_copies() -> TestResult {
    let a = recorded(1, &[Op::Like { track: track(1) }])?;
    let b = recorded(2, &[Op::Like { track: track(2) }])?;
    let combined = document(&a)?;
    combined.transact_mut().apply_update(Update::decode_v2(&b)?)?;
    let candidate = encode(&snapshot(&combined), AT);
    let marker = encode(&recorded(3, &[Op::Supersede { device: device(1) }, Op::Supersede { device: device(2) }])?, AT);
    let names = [format!("{}.journal", device(1)), format!("{}.journal", device(2))];
    let held_a = encode(&a, AT);
    let held_b = encode(&b, AT);
    let independent = encode(&recorded(4, &[Op::Like { track: track(1) }, Op::Like { track: track(2) }])?, AT);
    let result = inspect(&[
        NamedPlnm { name: "candidate", bytes: &candidate },
        NamedPlnm { name: &names[1], bytes: &held_b },
        NamedPlnm { name: "independent", bytes: &independent },
        NamedPlnm { name: "marker", bytes: &marker },
        NamedPlnm { name: &names[0], bytes: &held_a },
        NamedPlnm { name: "ancestor", bytes: &held_a },
    ])?;
    assert_eq!(result.files.len(), 6);
    assert_eq!(relation(&result, "candidate"), Some(PlnmRelation::ContainedInNamedSuperseded));
    assert_eq!(relation(&result, "ancestor"), Some(PlnmRelation::ContainedInNamedSuperseded));
    assert_eq!(relation(&result, "independent"), Some(PlnmRelation::Unclassified));
    assert_eq!(relation(&result, &names[0]), Some(PlnmRelation::NamedSuperseded));
    assert_eq!(relation(&result, &names[1]), Some(PlnmRelation::NamedSuperseded));
    Ok(())
}

#[test]
fn an_additional_delete_is_not_contained_despite_equal_counts_and_state_vector() -> TestResult {
    let dir = Scratch::new();
    let mut a = Journal::open(&dir.journal(), device(1))?;
    a.record_at(&Op::Like { track: track(1) }, AT)?;
    let b = recorded(2, &[Op::Like { track: track(1) }])?;
    let before = document(&a.snapshot())?;
    before.transact_mut().apply_update(Update::decode_v2(&b)?)?;
    a.record_at(&Op::Unlike { track: track(1) }, AT)?;
    let after = document(&a.snapshot())?;
    drop(a);
    after.transact_mut().apply_update(Update::decode_v2(&b)?)?;
    let held = snapshot(&before);
    let candidate = snapshot(&after);
    assert_eq!(state_of(&[&held])?, state_of(&[&candidate])?);
    assert_eq!(before.transact().state_vector(), after.transact().state_vector());
    assert_ne!(before.transact().snapshot().delete_set, after.transact().snapshot().delete_set);
    let marker = encode(&recorded(3, &[Op::Supersede { device: device(1) }])?, AT);
    let named = format!("{}.journal", device(1));
    let held = encode(&held, AT);
    let candidate = encode(&candidate, AT);
    let result = inspect(&[
        NamedPlnm { name: &named, bytes: &held },
        NamedPlnm { name: "new-delete", bytes: &candidate },
        NamedPlnm { name: "marker", bytes: &marker },
    ])?;
    assert_eq!(relation(&result, "new-delete"), Some(PlnmRelation::Unclassified));
    Ok(())
}

#[test]
fn extra_passports_and_superseded_facts_prevent_containment_without_changing_counts() -> TestResult {
    let base = recorded(1, &[Op::Like { track: track(1) }])?;
    let marker = encode(&recorded(3, &[Op::Supersede { device: device(1) }])?, AT);
    let named = format!("{}.journal", device(1));
    let held = encode(&base, AT);
    for extra in [
        Op::Describe(TrackPassport {
            track: track(1),
            title: "Passport".into(),
            artist: "Artist".into(),
            album: None,
            duration: None,
            mbid: None,
            sources: vec![],
        }),
        Op::Supersede { device: device(8) },
    ] {
        let dir = Scratch::new();
        let mut journal = Journal::open(&dir.journal(), device(2))?;
        journal.merge_snapshot(&base)?;
        journal.record_at(&extra, AT)?;
        let raw = journal.snapshot();
        drop(journal);
        let candidate = encode(&raw, AT);
        let result = inspect(&[
            NamedPlnm { name: &named, bytes: &held },
            NamedPlnm { name: "extra", bytes: &candidate },
            NamedPlnm { name: "marker", bytes: &marker },
        ])?;
        assert_eq!(relation(&result, "extra"), Some(PlnmRelation::Unclassified));
        let counts: Vec<_> = result
            .files
            .iter()
            .filter(|f| f.name == named || f.name == "extra")
            .map(|f| (f.likes, f.playlists, f.plays))
            .collect();
        assert_eq!(counts, [(1, 0, 0), (1, 0, 0)]);
        if matches!(extra, Op::Supersede { .. }) {
            assert!(result.superseded.contains(&device(8)));
        }
    }
    Ok(())
}

#[test]
fn divergent_full_copies_remain_separate_even_with_different_clock_order() -> TestResult {
    let original = playlist("Original");
    let base = recorded(1, &[Op::CreatePlaylist(original.clone())])?;
    let mut copies = Vec::new();
    for (author, title, millis) in [(2, "Left", i64::MAX), (3, "Right", -1)] {
        let dir = Scratch::new();
        let mut journal = Journal::open(&dir.journal(), device(author))?;
        journal.merge_snapshot(&base)?;
        journal.record_at(&Op::RenamePlaylist { playlist: original.id, name: title.into() }, AT)?;
        copies.push(encode(&journal.snapshot(), Timestamp::from_millis(millis)));
    }
    let result =
        inspect(&[NamedPlnm { name: "left", bytes: &copies[0] }, NamedPlnm { name: "right", bytes: &copies[1] }])?;
    assert_eq!(
        rows(&result),
        vec![
            ("left".into(), Timestamp::from_millis(i64::MAX), 0, 1, 0, PlnmRelation::Unclassified),
            ("right".into(), Timestamp::from_millis(-1), 0, 1, 0, PlnmRelation::Unclassified),
        ]
    );
    Ok(())
}

#[test]
fn superseded_union_is_taken_before_colliding_crdt_histories_can_hide_a_marker() -> TestResult {
    let source = recorded(7, &[Op::Supersede { device: device(9) }])?;
    let source = document(&source)?;
    let map = source.get_or_insert_map("superseded");
    let Some(yrs::Out::Any(value)) = map.get(&source.transact(), &device(9).to_string()) else {
        return Err("fixture must contain a readable superseded record".into());
    };
    let mut copies = Vec::new();
    for id in [device(1), device(2)] {
        // Both independently valid snapshots claim the same Yrs client/clock.
        // Merging first can retain only one marker; inspection must retain both.
        let doc = Doc::with_client_id(84);
        let map = doc.get_or_insert_map("superseded");
        map.insert(&mut doc.transact_mut(), id.to_string(), value.clone());
        let raw = snapshot(&doc);
        let state = state_of(&[&raw])?;
        assert_eq!(state.superseded, [id]);
        assert_eq!(state.unreadable, 0);
        copies.push(encode(&raw, AT));
    }
    for order in [[0, 1], [1, 0]] {
        let names = ["marker-a", "marker-b"];
        let files: Vec<_> = order.iter().map(|&i| NamedPlnm { name: names[i], bytes: &copies[i] }).collect();
        let result = inspect(&files)?;
        assert_eq!(result.superseded, BTreeSet::from([device(1), device(2)]));
        assert_eq!(result.files.len(), 2);
        assert!(result.files.iter().all(|f| f.relation == PlnmRelation::Unclassified));
    }
    Ok(())
}

#[test]
fn directly_named_superseded_files_are_still_strictly_validated() -> TestResult {
    let marker = encode(&recorded(3, &[Op::Supersede { device: device(1) }])?, AT);
    let named = format!("{}.journal (provider)", device(1));
    let mut crc = empty();
    crc[13] ^= 1;
    let mut future = empty();
    future[4] = 2;
    for (bad, expected) in
        [(vec![], InspectError::Incomplete), (crc, InspectError::Malformed), (future, InspectError::Unsupported)]
    {
        rejects(
            &[NamedPlnm { name: "marker", bytes: &marker }, NamedPlnm { name: &named, bytes: &bad }],
            unlimited(),
            expected,
        );
    }
    Ok(())
}
