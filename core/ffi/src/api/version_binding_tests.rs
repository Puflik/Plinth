//! Protected additions for P1/P2 and recovery/scanner/error boundaries.
//! Only bind_local_version/reset_local_version are approved new API.

#[path = "version_binding_support.rs"]
mod support;

use std::fs;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, SystemTime};

use plinth_library::scan::{FolderConfig, ScanPhase, ScanProgress};
use plinth_sync::journal::rebuild;
use plinth_types::TrackId;

use super::scan_api::ScanListener;
use support::{Case, Catalog};

#[test]
fn exact_catalog_and_history_links_survive_retry_reopen_reset_and_rebind() {
    let (case, core) = Case::new();
    let selected = case.bind(&core, &case.b).unwrap();
    let bound = Catalog::read(&core);
    bound.assert_extends_by_one(&case.original, case.a(), selected, &case.b);
    case.assert_row(&core, Some(&case.b));
    for _ in 0..3 {
        assert_eq!(case.bind(&core, &case.b).unwrap(), selected);
        assert_eq!(Catalog::read(&core), bound);
        case.assert_row(&core, Some(&case.b));
    }
    let core = case.reopen(core);
    assert_eq!(Catalog::read(&core), bound);
    assert_eq!(case.bind(&core, &case.b).unwrap(), selected);
    case.assert_row(&core, Some(&case.b));
    for _ in 0..2 {
        case.reset(&core).unwrap();
        assert_eq!(Catalog::read(&core), bound, "reset retains B with exact IDs");
        case.assert_row(&core, Some(&case.uris[1]));
    }
    let core = case.reopen(core);
    assert_eq!(Catalog::read(&core), bound);
    case.assert_row(&core, Some(&case.uris[1]));
    assert_eq!(case.bind(&core, &case.b).unwrap(), selected);
    let core = case.reopen(core);
    assert_eq!(Catalog::read(&core), bound);
    case.assert_row(&core, Some(&case.b));
    case.assert_files();
}

#[test]
fn choosing_an_existing_source_of_a_reuses_its_ids() {
    let (case, core) = Case::new();
    let original = case.original.version_at(case.a(), &case.uris[1]);
    assert_eq!(case.bind(&core, &case.uris[1]).unwrap(), original);
    assert_eq!(Catalog::read(&core), case.original);
    case.assert_row(&core, Some(&case.uris[1]));
    case.reset(&core).unwrap();
    assert_eq!(Catalog::read(&core), case.original);
    case.assert_files();
}

#[test]
fn different_spellings_of_one_path_reuse_the_same_version_and_source() {
    let (case, core) = Case::new();
    let selected = case.bind(&core, &case.b).unwrap();
    let bound = Catalog::read(&core);
    let alias = case.outside.0.join(".").join("B.wav").to_string_lossy().into_owned();
    assert_eq!(fs::read(&alias).unwrap(), fs::read(&case.b).unwrap());
    assert_eq!(case.bind(&core, &alias).unwrap(), selected);
    assert_eq!(Catalog::read(&core), bound);
    case.assert_row(&core, Some(&case.b));
    case.assert_files();
}

#[test]
fn a_foreign_owner_and_bad_files_leave_the_previous_choice_untouched() {
    let (case, core) = Case::new();
    case.bind(&core, &case.b).unwrap();
    let bound = Catalog::read(&core);
    let invalid = case.outside.0.join("invalid.wav");
    fs::write(&invalid, b"not audio").unwrap();
    let folder = case.outside.0.join("folder.wav");
    fs::create_dir(&folder).unwrap();
    let absent = case.outside.0.join("absent.wav");
    let foreign_alias = std::path::Path::new(&case.uris[0])
        .parent()
        .unwrap()
        .join(".")
        .join("Before.wav")
        .to_string_lossy()
        .into_owned();
    for uri in [
        &case.uris[0],
        &foreign_alias,
        &invalid.to_string_lossy().into_owned(),
        &folder.to_string_lossy().into_owned(),
        &absent.to_string_lossy().into_owned(),
    ] {
        assert!(case.bind(&core, uri).is_err());
        assert_eq!(Catalog::read(&core), bound);
        case.assert_row(&core, Some(&case.b));
    }
    assert_eq!(core.track_at(case.uris[0].clone()).unwrap(), Some(case.tracks[0]));
    assert!(core.bind_local_version(TrackId::new(), case.b.clone()).is_err());
    assert_eq!(Catalog::read(&core), bound);
    let core = case.reopen(core);
    assert_eq!(Catalog::read(&core), bound);
    case.assert_row(&core, Some(&case.b));
    assert_eq!(fs::read(invalid).unwrap(), b"not audio");
    case.assert_files();
}

