//! Protected version-case contract: real files, Core commands and persistent identity.
//! The planner executes the existing-API control before adding the new-API test.

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use plinth_library::db::query::{PlaylistRow, TrackSort};
use plinth_library::model::{OutputDevice, PlayEvent, Playlist, TrackUserData};
use plinth_library::scan::{FolderConfig, ScanProgress, ScanReport, read_raw};
use plinth_types::{CoreError, Timestamp, TrackId, VersionId};

use super::scan_api::ScanListener;
use crate::Core;
use crate::testing::Scratch;
use crate::types::{NewPlay, PlaylistItem};

const SAMPLE_RATE: u32 = 8_000;
const LENGTH: Duration = Duration::from_secs(40);

struct Quiet;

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

fn wav(path: &Path, title: &str, marker: bool) {
    let mut format = Vec::new();
    format.extend_from_slice(&1_u16.to_le_bytes()); // PCM
    format.extend_from_slice(&1_u16.to_le_bytes()); // mono
    format.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    format.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    format.extend_from_slice(&2_u16.to_le_bytes()); // block alignment
    format.extend_from_slice(&16_u16.to_le_bytes());

    let mut info = b"INFO".to_vec();
    chunk(&mut info, b"INAM", format!("{title}\0").as_bytes());
    chunk(&mut info, b"IART", b"Version Case\0");
    let mut audio = Vec::new();
    for index in 0..SAMPLE_RATE * 40 {
        let sample: i16 = if marker && (SAMPLE_RATE * 12..SAMPLE_RATE * 13).contains(&index) {
            if (index / 8).is_multiple_of(2) { 10_000 } else { -10_000 }
        } else {
            0
        };
        audio.extend_from_slice(&sample.to_le_bytes());
    }
    let mut body = b"WAVE".to_vec();
    chunk(&mut body, b"fmt ", &format);
    chunk(&mut body, b"LIST", &info);
    chunk(&mut body, b"data", &audio);
    let mut file = b"RIFF".to_vec();
    file.extend_from_slice(&u32::try_from(body.len()).unwrap().to_le_bytes());
    file.extend_from_slice(&body);
    fs::write(path, file).unwrap();
}

#[derive(Debug, PartialEq, Eq)]
struct Snapshot {
    playlists: Vec<Playlist>,
    items: Vec<PlaylistItem>,
    events: Vec<PlayEvent>,
    users: Vec<TrackUserData>,
}

struct Case {
    data: Scratch,
    volume: Scratch,
    outside: Scratch,
    uris: [String; 3],
    b_uri: String,
    tracks: [TrackId; 3],
    playlist: Playlist,
    before: Snapshot,
    rows: Vec<PlaylistRow>,
}

