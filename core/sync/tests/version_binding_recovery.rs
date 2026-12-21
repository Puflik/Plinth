//! Independently executable controls for the journal/catalogue recovery boundary.
//! These use the existing scanner fixture, not the new Core binding API.

mod common;

#[cfg(test)]
mod tests {
    use std::fs;

    use crate::common::{Scratch, Song, dump, play, playlist, scan, track_at};
    use plinth_library::db::{Database, IntegrityCheck};
    use plinth_library::model::{PlaylistEntry, Source, Track, Version};
    use plinth_sync::journal::{Journal, Op, catch_up, rebuild, record_and_project};
    use plinth_sync::mirror::{copy_of, restore};
    use plinth_types::{CoreError, DeviceId, PlaylistEntryId, Position, Timestamp};

    const A: Song = Song {
        path: "/local-only/Original.wav",
        title: "Original",
        artist: "Band",
        album: None,
        duration_ms: Some(40_000),
    };

    type Versions = Vec<(Version, Vec<Source>)>;
    type Catalog = Vec<(Track, Versions)>;

    fn catalog(db: &Database) -> Catalog {
        db.track_passports()
            .unwrap()
            .iter()
            .map(|passport| {
                let track = db.track(passport.track).unwrap().unwrap();
                let versions = db
                    .versions_of(track.id)
                    .unwrap()
                    .into_iter()
                    .map(|version| {
                        let sources = db.sources_of(version.id).unwrap();
                        (version, sources)
                    })
                    .collect();
                (track, versions)
            })
            .collect()
    }

    fn fixture() -> (Scratch, Database, Journal) {
        let dir = Scratch::new();
        let db = Database::open(&dir.db(), IntegrityCheck::Now).unwrap().db;
        scan(&db, &[A]);
        let a = track_at(&db, A);
        let version = db.versions_of(a).unwrap()[0].id;
        let source = db.sources_of(version).unwrap()[0].id;
        let mut event = play(a, 1_797_800_000_000, 30, Some(40));
        event.version = Some(version);
        event.source = Some(source);
        let road = playlist("Recovery");
        let entry = PlaylistEntry {
            id: PlaylistEntryId::new(),
            playlist: road.id,
            track: a,
            position: Position::first(),
            added_at: Timestamp::from_millis(1_797_800_000_000),
        };
        let mut journal = Journal::open(&dir.journal(), DeviceId::new()).unwrap();
        for op in [Op::Like { track: a }, Op::CreatePlaylist(road), Op::AddEntry(entry), Op::Play(event)] {
            record_and_project(&mut journal, &db, &op).unwrap();
        }
        (dir, db, journal)
    }

    #[test]
    fn projection_rebuild_and_reopen_preserve_original_catalog_and_history_links() {
        let (dir, db, journal) = fixture();
        let (users, old_catalog) = (dump(&db), catalog(&db));
        rebuild(&journal, &db).unwrap();
        assert_eq!(dump(&db), users);
        assert_eq!(catalog(&db), old_catalog);
        drop(db);
        let db = Database::open(&dir.db(), IntegrityCheck::Now).unwrap().db;
        assert_eq!(dump(&db), users);
        assert_eq!(catalog(&db), old_catalog);
        assert!(db.integrity_problems().unwrap().is_empty());
    }

    #[test]
    fn full_catalog_loss_or_corruption_restores_events_but_not_original_source_ids() {
        for corrupt in [false, true] {
            let (dir, db, journal) = fixture();
            let users = dump(&db);
            let old_version = users.plays[0].version.unwrap();
            let old_source = users.plays[0].source.unwrap();
            drop(db);
            if corrupt {
                fs::write(dir.db(), b"broken SQLite").unwrap();
            } else {
                fs::remove_file(dir.db()).unwrap();
            }
            let opened = Database::open(&dir.db(), IntegrityCheck::Now).unwrap();
            if corrupt {
                let saved = opened.recovery.as_ref().unwrap();
                assert_eq!(fs::read(&saved.quarantined).unwrap(), b"broken SQLite");
            }
            let db = opened.db;
            catch_up(&journal, &db).unwrap();
            assert_eq!(dump(&db), users, "immutable event and playlist entry IDs survive");
            assert!(catalog(&db).is_empty());
            assert_eq!(db.track_of_version(old_version).unwrap(), None);
            assert!(db.sources_of(old_version).unwrap().iter().all(|s| s.id != old_source));
            assert!(db.integrity_problems().unwrap().is_empty(), "FK check alone cannot prove history resolves");
        }
    }

    #[test]
    fn a_mirror_preserves_user_ids_and_does_not_transport_local_catalog_sources() {
        let (_source_dir, source_db, source_journal) = fixture();
        let users = dump(&source_db);
        let copy = copy_of(&source_journal, Timestamp::from_millis(1_797_800_100_000));
        let dest = Scratch::new();
        let db = Database::open(&dest.db(), IntegrityCheck::Now).unwrap().db;
        let mut journal = Journal::open(&dest.journal(), DeviceId::new()).unwrap();
        restore(&mut journal, &db, &[&copy]).unwrap();
        assert_eq!(dump(&db), users);
        assert!(db.known_local_files().unwrap().is_empty());
        let mark = journal.mark();
        restore(&mut journal, &db, &[&copy]).unwrap();
        assert_eq!(dump(&db), users);
        assert_eq!(journal.mark(), mark);
        let bad = b"not a mirror";
        let restored = restore(&mut journal, &db, &[bad]).unwrap();
        assert_eq!(restored.unreadable, 1);
        assert_eq!(dump(&db), users);
    }

    #[test]
    fn failed_sqlite_transaction_rolls_back_catalog_without_touching_user_data() {
        let (_dir, db, journal) = fixture();
        let (users, old_catalog, mark) = (dump(&db), catalog(&db), journal.mark());
        let a = track_at(&db, A);
        let result: Result<(), CoreError> = db.in_transaction(|db| {
            db.delete_track(a)?;
            Err(CoreError::storage("test: injected rollback before commit"))
        });
        assert!(matches!(result, Err(CoreError::Storage { .. })));
        assert_eq!(catalog(&db), old_catalog);
        assert_eq!(dump(&db), users);
        assert_eq!(journal.mark(), mark);
        assert!(db.integrity_problems().unwrap().is_empty());
    }
}
