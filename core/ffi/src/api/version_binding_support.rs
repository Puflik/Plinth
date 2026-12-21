//! Independent fixture for the protected version-binding tests.

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use plinth_library::db::query::{PlaylistRow, TrackSort};
use plinth_library::model::{
    AudioSpec, OutputDevice, PlayEvent, Playlist, SourceLocation, Track, TrackUserData, Version,
};
use plinth_library::scan::{FolderConfig, ScanProgress, ScanReport};
use plinth_types::{CoreError, SourceId, Timestamp, TrackId, VersionId};

use super::super::scan_api::ScanListener;
use crate::Core;
use crate::testing::Scratch;
use crate::types::{NewPlay, PlaylistItem};

pub(super) struct Quiet;

impl ScanListener for Quiet {
    fn progress(&self, _progress: ScanProgress) -> bool {
        true
    }
}

fn chunk(target: &mut Vec<u8>, id: &[u8; 4], bytes: &[u8]) {
    target.extend_from_slice(id);
    target.extend_from_slice(&u32::try_from(bytes.len()).unwrap().to_le_bytes());
    target.extend_from_slice(bytes);
    if bytes.len() % 2 == 1 {
        target.push(0);
    }
}

pub(super) fn wav(path: &Path, title: &str) {
    let mut format = Vec::new();
    format.extend_from_slice(&1_u16.to_le_bytes());
    format.extend_from_slice(&1_u16.to_le_bytes());
    format.extend_from_slice(&8_000_u32.to_le_bytes());
    format.extend_from_slice(&16_000_u32.to_le_bytes());
    format.extend_from_slice(&2_u16.to_le_bytes());
    format.extend_from_slice(&16_u16.to_le_bytes());
    let mut info = b"INFO".to_vec();
    chunk(&mut info, b"INAM", format!("{title}\0").as_bytes());
    chunk(&mut info, b"IART", b"Binding Tests\0");
    let mut body = b"WAVE".to_vec();
    chunk(&mut body, b"fmt ", &format);
    chunk(&mut body, b"LIST", &info);
    chunk(&mut body, b"data", &vec![0; 8_000 * 2 * 40]);
    let mut file = b"RIFF".to_vec();
    file.extend_from_slice(&u32::try_from(body.len()).unwrap().to_le_bytes());
    file.extend_from_slice(&body);
    fs::write(path, file).unwrap();
}

/// Availability and last_checked_at may change during a real scan; ownership must not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SourceLink {
    pub(super) id: SourceId,
    pub(super) version: VersionId,
    pub(super) location: SourceLocation,
    audio: AudioSpec,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Catalog(pub(super) Vec<(Track, VersionSources)>);

type VersionSources = Vec<(Version, Vec<SourceLink>)>;

impl Catalog {
    pub(super) fn read(core: &Core) -> Self {
        core.with(|state| {
            let mut tracks = Vec::new();
            // Includes tracks with zero versions and versions with zero sources.
            for passport in state.db.track_passports()? {
                let track = state.db.track(passport.track)?.unwrap();
                let mut versions = Vec::new();
                for version in state.db.versions_of(track.id)? {
                    let sources = state
                        .db
                        .sources_of(version.id)?
                        .into_iter()
                        .map(|source| SourceLink {
                            id: source.id,
                            version: source.version,
                            location: source.location,
                            audio: source.audio,
                        })
                        .collect();
                    versions.push((version, sources));
                }
                tracks.push((track, versions));
            }
            Ok(Self(tracks))
        })
        .unwrap()
    }

    pub(super) fn version_at(&self, track: TrackId, uri: &str) -> VersionId {
        let (_, versions) = self.0.iter().find(|(row, _)| row.id == track).unwrap();
        let found: Vec<_> = versions
            .iter()
            .filter(|(_, sources)| {
                sources.iter().any(|source| source.location == SourceLocation::Local { uri: uri.to_owned() })
            })
            .collect();
        assert_eq!(found.len(), 1, "one version must own the URI");
        found[0].0.id
    }

