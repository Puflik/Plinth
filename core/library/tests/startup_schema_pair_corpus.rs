//! Independent SQL preconditions: only temporary copies are ever opened.
use rusqlite::{Connection, OpenFlags, types::ValueRef};
use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const DOMAINS: [&str; 8] = [
    "track_user",
    "playlist",
    "playlist_entry",
    "play_event",
    "merge_decision",
    "subscription",
    "block_entry",
    "setting",
];
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Copy(PathBuf);
impl Copy {
    fn new(source: &Path) -> Result<Self> {
        let root = std::env::temp_dir().join(format!(
            "plinth-schema-sql-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root)?;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            if entry.file_type()?.is_file() {
                fs::copy(entry.path(), root.join(entry.file_name()))?;
            }
        }
        Ok(Self(root))
    }
    fn db(&self, immutable: bool) -> Result<Connection> {
        let uri = format!(
            "file:{}?mode=ro{}",
            self.0.join("library.db").display(),
            if immutable { "&immutable=1" } else { "" }
        );
        let conn = Connection::open_with_flags(uri, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI)?;
        conn.execute_batch("PRAGMA query_only=ON;")?;
        Ok(conn)
    }
}
impl Drop for Copy {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn corpus() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../ffi/tests/fixtures/startup_schema_pairs")
}

fn query(conn: &Connection, sql: &str) -> Result<Vec<Vec<String>>> {
    let mut statement = conn.prepare(sql)?;
    let count = statement.column_count();
    let result = statement
        .query_map([], |row| {
            (0..count)
                .map(|i| {
                    Ok(match row.get_ref(i)? {
                        ValueRef::Null => "n".to_owned(),
                        ValueRef::Integer(v) => format!("i:{v}"),
                        ValueRef::Real(v) => format!("r:{v}"),
                        ValueRef::Text(v) => format!("t:{}", String::from_utf8_lossy(v)),
                        ValueRef::Blob(v) => format!("b:{}", v.iter().map(|b| format!("{b:02x}")).collect::<String>()),
                    })
                })
                .collect::<rusqlite::Result<Vec<_>>>()
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(result)
}
fn table(conn: &Connection, table: &str) -> Result<Vec<String>> {
    Ok(query(conn, &format!("SELECT * FROM {table} ORDER BY 1"))?.into_iter().map(|row| row.join("|")).collect())
}
// Deliberately handwritten, independent of the maker's expected() and Core.
fn expected(tampered: bool) -> Vec<Vec<String>> {
    let blob = |n: u8| format!("b:{n:032x}");
    vec![
        vec![
            format!("{}|i:1|n|i:1|i:1800000002000", blob(1)),
            format!("{}|i:{}|i:4|i:0|n", blob(2), u8::from(tampered)),
        ],
        vec![format!("{}|t:Schema pair 🎧|t:manual|i:1800000000000", blob(3))],
        vec![
            format!("{}|{}|{}|t:80|i:1800000000000", blob(4), blob(3), blob(1)),
            format!("{}|{}|{}|t:8180|i:1800000001000", blob(5), blob(3), blob(2)),
        ],
        vec![format!("{}|{}|n|n|i:1800000002000|i:330|i:120000|i:240000|n|t:headphones|{}", blob(6), blob(1), blob(2))],
        vec![format!("{}|{}|{}|t:split|i:0|t:fingerprint|r:0.625|i:1800000003000", blob(7), blob(1), blob(2))],
        vec![format!("{}|i:1800000004000", blob(8))],
        vec![format!("t:track|{}|i:1800000005000", blob(2))],
        vec!["t:version_preference|t:clean".to_owned()],
    ]
}
fn mark() -> Result<Vec<String>> {
    Ok(fs::read_to_string(corpus().join("marks.txt"))?.split_whitespace().map(|v| format!("i:{v}")).collect())
}
fn check(conn: &Connection, version: i64, tampered: bool) -> Result<()> {
    assert_eq!(conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))?, version);
    assert_eq!(table(conn, "pragma_integrity_check")?, ["t:ok"]);
    assert!(table(conn, "pragma_foreign_key_check")?.is_empty());
    let mut names = vec![
        "album",
        "album_artist",
        "artist",
        "artist_alias",
        "block_entry",
        "merge_decision",
        "meta",
        "play_event",
        "playlist",
        "playlist_entry",
        "setting",
        "source",
        "subscription",
        "track",
        "track_artist",
        "track_user",
        "version",
    ];
    if version >= 2 {
        names.push("scan_file");
    }
    names.sort_unstable();
    assert_eq!(
        query(conn, "SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name")?,
        names.iter().map(|n| vec![format!("t:{n}")]).collect::<Vec<_>>()
    );
    let columns = [
        "track,liked,rating,play_count,last_played_at",
        "id,name,kind,created_at",
        "id,playlist,track,position,added_at",
        "id,track,version,source,started_at,utc_offset_minutes,listened_ms,track_length_ms,skipped_at_ms,output,previous_track",
        "id,track_low,track_high,verdict,by_user,basis,confidence,decided_at",
        "artist,since",
        "kind,target,since",
        "key,value",
    ];
    for ((name, wanted), columns) in DOMAINS.into_iter().zip(expected(tampered)).zip(columns) {
        assert_eq!(
            query(conn, &format!("SELECT name FROM pragma_table_info('{name}') ORDER BY cid"))?,
            columns.split(',').map(|c| vec![format!("t:{c}")]).collect::<Vec<_>>(),
            "{name} columns"
        );
        assert_eq!(table(conn, name)?, wanted, "{name} fields");
    }
    assert_eq!(
        query(conn, "SELECT j.value,s.value FROM meta j,meta s WHERE j.key='journal_id' AND s.key='journal_seq'")?,
        vec![mark()?]
    );
    Ok(())
}

