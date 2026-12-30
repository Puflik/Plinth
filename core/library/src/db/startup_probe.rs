//! Read-only inspection of captured SQLite bytes through a private disposable copy.
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags, OptionalExtension};

use super::JournalMark;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum ProjectionTable {
    TrackUser,
    PlayEvent,
    Playlist,
    PlaylistEntry,
    MergeDecision,
    Subscription,
    BlockEntry,
    Setting,
}
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum ProjectionValue {
    Null,
    Integer(i64),
    RealBits(u64),
    Text(String),
    Blob(Vec<u8>),
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupProjection {
    pub tables: BTreeMap<ProjectionTable, Vec<Vec<ProjectionValue>>>,
}
pub struct SqliteFiles {
    pub database: Vec<u8>,
    pub wal: Option<Vec<u8>>,
    pub shm: Option<Vec<u8>>,
}
pub struct StartupProbe {
    pub schema_version: u32,
    pub mark: Option<JournalMark>,
    pub projection: StartupProjection,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeError {
    Unsupported,
    Malformed,
    Incomplete,
    Access,
    ResourceLimit,
}

const MAX_BYTES: usize = 256 * 1024 * 1024;
const TABLES: [(ProjectionTable, &str, &str); 8] = [
    (ProjectionTable::TrackUser, "track_user", "track,liked,rating,play_count,last_played_at"),
    (
        ProjectionTable::PlayEvent,
        "play_event",
        "id,track,version,source,started_at,utc_offset_minutes,listened_ms,track_length_ms,skipped_at_ms,output,previous_track",
    ),
    (ProjectionTable::Playlist, "playlist", "id,name,kind,created_at"),
    (ProjectionTable::PlaylistEntry, "playlist_entry", "id,playlist,track,position,added_at"),
    (
        ProjectionTable::MergeDecision,
        "merge_decision",
        "id,track_low,track_high,verdict,by_user,basis,confidence,decided_at",
    ),
    (ProjectionTable::Subscription, "subscription", "artist,since"),
    (ProjectionTable::BlockEntry, "block_entry", "kind,target,since"),
    (ProjectionTable::Setting, "setting", "key,value"),
];

impl StartupProjection {
    /// Applies the same representation rules to independently obtained rows.
    pub fn canonicalize(&mut self) {
        use ProjectionTable::{Setting, TrackUser};
        use ProjectionValue::{Integer, Null, Text};
        for (table, _, _) in TABLES {
            self.tables.entry(table).or_default();
        }
        self.tables
            .entry(TrackUser)
            .or_default()
            .retain(|r| r.len() != 5 || r[1..] != [Integer(0), Null, Integer(0), Null]);
        let settings = self.tables.entry(Setting).or_default();
        settings.retain(|r| r.first() == Some(&Text("version_preference".into())));
        if settings.is_empty() {
            settings.push(vec![Text("version_preference".into()), Text("original".into())]);
        }
        for rows in self.tables.values_mut() {
            rows.sort();
        }
    }
}

/// The supplied path must not exist; SQLite never receives an original path.
pub fn probe_sqlite(files: &SqliteFiles, scratch: &Path) -> Result<StartupProbe, ProbeError> {
    let total = files
        .database
        .len()
        .checked_add(files.wal.as_ref().map_or(0, Vec::len))
        .and_then(|n| n.checked_add(files.shm.as_ref().map_or(0, Vec::len)))
        .ok_or(ProbeError::ResourceLimit)?;
    if total > MAX_BYTES {
        return Err(ProbeError::ResourceLimit);
    }
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(scratch).map_err(|_| ProbeError::Access)?;
    let result = probe_copy(files, scratch);
    // Only the directory atomically created by this call is ever removed.
    let cleanup = fs::remove_dir_all(scratch).map_err(|_| ProbeError::Access);
    match result {
        Err(e) => Err(e),
        Ok(value) => {
            cleanup?;
            Ok(value)
        }
    }
}

fn probe_copy(files: &SqliteFiles, scratch: &Path) -> Result<StartupProbe, ProbeError> {
    if files.database.len() < 100 || &files.database[..16] != b"SQLite format 3\0" {
        return Err(ProbeError::Malformed);
    }
    if let Some(wal) = &files.wal {
        validate_wal(wal)?;
    }
    let path = scratch.join("probe.db");
    fs::write(&path, &files.database).map_err(|_| ProbeError::Access)?;
    if let Some(wal) = &files.wal {
        fs::write(scratch.join("probe.db-wal"), wal).map_err(|_| ProbeError::Access)?;
    }
    if let Some(shm) = &files.shm {
        fs::write(scratch.join("probe.db-shm"), shm).map_err(|_| ProbeError::Access)?;
    }
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX)
        .map_err(sql_error)?;
    conn.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON; BEGIN;").map_err(sql_error)?;
    let version: u32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(sql_error)?;
    if version > 4 {
        return Err(ProbeError::Unsupported);
    }
    if version == 0 {
        return Err(ProbeError::Malformed);
    }
    validate_schema(&conn, version)?;
    let mut tables = BTreeMap::new();
    for (table, name, columns) in TABLES {
        let mut stmt = conn.prepare(&format!("SELECT {columns} FROM {name}")).map_err(sql_error)?;
        let mut cursor = stmt.query([]).map_err(sql_error)?;
        let mut rows = Vec::new();
        while let Some(row) = cursor.next().map_err(sql_error)? {
            let mut values = Vec::new();
            for i in 0..columns.split(',').count() {
                values.push(match row.get_ref(i).map_err(sql_error)? {
                    ValueRef::Null => ProjectionValue::Null,
                    ValueRef::Integer(v) => ProjectionValue::Integer(v),
                    ValueRef::Real(v) if v.is_finite() => {
                        ProjectionValue::RealBits(if v == 0.0 { 0.0_f64.to_bits() } else { v.to_bits() })
                    }
                    ValueRef::Text(v) => {
                        ProjectionValue::Text(std::str::from_utf8(v).map_err(|_| ProbeError::Malformed)?.into())
                    }
                    ValueRef::Blob(v) => ProjectionValue::Blob(v.to_vec()),
                    _ => return Err(ProbeError::Malformed),
                });
            }
            validate_row(&table, &values)?;
            rows.push(values);
        }
        tables.insert(table, rows);
    }
    let has_data = tables.iter().any(|(t, rows)| *t != ProjectionTable::Setting && !rows.is_empty())
        || tables[&ProjectionTable::Setting].iter().any(|r| r[0] == ProjectionValue::Text("version_preference".into()));
    let read_mark = |key| -> Result<Option<i64>, ProbeError> {
        conn.query_row("SELECT value FROM meta WHERE key=?1", [key], |r| r.get(0)).optional().map_err(sql_error)
    };
    let mark = match (read_mark("journal_id")?, read_mark("journal_seq")?) {
        (Some(journal), Some(seq)) if seq >= 0 => Some(JournalMark { journal, seq }),
        (Some(_), Some(_)) => return Err(ProbeError::Malformed),
        (None, None) if !has_data => None,
        _ => return Err(ProbeError::Incomplete),
    };
    let mut projection = StartupProjection { tables };
    projection.canonicalize();
    Ok(StartupProbe { schema_version: version, mark, projection })
}

fn sql_error(error: rusqlite::Error) -> ProbeError {
    match error {
        rusqlite::Error::SqliteFailure(e, _)
            if matches!(
                e.code,
                rusqlite::ErrorCode::OutOfMemory | rusqlite::ErrorCode::DiskFull | rusqlite::ErrorCode::TooBig
            ) =>
        {
            ProbeError::ResourceLimit
        }
        rusqlite::Error::SqliteFailure(e, _)
            if matches!(
                e.code,
                rusqlite::ErrorCode::CannotOpen
                    | rusqlite::ErrorCode::PermissionDenied
                    | rusqlite::ErrorCode::SystemIoFailure
            ) =>
        {
            ProbeError::Access
        }
        _ => ProbeError::Malformed,
    }
}

fn validate_schema(conn: &Connection, version: u32) -> Result<(), ProbeError> {
    // Inspect the same SQLite snapshot as user_version, including committed WAL.
    // Only known objects from later app migrations contradict an older version.
    if version < 2 {
        let has_scan_file: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name=?1 COLLATE NOCASE)",
                ["scan_file"],
                |r| r.get(0),
            )
            .map_err(sql_error)?;
        if has_scan_file {
            return Err(ProbeError::Malformed);
        }
    }
    if version < 3 {
        for table in ["track", "album"] {
            reject_future_columns(conn, table, &["title_sort", "artist_sort"])?;
        }
        reject_future_columns(conn, "artist", &["name_sort"])?;
        reject_future_columns(conn, "scan_file", &["folder"])?;
    }
    if version < 4 {
        for table in ["track", "album"] {
            reject_future_columns(conn, table, &["sort_artist_credit"])?;
        }
    }
    // These descriptions are read as text, never executed as migrations.
    let source = include_str!("migrations/m0001_initial.rs");
    let schema = source.split("const SCHEMA: &str = \"").nth(1).ok_or(ProbeError::Incomplete)?;
    for part in schema.split(") STRICT;") {
        let Some((_, definition)) = part.split_once("CREATE TABLE ") else { continue };
        let Some((table, body)) = definition.split_once(" (") else { continue };
        let mut expected = Vec::new();
        let primary_key = body.lines().find_map(|line| {
            line.trim().strip_prefix("PRIMARY KEY (").and_then(|key| key.split_once(')').map(|(key, _)| key))
        });
        for line in body.lines() {
            let mut words = line.split_whitespace();
            if let (Some(name), Some(kind)) = (words.next(), words.next().map(|kind| kind.trim_end_matches(',')))
                && matches!(kind, "TEXT" | "INTEGER" | "BLOB" | "REAL")
            {
                let pk = if line.contains("PRIMARY KEY") {
                    1
                } else {
                    primary_key
                        .and_then(|key| key.split(',').position(|component| component.trim() == name))
                        .map_or(0, |index| index as i64 + 1)
                };
                expected.push((name, kind, line.contains("NOT NULL") || pk != 0, pk));
            }
        }
        if version >= 3 {
            match table {
                "track" | "album" => {
                    expected.push(("title_sort", "TEXT", true, 0));
                    expected.push(("artist_sort", "TEXT", true, 0));
                }
                "artist" => expected.push(("name_sort", "TEXT", true, 0)),
                _ => {}
            }
        }
        if version >= 4 && matches!(table, "track" | "album") {
            expected.push(("sort_artist_credit", "TEXT", false, 0));
        }
        check_columns(conn, table, &expected)?;
    }
    if version >= 2 {
        let mut expected =
            vec![("source", "BLOB", true, 1), ("modified_at", "INTEGER", true, 0), ("size", "INTEGER", true, 0)];
        if version >= 3 {
            expected.push(("folder", "TEXT", true, 0));
        }
        check_columns(conn, "scan_file", &expected)?;
    }
    Ok(())
}

