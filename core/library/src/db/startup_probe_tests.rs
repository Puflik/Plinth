//! Изолированная проба только захваченных байтов; источники SQLite не открывает.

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
        let path = std::env::temp_dir().join(format!("plinth-startup-probe-{}", DeviceId::new()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// Инвентаризируются и каталоги: новые sidecar/backup также меняют результат.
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

fn blob(n: u8) -> V {
    V::Blob(vec![n; 16])
}
fn text(value: &str) -> V {
    V::Text(value.into())
}

fn expected(liked_y: bool) -> StartupProjection {
    // Независимые литералы: не Database::open, не migration/rebuild/comparer.
    StartupProjection {
        tables: BTreeMap::from([
            (
                T::TrackUser,
                vec![
                    vec![blob(1), V::Integer(1), V::Null, V::Integer(1), V::Integer(200)],
                    vec![blob(2), V::Integer(i64::from(liked_y)), V::Integer(4), V::Integer(0), V::Null],
                ],
            ),
            (T::Playlist, vec![vec![blob(10), text("Evening"), text("manual"), V::Integer(100)]]),
            (
                T::PlaylistEntry,
                vec![
                    vec![blob(11), blob(10), blob(1), text("80"), V::Integer(110)],
                    vec![blob(12), blob(10), blob(2), text("8180"), V::Integer(120)],
                ],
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
                vec![
                    vec![
                        blob(30),
                        blob(1),
                        blob(2),
                        text("split"),
                        V::Integer(0),
                        text("fingerprint"),
                        V::RealBits(0.625_f64.to_bits()),
                        V::Integer(400),
                    ],
                    vec![blob(31), blob(1), blob(2), text("merge"), V::Integer(1), V::Null, V::Null, V::Integer(410)],
                ],
            ),
            (T::Subscription, vec![vec![blob(40), V::Integer(500)]]),
            (
                T::BlockEntry,
                vec![vec![text("artist"), blob(41), V::Integer(610)], vec![text("track"), blob(2), V::Integer(600)]],
            ),
            (T::Setting, vec![vec![text("version_preference"), text("clean")]]),
        ]),
    }
}

const CLEAR: &str = "DELETE FROM playlist_entry; DELETE FROM playlist; DELETE FROM track_user;
    DELETE FROM play_event; DELETE FROM merge_decision; DELETE FROM subscription;
    DELETE FROM block_entry; DELETE FROM setting;";

fn prepare(root: &Dir, version: u32) -> (PathBuf, Connection) {
    let original = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fixtures/db/v{version}.db"));
    let build = root.0.join("preparation.db");
    fs::copy(original, &build).unwrap();
    let conn = Connection::open(&build).unwrap();
    conn.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
    conn.execute_batch(CLEAR).unwrap();
    conn.execute_batch(
        "INSERT OR REPLACE INTO meta(key,value) VALUES ('launches',7),('journal_id',73),('journal_seq',3);",
    )
    .unwrap();
    // Порядок вставок обратный PK, чтобы проверить сортировку каждой таблицы.
    conn.execute_batch("
        INSERT INTO track_user VALUES (x'03030303030303030303030303030303',0,NULL,0,NULL);
        INSERT INTO track_user VALUES (x'02020202020202020202020202020202',0,4,0,NULL);
        INSERT INTO track_user VALUES (x'01010101010101010101010101010101',1,NULL,1,200);
        INSERT INTO playlist VALUES (x'0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a','Evening','manual',100);
        INSERT INTO playlist_entry VALUES (x'0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c',x'0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a',x'02020202020202020202020202020202','8180',120);
        INSERT INTO playlist_entry VALUES (x'0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b',x'0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a',x'01010101010101010101010101010101','80',110);
        INSERT INTO play_event VALUES (x'17171717171717171717171717171717',x'02020202020202020202020202020202',NULL,NULL,300,-60,10000,20000,10000,'unknown',NULL);
        INSERT INTO play_event VALUES (x'14141414141414141414141414141414',x'01010101010101010101010101010101',x'15151515151515151515151515151515',x'16161616161616161616161616161616',200,300,60000,120000,NULL,'headphones',x'02020202020202020202020202020202');
        INSERT INTO merge_decision VALUES (x'1f1f1f1f1f1f1f1f1f1f1f1f1f1f1f1f',x'01010101010101010101010101010101',x'02020202020202020202020202020202','merge',1,NULL,NULL,410);
        INSERT INTO merge_decision VALUES (x'1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e',x'01010101010101010101010101010101',x'02020202020202020202020202020202','split',0,'fingerprint',0.625,400);
        INSERT INTO subscription VALUES (x'28282828282828282828282828282828',500);
        INSERT INTO block_entry VALUES ('track',x'02020202020202020202020202020202',600);
        INSERT INTO block_entry VALUES ('artist',x'29292929292929292929292929292929',610);
        INSERT INTO setting VALUES ('version_preference','clean'),('local_only','ignore me');
    ").unwrap();
    assert_eq!(conn.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0)).unwrap(), version);
    (build, conn)
}

struct Fixture {
    root: Dir,
    source: PathBuf,
    files: SqliteFiles,
    before: BTreeMap<PathBuf, Option<Vec<u8>>>,
}

impl Fixture {
    fn capture(root: Dir, files: SqliteFiles) -> Self {
        let source = root.0.join("source");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("library.db"), &files.database).unwrap();
        if let Some(bytes) = &files.wal {
            fs::write(source.join("library.db-wal"), bytes).unwrap();
        }
        if let Some(bytes) = &files.shm {
            fs::write(source.join("library.db-shm"), bytes).unwrap();
        }
        fs::write(source.join("unchanged.sentinel"), b"source must stay byte-for-byte identical").unwrap();
        let before = inventory(&source);
        Self { root, source, files, before }
    }

    fn new(version: u32, edit: impl FnOnce(&Connection)) -> Self {
        let root = Dir::new();
        let (build, conn) = prepare(&root, version);
        edit(&conn);
        drop(conn);
        let files = SqliteFiles { database: fs::read(build).unwrap(), wal: None, shm: None };
        Self::capture(root, files)
    }

    fn unchanged(&self, before: &(Vec<u8>, Option<Vec<u8>>, Option<Vec<u8>>)) {
        assert_eq!(inventory(&self.source), self.before);
        assert_eq!((&self.files.database, &self.files.wal, &self.files.shm), (&before.0, &before.1, &before.2));
    }

    fn accepts(&self, version: u32, mark: Option<JournalMark>, projection: &StartupProjection) {
        let before = (self.files.database.clone(), self.files.wal.clone(), self.files.shm.clone());
        let mut outcomes = Vec::new();
        for attempt in 0..2 {
            let scratch = self.root.0.join(format!("probe-{attempt}"));
            assert!(!scratch.exists());
            outcomes.push(probe_sqlite(&self.files, &scratch));
            self.unchanged(&before);
        }
        for outcome in outcomes {
            match outcome {
                Ok(probe) => {
                    assert_eq!(probe.schema_version, version);
                    assert_eq!(probe.mark, mark);
                    assert_eq!(&probe.projection, projection);
                }
                Err(_) => panic!("a supported complete SQLite fixture was rejected"),
            }
        }
    }

    fn rejects(&self, expected: &str) {
        let before = (self.files.database.clone(), self.files.wal.clone(), self.files.shm.clone());
        let mut outcomes = Vec::new();
        for attempt in 0..2 {
            let result = probe_sqlite(&self.files, &self.root.0.join(format!("rejected-{attempt}")));
            self.unchanged(&before);
            outcomes.push(match result {
                Err(error) => error_name(&error),
                Ok(_) => "Ok",
            });
        }
        assert_eq!(outcomes, [expected, expected]);
    }
}