impl Case {
    fn new() -> (Self, Arc<Core>) {
        let (data, volume, outside) = (Scratch::new(), Scratch::new(), Scratch::new());
        fs::create_dir_all(volume.0.join("Music")).unwrap();
        fs::create_dir_all(&outside.0).unwrap();
        let uris = ["Before", "Middle", "After"].map(|title| {
            let path = volume.0.join("Music").join(format!("{title}.wav"));
            wav(&path, title, false);
            path.to_string_lossy().into_owned()
        });
        let b_path = outside.0.join("B.wav");
        wav(&b_path, "Middle", true);
        let b_uri = b_path.to_string_lossy().into_owned();
        let a_tags = read_raw(Path::new(&uris[1])).unwrap();
        assert_eq!(a_tags.title.as_deref(), Some("Middle"));
        assert_eq!(a_tags.artist, ["Version Case"]);
        assert_eq!(a_tags.duration, Some(LENGTH));
        assert_eq!(a_tags, read_raw(&b_path).unwrap());
        assert_ne!(fs::read(&uris[1]).unwrap(), fs::read(&b_path).unwrap());

        let core = Core::open(data.path()).unwrap();
        let scan = core.scan(vec![volume.path()], FolderConfig::default(), Arc::new(Quiet)).unwrap();
        assert_eq!((scan.found, scan.added, scan.unreadable_files, scan.stopped), (3, 3, 0, false));
        assert_eq!(core.tracks(TrackSort::Title, None).unwrap().len(), 3);
        assert_eq!(core.track_at(b_uri.clone()).unwrap(), None);
        let tracks = uris.clone().map(|uri| core.track_at(uri).unwrap().unwrap());
        let playlist = core.create_playlist("Before / Middle / After".to_owned()).unwrap();
        for track in tracks {
            core.add_to_playlist(playlist.id, track, None).unwrap();
        }
        core.like(tracks[1]).unwrap();
        // Existing read-only queries obtain the real original IDs for the old event.
        let (version, source) = core
            .with(|state| {
                let versions = state.db.versions_of(tracks[1])?;
                assert_eq!(versions.len(), 1);
                let sources = state.db.sources_of(versions[0].id)?;
                assert_eq!(sources.len(), 1);
                Ok((versions[0].id, sources[0].id))
            })
            .unwrap();
        let event_id = core
            .record_play(NewPlay {
                track: tracks[1],
                version: Some(version),
                source: Some(source),
                started_at: Timestamp::from_millis(1_797_800_000_000),
                utc_offset_minutes: 300,
                listened: Duration::from_secs(30),
                track_length: Some(LENGTH),
                skipped_at: None,
                output: OutputDevice::Headphones,
                previous_track: Some(tracks[0]),
            })
            .unwrap();
        let before = Self::snapshot_of(&core, &playlist, &tracks);
        assert_eq!(before.events.len(), 1);
        assert_eq!(before.events[0].id, event_id);
        assert!(before.events[0].counts());
        assert_eq!(before.users[1].play_count, 1);
        assert!(before.users[1].liked);
        assert_eq!(before.users[0], TrackUserData::empty(tracks[0]));
        assert_eq!(before.users[2], TrackUserData::empty(tracks[2]));
        assert_eq!(before.items.iter().map(|item| item.track).collect::<Vec<_>>(), tracks);
        assert_eq!(before.items.len(), 3);
        assert_eq!(before.playlists, [playlist.clone()]);
        let rows = core.playlist_tracks(playlist.id).unwrap();
        let case = Self { data, volume, outside, uris, b_uri, tracks, playlist, before, rows };
        case.assert_rows(&core, &case.uris[1]);
        (case, core)
    }

    fn snapshot_of(core: &Core, playlist: &Playlist, tracks: &[TrackId; 3]) -> Snapshot {
        Snapshot {
            playlists: core.playlists().unwrap(),
            items: core.playlist_items(playlist.id).unwrap(),
            events: core.recent_plays(u32::MAX).unwrap(),
            users: tracks.iter().map(|track| core.user_data(*track).unwrap()).collect(),
        }
    }

    fn assert_unchanged(&self, core: &Core) {
        assert_eq!(Self::snapshot_of(core, &self.playlist, &self.tracks), self.before);
        assert_eq!(core.user_data(self.tracks[1]).unwrap().play_count, 1);
        for (uri, track) in self.uris.iter().zip(self.tracks) {
            assert_eq!(core.track_at(uri.clone()).unwrap(), Some(track));
        }
    }

    fn assert_rows(&self, core: &Core, middle_uri: &str) {
        self.assert_unchanged(core);
        let rows = core.playlist_tracks(self.playlist.id).unwrap();
        assert_eq!(rows.len(), 3);
        for index in 0..3 {
            assert_eq!(rows[index].entry, self.before.items[index].id);
            assert_eq!(rows[index].track.id, self.tracks[index]);
            let expected_uri = if index == 1 { middle_uri } else { &self.uris[index] };
            assert_eq!(rows[index].track.uri.as_deref(), Some(expected_uri));
            // Metadata and user-facing fields must stay the same as well.
            let mut original = rows[index].track.clone();
            original.uri.clone_from(&self.rows[index].track.uri);
            original.folder.clone_from(&self.rows[index].track.folder);
            assert_eq!(original, self.rows[index].track);
        }
        let liked = core.liked_tracks().unwrap();
        assert_eq!(liked.len(), 1);
        assert_eq!(liked[0], rows[1].track);
        assert_eq!(core.tracks(TrackSort::Title, None).unwrap().len(), 3);
    }