fn reject_future_columns(conn: &Connection, table: &str, forbidden: &[&str]) -> Result<(), ProbeError> {
    // xinfo also reports generated columns; SQLite identifiers ignore ASCII case.
    let mut statement = conn.prepare("SELECT name FROM pragma_table_xinfo(?1)").map_err(sql_error)?;
    let names = statement.query_map([table], |r| r.get::<_, String>(0)).map_err(sql_error)?;
    for name in names {
        let name = name.map_err(sql_error)?;
        if forbidden.iter().any(|column| name.eq_ignore_ascii_case(column)) {
            return Err(ProbeError::Malformed);
        }
    }
    Ok(())
}

fn check_columns(conn: &Connection, table: &str, expected: &[(&str, &str, bool, i64)]) -> Result<(), ProbeError> {
    let kind: Option<String> = conn
        .query_row("SELECT type FROM sqlite_schema WHERE name=?1", [table], |r| r.get(0))
        .optional()
        .map_err(sql_error)?;
    match kind.as_deref() {
        None => return Err(ProbeError::Incomplete),
        Some("table") => {}
        _ => return Err(ProbeError::Malformed),
    }
    let strict: bool = conn
        .query_row("SELECT strict FROM pragma_table_list(?1) WHERE schema='main' AND name=?1", [table], |r| r.get(0))
        .map_err(sql_error)?;
    if !strict {
        return Err(ProbeError::Malformed);
    }
    let mut statement = conn.prepare(&format!("PRAGMA table_info({table})")).map_err(sql_error)?;
    let actual = statement
        .query_map([], |r| {
            Ok((r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, bool>(3)?, r.get::<_, i64>(5)?))
        })
        .map_err(sql_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_error)?;
    for (name, kind, not_null, pk) in expected {
        match actual.iter().find(|(n, ..)| n == name) {
            None => return Err(ProbeError::Incomplete),
            Some((_, actual_kind, actual_not_null, actual_pk))
                if actual_kind != kind || actual_not_null != not_null || actual_pk != pk =>
            {
                return Err(ProbeError::Malformed);
            }
            _ => {}
        }
    }
    if actual.iter().filter(|(_, _, _, pk)| *pk != 0).count()
        != expected.iter().filter(|(_, _, _, pk)| *pk != 0).count()
    {
        return Err(ProbeError::Malformed);
    }
    Ok(())
}