fn error_name(error: &ProbeError) -> &'static str {
    match error {
        ProbeError::Unsupported => "Unsupported",
        ProbeError::Malformed => "Malformed",
        ProbeError::Incomplete => "Incomplete",
        ProbeError::Access => "Access",
        ProbeError::ResourceLimit => "ResourceLimit",
    }
}

fn mark() -> Option<JournalMark> {
    Some(JournalMark { journal: 73, seq: 3 })
}

fn set_y(conn: &Connection, value: bool) {
    conn.execute("UPDATE track_user SET liked=?1 WHERE track=x'02020202020202020202020202020202'", [i64::from(value)])
        .unwrap();
}

fn be32(bytes: &[u8]) -> usize {
    usize::try_from(u32::from_be_bytes(bytes.try_into().unwrap())).unwrap()
}

// Настоящие SQLite WAL: никакой ручной подмены salt/CRC/заголовков в R1.
fn wal_fixture(restart: bool, shm: bool, final_y: bool, uncommitted: bool) -> Fixture {
    let root = Dir::new();
    let (build, conn) = prepare(&root, 4);
    set_y(&conn, !final_y);
    conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA wal_autocheckpoint=0; PRAGMA wal_checkpoint(TRUNCATE);").unwrap();
    let wal_path = root.0.join("preparation.db-wal");
    let shm_path = root.0.join("preparation.db-shm");
    if restart {
        for i in 0..6 {
            set_y(&conn, if i % 2 == 0 { final_y } else { !final_y });
        }
        let old = fs::read(&wal_path).unwrap();
        let checkpoint: (i64, i64, i64) =
            conn.query_row("PRAGMA wal_checkpoint(RESTART)", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        assert_eq!(checkpoint.0, 0);
        assert!(checkpoint.1 >= 6);
        assert_eq!(checkpoint.1, checkpoint.2);
        set_y(&conn, final_y);
        let reused = fs::read(&wal_path).unwrap();
        let stride = 24 + be32(&reused[8..12]);
        assert_eq!(reused.len(), old.len(), "RESTART must leave a physical old tail");
        assert!(reused.len() >= 32 + 6 * stride);
        assert_eq!(&reused[40..48], &reused[16..24], "first frame uses the active salt");
        assert_ne!(&reused[16..24], &old[16..24]);
        assert_eq!(&reused[32 + stride..], &old[32 + stride..], "five old frames are untouched");
        assert_ne!(&reused[32 + stride + 8..32 + stride + 16], &reused[16..24]);
    } else {
        set_y(&conn, final_y);
    }
    // Отдельная копия только main доказывает, что подтверждённое значение — в WAL.
    let main = fs::read(&build).unwrap();
    let proof = root.0.join("main-only-proof.db");
    fs::write(&proof, &main).unwrap();
    let proof_conn = Connection::open_with_flags(&proof, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let main_y: i64 = proof_conn
        .query_row("SELECT liked FROM track_user WHERE track=x'02020202020202020202020202020202'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(main_y, i64::from(!final_y));
    drop(proof_conn);
    if uncommitted {
        let committed_len = fs::metadata(&wal_path).unwrap().len();
        conn.execute_batch("PRAGMA cache_size=1; PRAGMA cache_spill=1; BEGIN IMMEDIATE;").unwrap();
        set_y(&conn, !final_y);
        conn.execute("INSERT INTO setting VALUES ('local_uncommitted', hex(zeroblob(131072)))", []).unwrap();
        let spilled = fs::read(&wal_path).unwrap();
        let start = usize::try_from(committed_len).unwrap();
        let stride = 24 + be32(&spilled[8..12]);
        assert!(spilled.len() > start, "fixture must have physical uncommitted WAL frames");
        assert_eq!((spilled.len() - start) % stride, 0);
        for frame in spilled[start..].chunks_exact(stride) {
            assert_eq!(be32(&frame[4..8]), 0, "uncommitted spill must have no commit marker");
        }
    }
    let files = SqliteFiles {
        database: fs::read(&build).unwrap(),
        wal: Some(fs::read(&wal_path).unwrap()),
        shm: shm.then(|| fs::read(&shm_path).unwrap()),
    };
    let fixture = Fixture::capture(root, files);
    // Закрытие/rollback меняют только preparation.db; источник уже скопирован.
    drop(conn);
    fixture
}

#[test]
fn all_four_completed_schemas_keep_every_column_type_and_row_order() {
    for version in 1..=4 {
        Fixture::new(version, |_| {}).accepts(version, mark(), &expected(false));
    }
}

#[test]
fn defaults_are_normalized_and_local_settings_are_excluded() {
    for explicit in [false, true] {
        let f = Fixture::new(4, |conn| {
            conn.execute_batch("DELETE FROM setting WHERE key='version_preference';").unwrap();
            if explicit {
                conn.execute_batch("INSERT INTO setting VALUES ('version_preference','original');").unwrap();
            }
        });
        let mut projection = expected(false);
        projection.tables.insert(T::Setting, vec![vec![text("version_preference"), text("original")]]);
        f.accepts(4, mark(), &projection);
    }
}

#[test]
fn zero_real_is_normalized_and_null_stays_distinct_from_real() {
    let f = Fixture::new(4, |conn| {
        conn.execute("UPDATE merge_decision SET confidence=?1 WHERE by_user=0", [-0.0_f64]).unwrap();
    });
    let mut projection = expected(false);
    projection.tables.get_mut(&T::MergeDecision).unwrap()[0][6] = V::RealBits(0.0_f64.to_bits());
    f.accepts(4, mark(), &projection);
}

#[test]
fn completed_empty_legacy_schemas_without_marks_are_valid() {
    for version in 1..=4 {
        let f = Fixture::new(version, |conn| {
            conn.execute_batch(CLEAR).unwrap();
            conn.execute_batch("DELETE FROM meta WHERE key IN ('journal_id','journal_seq');").unwrap();
        });
        let mut projection = expected(false);
        for rows in projection.tables.values_mut() {
            rows.clear();
        }
        projection.tables.insert(T::Setting, vec![vec![text("version_preference"), text("original")]]);
        f.accepts(version, None, &projection);
    }
}

#[test]
fn committed_values_only_in_wal_are_read_with_or_without_shm() {
    for final_y in [false, true] {
        for shm in [false, true] {
            wal_fixture(false, shm, final_y, false).accepts(4, mark(), &expected(final_y));
        }
    }
}

#[test]
fn restart_wal_with_real_old_generation_frames_is_valid_r1() {
    for final_y in [false, true] {
        for shm in [false, true] {
            wal_fixture(true, shm, final_y, false).accepts(4, mark(), &expected(final_y));
        }
    }
}

#[test]
fn uncommitted_wal_spill_cannot_replace_the_latest_committed_state() {
    for final_y in [false, true] {
        wal_fixture(false, false, final_y, true).accepts(4, mark(), &expected(final_y));
    }
}

#[test]
fn truncated_current_wal_frame_is_incomplete() {
    let mut f = wal_fixture(false, false, true, false);
    f.files.wal.as_mut().unwrap().pop().unwrap();
    fs::write(f.source.join("library.db-wal"), f.files.wal.as_ref().unwrap()).unwrap();
    f.before = inventory(&f.source);
    f.rejects("Incomplete");
}

#[test]
fn unsupported_schema_is_not_migrated() {
    Fixture::new(4, |conn| conn.execute_batch("PRAGMA user_version=5;").unwrap()).rejects("Unsupported");
}

#[test]
fn a_database_with_content_and_version_zero_is_malformed() {
    Fixture::new(4, |conn| conn.execute_batch("PRAGMA user_version=0;").unwrap()).rejects("Malformed");
}

#[test]
fn absent_tables_columns_and_incomplete_schema_steps_are_incomplete() {
    for sql in [
        "DROP TABLE subscription;",
        "DROP TABLE meta;",
        "ALTER TABLE play_event DROP COLUMN previous_track;",
        "ALTER TABLE track DROP COLUMN sort_artist_credit;",
    ] {
        Fixture::new(4, |conn| conn.execute_batch(sql).unwrap()).rejects("Incomplete");
    }
    Fixture::new(3, |conn| conn.execute_batch("PRAGMA user_version=4;").unwrap()).rejects("Incomplete");
}

#[test]
fn missing_half_or_both_marks_with_user_data_are_incomplete() {
    for sql in [
        "DELETE FROM meta WHERE key='journal_id';",
        "DELETE FROM meta WHERE key='journal_seq';",
        "DELETE FROM meta WHERE key IN ('journal_id','journal_seq');",
    ] {
        Fixture::new(4, |conn| conn.execute_batch(sql).unwrap()).rejects("Incomplete");
    }
}

#[test]
fn invalid_enums_ids_counters_and_marks_are_malformed() {
    for sql in [
        "UPDATE play_event SET output='future-output';",
        "PRAGMA ignore_check_constraints=ON; UPDATE track_user SET liked=2;",
        "PRAGMA ignore_check_constraints=ON; UPDATE track_user SET rating=6;",
        "PRAGMA ignore_check_constraints=ON; UPDATE track_user SET play_count=-1;",
        "UPDATE subscription SET artist=x'01';",
        "UPDATE setting SET value='future-choice' WHERE key='version_preference';",
        "UPDATE meta SET value=-1 WHERE key='journal_seq';",
    ] {
        Fixture::new(4, |conn| conn.execute_batch(sql).unwrap()).rejects("Malformed");
    }
}

#[test]
fn invalid_real_values_and_missing_automatic_confidence_are_malformed() {
    for value in [f64::INFINITY, f64::NEG_INFINITY, -0.25, 1.25] {
        Fixture::new(4, |conn| {
            conn.execute("UPDATE merge_decision SET confidence=?1 WHERE by_user=0", [value]).unwrap();
        })
        .rejects("Malformed");
    }
    Fixture::new(4, |conn| conn.execute_batch("UPDATE merge_decision SET confidence=NULL WHERE by_user=0;").unwrap())
        .rejects("Malformed");
}

#[test]
fn textual_values_cannot_masquerade_as_integer_columns() {
    Fixture::new(4, |conn| conn.execute_batch("
        ALTER TABLE track_user RENAME TO old_track_user;
        CREATE TABLE track_user(track BLOB PRIMARY KEY, liked TEXT NOT NULL, rating INTEGER, play_count INTEGER NOT NULL, last_played_at INTEGER) STRICT;
        INSERT INTO track_user SELECT track,CAST(liked AS TEXT),rating,play_count,last_played_at FROM old_track_user;
        DROP TABLE old_track_user;
    ").unwrap()).rejects("Malformed");
}

#[test]
fn malformed_database_bytes_are_rejected_without_touching_sources() {
    let root = Dir::new();
    let f = Fixture::capture(root, SqliteFiles { database: b"not SQLite".to_vec(), wal: None, shm: None });
    f.rejects("Malformed");
}

#[test]
fn an_existing_scratch_is_an_access_error_and_is_not_reused() {
    let f = Fixture::new(4, |_| {});
    let scratch = f.root.0.join("existing");
    fs::create_dir(&scratch).unwrap();
    fs::write(scratch.join("sentinel"), b"do not replace").unwrap();
    let scratch_before = inventory(&scratch);
    let before = (f.files.database.clone(), f.files.wal.clone(), f.files.shm.clone());
    for _ in 0..2 {
        let result = probe_sqlite(&f.files, &scratch);
        f.unchanged(&before);
        assert_eq!(inventory(&scratch), scratch_before);
        assert!(matches!(result, Err(ProbeError::Access)));
    }
}

#[test]
fn a_position_without_its_terminating_byte_is_malformed() {
    for version in 1..=4 {
        let f = Fixture::new(version, |conn| {
            let position: String = conn
                .query_row(
                    "SELECT position FROM playlist_entry WHERE id=x'0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(position, "8180", "the negative case starts with a corrected healthy position");
            assert_eq!(
                conn.execute(
                    "UPDATE playlist_entry SET position='c0' WHERE id=x'0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c'",
                    [],
                )
                .unwrap(),
                1
            );
        });
        let bytes = (f.files.database.clone(), f.files.wal.clone(), f.files.shm.clone());
        let mut outcomes = Vec::new();
        for attempt in 0..2 {
            outcomes.push(probe_sqlite(&f.files, &f.root.0.join(format!("bad-position-{attempt}"))));
            f.unchanged(&bytes);
        }
        for outcome in outcomes {
            assert!(matches!(outcome, Err(ProbeError::Malformed)), "c0 requires the exact Malformed error");
        }
    }
}

#[test]
fn a_track_user_without_its_primary_key_is_malformed() {
    let f = Fixture::new(4, |conn| {
        let table = "track_user";
        let columns = |conn: &Connection| {
            let mut statement = conn.prepare(&format!("PRAGMA table_info({table})")).unwrap();
            statement
                .query_map([], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, Option<String>>(4)?,
                        r.get::<_, i64>(5)?,
                    ))
                })
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        let before = columns(conn);
        let rows = |conn: &Connection| {
            let mut statement = conn.prepare(&format!("SELECT * FROM {table} ORDER BY 1, 2")).unwrap();
            statement
                .query_map([], |r| {
                    (0..before.len()).map(|i| r.get::<_, rusqlite::types::Value>(i)).collect::<Result<Vec<_>, _>>()
                })
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        let before_rows = rows(conn);
        let version: u32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(version, 4);
        assert_eq!(
            conn.query_row("SELECT type, strict FROM pragma_table_list WHERE name=?1", [table], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })
            .unwrap(),
            ("table".to_owned(), 1)
        );
        let schema: String = conn
            .query_row("SELECT sql FROM sqlite_schema WHERE name=?1 AND type='table'", [table], |r| r.get(0))
            .unwrap();
        let removed = "BLOB PRIMARY KEY";
        assert_eq!(schema.matches(removed).count(), 1);
        let changed = schema.replacen(removed, "BLOB NOT NULL", 1);
        assert_ne!(changed, schema);
        let replacement = changed.replacen(&format!("CREATE TABLE {table}"), "CREATE TABLE replacement", 1);
        conn.execute_batch(&format!(
            "{replacement}; INSERT INTO replacement SELECT * FROM {table};
             DROP TABLE {table}; ALTER TABLE replacement RENAME TO {table};"
        ))
        .unwrap();
        let after = columns(conn);
        assert_eq!(after.len(), before.len());
        assert_eq!(rows(conn), before_rows, "all original values and row order are unchanged");
        assert_eq!(conn.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0)).unwrap(), version);
        assert_eq!(
            conn.query_row("SELECT type, strict FROM pragma_table_list WHERE name=?1", [table], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })
            .unwrap(),
            ("table".to_owned(), 1)
        );
        assert_eq!(before.iter().map(|c| c.5).collect::<Vec<_>>(), vec![1, 0, 0, 0, 0]);
        assert_eq!(after.iter().map(|c| c.5).collect::<Vec<_>>(), vec![0, 0, 0, 0, 0]);
        for (index, (old, new)) in before.iter().zip(&after).enumerate() {
            assert_eq!((&old.0, &old.1, &old.2, &old.4), (&new.0, &new.1, &new.2, &new.4));
            assert_eq!(old.3, new.3, "nullability is preserved at column {index}");
        }
    });
    let bytes = (f.files.database.clone(), f.files.wal.clone(), f.files.shm.clone());
    let mut outcomes = Vec::new();
    for attempt in 0..2 {
        let outcome = probe_sqlite(&f.files, &f.root.0.join(format!("bad-schema-{attempt}")));
        f.unchanged(&bytes);
        eprintln!(
            "attempt={attempt}, returned_ok={}, exact_malformed={}",
            outcome.is_ok(),
            matches!(&outcome, Err(ProbeError::Malformed))
        );
        outcomes.push(outcome);
    }
    for outcome in outcomes {
        assert!(matches!(outcome, Err(ProbeError::Malformed)), "incompatible existing schema requires exact Malformed");
    }
}

#[test]
fn a_block_entry_without_its_composite_primary_key_is_malformed() {
    let f = Fixture::new(4, |conn| {
        let table = "block_entry";
        let columns = |conn: &Connection| {
            let mut statement = conn.prepare(&format!("PRAGMA table_info({table})")).unwrap();
            statement
                .query_map([], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, Option<String>>(4)?,
                        r.get::<_, i64>(5)?,
                    ))
                })
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        let before = columns(conn);
        let rows = |conn: &Connection| {
            let mut statement = conn.prepare(&format!("SELECT * FROM {table} ORDER BY 1, 2")).unwrap();
            statement
                .query_map([], |r| {
                    (0..before.len()).map(|i| r.get::<_, rusqlite::types::Value>(i)).collect::<Result<Vec<_>, _>>()
                })
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        let before_rows = rows(conn);
        let version: u32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(version, 4);
        assert_eq!(
            conn.query_row("SELECT type, strict FROM pragma_table_list WHERE name=?1", [table], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })
            .unwrap(),
            ("table".to_owned(), 1)
        );
        let schema: String = conn
            .query_row("SELECT sql FROM sqlite_schema WHERE name=?1 AND type='table'", [table], |r| r.get(0))
            .unwrap();
        let removed = ",\n    PRIMARY KEY (kind, target)";
        assert_eq!(schema.matches(removed).count(), 1);
        let changed = schema.replacen(removed, "", 1);
        assert_ne!(changed, schema);
        let replacement = changed.replacen(&format!("CREATE TABLE {table}"), "CREATE TABLE replacement", 1);
        conn.execute_batch(&format!(
            "{replacement}; INSERT INTO replacement SELECT * FROM {table};
             DROP TABLE {table}; ALTER TABLE replacement RENAME TO {table};"
        ))
        .unwrap();
        let after = columns(conn);
        assert_eq!(after.len(), before.len());
        assert_eq!(rows(conn), before_rows, "all original values and row order are unchanged");
        assert_eq!(conn.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0)).unwrap(), version);
        assert_eq!(
            conn.query_row("SELECT type, strict FROM pragma_table_list WHERE name=?1", [table], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })
            .unwrap(),
            ("table".to_owned(), 1)
        );
        assert_eq!(before.iter().map(|c| c.5).collect::<Vec<_>>(), vec![1, 2, 0]);
        assert_eq!(after.iter().map(|c| c.5).collect::<Vec<_>>(), vec![0, 0, 0]);
        for (index, (old, new)) in before.iter().zip(&after).enumerate() {
            assert_eq!((&old.0, &old.1, &old.2, &old.4), (&new.0, &new.1, &new.2, &new.4));
            assert_eq!(old.3, new.3, "nullability is preserved at column {index}");
        }
    });
    let bytes = (f.files.database.clone(), f.files.wal.clone(), f.files.shm.clone());
    let mut outcomes = Vec::new();
    for attempt in 0..2 {
        let outcome = probe_sqlite(&f.files, &f.root.0.join(format!("bad-schema-{attempt}")));
        f.unchanged(&bytes);
        eprintln!(
            "attempt={attempt}, returned_ok={}, exact_malformed={}",
            outcome.is_ok(),
            matches!(&outcome, Err(ProbeError::Malformed))
        );
        outcomes.push(outcome);
    }
    for outcome in outcomes {
        assert!(matches!(outcome, Err(ProbeError::Malformed)), "incompatible existing schema requires exact Malformed");
    }
}