#[test]
fn scans_keep_outside_b_available_and_do_not_create_tracks_when_b_is_walked() {
    let (case, core) = Case::new();
    let selected = case.bind(&core, &case.b).unwrap();
    let bound = Catalog::read(&core);
    for include_b in [false, true, true, false] {
        case.scan(&core, include_b);
        assert_eq!(Catalog::read(&core), bound);
        case.assert_row(&core, Some(&case.b));
        assert_eq!(case.bind(&core, &case.b).unwrap(), selected);
        case.assert_row(&core, Some(&case.b));
    }
    let core = case.reopen(core);
    assert_eq!(Catalog::read(&core), bound);
    case.assert_row(&core, Some(&case.b));
    case.assert_files();
}

#[test]
fn loss_of_a_then_b_keeps_the_assigned_row_and_reset_does_not_fallback() {
    let (case, core) = Case::new();
    let selected = case.bind(&core, &case.b).unwrap();
    let bound = Catalog::read(&core);
    let parked_a = case.data.0.join("parked-A.wav");
    let parked_b = case.data.0.join("parked-B.wav");
    fs::rename(&case.uris[1], &parked_a).unwrap();
    case.scan(&core, false);
    case.assert_row(&core, Some(&case.b));
    assert_eq!(Catalog::read(&core), bound);
    fs::rename(&case.b, &parked_b).unwrap();
    case.scan(&core, false);
    let core = case.reopen(core);
    case.assert_row(&core, None);
    assert_eq!(Catalog::read(&core), bound);
    case.reset(&core).unwrap();
    case.scan(&core, false);
    let core = case.reopen(core);
    case.assert_row(&core, None);
    assert_eq!(Catalog::read(&core), bound);
    fs::rename(&parked_a, &case.uris[1]).unwrap();
    fs::rename(&parked_b, &case.b).unwrap();
    case.scan(&core, true);
    case.assert_row(&core, Some(&case.uris[1]));
    assert_eq!(case.bind(&core, &case.b).unwrap(), selected);
    assert_eq!(Catalog::read(&core), bound);
    case.assert_row(&core, Some(&case.b));
    case.assert_files();
}

#[test]
fn loss_of_b_with_a_available_requires_explicit_reset_and_b_can_return() {
    let (case, core) = Case::new();
    let selected = case.bind(&core, &case.b).unwrap();
    let bound = Catalog::read(&core);
    let parked = case.data.0.join("parked-B.wav");
    fs::rename(&case.b, &parked).unwrap();
    case.scan(&core, false);
    case.assert_row(&core, None);
    let core = case.reopen(core);
    case.assert_row(&core, None);
    assert!(case.bind(&core, &case.b).is_err());
    assert_eq!(Catalog::read(&core), bound);
    case.assert_row(&core, None);
    fs::rename(&parked, &case.b).unwrap();
    case.scan(&core, false);
    case.assert_row(&core, Some(&case.b));
    assert_eq!(case.bind(&core, &case.b).unwrap(), selected);
    case.assert_row(&core, Some(&case.b));
    case.reset(&core).unwrap();
    case.assert_row(&core, Some(&case.uris[1]));
    assert_eq!(Catalog::read(&core), bound);
    case.assert_files();
}

#[test]
fn rebuilding_the_user_projection_keeps_the_local_choice_and_exact_links() {
    let (case, core) = Case::new();
    case.bind(&core, &case.b).unwrap();
    let bound = Catalog::read(&core);
    core.with(|state| rebuild(&state.journal, &state.db)).unwrap();
    assert_eq!(Catalog::read(&core), bound);
    case.assert_row(&core, Some(&case.b));
    let core = case.reopen(core);
    assert_eq!(Catalog::read(&core), bound);
    case.assert_row(&core, Some(&case.b));
    case.assert_files();
}

struct PausedScan {
    reached: mpsc::SyncSender<()>,
    resume: Mutex<mpsc::Receiver<()>>,
    paused: std::sync::atomic::AtomicBool,
}

impl ScanListener for PausedScan {
    fn progress(&self, progress: ScanProgress) -> bool {
        if progress.phase == ScanPhase::Reading && !self.paused.swap(true, std::sync::atomic::Ordering::SeqCst) {
            if self.reached.send(()).is_err() {
                return false;
            }
            return self.resume.lock().unwrap().recv_timeout(Duration::from_secs(10)).is_ok();
        }
        true
    }
}