fn validate_row(table: &ProjectionTable, r: &[ProjectionValue]) -> Result<(), ProbeError> {
    use ProjectionTable::*;
    use ProjectionValue::{Blob, Integer, Null, RealBits, Text};
    let types: &[&str] = match table {
        TrackUser => &["B", "I", "I?", "I", "I?"],
        PlayEvent => &["B", "B", "B?", "B?", "I", "I", "I", "I?", "I?", "T", "B?"],
        Playlist => &["B", "T", "T", "I"],
        PlaylistEntry => &["B", "B", "B", "T", "I"],
        MergeDecision => &["B", "B", "B", "T", "I", "T?", "R?", "I"],
        Subscription => &["B", "I"],
        BlockEntry => &["T", "B", "I"],
        Setting => &["T", "T"],
    };
    for (v, ty) in r.iter().zip(types) {
        let valid = match v {
            Null => ty.ends_with('?'),
            Blob(b) => ty.starts_with('B') && b.len() == 16,
            Integer(_) => ty.starts_with('I'),
            Text(_) => ty.starts_with('T'),
            RealBits(_) => ty.starts_with('R'),
        };
        if !valid {
            return Err(ProbeError::Malformed);
        }
    }
    let enum_at = |i: usize, choices: &[&str]| matches!(&r[i], Text(v) if choices.contains(&v.as_str()));
    let valid = match table {
        TrackUser => {
            matches!(r[1], Integer(0 | 1)) && matches!(r[2], Null | Integer(1..=5)) && matches!(r[3], Integer(0..))
        }
        Playlist => enum_at(2, &["manual"]),
        PlaylistEntry => matches!(&r[3], Text(v) if v.parse::<plinth_types::Position>().is_ok()),
        PlayEvent => {
            enum_at(9, &["speaker", "headphones", "bluetooth", "car", "cast", "unknown"])
                && matches!(r[5], Integer(v) if i16::try_from(v).is_ok())
                && matches!(r[6], Integer(0..))
                && matches!(r[7], Null | Integer(0..))
                && matches!(r[8], Null | Integer(0..))
        }
        MergeDecision => {
            let confidence = match r[6] {
                RealBits(b) => (0.0..=1.0).contains(&f64::from_bits(b)),
                Null => r[4] == Integer(1),
                _ => false,
            };
            r[1] < r[2]
                && enum_at(3, &["merge", "split"])
                && matches!(r[4], Integer(0 | 1))
                && (r[5] == Null || enum_at(5, &["mbid", "fingerprint", "normalized"]))
                && confidence
                && (r[4] == Integer(1) || r[5] != Null)
        }
        BlockEntry => enum_at(0, &["track", "artist"]),
        Setting => r[0] != Text("version_preference".into()) || enum_at(1, &["original", "clean", "any"]),
        Subscription => true,
    };
    if valid { Ok(()) } else { Err(ProbeError::Malformed) }
}