#[test]
fn a_block_entry_with_reversed_primary_key_components_is_malformed() {
    let f = Fixture::new(4, |conn| {
        let table = "block_entry";
        let columns = |conn: &Connection| {
            let mut statement = conn.prepare(&format!("PRAGMA table_info({table})")).unwrap();
            statement
                .query_map([], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, Option<String>>(4)?,
                        r.get::<_, i64>(5)?,
                    ))
                })
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        let before = columns(conn);
        let rows = |conn: &Connection| {
            let mut statement = conn.prepare(&format!("SELECT * FROM {table} ORDER BY 1, 2")).unwrap();
            statement
                .query_map([], |r| {
                    (0..before.len()).map(|i| r.get::<_, rusqlite::types::Value>(i)).collect::<Result<Vec<_>, _>>()
                })
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        let before_rows = rows(conn);
        let version: u32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(version, 4);
        assert_eq!(
            conn.query_row("SELECT type, strict FROM pragma_table_list WHERE name=?1", [table], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })
            .unwrap(),
            ("table".to_owned(), 1)
        );
        let schema: String = conn
            .query_row("SELECT sql FROM sqlite_schema WHERE name=?1 AND type='table'", [table], |r| r.get(0))
            .unwrap();
        let removed = "PRIMARY KEY (kind, target)";
        assert_eq!(schema.matches(removed).count(), 1);
        let changed = schema.replacen(removed, "PRIMARY KEY (target, kind)", 1);
        assert_ne!(changed, schema);
        let replacement = changed.replacen(&format!("CREATE TABLE {table}"), "CREATE TABLE replacement", 1);
        conn.execute_batch(&format!(
            "{replacement}; INSERT INTO replacement SELECT * FROM {table};
             DROP TABLE {table}; ALTER TABLE replacement RENAME TO {table};"
        ))
        .unwrap();
        let after = columns(conn);
        assert_eq!(after.len(), before.len());
        assert_eq!(rows(conn), before_rows, "all original values and row order are unchanged");
        assert_eq!(conn.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0)).unwrap(), version);
        assert_eq!(
            conn.query_row("SELECT type, strict FROM pragma_table_list WHERE name=?1", [table], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })
            .unwrap(),
            ("table".to_owned(), 1)
        );
        assert_eq!(before.iter().map(|c| c.5).collect::<Vec<_>>(), vec![1, 2, 0]);
        assert_eq!(after.iter().map(|c| c.5).collect::<Vec<_>>(), vec![2, 1, 0]);
        for (index, (old, new)) in before.iter().zip(&after).enumerate() {
            assert_eq!((&old.0, &old.1, &old.2, &old.4), (&new.0, &new.1, &new.2, &new.4));
            assert_eq!(old.3, new.3, "nullability is preserved at column {index}");
        }
    });
    let bytes = (f.files.database.clone(), f.files.wal.clone(), f.files.shm.clone());
    let mut outcomes = Vec::new();
    for attempt in 0..2 {
        let outcome = probe_sqlite(&f.files, &f.root.0.join(format!("bad-schema-{attempt}")));
        f.unchanged(&bytes);
        eprintln!(
            "attempt={attempt}, returned_ok={}, exact_malformed={}",
            outcome.is_ok(),
            matches!(&outcome, Err(ProbeError::Malformed))
        );
        outcomes.push(outcome);
    }
    for outcome in outcomes {
        assert!(matches!(outcome, Err(ProbeError::Malformed)), "incompatible existing schema requires exact Malformed");
    }
}

