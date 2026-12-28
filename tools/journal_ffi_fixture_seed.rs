//! Synthetic seed driver; compiled with exact cargo artifact paths by the shell maker.
use plinth_ffi::Core;
use plinth_library::model::{
    BlockEntry, BlockTarget, DecidedBy, IdentityBasis, MergeDecision, OutputDevice, PlayEvent,
    Playlist, PlaylistEntry, PlaylistKind, Rating, Setting, Subscription, TrackPair, Verdict,
    VersionPreference,
};
use plinth_sync::journal::{Journal, Op};
use plinth_types::{DeviceId, Timestamp};
use std::{fs, path::PathBuf, time::Duration};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = PathBuf::from(std::env::args().nth(1).ok_or("seed output required")?);
    fs::create_dir(&dir)?;
    let device: DeviceId = "00000000-0000-0000-0000-000000000009".parse()?;
    fs::write(dir.join("device"), format!("{device}\n"))?;
    drop(Core::open(dir.to_string_lossy().into_owned())?);
    let x = "00000000-0000-0000-0000-000000000001".parse()?;
    let y = "00000000-0000-0000-0000-000000000002".parse()?;
    let playlist = "00000000-0000-0000-0000-000000000003".parse()?;
    let at = Timestamp::from_millis(1_800_000_000_000);
    let mut journal = Journal::open(&dir.join("journal"), device)?;
    journal.record_all_at(
        &[
            Op::Like { track: x },
            Op::Like { track: y },
            Op::Unlike { track: y },
            Op::CreatePlaylist(Playlist {
                id: playlist,
                name: "Schema pair 🎧".into(),
                kind: PlaylistKind::Manual,
                created_at: at,
            }),
            Op::AddEntry(PlaylistEntry {
                id: "00000000-0000-0000-0000-000000000004".parse()?,
                playlist,
                track: x,
                position: "80".parse()?,
                added_at: at,
            }),
            Op::AddEntry(PlaylistEntry {
                id: "00000000-0000-0000-0000-000000000005".parse()?,
                playlist,
                track: y,
                position: "8180".parse()?,
                added_at: Timestamp::from_millis(1_800_000_001_000),
            }),
        ],
        at,
    )?;
    journal.compact()?;
    journal.record_all_at(
        &[
            Op::Rate {
                track: y,
                rating: Some(Rating::new(4)?),
            },
            Op::Play(PlayEvent {
                id: "00000000-0000-0000-0000-000000000006".parse()?,
                track: x,
                version: None,
                source: None,
                started_at: Timestamp::from_millis(1_800_000_002_000),
                utc_offset_minutes: 330,
                listened: Duration::from_secs(120),
                track_length: Some(Duration::from_secs(240)),
                skipped_at: None,
                output: OutputDevice::Headphones,
                previous_track: Some(y),
            }),
            Op::Decide(MergeDecision {
                id: "00000000-0000-0000-0000-000000000007".parse()?,
                pair: TrackPair::new(x, y)?,
                verdict: Verdict::Split,
                by: DecidedBy::Auto {
                    basis: IdentityBasis::Fingerprint,
                    confidence: 0.625,
                },
                decided_at: Timestamp::from_millis(1_800_000_003_000),
            }),
            Op::Subscribe(Subscription {
                artist: "00000000-0000-0000-0000-000000000008".parse()?,
                since: Timestamp::from_millis(1_800_000_004_000),
            }),
            Op::Block(BlockEntry {
                target: BlockTarget::Track(y),
                since: Timestamp::from_millis(1_800_000_005_000),
            }),
            Op::Set(Setting::VersionPreference(VersionPreference::Clean)),
        ],
        Timestamp::from_millis(1_800_000_006_000),
    )?;
    let mark = journal.mark();
    fs::write(
        dir.join("seed-mark.txt"),
        format!("{} {}\n", mark.journal, mark.seq),
    )?;
    drop(journal);
    let core = Core::open(dir.to_string_lossy().into_owned())?;
    if !core.startup_report()?.restored_from_journal {
        return Err("seed was not projected".into());
    }
    drop(core);
    println!("seed mark: {} {}", mark.journal, mark.seq);
    Ok(())
}