    pub(super) fn assert_recovers_assignment(&self, bound: &Self, a: TrackId, complete: bool) {
        let assigned = bound.0.iter().find(|(t, _)| t.id == a).unwrap();
        assert_eq!(self.0.iter().find(|(t, _)| t.id == a), Some(assigned));
        for (track, versions) in &self.0 {
            let (_, old_versions) =
                bound.0.iter().find(|(t, _)| t.id == track.id).expect("recovery must not introduce hidden track IDs");
            if track.id != a {
                // Neighboring files are rescanned: their local IDs are not backed up.
                // Once present, each still has exactly its one original path and no extra rows.
                assert_eq!(versions.len(), 1);
                assert_eq!(versions[0].0.track, track.id);
                assert_eq!(versions[0].1.len(), 1);
                assert_eq!(versions[0].1[0].version, versions[0].0.id);
                assert_eq!(versions[0].1[0].location, old_versions[0].1[0].location);
            }
        }
        if complete {
            assert_eq!(self.0.len(), bound.0.len());
        }
    }

    pub(super) fn assert_extends_by_one(&self, before: &Self, a: TrackId, selected: VersionId, b: &str) {
        assert_eq!(self.0.len(), before.0.len(), "no extra tracks, including hidden ones");
        for (old_track, old_versions) in &before.0 {
            let (track, versions) = self.0.iter().find(|(t, _)| t.id == old_track.id).unwrap();
            assert_eq!(track, old_track, "B tags must not overwrite A's passport");
            for old in old_versions {
                assert_eq!(versions.iter().find(|(v, _)| v.id == old.0.id), Some(old));
            }
            if track.id == a {
                assert_eq!(versions.len(), old_versions.len() + 1);
                let (version, sources) = versions.iter().find(|(v, _)| v.id == selected).unwrap();
                assert_eq!(version.track, a);
                assert_eq!(sources.len(), 1);
                assert_eq!(sources[0].version, selected);
                assert_eq!(sources[0].location, SourceLocation::Local { uri: b.to_owned() });
                assert!(!old_versions.iter().any(|(v, _)| v.id == selected));
                let old_source_ids: Vec<_> =
                    before.0.iter().flat_map(|(_, vs)| vs.iter()).flat_map(|(_, ss)| ss.iter().map(|s| s.id)).collect();
                assert!(!old_source_ids.contains(&sources[0].id));
            } else {
                assert_eq!(versions, old_versions);
            }
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct UserSnapshot {
    playlists: Vec<Playlist>,
    entries: Vec<PlaylistItem>,
    events: Vec<PlayEvent>,
    users: Vec<TrackUserData>,
}

pub(super) struct Case {
    pub(super) data: Scratch,
    pub(super) volume: Scratch,
    pub(super) outside: Scratch,
    pub(super) uris: [String; 3],
    pub(super) b: String,
    pub(super) tracks: [TrackId; 3],
    playlist: Playlist,
    users: UserSnapshot,
    pub(super) original: Catalog,
    original_rows: Vec<PlaylistRow>,
    bytes: Vec<(String, Vec<u8>)>,
}

impl Case {
    pub(super) fn new() -> (Self, Arc<Core>) {
        let (data, volume, outside) = (Scratch::new(), Scratch::new(), Scratch::new());
        fs::create_dir_all(volume.0.join("Music")).unwrap();
        fs::create_dir_all(&outside.0).unwrap();
        let uris = ["Before", "Original A", "After"].map(|title| {
            let path = volume.0.join("Music").join(format!("{title}.wav"));
            wav(&path, title);
            path.to_string_lossy().into_owned()
        });
        let b_path = outside.0.join("B.wav");
        // Deliberately different metadata: protects A from scanner updates using B tags.
        wav(&b_path, "Different recording B");
        let b = b_path.to_string_lossy().into_owned();
        let bytes = uris.iter().chain([&b]).map(|uri| (uri.clone(), fs::read(uri).unwrap())).collect();
        let core = Core::open(data.path()).unwrap();
        let report = core.scan(vec![volume.path()], FolderConfig::default(), Arc::new(Quiet)).unwrap();
        assert_eq!((report.added, report.found, report.unreadable_files), (3, 3, 0));
        let tracks = uris.clone().map(|uri| core.track_at(uri).unwrap().unwrap());
        let playlist = core.create_playlist("Binding identity".to_owned()).unwrap();
        for track in tracks {
            core.add_to_playlist(playlist.id, track, None).unwrap();
        }
        core.like(tracks[1]).unwrap();
        let original = Catalog::read(&core);
        let version = original.version_at(tracks[1], &uris[1]);
        let source = core.with(|state| Ok(state.db.sources_of(version)?[0].id)).unwrap();
        core.record_play(NewPlay {
            track: tracks[1],
            version: Some(version),
            source: Some(source),
            started_at: Timestamp::from_millis(1_797_800_000_000),
            utc_offset_minutes: 300,
            listened: Duration::from_secs(30),
            track_length: Some(Duration::from_secs(40)),
            skipped_at: None,
            output: OutputDevice::Headphones,
            previous_track: Some(tracks[0]),
        })
        .unwrap();
        let users = Self::snapshot(&core, &playlist, &tracks);
        let original_rows = core.playlist_tracks(playlist.id).unwrap();
        let case = Self { data, volume, outside, uris, b, tracks, playlist, users, original, original_rows, bytes };
        case.assert_users(&core);
        case.assert_row(&core, Some(&case.uris[1]));
        (case, core)
    }

    fn snapshot(core: &Core, playlist: &Playlist, tracks: &[TrackId; 3]) -> UserSnapshot {
        UserSnapshot {
            playlists: core.playlists().unwrap(),
            entries: core.playlist_items(playlist.id).unwrap(),
            events: core.recent_plays(u32::MAX).unwrap(),
            users: tracks.iter().map(|track| core.user_data(*track).unwrap()).collect(),
        }
    }

    pub(super) fn assert_users(&self, core: &Core) {
        assert_eq!(Self::snapshot(core, &self.playlist, &self.tracks), self.users);
        assert_eq!(core.user_data(self.a()).unwrap().play_count, 1);
    }

    pub(super) fn assert_history_resolves(&self, core: &Core) {
        self.assert_users(core);
        core.with(|state| {
            for event in &self.users.events {
                let version = event.version.unwrap();
                assert_eq!(state.db.track_of_version(version)?, Some(event.track));
                let sources = state.db.sources_of(version)?;
                let source = sources.iter().find(|s| Some(s.id) == event.source).unwrap();
                assert_eq!(source.version, version);
                assert_eq!(source.location, SourceLocation::Local { uri: self.uris[1].clone() });
            }
            Ok(())
        })
        .unwrap();
    }

    pub(super) fn assert_row(&self, core: &Core, uri: Option<&str>) {
        self.assert_users(core);
        let rows = core.playlist_tracks(self.playlist.id).unwrap();
        assert_eq!(rows.len(), 3, "an explicitly assigned track remains visible when files disappear");
        for (row, old) in rows.iter().zip(&self.original_rows) {
            assert_eq!((row.entry, row.track.id), (old.entry, old.track.id));
            assert_eq!((&row.track.title, &row.track.artist_credit), (&old.track.title, &old.track.artist_credit));
        }
        assert_eq!(rows[1].track.uri.as_deref(), uri);
        let liked = core.liked_tracks().unwrap();
        assert_eq!(liked.len(), 1);
        assert_eq!(liked[0], rows[1].track);
        let tracks = core.tracks(TrackSort::Title, None).unwrap();
        assert_eq!(tracks.len(), 3);
        assert_eq!(tracks.iter().find(|r| r.id == self.a()).unwrap().uri.as_deref(), uri);
        self.assert_history_resolves(core);
    }

    pub(super) fn assert_files(&self) {
        for (uri, bytes) in &self.bytes {
            assert_eq!(&fs::read(uri).unwrap(), bytes);
        }
    }

    pub(super) fn a(&self) -> TrackId {
        self.tracks[1]
    }

    pub(super) fn bind(&self, core: &Core, uri: &str) -> Result<VersionId, CoreError> {
        core.bind_local_version(self.a(), uri.to_owned())
    }

    pub(super) fn reset(&self, core: &Core) -> Result<(), CoreError> {
        core.reset_local_version(self.a())
    }

    pub(super) fn scan(&self, core: &Core, include_b: bool) -> ScanReport {
        let mut roots = vec![self.volume.path()];
        if include_b {
            roots.push(self.outside.path());
        }
        let report = core.scan(roots, FolderConfig::default(), Arc::new(Quiet)).unwrap();
        assert!(!report.stopped);
        assert_eq!(report.unreadable_files, 0);
        report
    }

    pub(super) fn reopen(&self, core: Arc<Core>) -> Arc<Core> {
        drop(core);
        Core::open(self.data.path()).unwrap()
    }
}