#[test]
fn a_meta_table_without_its_primary_key_is_malformed() {
    let f = Fixture::new(4, |conn| {
        let table = "meta";
        let columns = |conn: &Connection| {
            let mut statement = conn.prepare(&format!("PRAGMA table_info({table})")).unwrap();
            statement
                .query_map([], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, Option<String>>(4)?,
                        r.get::<_, i64>(5)?,
                    ))
                })
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        let before = columns(conn);
        let rows = |conn: &Connection| {
            let mut statement = conn.prepare(&format!("SELECT * FROM {table} ORDER BY 1, 2")).unwrap();
            statement
                .query_map([], |r| {
                    (0..before.len()).map(|i| r.get::<_, rusqlite::types::Value>(i)).collect::<Result<Vec<_>, _>>()
                })
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        let before_rows = rows(conn);
        let version: u32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(version, 4);
        assert_eq!(
            conn.query_row("SELECT type, strict FROM pragma_table_list WHERE name=?1", [table], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })
            .unwrap(),
            ("table".to_owned(), 1)
        );
        let schema: String = conn
            .query_row("SELECT sql FROM sqlite_schema WHERE name=?1 AND type='table'", [table], |r| r.get(0))
            .unwrap();
        let removed = "TEXT PRIMARY KEY";
        assert_eq!(schema.matches(removed).count(), 1);
        let changed = schema.replacen(removed, "TEXT NOT NULL", 1);
        assert_ne!(changed, schema);
        let replacement = changed.replacen(&format!("CREATE TABLE {table}"), "CREATE TABLE replacement", 1);
        conn.execute_batch(&format!(
            "{replacement}; INSERT INTO replacement SELECT * FROM {table};
             DROP TABLE {table}; ALTER TABLE replacement RENAME TO {table};"
        ))
        .unwrap();
        let after = columns(conn);
        assert_eq!(after.len(), before.len());
        assert_eq!(rows(conn), before_rows, "all original values and row order are unchanged");
        assert_eq!(conn.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0)).unwrap(), version);
        assert_eq!(
            conn.query_row("SELECT type, strict FROM pragma_table_list WHERE name=?1", [table], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })
            .unwrap(),
            ("table".to_owned(), 1)
        );
        assert_eq!(before.iter().map(|c| c.5).collect::<Vec<_>>(), vec![1, 0]);
        assert_eq!(after.iter().map(|c| c.5).collect::<Vec<_>>(), vec![0, 0]);
        for (index, (old, new)) in before.iter().zip(&after).enumerate() {
            assert_eq!((&old.0, &old.1, &old.2, &old.4), (&new.0, &new.1, &new.2, &new.4));
            assert_eq!(old.3, new.3, "nullability is preserved at column {index}");
        }
    });
    let bytes = (f.files.database.clone(), f.files.wal.clone(), f.files.shm.clone());
    let mut outcomes = Vec::new();
    for attempt in 0..2 {
        let outcome = probe_sqlite(&f.files, &f.root.0.join(format!("bad-schema-{attempt}")));
        f.unchanged(&bytes);
        eprintln!(
            "attempt={attempt}, returned_ok={}, exact_malformed={}",
            outcome.is_ok(),
            matches!(&outcome, Err(ProbeError::Malformed))
        );
        outcomes.push(outcome);
    }
    for outcome in outcomes {
        assert!(matches!(outcome, Err(ProbeError::Malformed)), "incompatible existing schema requires exact Malformed");
    }
}

