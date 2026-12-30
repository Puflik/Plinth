//! Protected filesystem contract for the pre-Core returned-journal adapter.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use plinth_sync::journal::{Journal, Op};
use plinth_types::{CoreError, DeviceId, EntityId, Timestamp, TrackId};

use crate::{ReturnedJournalCapture, ReturnedJournalSummary};

struct Fixture {
    container: PathBuf,
    root: PathBuf,
}

impl Fixture {
    fn new(empty: bool) -> Self {
        let container = std::env::temp_dir().join(format!("plinth-returned-capture-{}", DeviceId::new()));
        let root = container.join("files/core");
        fs::create_dir_all(&root).unwrap();
        let mut journal = Journal::open(&root.join("journal"), DeviceId::from_bytes([90; 16])).unwrap();
        if !empty {
            journal.record_all_at(&[Op::Like { track: TrackId::from_bytes([1; 16]) }], at(1000)).unwrap();
        }
        journal.compact().unwrap();
        if !empty {
            journal.record_all_at(&[Op::Like { track: TrackId::from_bytes([2; 16]) }], at(2000)).unwrap();
        }
        drop(journal);
        Self { container, root }
    }

    fn path(&self) -> String {
        self.root.to_str().unwrap().to_owned()
    }

    fn file(&self, name: &str) -> PathBuf {
        self.root.join("journal").join(name)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.container);
    }
}

fn at(millis: i64) -> Timestamp {
    Timestamp::from_millis(millis)
}

fn summary(value: ReturnedJournalSummary) -> (u64, u64, u64, bool) {
    (value.likes, value.playlists, value.plays, value.latest_changes_may_be_missing)
}

fn rejected<T>(result: Result<T, CoreError>) {
    let error = result.err().expect("only a complete, unambiguous returned-journal root is accepted");
    let message = match error {
        CoreError::Parse { message } | CoreError::Storage { message } | CoreError::Unavailable { message } => message,
        unexpected => panic!("filesystem refusal must not be an internal/network failure: {unexpected:?}"),
    };
    assert!(!message.trim().is_empty(), "the refusal needs a visible reason");
}

#[derive(Debug, PartialEq, Eq)]
enum Entry {
    Directory(u32),
    File(Vec<u8>, u32),
    Symlink(PathBuf),
    Other(u32),
}

fn mode(metadata: &fs::Metadata) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode()
    }
    #[cfg(not(unix))]
    u32::from(metadata.permissions().readonly())
}

// Includes every entry and permission; never follows links or opens special files.
fn inventory(root: &Path) -> BTreeMap<PathBuf, Entry> {
    fn visit(root: &Path, relative: &Path, found: &mut BTreeMap<PathBuf, Entry>) {
        let path = root.join(relative);
        let metadata = fs::symlink_metadata(&path).unwrap();
        let entry = if metadata.file_type().is_symlink() {
            Entry::Symlink(fs::read_link(&path).unwrap())
        } else if metadata.is_dir() {
            Entry::Directory(mode(&metadata))
        } else if metadata.is_file() {
            Entry::File(fs::read(&path).unwrap(), mode(&metadata))
        } else {
            Entry::Other(mode(&metadata))
        };
        found.insert(relative.to_owned(), entry);
        if metadata.is_dir() {
            for entry in fs::read_dir(path).unwrap() {
                visit(root, &relative.join(entry.unwrap().file_name()), found);
            }
        }
    }
    let mut found = BTreeMap::new();
    visit(root, Path::new(""), &mut found);
    found
}

fn reject_without_changes(fixture: &Fixture) {
    let before = inventory(&fixture.container);
    rejected(ReturnedJournalCapture::inspect(fixture.path()));
    rejected(ReturnedJournalCapture::inspect(fixture.path()));
    assert_eq!(inventory(&fixture.container), before);
}