    fn scan(&self, core: &Core) -> ScanReport {
        let report = core.scan(vec![self.volume.path()], FolderConfig::default(), Arc::new(Quiet)).unwrap();
        assert!(!report.stopped);
        assert_eq!(report.unreadable_files, 0);
        report
    }

    fn reopen(&self, core: Arc<Core>) -> Arc<Core> {
        drop(core);
        Core::open(self.data.path()).unwrap()
    }
}

#[test]
fn without_a_choice_reopen_and_a_missing_file_preserve_the_snapshot() {
    let (case, core) = Case::new();
    let core = case.reopen(core);
    case.assert_rows(&core, &case.uris[1]);
    assert_eq!(core.track_at(case.b_uri.clone()).unwrap(), None);

    let parked = case.outside.0.join("A-parked.wav");
    fs::rename(&case.uris[1], &parked).unwrap();
    let report = case.scan(&core);
    assert_eq!((report.found, report.missing), (2, 1));
    let core = case.reopen(core);
    case.assert_unchanged(&core);
    assert_eq!(core.playlist_tracks(case.playlist.id).unwrap(), [case.rows[0].clone(), case.rows[2].clone()]);
    assert!(core.liked_tracks().unwrap().is_empty());
    assert_eq!(core.track_at(case.b_uri.clone()).unwrap(), None);

    fs::rename(&parked, &case.uris[1]).unwrap();
    let report = case.scan(&core);
    assert_eq!((report.found, report.returned), (3, 1));
    let core = case.reopen(core);
    case.assert_rows(&core, &case.uris[1]);
    assert_eq!(core.track_at(case.b_uri.clone()).unwrap(), None);
}

#[test]
fn a_choice_survives_reopen_repeats_and_resets_without_changing_user_data() {
    let (case, core) = Case::new();
    let a = case.tracks[1];
    let original_a = fs::read(&case.uris[1]).unwrap();
    let original_b = fs::read(&case.b_uri).unwrap();
    assert_eq!(core.track_at(case.b_uri.clone()).unwrap(), None);

    // Both files exist: switching to B must be an explicit, persistent choice.
    let bound: Result<VersionId, CoreError> = core.bind_local_version(a, case.b_uri.clone());
    let selected = bound.unwrap();
    assert_ne!(Some(selected), case.before.events[0].version);
    case.assert_rows(&core, &case.b_uri);
    assert_eq!(core.track_at(case.b_uri.clone()).unwrap(), Some(a));

    let repeated: Result<VersionId, CoreError> = core.bind_local_version(a, case.b_uri.clone());
    assert_eq!(repeated.unwrap(), selected);
    case.assert_rows(&core, &case.b_uri);
    assert_eq!(core.track_at(case.b_uri.clone()).unwrap(), Some(a));

    let core = case.reopen(core);
    case.assert_rows(&core, &case.b_uri);
    assert_eq!(core.track_at(case.b_uri.clone()).unwrap(), Some(a));
    let repeated: Result<VersionId, CoreError> = core.bind_local_version(a, case.b_uri.clone());
    assert_eq!(repeated.unwrap(), selected);
    case.assert_rows(&core, &case.b_uri);

    // Reopen after the retry too: neither a retry nor reset rewrites the old event.
    let core = case.reopen(core);
    case.assert_rows(&core, &case.b_uri);
    let reset: Result<(), CoreError> = core.reset_local_version(a);
    reset.unwrap();
    case.assert_rows(&core, &case.uris[1]);

    let core = case.reopen(core);
    case.assert_rows(&core, &case.uris[1]);
    assert_eq!(fs::read(&case.uris[1]).unwrap(), original_a);
    assert_eq!(fs::read(&case.b_uri).unwrap(), original_b);
}