#[test]
fn a_scan_file_without_its_primary_key_is_malformed() {
    let f = Fixture::new(4, |conn| {
        let table = "scan_file";
        let columns = |conn: &Connection| {
            let mut statement = conn.prepare(&format!("PRAGMA table_info({table})")).unwrap();
            statement
                .query_map([], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, Option<String>>(4)?,
                        r.get::<_, i64>(5)?,
                    ))
                })
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        let before = columns(conn);
        let rows = |conn: &Connection| {
            let mut statement = conn.prepare(&format!("SELECT * FROM {table} ORDER BY 1, 2")).unwrap();
            statement
                .query_map([], |r| {
                    (0..before.len()).map(|i| r.get::<_, rusqlite::types::Value>(i)).collect::<Result<Vec<_>, _>>()
                })
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        let before_rows = rows(conn);
        let version: u32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(version, 4);
        assert_eq!(
            conn.query_row("SELECT type, strict FROM pragma_table_list WHERE name=?1", [table], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })
            .unwrap(),
            ("table".to_owned(), 1)
        );
        let schema: String = conn
            .query_row("SELECT sql FROM sqlite_schema WHERE name=?1 AND type='table'", [table], |r| r.get(0))
            .unwrap();
        let removed = "BLOB PRIMARY KEY";
        assert_eq!(schema.matches(removed).count(), 1);
        let changed = schema.replacen(removed, "BLOB NOT NULL", 1);
        assert_ne!(changed, schema);
        let replacement = changed.replacen(&format!("CREATE TABLE {table}"), "CREATE TABLE replacement", 1);
        conn.execute_batch(&format!(
            "{replacement}; INSERT INTO replacement SELECT * FROM {table};
             DROP TABLE {table}; ALTER TABLE replacement RENAME TO {table};"
        ))
        .unwrap();
        let after = columns(conn);
        assert_eq!(after.len(), before.len());
        assert_eq!(rows(conn), before_rows, "all original values and row order are unchanged");
        assert_eq!(conn.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0)).unwrap(), version);
        assert_eq!(
            conn.query_row("SELECT type, strict FROM pragma_table_list WHERE name=?1", [table], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })
            .unwrap(),
            ("table".to_owned(), 1)
        );
        assert_eq!(before.iter().map(|c| c.5).collect::<Vec<_>>(), vec![1, 0, 0, 0]);
        assert_eq!(after.iter().map(|c| c.5).collect::<Vec<_>>(), vec![0, 0, 0, 0]);
        for (index, (old, new)) in before.iter().zip(&after).enumerate() {
            assert_eq!((&old.0, &old.1, &old.2, &old.4), (&new.0, &new.1, &new.2, &new.4));
            assert_eq!(old.3, new.3, "nullability is preserved at column {index}");
        }
    });
    let bytes = (f.files.database.clone(), f.files.wal.clone(), f.files.shm.clone());
    let mut outcomes = Vec::new();
    for attempt in 0..2 {
        let outcome = probe_sqlite(&f.files, &f.root.0.join(format!("bad-schema-{attempt}")));
        f.unchanged(&bytes);
        eprintln!(
            "attempt={attempt}, returned_ok={}, exact_malformed={}",
            outcome.is_ok(),
            matches!(&outcome, Err(ProbeError::Malformed))
        );
        outcomes.push(outcome);
    }
    for outcome in outcomes {
        assert!(matches!(outcome, Err(ProbeError::Malformed)), "incompatible existing schema requires exact Malformed");
    }
}