#[test]
fn all_versions_have_complete_typed_projection_and_original_catalog() -> Result<()> {
    for version in 1..=4 {
        let source_root = std::env::temp_dir().join(format!("plinth-schema-original-{}-{version}", std::process::id()));
        fs::create_dir(&source_root)?;
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fixtures/db/v{version}.db")),
            source_root.join("library.db"),
        )?;
        let original = Copy(source_root);
        let source = original.db(true)?;
        for tampered in [false, true] {
            let copy =
                Copy::new(&corpus().join(format!("v{version}-{}", if tampered { "tampered" } else { "healthy" })))?;
            for suffix in ["-wal", "-shm"] {
                assert!(
                    !corpus()
                        .join(format!("v{version}-{}", if tampered { "tampered" } else { "healthy" }))
                        .join(format!("library.db{suffix}"))
                        .exists(),
                    "ordinary closed pair must contain no sidecar"
                );
            }
            let conn = copy.db(false)?;
            check(&conn, version, tampered)?;
            assert_eq!(
                query(&conn, "SELECT type,name,tbl_name,sql FROM sqlite_schema ORDER BY name")?,
                query(&source, "SELECT type,name,tbl_name,sql FROM sqlite_schema ORDER BY name")?
            );
            let names = query(
                &source,
                "SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
            )?;
            for row in names {
                let name = row[0].strip_prefix("t:").ok_or("table name")?;
                if name != "meta" && !DOMAINS.contains(&name) {
                    assert_eq!(table(&conn, name)?, table(&source, name)?, "catalog {name}");
                }
            }
            assert_eq!(
                query(&conn, "SELECT * FROM meta WHERE key NOT IN ('journal_id','journal_seq') ORDER BY key")?,
                query(&source, "SELECT * FROM meta ORDER BY key")?
            );
        }
    }
    Ok(())
}

#[test]
fn each_tampered_pair_has_exactly_one_changed_sql_field() -> Result<()> {
    for version in 1..=4 {
        let healthy = Copy::new(&corpus().join(format!("v{version}-healthy")))?;
        let tampered = Copy::new(&corpus().join(format!("v{version}-tampered")))?;
        let left = healthy.db(false)?;
        let right = tampered.db(false)?;
        let names = query(
            &left,
            "SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
        )?;
        let mut differences = Vec::new();
        for row in names {
            let name = row[0].strip_prefix("t:").ok_or("name")?;
            let a = query(&left, &format!("SELECT * FROM {name} ORDER BY 1"))?;
            let b = query(&right, &format!("SELECT * FROM {name} ORDER BY 1"))?;
            assert_eq!(a.len(), b.len());
            for (row, (a, b)) in a.iter().zip(&b).enumerate() {
                assert_eq!(a.len(), b.len());
                for (col, (a, b)) in a.iter().zip(b).enumerate() {
                    if a != b {
                        differences.push((name.to_owned(), row, col, a.clone(), b.clone()));
                    }
                }
            }
        }
        assert_eq!(differences, vec![("track_user".to_owned(), 1, 1, "i:0".to_owned(), "i:1".to_owned())]);
        for file in ["device", "journal/snapshot", "journal/tail"] {
            assert_eq!(
                fs::read(corpus().join(format!("v{version}-healthy")).join(file))?,
                fs::read(corpus().join(format!("v{version}-tampered")).join(file))?
            );
        }
    }
    Ok(())
}

#[test]
fn committed_wal_changes_main_only_in_both_directions() -> Result<()> {
    for (name, with_wal) in [("wal-healthy", false), ("wal-tampered", true)] {
        assert!(!corpus().join(name).join("library.db-shm").exists());
        let main = Copy::new(&corpus().join(name))?;
        let pair = Copy::new(&corpus().join(name))?;
        fs::remove_file(main.0.join("library.db-wal"))?;
        let a = main.db(true)?;
        let b = pair.db(false)?;
        check(&a, 4, !with_wal)?;
        check(&b, 4, with_wal)?;
        assert_ne!(table(&a, "track_user")?, table(&b, "track_user")?);
        for table_name in DOMAINS.into_iter().filter(|n| *n != "track_user") {
            assert_eq!(table(&a, table_name)?, table(&b, table_name)?);
        }
    }
    Ok(())
}
