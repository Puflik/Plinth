//! SQL half of tools/make_startup_schema_pairs.sh; never opens source fixtures.
use rusqlite::{Connection, types::ValueRef};
use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const TABLES: [&str; 8] = [
    "track_user",
    "playlist",
    "playlist_entry",
    "play_event",
    "merge_decision",
    "subscription",
    "block_entry",
    "setting",
];

fn rows(conn: &Connection, table: &str) -> Result<Vec<String>> {
    let mut statement = conn.prepare(&format!("SELECT * FROM {table} ORDER BY 1"))?;
    let width = statement.column_count();
    let values = statement
        .query_map([], |row| {
            (0..width)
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
                .map(|v| v.join("|"))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(values)
}

// Handwritten recipe: no expected field is obtained from catch_up/inspect/rebuild.
fn expected() -> Vec<Vec<String>> {
    let id = |n: u8| format!("b:{n:032x}");
    vec![
        vec![format!("{}|i:1|n|i:1|i:1800000002000", id(1)), format!("{}|i:0|i:4|i:0|n", id(2))],
        vec![format!("{}|t:Schema pair 🎧|t:manual|i:1800000000000", id(3))],
        vec![
            format!("{}|{}|{}|t:80|i:1800000000000", id(4), id(3), id(1)),
            format!("{}|{}|{}|t:8180|i:1800000001000", id(5), id(3), id(2)),
        ],
        vec![format!("{}|{}|n|n|i:1800000002000|i:330|i:120000|i:240000|n|t:headphones|{}", id(6), id(1), id(2))],
        vec![format!("{}|{}|{}|t:split|i:0|t:fingerprint|r:0.625|i:1800000003000", id(7), id(1), id(2))],
        vec![format!("{}|i:1800000004000", id(8))],
        vec![format!("t:track|{}|i:1800000005000", id(2))],
        vec!["t:version_preference|t:clean".to_owned()],
    ]
}

fn copy_journal(seed: &Path, dest: &Path) -> Result<()> {
    fs::create_dir(dest.join("journal"))?;
    for name in ["device", "journal/snapshot", "journal/tail"] {
        fs::copy(seed.join(name), dest.join(name))?;
    }
    Ok(())
}

fn make_pair(seed: &Path, source: &Path, out: &Path, tampered: bool) -> Result<()> {
    fs::create_dir(out)?;
    fs::copy(source, out.join("library.db"))?;
    copy_journal(seed, out)?;
    let mut db = Connection::open(out.join("library.db"))?;
    db.execute_batch("PRAGMA foreign_keys=ON;")?;
    db.execute("ATTACH DATABASE ?1 AS seed", [seed.join("library.db").to_string_lossy().as_ref()])?;
    let tx = db.transaction()?;
    for table in [
        "playlist_entry",
        "playlist",
        "track_user",
        "play_event",
        "merge_decision",
        "subscription",
        "block_entry",
        "setting",
    ] {
        tx.execute(&format!("DELETE FROM {table}"), [])?;
    }
    for table in TABLES {
        tx.execute(&format!("INSERT INTO {table} SELECT * FROM seed.{table}"), [])?;
    }
    tx.execute("INSERT OR REPLACE INTO meta SELECT * FROM seed.meta WHERE key IN ('journal_id','journal_seq')", [])?;
    if tampered {
        tx.execute("UPDATE track_user SET liked=1 WHERE track=x'00000000000000000000000000000002'", [])?;
    }
    tx.commit()?;
    db.execute_batch("DETACH DATABASE seed;")?;
    if rows(&db, "pragma_foreign_key_check")? != Vec::<String>::new() {
        return Err("foreign key violation".into());
    }
    Ok(())
}

fn make_wal(seed: &Path, source: &Path, out: &Path, main_liked: bool) -> Result<()> {
    let staging = out.with_extension("staging");
    make_pair(seed, source, &staging, main_liked)?;
    let conn = Connection::open(staging.join("library.db"))?;
    conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0; PRAGMA wal_checkpoint(TRUNCATE);")?;
    // COMMIT while this sole connection remains open and stationary during copying.
    conn.execute_batch(&format!(
        "BEGIN; UPDATE track_user SET liked={} WHERE track=x'00000000000000000000000000000002'; COMMIT;",
        i32::from(!main_liked)
    ))?;
    fs::create_dir(out)?;
    copy_journal(seed, out)?;
    for name in ["library.db", "library.db-wal"] {
        fs::copy(staging.join(name), out.join(name))?;
    }
    if out.join("library.db-shm").exists() {
        return Err("SHM must not be copied".into());
    }
    drop(conn);
    fs::remove_dir_all(staging)?;
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if args.len() != 3 {
        return Err("expected SEED SOURCE_FIXTURES NEW_OUTPUT".into());
    }
    let (seed, sources, out) = (&args[0], &args[1], &args[2]);
    if out.exists() {
        return Err("refusing to overwrite output".into());
    }
    let db = Connection::open_with_flags(seed.join("library.db"), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut contract = String::new();
    for (table, wanted) in TABLES.into_iter().zip(expected()) {
        let actual = rows(&db, table)?;
        if actual != wanted {
            return Err(format!("seed contract {table}: {actual:?} != {wanted:?}").into());
        }
        contract.push_str(&format!("{table}: {wanted:?}\n"));
    }
    let mark = fs::read_to_string(seed.join("seed-mark.txt"))?;
    let mark_values = mark.split_whitespace().map(str::parse::<i64>).collect::<std::result::Result<Vec<_>, _>>()?;
    let sql_mark: (i64, i64) = db.query_row(
        "SELECT j.value,s.value FROM meta j,meta s WHERE j.key='journal_id' AND s.key='journal_seq'",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if mark_values != [sql_mark.0, sql_mark.1] {
        return Err("seed marks differ".into());
    }
    drop(db);
    fs::create_dir_all(out)?;
    for version in 1..=4 {
        for tampered in [false, true] {
            make_pair(
                seed,
                &sources.join(format!("v{version}.db")),
                &out.join(format!("v{version}-{}", if tampered { "tampered" } else { "healthy" })),
                tampered,
            )?;
        }
    }
    make_wal(seed, &sources.join("v4.db"), &out.join("wal-healthy"), true)?;
    make_wal(seed, &sources.join("v4.db"), &out.join("wal-tampered"), false)?;
    let mut launches = String::new();
    for version in 1..=4 {
        let db = Connection::open_with_flags(
            format!("file:{}?mode=ro&immutable=1", out.join(format!("v{version}-healthy/library.db")).display()),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI,
        )?;
        let value: i64 = db.query_row("SELECT value FROM meta WHERE key='launches'", [], |r| r.get(0))?;
        launches.push_str(&format!("{version} {value}\n"));
    }
    fs::write(out.join("initial-launches.txt"), launches)?;
    fs::write(out.join("marks.txt"), mark)?;
    fs::write(out.join("expected-rows.txt"), contract)?;
    fs::write(
        out.join("MANIFEST.md"),
        "# Synthetic schema-pair corpus\n\nRecipe: fixed UUID suffixes X=1, Y=2, playlist=3, entries=4/5, play=6, decision=7, artist=8, device=9. All UUIDs have a zero prefix. First batch: Like X, Like Y, Unlike Y, create manual playlist Schema pair 🎧 at 1800000000000, add X at position 80 and time 1800000000000, add Y at 8180 and 1800000001000. Compact snapshot. Tail batch at 1800000006000: rate Y=4, play X (120000/240000 ms, offset 330, headphones, previous Y, NULL version/source/skipped_at), split X/Y automatically by fingerprint confidence REAL 0.625, subscribe artist at 1800000004000, block Y at 1800000005000, set version_preference=clean. Play time 1800000002000; decision time 1800000003000. X count=1 and last_played_at=1800000002000; Y count=0 and NULL last_played_at.\n\nmarks.txt records the seed journal_id and seq; journal identity is random on regeneration. Device and recipe entity IDs are fixed. Byte equality across regenerations is not required: equality of this complete logical projection and metadata contract is required. All ten pairs share device/snapshot/tail. expected-rows.txt records every typed field in SQL column order, including NULL and REAL. Independent tests contain their own handwritten expectations.\n\nv1–4 are copies of core/library/tests/fixtures/db/v1.db through v4.db at 746a90104a5b116ddb4e61fdf7b57d5fc61a1fd6. Schema, catalog and launches remain original; eight projection tables are replaced transactionally, journal marks copied from the verified seed. Tampered pairs differ only in liked Y: 0 to 1. WAL uses v4: main-only healthy-WAL is tampered, committed WAL restores liked Y=0; main-only tampered-WAL is healthy, committed WAL sets liked Y=1. Autocheckpoint disabled, baseline TRUNCATE checkpoint, COMMIT then DB+WAL copied with a live stationary connection; SHM omitted.\n\nReproduce from repository root: bash tools/make_startup_schema_pairs.sh /absolute/path/to/NEW_OUTPUT. Rust/cargo 1.98.1, offline locked, debug info disabled. build-artifacts.txt records exact commands and paths from cargo compiler-artifact JSON; no glob selection. Source fixtures are never opened by the maker. To compare regeneration, rerun into a new directory and use the independent logical corpus test against temporary copies (never point it at source SQLite files).\n",
    )?;
    println!("created {}", out.display());
    Ok(())
}