#[test]
fn a_track_user_without_required_like_nullability_is_malformed() {
    let f = Fixture::new(4, |conn| {
        let table = "track_user";
        let columns = |conn: &Connection| {
            let mut statement = conn.prepare(&format!("PRAGMA table_info({table})")).unwrap();
            statement
                .query_map([], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, Option<String>>(4)?,
                        r.get::<_, i64>(5)?,
                    ))
                })
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        let before = columns(conn);
        let rows = |conn: &Connection| {
            let mut statement = conn.prepare(&format!("SELECT * FROM {table} ORDER BY 1, 2")).unwrap();
            statement
                .query_map([], |r| {
                    (0..before.len()).map(|i| r.get::<_, rusqlite::types::Value>(i)).collect::<Result<Vec<_>, _>>()
                })
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        let before_rows = rows(conn);
        let version: u32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(version, 4);
        assert_eq!(
            conn.query_row("SELECT type, strict FROM pragma_table_list WHERE name=?1", [table], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })
            .unwrap(),
            ("table".to_owned(), 1)
        );
        let schema: String = conn
            .query_row("SELECT sql FROM sqlite_schema WHERE name=?1 AND type='table'", [table], |r| r.get(0))
            .unwrap();
        let removed = "liked          INTEGER NOT NULL";
        assert_eq!(schema.matches(removed).count(), 1);
        let changed = schema.replacen(removed, "liked          INTEGER", 1);
        assert_ne!(changed, schema);
        let replacement = changed.replacen(&format!("CREATE TABLE {table}"), "CREATE TABLE replacement", 1);
        conn.execute_batch(&format!(
            "{replacement}; INSERT INTO replacement SELECT * FROM {table};
             DROP TABLE {table}; ALTER TABLE replacement RENAME TO {table};"
        ))
        .unwrap();
        let after = columns(conn);
        assert_eq!(after.len(), before.len());
        assert_eq!(rows(conn), before_rows, "all original values and row order are unchanged");
        assert_eq!(conn.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0)).unwrap(), version);
        assert_eq!(
            conn.query_row("SELECT type, strict FROM pragma_table_list WHERE name=?1", [table], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })
            .unwrap(),
            ("table".to_owned(), 1)
        );
        assert_eq!(before.iter().map(|c| c.5).collect::<Vec<_>>(), vec![1, 0, 0, 0, 0]);
        assert_eq!(after.iter().map(|c| c.5).collect::<Vec<_>>(), vec![1, 0, 0, 0, 0]);
        for (index, (old, new)) in before.iter().zip(&after).enumerate() {
            assert_eq!((&old.0, &old.1, &old.2, &old.4), (&new.0, &new.1, &new.2, &new.4));
            if index == 1 {
                assert_eq!((old.3, new.3), (1, 0), "only the required NOT NULL is removed");
            } else {
                assert_eq!(old.3, new.3);
            }
        }
    });
    let bytes = (f.files.database.clone(), f.files.wal.clone(), f.files.shm.clone());
    let mut outcomes = Vec::new();
    for attempt in 0..2 {
        let outcome = probe_sqlite(&f.files, &f.root.0.join(format!("bad-schema-{attempt}")));
        f.unchanged(&bytes);
        eprintln!(
            "attempt={attempt}, returned_ok={}, exact_malformed={}",
            outcome.is_ok(),
            matches!(&outcome, Err(ProbeError::Malformed))
        );
        outcomes.push(outcome);
    }
    for outcome in outcomes {
        assert!(matches!(outcome, Err(ProbeError::Malformed)), "incompatible existing schema requires exact Malformed");
    }
}