#[test]
fn real_snapshot_and_tail_are_read_without_core_or_new_entries() {
    let fixture = Fixture::new(false);
    let before = inventory(&fixture.container);
    let capture = ReturnedJournalCapture::inspect(fixture.path()).unwrap();
    assert_eq!(summary(capture.summary().unwrap()), (2, 0, 0, true));
    assert!(capture.recheck().unwrap());
    assert!(capture.recheck().unwrap());
    drop(capture);
    let again = ReturnedJournalCapture::inspect(fixture.path()).unwrap();
    assert_eq!(summary(again.summary().unwrap()), (2, 0, 0, true));
    drop(again);
    assert_eq!(inventory(&fixture.container), before);
}

#[test]
fn valid_empty_snapshot_without_tail_is_previewed_as_existing_data() {
    let fixture = Fixture::new(true);
    fs::remove_file(fixture.file("tail")).unwrap();
    let before = inventory(&fixture.container);
    let capture = ReturnedJournalCapture::inspect(fixture.path()).unwrap();
    assert_eq!(summary(capture.summary().unwrap()), (0, 0, 0, true));
    assert!(capture.recheck().unwrap());
    assert_eq!(inventory(&fixture.container), before);
}

#[test]
fn absent_empty_and_incomplete_roots_are_never_created_or_accepted() {
    let fixture = Fixture::new(false);
    let missing = fixture.container.join("absent/files/core");
    let before = inventory(&fixture.container);
    rejected(ReturnedJournalCapture::inspect(missing.to_str().unwrap().to_owned()));
    assert_eq!(inventory(&fixture.container), before);
    assert!(!fixture.container.join("absent").exists());

    fs::remove_file(fixture.file("snapshot")).unwrap();
    reject_without_changes(&fixture);
    fs::remove_file(fixture.file("tail")).unwrap();
    reject_without_changes(&fixture);
    fs::remove_dir(fixture.root.join("journal")).unwrap();
    reject_without_changes(&fixture);
}

#[test]
fn relative_empty_and_parent_traversal_paths_are_rejected() {
    let fixture = Fixture::new(false);
    let before = inventory(&fixture.container);
    for path in [String::new(), "files/core".into(), format!("{}/../core", fixture.path())] {
        rejected(ReturnedJournalCapture::inspect(path));
    }
    assert_eq!(inventory(&fixture.container), before);
}

#[test]
fn every_sql_device_lock_aside_or_unknown_root_entry_refuses_preview() {
    for name in [
        "library.sqlite",
        "library.sqlite-wal",
        "library.sqlite-shm",
        "device",
        ".lock",
        "journal.aside",
        "journal.tmp",
        "unknown",
    ] {
        let fixture = Fixture::new(false);
        fs::write(fixture.root.join(name), b"preserved evidence").unwrap();
        reject_without_changes(&fixture);
    }
    let fixture = Fixture::new(false);
    fs::create_dir(fixture.root.join("aside")).unwrap();
    reject_without_changes(&fixture);
}

#[test]
fn unexpected_journal_entries_and_non_file_known_names_are_rejected() {
    for name in ["snapshot.tmp", "tail.aside", ".lock", "unknown"] {
        let fixture = Fixture::new(false);
        fs::write(fixture.file(name), b"preserved evidence").unwrap();
        reject_without_changes(&fixture);
    }
    for name in ["snapshot", "tail", "nested"] {
        let fixture = Fixture::new(false);
        let path = fixture.file(name);
        if path.exists() {
            fs::remove_file(&path).unwrap();
        }
        fs::create_dir(path).unwrap();
        reject_without_changes(&fixture);
    }
}

#[cfg(unix)]
#[test]
fn symlinks_at_ancestors_root_journal_and_each_file_are_rejected() {
    use std::os::unix::fs::symlink;

    let fixture = Fixture::new(false);
    let alias = fixture.container.join("alias");
    symlink(fixture.container.join("files"), &alias).unwrap();
    let before = inventory(&fixture.container);
    rejected(ReturnedJournalCapture::inspect(alias.join("core").to_str().unwrap().to_owned()));
    assert_eq!(inventory(&fixture.container), before);

    for relative in ["", "journal", "journal/snapshot", "journal/tail"] {
        let fixture = Fixture::new(false);
        let path = if relative.is_empty() { fixture.root.clone() } else { fixture.root.join(relative) };
        let original = fixture.container.join("original");
        fs::rename(&path, &original).unwrap();
        symlink(&original, &path).unwrap();
        reject_without_changes(&fixture);
    }
}