#[test]
fn binding_while_a_scan_is_paused_is_rejected_without_partial_catalog_writes() {
    let (case, core) = Case::new();
    // A changed stamp guarantees a Reading callback; bytes and tags stay untouched.
    fs::File::open(&case.uris[1]).unwrap().set_modified(SystemTime::now() + Duration::from_secs(60)).unwrap();
    let (reached, reached_rx) = mpsc::sync_channel(1);
    let (resume, resume_rx) = mpsc::sync_channel(1);
    let worker_core = core.clone();
    let volume = case.volume.path();
    let listener = Arc::new(PausedScan {
        reached,
        resume: Mutex::new(resume_rx),
        paused: std::sync::atomic::AtomicBool::new(false),
    });
    let worker = std::thread::spawn(move || worker_core.scan(vec![volume], FolderConfig::default(), listener));
    reached_rx.recv_timeout(Duration::from_secs(10)).unwrap();
    let (result_tx, result_rx) = mpsc::sync_channel(1);
    let binding_core = core.clone();
    let (a, b) = (case.a(), case.b.clone());
    let binding = std::thread::spawn(move || {
        result_tx.send(binding_core.bind_local_version(a, b)).unwrap();
    });
    let result = result_rx.recv_timeout(Duration::from_secs(3));
    // Always release and join before assertions, including a blocking implementation.
    resume.send(()).unwrap();
    worker.join().unwrap().unwrap();
    binding.join().unwrap();
    assert!(result.unwrap().is_err(), "binding must reject a concurrent scan promptly");
    assert_eq!(Catalog::read(&core), case.original);
    case.assert_row(&core, Some(&case.uris[1]));
    case.bind(&core, &case.b).unwrap();
    case.assert_row(&core, Some(&case.b));
    case.assert_files();
}

#[test]
fn losing_or_corrupting_only_sqlite_restores_exact_local_ids_before_rescanning() {
    for corrupt in [false, true] {
        let (case, core) = Case::new();
        let selected = case.bind(&core, &case.b).unwrap();
        let bound = Catalog::read(&core);
        drop(core);
        let database = case.data.0.join("library.db");
        if corrupt {
            fs::write(&database, b"damaged SQLite catalogue").unwrap();
        } else {
            fs::remove_file(&database).unwrap();
        }
        // All other local files survive: this tests same-installation recovery only.
        let core = crate::Core::open(case.data.path()).unwrap();
        Catalog::read(&core).assert_recovers_assignment(&bound, case.a(), false);
        case.assert_history_resolves(&core);
        let liked = core.liked_tracks().unwrap();
        assert_eq!(liked.len(), 1);
        assert_eq!((liked[0].id, liked[0].uri.as_deref()), (case.a(), Some(case.b.as_str())));
        assert_eq!(core.track_at(case.b.clone()).unwrap(), Some(case.a()));
        // The local ledger backs assigned A; neighbors return via the existing scanner.
        for include_b in [false, true] {
            case.scan(&core, include_b);
            Catalog::read(&core).assert_recovers_assignment(&bound, case.a(), true);
            case.assert_row(&core, Some(&case.b));
        }
        case.assert_row(&core, Some(&case.b));
        assert_eq!(case.bind(&core, &case.b).unwrap(), selected);
        case.assert_row(&core, Some(&case.b));
        case.assert_files();
    }
}

#[test]
fn missing_or_damaged_journal_keeps_sqlite_user_data_and_the_local_selection() {
    for corrupt in [false, true] {
        let (case, core) = Case::new();
        case.bind(&core, &case.b).unwrap();
        let bound = Catalog::read(&core);
        core.with(|state| state.journal.compact()).unwrap();
        drop(core);
        let journal = case.data.0.join("journal");
        if corrupt {
            fs::write(journal.join("snapshot"), b"damaged journal snapshot").unwrap();
        } else {
            // Preserve a forensic copy without passing it to Core as a mirror.
            fs::rename(&journal, case.data.0.join("journal-offline")).unwrap();
        }
        let core = crate::Core::open(case.data.path()).unwrap();
        assert_eq!(Catalog::read(&core), bound);
        case.assert_row(&core, Some(&case.b));
        let core = case.reopen(core);
        assert_eq!(Catalog::read(&core), bound);
        case.assert_row(&core, Some(&case.b));
        case.assert_files();
    }
}

#[test]
fn local_binding_commands_leave_the_portable_journal_byte_for_byte_unchanged() {
    let (case, core) = Case::new();
    // Ensure the old passport is present before measuring the new commands.
    core.mirror_copy().unwrap();
    let before = core.with(|state| Ok((state.journal.mark(), state.journal.snapshot()))).unwrap();
    case.bind(&core, &case.b).unwrap();
    case.bind(&core, &case.b).unwrap();
    case.reset(&core).unwrap();
    case.reset(&core).unwrap();
    let after = core.with(|state| Ok((state.journal.mark(), state.journal.snapshot()))).unwrap();
    assert_eq!(after, before, "no URI, grant, preference or synthetic user operation in CRDT");
    case.assert_row(&core, Some(&case.uris[1]));
    case.assert_files();
}
