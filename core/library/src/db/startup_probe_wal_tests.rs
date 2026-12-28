//! Дополнение I2: полный повреждённый текущий кадр нельзя скрыть откатом SQLite.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use plinth_types::DeviceId;
use rusqlite::{Connection, OpenFlags};

use super::JournalMark;
use super::startup_probe::{
    ProbeError, ProjectionTable as T, ProjectionValue as V, SqliteFiles, StartupProjection, probe_sqlite,
};

struct Dir(PathBuf);

impl Dir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("plinth-startup-wal-{}", DeviceId::new()));
        fs::create_dir(&path).unwrap();
        Self(path)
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

fn expected(liked: bool) -> StartupProjection {
    StartupProjection {
        tables: BTreeMap::from([
            (
                T::TrackUser,
                if liked {
                    vec![vec![V::Blob(vec![9; 16]), V::Integer(1), V::Null, V::Integer(0), V::Null]]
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

fn be32(bytes: &[u8]) -> usize {
    usize::try_from(u32::from_be_bytes(bytes.try_into().unwrap())).unwrap()
}

fn liked(path: &Path) -> bool {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    conn.query_row("SELECT liked FROM track_user WHERE track=x'09090909090909090909090909090909'", [], |r| r.get(0))
        .unwrap()
}

fn set_like(conn: &Connection, value: bool) {
    assert_eq!(
        conn.execute(
            "UPDATE track_user SET liked=?1 WHERE track=x'09090909090909090909090909090909'",
            [i64::from(value)]
        )
        .unwrap(),
        1
    );
}

struct Fixture {
    root: Dir,
    source: PathBuf,
    files: SqliteFiles,
    before: BTreeMap<PathBuf, Option<Vec<u8>>>,
}

impl Fixture {
    fn current_wal(final_like: bool, shm: bool, spill: bool) -> Self {
        let root = Dir::new();
        let build = root.0.join("preparation.db");
        fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/db/v4.db"), &build).unwrap();
        let conn = Connection::open(&build).unwrap();
        conn.execute_batch(
            "DELETE FROM playlist_entry; DELETE FROM playlist; DELETE FROM track_user;
            DELETE FROM play_event; DELETE FROM merge_decision; DELETE FROM subscription;
            DELETE FROM block_entry; DELETE FROM setting;
            INSERT OR REPLACE INTO meta(key,value) VALUES ('journal_id',73),('journal_seq',3);
            INSERT INTO track_user VALUES (x'09090909090909090909090909090909',0,NULL,0,NULL);",
        )
        .unwrap();
        set_like(&conn, !final_like);
        conn.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;
            PRAGMA wal_autocheckpoint=0; PRAGMA wal_checkpoint(TRUNCATE);",
        )
        .unwrap();
        set_like(&conn, final_like);
        let wal_path = root.0.join("preparation.db-wal");
        let wal = fs::read(&wal_path).unwrap();
        let stride = 24 + be32(&wal[8..12]);
        assert_eq!(wal.len(), 32 + stride, "один полный первый подтверждённый кадр текущего WAL");
        assert_ne!(be32(&wal[32..36]), 0, "page number сохранён");
        assert_ne!(be32(&wal[36..40]), 0, "первый кадр подтверждает транзакцию");
        assert_eq!(&wal[40..48], &wal[16..24], "первый кадр имеет текущий salt, не остаток RESTART");
        let database = fs::read(&build).unwrap();
        let proof = root.0.join("main-only-proof.db");
        fs::write(&proof, &database).unwrap();
        assert_eq!(liked(&proof), !final_like, "основной файл содержит прежнее значение");
        let healthy = root.0.join("healthy-wal-proof.db");
        fs::write(&healthy, &database).unwrap();
        fs::write(root.0.join("healthy-wal-proof.db-wal"), &wal).unwrap();
        assert_eq!(liked(&healthy), final_like, "здоровый WAL действительно содержит новое подтверждённое значение");
        if spill {
            conn.execute_batch("PRAGMA cache_size=1; PRAGMA cache_spill=1; BEGIN IMMEDIATE;").unwrap();
            set_like(&conn, !final_like);
            conn.execute("INSERT INTO setting VALUES ('local_uncommitted', hex(zeroblob(131072)))", []).unwrap();
            let spilled = fs::read(&wal_path).unwrap();
            assert!(spilled.len() > wal.len(), "незавершённые кадры действительно сброшены на диск");
            assert_eq!(&spilled[..wal.len()], &wal);
            assert_eq!((spilled.len() - wal.len()) % stride, 0);
            for frame in spilled[wal.len()..].chunks_exact(stride) {
                assert_eq!(be32(&frame[4..8]), 0, "spill не содержит commit marker");
                assert_eq!(&frame[8..16], &wal[16..24]);
            }
        }
        let files = SqliteFiles {
            database: fs::read(&build).unwrap(),
            wal: Some(fs::read(&wal_path).unwrap()),
            shm: shm.then(|| fs::read(root.0.join("preparation.db-shm")).unwrap()),
        };
        assert_eq!(files.shm.is_some(), shm);
        let source = root.0.join("source");
        fs::create_dir(&source).unwrap();
        fs::create_dir(source.join("sentinel-directory")).unwrap();
        fs::write(source.join("library.db"), &files.database).unwrap();
        fs::write(source.join("library.db-wal"), files.wal.as_ref().unwrap()).unwrap();
        if let Some(bytes) = &files.shm {
            fs::write(source.join("library.db-shm"), bytes).unwrap();
        }
        let before = inventory(&source);
        // Закрытие/rollback меняют только подготовительный экземпляр после захвата.
        drop(conn);
        Self { root, source, files, before }
    }

    fn corrupt_one_byte(&mut self, offset: usize) {
        assert!(self.files.shm.is_none());
        let wal = self.files.wal.as_mut().unwrap();
        let healthy = wal.clone();
        wal[offset] ^= 1;
        assert_eq!(wal.len(), healthy.len());
        assert_eq!(&wal[..offset], &healthy[..offset]);
        assert_eq!(&wal[offset + 1..], &healthy[offset + 1..]);
        assert_eq!(wal[offset] ^ healthy[offset], 1);
        // До checksum/payload неизменны WAL header, page number, commit marker, salt.
        assert_eq!(&wal[..48], &healthy[..48]);
        fs::write(self.source.join("library.db-wal"), wal).unwrap();
        self.before = inventory(&self.source);
    }

    fn accepts(&self, final_like: bool) {
        let bytes = (self.files.database.clone(), self.files.wal.clone(), self.files.shm.clone());
        let mut outcomes = Vec::new();
        for attempt in 0..2 {
            outcomes.push(probe_sqlite(&self.files, &self.root.0.join(format!("accepted-{attempt}"))));
            self.unchanged(&bytes);
        }
        for outcome in outcomes {
            let probe = match outcome {
                Ok(probe) => probe,
                Err(_) => panic!("здоровое подтверждённое состояние WAL должно быть принято"),
            };
            assert_eq!(probe.schema_version, 4);
            assert_eq!(probe.mark, Some(JournalMark { journal: 73, seq: 3 }));
            assert_eq!(probe.projection, expected(final_like));
        }
    }

    fn rejects_malformed(&self) {
        let bytes = (self.files.database.clone(), self.files.wal.clone(), self.files.shm.clone());
        let mut outcomes = Vec::new();
        for attempt in 0..2 {
            outcomes.push(probe_sqlite(&self.files, &self.root.0.join(format!("rejected-{attempt}"))));
            self.unchanged(&bytes);
        }
        for outcome in outcomes {
            assert!(
                matches!(outcome, Err(ProbeError::Malformed)),
                "полный повреждённый текущий кадр требует точного Malformed"
            );
        }
    }

    fn unchanged(&self, before: &(Vec<u8>, Option<Vec<u8>>, Option<Vec<u8>>)) {
        assert_eq!(inventory(&self.source), self.before);
        assert_eq!((&self.files.database, &self.files.wal, &self.files.shm), (&before.0, &before.1, &before.2));
    }
}

#[test]
fn a_healthy_first_committed_current_wal_frame_changes_both_like_directions_without_shm() {
    for final_like in [false, true] {
        Fixture::current_wal(final_like, false, false).accepts(final_like);
    }
}

#[test]
fn a_bad_checksum_in_a_full_first_committed_current_frame_is_malformed() {
    for final_like in [false, true] {
        let mut f = Fixture::current_wal(final_like, false, false);
        f.corrupt_one_byte(32 + 16);
        f.rejects_malformed();
    }
}

#[test]
fn a_bad_payload_in_a_full_first_committed_current_frame_is_malformed() {
    for final_like in [false, true] {
        let mut f = Fixture::current_wal(final_like, false, false);
        f.corrupt_one_byte(32 + 24 + 100);
        f.rejects_malformed();
    }
}

#[test]
fn an_uncommitted_spill_with_shm_keeps_the_latest_committed_like_in_both_directions() {
    for final_like in [false, true] {
        Fixture::current_wal(final_like, true, true).accepts(final_like);
    }
}

#[test]
fn a_changed_first_salt_in_the_first_committed_current_frame_is_malformed() {
    let mut outcomes = Vec::new();
    for final_like in [false, true] {
        let mut f = Fixture::current_wal(final_like, false, false);
        let verify_chain = |bytes: &[u8]| {
            let little = match be32(&bytes[..4]) {
                0x377f0682 => true,
                0x377f0683 => false,
                magic => panic!("unexpected SQLite WAL magic {magic:x}"),
            };
            let stride = 24 + be32(&bytes[8..12]);
            assert_eq!((bytes.len() - 32) % stride, 0);
            let mut sum = [0_u32; 2];
            let mut feed = |part: &[u8]| {
                assert_eq!(part.len() % 8, 0);
                for pair in part.as_chunks::<8>().0 {
                    let word = |b: &[u8]| {
                        if little {
                            u32::from_le_bytes(b.try_into().unwrap())
                        } else {
                            u32::from_be_bytes(b.try_into().unwrap())
                        }
                    };
                    sum[0] = sum[0].wrapping_add(word(&pair[..4])).wrapping_add(sum[1]);
                    sum[1] = sum[1].wrapping_add(word(&pair[4..])).wrapping_add(sum[0]);
                }
                sum
            };
            let header_sum = feed(&bytes[..24]);
            assert_eq!(header_sum, [be32(&bytes[24..28]) as u32, be32(&bytes[28..32]) as u32]);
            for frame in bytes[32..].chunks_exact(stride) {
                assert_ne!(be32(&frame[..4]), 0, "every page number is preserved");
                assert_ne!(be32(&frame[4..8]), 0, "every fixture frame is committed");
                feed(&frame[..8]);
                let frame_sum = feed(&frame[24..]);
                assert_eq!(frame_sum, [be32(&frame[16..20]) as u32, be32(&frame[20..24]) as u32]);
            }
        };
        let healthy = f.files.wal.as_ref().unwrap().clone();
        verify_chain(&healthy);
        assert!(f.files.shm.is_none());
        let offset = 40;
        let wal = f.files.wal.as_mut().unwrap();
        wal[offset] ^= 1;
        assert_eq!(wal.len(), healthy.len());
        assert_eq!(&wal[..offset], &healthy[..offset]);
        assert_eq!(&wal[offset + 1..], &healthy[offset + 1..]);
        assert_eq!(wal[offset] ^ healthy[offset], 1);
        assert_eq!(&wal[..32], &healthy[..32], "the entire WAL header is unchanged");
        verify_chain(wal);
        fs::write(f.source.join("library.db-wal"), wal).unwrap();
        f.before = inventory(&f.source);
        let bytes = (f.files.database.clone(), f.files.wal.clone(), f.files.shm.clone());
        for attempt in 0..2 {
            let outcome = probe_sqlite(&f.files, &f.root.0.join(format!("bad-salt-{attempt}")));
            f.unchanged(&bytes);
            eprintln!(
                "liked={final_like}, attempt={attempt}, returned_ok={}, exact_malformed={}, old_projection={}",
                outcome.is_ok(),
                matches!(&outcome, Err(ProbeError::Malformed)),
                matches!(&outcome, Ok(probe) if probe.projection == expected(!final_like))
            );
            outcomes.push((final_like, attempt, outcome));
        }
    }
    for (final_like, attempt, outcome) in outcomes {
        assert!(
            matches!(outcome, Err(ProbeError::Malformed)),
            "salt-only corruption requires exact Malformed: liked={final_like}, attempt={attempt}"
        );
    }
}

#[test]
fn a_changed_second_salt_in_the_first_committed_current_frame_is_malformed() {
    let mut outcomes = Vec::new();
    for final_like in [false, true] {
        let mut f = Fixture::current_wal(final_like, false, false);
        let verify_chain = |bytes: &[u8]| {
            let little = match be32(&bytes[..4]) {
                0x377f0682 => true,
                0x377f0683 => false,
                magic => panic!("unexpected SQLite WAL magic {magic:x}"),
            };
            let stride = 24 + be32(&bytes[8..12]);
            assert_eq!((bytes.len() - 32) % stride, 0);
            let mut sum = [0_u32; 2];
            let mut feed = |part: &[u8]| {
                assert_eq!(part.len() % 8, 0);
                for pair in part.as_chunks::<8>().0 {
                    let word = |b: &[u8]| {
                        if little {
                            u32::from_le_bytes(b.try_into().unwrap())
                        } else {
                            u32::from_be_bytes(b.try_into().unwrap())
                        }
                    };
                    sum[0] = sum[0].wrapping_add(word(&pair[..4])).wrapping_add(sum[1]);
                    sum[1] = sum[1].wrapping_add(word(&pair[4..])).wrapping_add(sum[0]);
                }
                sum
            };
            let header_sum = feed(&bytes[..24]);
            assert_eq!(header_sum, [be32(&bytes[24..28]) as u32, be32(&bytes[28..32]) as u32]);
            for frame in bytes[32..].chunks_exact(stride) {
                assert_ne!(be32(&frame[..4]), 0, "every page number is preserved");
                assert_ne!(be32(&frame[4..8]), 0, "every fixture frame is committed");
                feed(&frame[..8]);
                let frame_sum = feed(&frame[24..]);
                assert_eq!(frame_sum, [be32(&frame[16..20]) as u32, be32(&frame[20..24]) as u32]);
            }
        };
        let healthy = f.files.wal.as_ref().unwrap().clone();
        verify_chain(&healthy);
        assert!(f.files.shm.is_none());
        let offset = 40 + 4;
        let wal = f.files.wal.as_mut().unwrap();
        wal[offset] ^= 1;
        assert_eq!(wal.len(), healthy.len());
        assert_eq!(&wal[..offset], &healthy[..offset]);
        assert_eq!(&wal[offset + 1..], &healthy[offset + 1..]);
        assert_eq!(wal[offset] ^ healthy[offset], 1);
        assert_eq!(&wal[..32], &healthy[..32], "the entire WAL header is unchanged");
        verify_chain(wal);
        fs::write(f.source.join("library.db-wal"), wal).unwrap();
        f.before = inventory(&f.source);
        let bytes = (f.files.database.clone(), f.files.wal.clone(), f.files.shm.clone());
        for attempt in 0..2 {
            let outcome = probe_sqlite(&f.files, &f.root.0.join(format!("bad-salt-{attempt}")));
            f.unchanged(&bytes);
            eprintln!(
                "liked={final_like}, attempt={attempt}, returned_ok={}, exact_malformed={}, old_projection={}",
                outcome.is_ok(),
                matches!(&outcome, Err(ProbeError::Malformed)),
                matches!(&outcome, Ok(probe) if probe.projection == expected(!final_like))
            );
            outcomes.push((final_like, attempt, outcome));
        }
    }
    for (final_like, attempt, outcome) in outcomes {
        assert!(
            matches!(outcome, Err(ProbeError::Malformed)),
            "salt-only corruption requires exact Malformed: liked={final_like}, attempt={attempt}"
        );
    }
}

#[test]
fn a_changed_first_salt_in_a_committed_frame_after_a_valid_current_prefix_is_malformed() {
    let mut outcomes = Vec::new();
    for final_like in [false, true] {
        let mut f = Fixture::current_wal(final_like, false, false);
        let build = f.root.0.join("extended-current.db");
        fs::write(&build, &f.files.database).unwrap();
        fs::write(f.root.0.join("extended-current.db-wal"), f.files.wal.as_ref().unwrap()).unwrap();
        let conn = Connection::open(&build).unwrap();
        conn.execute_batch("PRAGMA wal_autocheckpoint=0; PRAGMA synchronous=FULL;").unwrap();
        set_like(&conn, !final_like);
        set_like(&conn, final_like);
        let extended = fs::read(f.root.0.join("extended-current.db-wal")).unwrap();
        assert_eq!(&extended[..f.files.wal.as_ref().unwrap().len()], f.files.wal.as_ref().unwrap());
        let stride = 24 + be32(&extended[8..12]);
        assert_eq!(extended.len(), 32 + 3 * stride, "two committed frames precede the damaged third frame");
        assert_eq!(fs::read(&build).unwrap(), f.files.database, "the main file remains the old state");
        let healthy = f.root.0.join("extended-healthy-proof.db");
        fs::write(&healthy, &f.files.database).unwrap();
        fs::write(f.root.0.join("extended-healthy-proof.db-wal"), &extended).unwrap();
        assert_eq!(liked(&healthy), final_like);
        let prefix = f.root.0.join("prefix-only-proof.db");
        fs::write(&prefix, &f.files.database).unwrap();
        fs::write(f.root.0.join("prefix-only-proof.db-wal"), &extended[..32 + 2 * stride]).unwrap();
        assert_eq!(liked(&prefix), !final_like, "the intact committed prefix has the opposite value");
        for frame in extended[32..].chunks_exact(stride) {
            assert_eq!(&frame[8..16], &extended[16..24], "all frames belong to the current generation");
        }
        f.files.wal = Some(extended);
        drop(conn);
        let verify_chain = |bytes: &[u8]| {
            let little = match be32(&bytes[..4]) {
                0x377f0682 => true,
                0x377f0683 => false,
                magic => panic!("unexpected SQLite WAL magic {magic:x}"),
            };
            let stride = 24 + be32(&bytes[8..12]);
            assert_eq!((bytes.len() - 32) % stride, 0);
            let mut sum = [0_u32; 2];
            let mut feed = |part: &[u8]| {
                assert_eq!(part.len() % 8, 0);
                for pair in part.as_chunks::<8>().0 {
                    let word = |b: &[u8]| {
                        if little {
                            u32::from_le_bytes(b.try_into().unwrap())
                        } else {
                            u32::from_be_bytes(b.try_into().unwrap())
                        }
                    };
                    sum[0] = sum[0].wrapping_add(word(&pair[..4])).wrapping_add(sum[1]);
                    sum[1] = sum[1].wrapping_add(word(&pair[4..])).wrapping_add(sum[0]);
                }
                sum
            };
            let header_sum = feed(&bytes[..24]);
            assert_eq!(header_sum, [be32(&bytes[24..28]) as u32, be32(&bytes[28..32]) as u32]);
            for frame in bytes[32..].chunks_exact(stride) {
                assert_ne!(be32(&frame[..4]), 0, "every page number is preserved");
                assert_ne!(be32(&frame[4..8]), 0, "every fixture frame is committed");
                feed(&frame[..8]);
                let frame_sum = feed(&frame[24..]);
                assert_eq!(frame_sum, [be32(&frame[16..20]) as u32, be32(&frame[20..24]) as u32]);
            }
        };
        let healthy = f.files.wal.as_ref().unwrap().clone();
        verify_chain(&healthy);
        assert!(f.files.shm.is_none());
        let offset = 32 + 2 * (24 + be32(&healthy[8..12])) + 8;
        let wal = f.files.wal.as_mut().unwrap();
        wal[offset] ^= 1;
        assert_eq!(wal.len(), healthy.len());
        assert_eq!(&wal[..offset], &healthy[..offset]);
        assert_eq!(&wal[offset + 1..], &healthy[offset + 1..]);
        assert_eq!(wal[offset] ^ healthy[offset], 1);
        assert_eq!(&wal[..32], &healthy[..32], "the entire WAL header is unchanged");
        verify_chain(wal);
        fs::write(f.source.join("library.db-wal"), wal).unwrap();
        f.before = inventory(&f.source);
        let bytes = (f.files.database.clone(), f.files.wal.clone(), f.files.shm.clone());
        for attempt in 0..2 {
            let outcome = probe_sqlite(&f.files, &f.root.0.join(format!("bad-salt-{attempt}")));
            f.unchanged(&bytes);
            eprintln!(
                "liked={final_like}, attempt={attempt}, returned_ok={}, exact_malformed={}, old_projection={}",
                outcome.is_ok(),
                matches!(&outcome, Err(ProbeError::Malformed)),
                matches!(&outcome, Ok(probe) if probe.projection == expected(!final_like))
            );
            outcomes.push((final_like, attempt, outcome));
        }
    }
    for (final_like, attempt, outcome) in outcomes {
        assert!(
            matches!(outcome, Err(ProbeError::Malformed)),
            "salt-only corruption requires exact Malformed: liked={final_like}, attempt={attempt}"
        );
    }
}

#[test]
fn a_changed_second_salt_in_a_committed_frame_after_a_valid_current_prefix_is_malformed() {
    let mut outcomes = Vec::new();
    for final_like in [false, true] {
        let mut f = Fixture::current_wal(final_like, false, false);
        let build = f.root.0.join("extended-current.db");
        fs::write(&build, &f.files.database).unwrap();
        fs::write(f.root.0.join("extended-current.db-wal"), f.files.wal.as_ref().unwrap()).unwrap();
        let conn = Connection::open(&build).unwrap();
        conn.execute_batch("PRAGMA wal_autocheckpoint=0; PRAGMA synchronous=FULL;").unwrap();
        set_like(&conn, !final_like);
        set_like(&conn, final_like);
        let extended = fs::read(f.root.0.join("extended-current.db-wal")).unwrap();
        assert_eq!(&extended[..f.files.wal.as_ref().unwrap().len()], f.files.wal.as_ref().unwrap());
        let stride = 24 + be32(&extended[8..12]);
        assert_eq!(extended.len(), 32 + 3 * stride, "two committed frames precede the damaged third frame");
        assert_eq!(fs::read(&build).unwrap(), f.files.database, "the main file remains the old state");
        let healthy = f.root.0.join("extended-healthy-proof.db");
        fs::write(&healthy, &f.files.database).unwrap();
        fs::write(f.root.0.join("extended-healthy-proof.db-wal"), &extended).unwrap();
        assert_eq!(liked(&healthy), final_like);
        let prefix = f.root.0.join("prefix-only-proof.db");
        fs::write(&prefix, &f.files.database).unwrap();
        fs::write(f.root.0.join("prefix-only-proof.db-wal"), &extended[..32 + 2 * stride]).unwrap();
        assert_eq!(liked(&prefix), !final_like, "the intact committed prefix has the opposite value");
        for frame in extended[32..].chunks_exact(stride) {
            assert_eq!(&frame[8..16], &extended[16..24], "all frames belong to the current generation");
        }
        f.files.wal = Some(extended);
        drop(conn);
        let verify_chain = |bytes: &[u8]| {
            let little = match be32(&bytes[..4]) {
                0x377f0682 => true,
                0x377f0683 => false,
                magic => panic!("unexpected SQLite WAL magic {magic:x}"),
            };
            let stride = 24 + be32(&bytes[8..12]);
            assert_eq!((bytes.len() - 32) % stride, 0);
            let mut sum = [0_u32; 2];
            let mut feed = |part: &[u8]| {
                assert_eq!(part.len() % 8, 0);
                for pair in part.as_chunks::<8>().0 {
                    let word = |b: &[u8]| {
                        if little {
                            u32::from_le_bytes(b.try_into().unwrap())
                        } else {
                            u32::from_be_bytes(b.try_into().unwrap())
                        }
                    };
                    sum[0] = sum[0].wrapping_add(word(&pair[..4])).wrapping_add(sum[1]);
                    sum[1] = sum[1].wrapping_add(word(&pair[4..])).wrapping_add(sum[0]);
                }
                sum
            };
            let header_sum = feed(&bytes[..24]);
            assert_eq!(header_sum, [be32(&bytes[24..28]) as u32, be32(&bytes[28..32]) as u32]);
            for frame in bytes[32..].chunks_exact(stride) {
                assert_ne!(be32(&frame[..4]), 0, "every page number is preserved");
                assert_ne!(be32(&frame[4..8]), 0, "every fixture frame is committed");
                feed(&frame[..8]);
                let frame_sum = feed(&frame[24..]);
                assert_eq!(frame_sum, [be32(&frame[16..20]) as u32, be32(&frame[20..24]) as u32]);
            }
        };
        let healthy = f.files.wal.as_ref().unwrap().clone();
        verify_chain(&healthy);
        assert!(f.files.shm.is_none());
        let offset = 32 + 2 * (24 + be32(&healthy[8..12])) + 8 + 4;
        let wal = f.files.wal.as_mut().unwrap();
        wal[offset] ^= 1;
        assert_eq!(wal.len(), healthy.len());
        assert_eq!(&wal[..offset], &healthy[..offset]);
        assert_eq!(&wal[offset + 1..], &healthy[offset + 1..]);
        assert_eq!(wal[offset] ^ healthy[offset], 1);
        assert_eq!(&wal[..32], &healthy[..32], "the entire WAL header is unchanged");
        verify_chain(wal);
        fs::write(f.source.join("library.db-wal"), wal).unwrap();
        f.before = inventory(&f.source);
        let bytes = (f.files.database.clone(), f.files.wal.clone(), f.files.shm.clone());
        for attempt in 0..2 {
            let outcome = probe_sqlite(&f.files, &f.root.0.join(format!("bad-salt-{attempt}")));
            f.unchanged(&bytes);
            eprintln!(
                "liked={final_like}, attempt={attempt}, returned_ok={}, exact_malformed={}, old_projection={}",
                outcome.is_ok(),
                matches!(&outcome, Err(ProbeError::Malformed)),
                matches!(&outcome, Ok(probe) if probe.projection == expected(!final_like))
            );
            outcomes.push((final_like, attempt, outcome));
        }
    }
    for (final_like, attempt, outcome) in outcomes {
        assert!(
            matches!(outcome, Err(ProbeError::Malformed)),
            "salt-only corruption requires exact Malformed: liked={final_like}, attempt={attempt}"
        );
    }
}
