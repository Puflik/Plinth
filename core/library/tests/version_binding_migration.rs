//! Existing-schema control: migration cannot rewrite historical/catalogue identities.
//! No fixture is modified and no binding table layout is presumed by these tests.

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use plinth_library::db::{Database, IntegrityCheck};
    use plinth_types::DeviceId;
    use rusqlite::types::Value;
    use rusqlite::{Connection, OpenFlags};

    struct Scratch(std::path::PathBuf);

    impl Scratch {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("plinth-binding-migration-{}", DeviceId::new()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn identities(path: &Path) -> Vec<Vec<Vec<Value>>> {
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        [
            "SELECT id, title, artist_credit, added_at FROM track ORDER BY id",
            "SELECT id, track FROM version ORDER BY id",
            "SELECT id, version, local_uri, provider, external_id FROM source ORDER BY id",
            "SELECT id, playlist, track, added_at FROM playlist_entry ORDER BY id",
            "SELECT id, track, version, source FROM play_event ORDER BY id",
        ]
        .iter()
        .map(|sql| {
            let mut query = db.prepare(sql).unwrap();
            let count = query.column_count();
            query
                .query_map([], |row| (0..count).map(|i| row.get::<_, Value>(i)).collect())
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        })
        .collect()
    }

    #[test]
    fn every_existing_schema_keeps_exact_owner_ids_and_old_event_links_on_migration() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/db");
        // Frozen old schemas; the implementation must add v5 coverage separately.
        for version in 1..=4 {
            let dir = Scratch::new();
            let path = dir.0.join("library.db");
            fs::copy(root.join(format!("v{version}.db")), &path).unwrap();
            let before = identities(&path);
            assert_eq!(before[0].len(), 3);
            let opened = Database::open(&path, IntegrityCheck::Now).unwrap();
            assert!(opened.recovery.is_none());
            assert!(opened.db.integrity_problems().unwrap().is_empty());
            drop(opened);
            assert_eq!(identities(&path), before);
            drop(Database::open(&path, IntegrityCheck::Now).unwrap());
            assert_eq!(identities(&path), before);
        }
    }

    #[test]
    fn refusing_a_future_schema_preserves_all_database_and_media_bytes() {
        let dir = Scratch::new();
        let path = dir.0.join("library.db");
        drop(Database::open(&path, IntegrityCheck::Now).unwrap());
        let db = Connection::open(&path).unwrap();
        db.pragma_update(None, "user_version", i32::MAX).unwrap();
        drop(db);
        let media = dir.0.join("B.wav");
        fs::write(&media, b"untouched media").unwrap();
        let before = fs::read(&path).unwrap();
        assert!(Database::open(&path, IntegrityCheck::Now).is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
        assert_eq!(fs::read(&media).unwrap(), b"untouched media");
        assert!(
            !fs::read_dir(&dir.0)
                .unwrap()
                .any(|entry| { entry.unwrap().file_name().to_string_lossy().contains("corrupt") })
        );
    }
}