#[test]
fn a_scan_file_without_required_folder_nullability_is_malformed() {
    let f = Fixture::new(4, |conn| {
        let table = "scan_file";
        let columns = |conn: &Connection| {
            let mut statement = conn.prepare(&format!("PRAGMA table_info({table})")).unwrap();
            statement
                .query_map([], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, Option<String>>(4)?,
                        r.get::<_, i64>(5)?,
                    ))
                })
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        let before = columns(conn);
        let rows = |conn: &Connection| {
            let mut statement = conn.prepare(&format!("SELECT * FROM {table} ORDER BY 1, 2")).unwrap();
            statement
                .query_map([], |r| {
                    (0..before.len()).map(|i| r.get::<_, rusqlite::types::Value>(i)).collect::<Result<Vec<_>, _>>()
                })
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        let before_rows = rows(conn);
        let version: u32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(version, 4);
        assert_eq!(
            conn.query_row("SELECT type, strict FROM pragma_table_list WHERE name=?1", [table], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })
            .unwrap(),
            ("table".to_owned(), 1)
        );
        let schema: String = conn
            .query_row("SELECT sql FROM sqlite_schema WHERE name=?1 AND type='table'", [table], |r| r.get(0))
            .unwrap();
        let removed = "folder TEXT NOT NULL DEFAULT ''";
        assert_eq!(schema.matches(removed).count(), 1);
        let changed = schema.replacen(removed, "folder TEXT DEFAULT ''", 1);
        assert_ne!(changed, schema);
        let replacement = changed.replacen(&format!("CREATE TABLE {table}"), "CREATE TABLE replacement", 1);
        conn.execute_batch(&format!(
            "{replacement}; INSERT INTO replacement SELECT * FROM {table};
             DROP TABLE {table}; ALTER TABLE replacement RENAME TO {table};"
        ))
        .unwrap();
        let after = columns(conn);
        assert_eq!(after.len(), before.len());
        assert_eq!(rows(conn), before_rows, "all original values and row order are unchanged");
        assert_eq!(conn.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0)).unwrap(), version);
        assert_eq!(
            conn.query_row("SELECT type, strict FROM pragma_table_list WHERE name=?1", [table], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })
            .unwrap(),
            ("table".to_owned(), 1)
        );
        assert_eq!(before.iter().map(|c| c.5).collect::<Vec<_>>(), vec![1, 0, 0, 0]);
        assert_eq!(after.iter().map(|c| c.5).collect::<Vec<_>>(), vec![1, 0, 0, 0]);
        for (index, (old, new)) in before.iter().zip(&after).enumerate() {
            assert_eq!((&old.0, &old.1, &old.2, &old.4), (&new.0, &new.1, &new.2, &new.4));
            if index == 3 {
                assert_eq!((old.3, new.3), (1, 0), "only the required NOT NULL is removed");
            } else {
                assert_eq!(old.3, new.3);
            }
        }
    });
    let bytes = (f.files.database.clone(), f.files.wal.clone(), f.files.shm.clone());
    let mut outcomes = Vec::new();
    for attempt in 0..2 {
        let outcome = probe_sqlite(&f.files, &f.root.0.join(format!("bad-schema-{attempt}")));
        f.unchanged(&bytes);
        eprintln!(
            "attempt={attempt}, returned_ok={}, exact_malformed={}",
            outcome.is_ok(),
            matches!(&outcome, Err(ProbeError::Malformed))
        );
        outcomes.push(outcome);
    }
    for outcome in outcomes {
        assert!(matches!(outcome, Err(ProbeError::Malformed)), "incompatible existing schema requires exact Malformed");
    }
}
