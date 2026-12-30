//! Genuine completed schemas remain compatible; a lower header cannot hide later migrations.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use plinth_types::DeviceId;

use super::startup_probe::{ProbeError, SqliteFiles, probe_sqlite};

struct Dir(PathBuf);

impl Dir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("plinth-startup-probe-version-{}", DeviceId::new()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn inventory(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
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
    visit(root, root, &mut out);
    out
}

fn genuine_schema(version: u32) -> &'static [u8] {
    // These completed checked-in schema pairs include journal marks; no fixture is rebuilt here.
    match version {
        1 => include_bytes!("../../../ffi/tests/fixtures/startup_schema_pairs/v1-healthy/library.db"),
        2 => include_bytes!("../../../ffi/tests/fixtures/startup_schema_pairs/v2-healthy/library.db"),
        3 => include_bytes!("../../../ffi/tests/fixtures/startup_schema_pairs/v3-healthy/library.db"),
        4 => include_bytes!("../../../ffi/tests/fixtures/startup_schema_pairs/v4-healthy/library.db"),
        _ => panic!("unsupported fixture version"),
    }
}

fn check_twice(actual: u32, declared: u32, expected: Result<u32, ProbeError>) {
    let original = genuine_schema(actual);
    assert_eq!(&original[60..64], &actual.to_be_bytes());
    let mut database = original.to_vec();
    // This is the entire fault: no SQL, migration, schema reconstruction, or row changes.
    database[60..64].copy_from_slice(&declared.to_be_bytes());
    assert_eq!(&database[..60], &original[..60]);
    assert_eq!(&database[64..], &original[64..]);
    assert_eq!(&database[60..64], &declared.to_be_bytes());
    if actual == declared {
        assert_eq!(database, original);
    }

    let root = Dir::new();
    let source = root.0.join("source");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("library.db"), &database).unwrap();
    let files = SqliteFiles { database: fs::read(source.join("library.db")).unwrap(), wal: None, shm: None };
    let before = inventory(&root.0);
    let captured = (files.database.clone(), files.wal.clone(), files.shm.clone());
    let scratch = root.0.join("scratch");
    let mut outcomes = Vec::new();
    for attempt in 1..=2 {
        assert!(!scratch.exists(), "scratch must be absent before attempt {attempt}");
        outcomes.push(probe_sqlite(&files, &scratch).map(|probe| probe.schema_version));
        assert!(!scratch.exists(), "scratch must be cleaned after attempt {attempt}");
        assert_eq!(inventory(&root.0), before, "all original names and bytes after attempt {attempt}");
        assert_eq!(files.database, captured.0, "captured DB after attempt {attempt}");
        assert_eq!(files.wal, captured.1, "captured WAL after attempt {attempt}");
        assert_eq!(files.shm, captured.2, "captured SHM after attempt {attempt}");
    }
    // Assert classification only after both probes and preservation checks have executed.
    assert_eq!(outcomes, [expected; 2], "actual schema {actual}, declared schema {declared}, both attempts");
}

#[test]
fn genuine_schema_1_is_accepted_twice() {
    check_twice(1, 1, Ok(1));
}

#[test]
fn genuine_schema_2_is_accepted_twice() {
    check_twice(2, 2, Ok(2));
}

#[test]
fn genuine_schema_3_is_accepted_twice() {
    check_twice(3, 3, Ok(3));
}

#[test]
fn genuine_schema_4_is_accepted_twice() {
    check_twice(4, 4, Ok(4));
}

#[test]
fn schema_2_declared_1_is_malformed_twice() {
    check_twice(2, 1, Err(ProbeError::Malformed));
}

#[test]
fn schema_3_declared_1_is_malformed_twice() {
    check_twice(3, 1, Err(ProbeError::Malformed));
}

#[test]
fn schema_3_declared_2_is_malformed_twice() {
    check_twice(3, 2, Err(ProbeError::Malformed));
}

#[test]
fn schema_4_declared_1_is_malformed_twice() {
    check_twice(4, 1, Err(ProbeError::Malformed));
}

#[test]
fn schema_4_declared_2_is_malformed_twice() {
    check_twice(4, 2, Err(ProbeError::Malformed));
}

#[test]
fn schema_4_declared_3_is_malformed_twice() {
    check_twice(4, 3, Err(ProbeError::Malformed));
}