#[cfg(unix)]
#[test]
fn hardlinked_snapshot_and_tail_are_not_owned_ordinary_sources() {
    for name in ["snapshot", "tail"] {
        let fixture = Fixture::new(false);
        fs::hard_link(fixture.file(name), fixture.container.join("second-name")).unwrap();
        reject_without_changes(&fixture);
    }
}

#[cfg(unix)]
#[test]
fn fifo_is_rejected_without_blocking() {
    use std::process::{Command, Stdio};
    use std::sync::mpsc;
    use std::time::Duration;

    const CHILD_ROOT: &str = "PLINTH_CAPTURE_FIFO_CHILD_ROOT";
    if let Some(root) = std::env::var_os(CHILD_ROOT) {
        rejected(ReturnedJournalCapture::inspect(root.into_string().unwrap()));
        return;
    }
    let fixture = Fixture::new(false);
    fs::remove_file(fixture.file("snapshot")).unwrap();
    assert!(Command::new("mkfifo").arg(fixture.file("snapshot")).status().unwrap().success());
    let before = inventory(&fixture.container);
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "returned_journal_capture_tests::fifo_is_rejected_without_blocking", "--nocapture"])
        .env(CHILD_ROOT, fixture.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let pid = child.id();
    let (sender, receiver) = mpsc::channel();
    let waiter = std::thread::spawn(move || sender.send(child.wait_with_output()).unwrap());
    let first = receiver.recv_timeout(Duration::from_secs(5));
    let timed_out = first.is_err();
    let output = if let Ok(output) = first {
        output.unwrap()
    } else {
        assert!(Command::new("kill").args(["-KILL", &pid.to_string()]).status().unwrap().success());
        receiver.recv_timeout(Duration::from_secs(5)).unwrap().unwrap()
    };
    waiter.join().unwrap();
    assert!(!timed_out, "capture hung while inspecting a FIFO");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(inventory(&fixture.container), before);
}

#[cfg(unix)]
struct Permissions {
    path: PathBuf,
    original: fs::Permissions,
}

#[cfg(unix)]
impl Permissions {
    fn set(path: PathBuf, mode: u32) -> Self {
        use std::os::unix::fs::PermissionsExt;
        let original = fs::metadata(&path).unwrap().permissions();
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
        Self { path, original }
    }
}

#[cfg(unix)]
impl Drop for Permissions {
    fn drop(&mut self) {
        fs::set_permissions(&self.path, self.original.clone()).unwrap();
    }
}

#[cfg(unix)]
#[test]
fn readonly_sources_need_no_lock_or_scratch_directory() {
    let fixture = Fixture::new(false);
    let _snapshot = Permissions::set(fixture.file("snapshot"), 0o400);
    let _tail = Permissions::set(fixture.file("tail"), 0o400);
    let _journal = Permissions::set(fixture.root.join("journal"), 0o500);
    let _root = Permissions::set(fixture.root.clone(), 0o500);
    let before = inventory(&fixture.container);
    let capture = ReturnedJournalCapture::inspect(fixture.path()).unwrap();
    assert_eq!(summary(capture.summary().unwrap()), (2, 0, 0, true));
    assert!(capture.recheck().unwrap());
    assert_eq!(inventory(&fixture.container), before);
}

#[cfg(unix)]
#[test]
fn unreadable_directory_or_file_is_an_error_not_an_incomplete_success() {
    for relative in ["journal", "journal/snapshot", "journal/tail"] {
        let fixture = Fixture::new(false);
        let before = inventory(&fixture.container);
        let blocked = fixture.root.join(relative);
        let permissions = Permissions::set(blocked.clone(), 0);
        let access = if blocked.is_dir() { fs::read_dir(&blocked).map(|_| ()) } else { fs::read(&blocked).map(|_| ()) };
        assert_eq!(access.unwrap_err().kind(), std::io::ErrorKind::PermissionDenied, "run without root privileges");
        rejected(ReturnedJournalCapture::inspect(fixture.path()));
        drop(permissions);
        assert_eq!(inventory(&fixture.container), before);
    }
}