fn be32(bytes: &[u8]) -> u32 {
    u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}
fn checksum(bytes: &[u8], little: bool, mut sum: (u32, u32)) -> (u32, u32) {
    for pair in bytes.as_chunks::<8>().0 {
        let word = |b: &[u8]| if little { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) } else { be32(b) };
        sum.0 = sum.0.wrapping_add(word(&pair[..4])).wrapping_add(sum.1);
        sum.1 = sum.1.wrapping_add(word(&pair[4..])).wrapping_add(sum.0);
    }
    sum
}

fn validate_wal(wal: &[u8]) -> Result<(), ProbeError> {
    if wal.is_empty() {
        return Ok(());
    }
    if wal.len() < 32 {
        return Err(ProbeError::Incomplete);
    }
    let little = match be32(wal) {
        0x377f0682 => true,
        0x377f0683 => false,
        _ => return Err(ProbeError::Malformed),
    };
    if be32(&wal[4..]) != 3_007_000 {
        return Err(ProbeError::Unsupported);
    }
    let page = usize::try_from(be32(&wal[8..])).map_err(|_| ProbeError::Malformed)?;
    if !(512..=65536).contains(&page) || !page.is_power_of_two() {
        return Err(ProbeError::Malformed);
    }
    let mut sum = checksum(&wal[..24], little, (0, 0));
    if sum != (be32(&wal[24..]), be32(&wal[28..])) {
        return Err(ProbeError::Malformed);
    }
    let mut rest = &wal[32..];
    while !rest.is_empty() {
        if rest.len() < 24 {
            return Err(ProbeError::Incomplete);
        }
        // Salt alone does not distinguish RESTART residue from a damaged
        // current frame: its checksum excludes salt and still links it to us.
        if rest[8..16] != wal[16..24] {
            if rest.len() >= 24 + page {
                let frame_sum = checksum(&rest[..8], little, sum);
                let frame_sum = checksum(&rest[24..24 + page], little, frame_sum);
                if frame_sum == (be32(&rest[16..]), be32(&rest[20..])) {
                    return Err(ProbeError::Malformed);
                }
            }
            return Ok(());
        }
        if rest.len() < 24 + page {
            return Err(ProbeError::Incomplete);
        }
        if be32(rest) == 0 {
            return Err(ProbeError::Malformed);
        }
        sum = checksum(&rest[..8], little, sum);
        sum = checksum(&rest[24..24 + page], little, sum);
        if sum != (be32(&rest[16..]), be32(&rest[20..])) {
            return Err(ProbeError::Malformed);
        }
        rest = &rest[24 + page..];
    }
    Ok(())
}