#[test]
fn file_and_total_size_limits_refuse_sparse_inputs_before_journal_parsing() {
    const LIMIT: u64 = 256 * 1024 * 1024;
    for (snapshot, tail) in [(LIMIT + 1, 0), (LIMIT / 2 + 1, LIMIT / 2)] {
        let fixture = Fixture::new(false);
        fs::OpenOptions::new().write(true).open(fixture.file("snapshot")).unwrap().set_len(snapshot).unwrap();
        fs::OpenOptions::new().write(true).open(fixture.file("tail")).unwrap().set_len(tail).unwrap();
        let error = ReturnedJournalCapture::inspect(fixture.path()).err().expect("oversized capture must fail");
        assert!(matches!(error, CoreError::Storage { ref message } if !message.trim().is_empty()), "{error:?}");
        assert_eq!(fs::metadata(fixture.file("snapshot")).unwrap().len(), snapshot);
        assert_eq!(fs::metadata(fixture.file("tail")).unwrap().len(), tail);
        assert_eq!(fs::read_dir(&fixture.root).unwrap().count(), 1);
        assert_eq!(fs::read_dir(fixture.root.join("journal")).unwrap().count(), 2);
    }
}

#[test]
fn malformed_files_are_not_repaired_or_converted_to_zero_summary() {
    let fixture = Fixture::new(false);
    fs::write(fixture.file("snapshot"), b"not PLNJ").unwrap();
    reject_without_changes(&fixture);
}

#[test]
fn recheck_rereads_bytes_and_membership_without_replacing_the_offer() {
    let fixture = Fixture::new(false);
    let other = Fixture::new(false);
    let capture = ReturnedJournalCapture::inspect(fixture.path()).unwrap();
    let original_summary = summary(capture.summary().unwrap());
    let original: Vec<_> = ["snapshot", "tail"]
        .into_iter()
        .map(|name| (name, fs::read(fixture.file(name)).unwrap(), fs::metadata(fixture.file(name)).unwrap()))
        .collect();
    assert_ne!(original[0].1, fs::read(other.file("snapshot")).unwrap());
    for (name, bytes, metadata) in &original {
        let changed = fs::read(other.file(name)).unwrap();
        assert_eq!(changed.len(), bytes.len(), "fixture preserves lengths while changing valid bytes");
        fs::write(fixture.file(name), changed).unwrap();
        fs::File::open(fixture.file(name))
            .unwrap()
            .set_times(fs::FileTimes::new().set_modified(metadata.modified().unwrap()))
            .unwrap();
    }
    assert!(!capture.recheck().unwrap(), "same summary, length and mtime are not byte equality");
    assert_eq!(summary(capture.summary().unwrap()), original_summary);
    for (name, bytes, _) in &original {
        fs::write(fixture.file(name), bytes).unwrap();
    }
    assert!(capture.recheck().unwrap(), "false did not replace the original capture");

    fs::remove_file(fixture.file("tail")).unwrap();
    assert!(!capture.recheck().unwrap(), "snapshot-only is valid but a different named capture");
    fs::write(fixture.file("tail"), &original[1].1).unwrap();
    fs::write(fixture.root.join(".lock"), b"new evidence").unwrap();
    let before = inventory(&fixture.container);
    rejected(capture.recheck());
    assert_eq!(inventory(&fixture.container), before);
    fs::remove_file(fixture.root.join(".lock")).unwrap();
    assert!(capture.recheck().unwrap(), "error did not replace the original capture");
    assert_eq!(summary(capture.summary().unwrap()), original_summary);
}

#[test]
fn recheck_of_disappeared_source_refuses_without_recreating_it() {
    let fixture = Fixture::new(false);
    let capture = ReturnedJournalCapture::inspect(fixture.path()).unwrap();
    fs::remove_dir_all(&fixture.root).unwrap();
    let before = inventory(&fixture.container);
    rejected(capture.recheck());
    rejected(capture.recheck());
    assert!(!fixture.root.exists());
    assert_eq!(summary(capture.summary().unwrap()), (2, 0, 0, true));
    assert_eq!(inventory(&fixture.container), before);
}
