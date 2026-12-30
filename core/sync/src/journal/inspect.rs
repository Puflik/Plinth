//! Strict, non-repairing inspection of an already captured PLNJ file set.
use std::collections::{BTreeMap, BTreeSet};
use std::panic::AssertUnwindSafe;
use std::time::Duration;

use plinth_library::db::JournalMark;
use plinth_library::db::startup_probe::{ProjectionTable as T, ProjectionValue as V, StartupProjection};
use plinth_library::model::{
    BlockTarget, DecidedBy, IdentityBasis, OutputDevice, Setting, TrackUserData, Verdict, VersionPreference,
};
use plinth_types::{EntityId, TrackId};
use yrs::encoding::read::Cursor;
use yrs::updates::decoder::{Decode, Decoder, DecoderV1, DecoderV2};
use yrs::updates::encoder::Encode;
use yrs::{Array, Doc, Map, ReadTxn, StateVector, Transact, Update};

use super::JournalState;
use super::doc::Roots;

#[cfg(test)]
#[path = "inspect_plnm_panic_tests.rs"]
mod inspect_plnm_panic_tests;

pub struct JournalInput<'a> {
    pub snapshot: Option<&'a [u8]>,
    pub tail: Option<&'a [u8]>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JournalLayout {
    Ordinary,
    SnapshotOnly,
    AbsorbedOldTail,
}
pub struct JournalInspection {
    pub mark: JournalMark,
    pub projection: StartupProjection,
    pub state: JournalState,
    pub snapshot_v2: Vec<u8>,
    pub state_vector: Vec<u8>,
    pub layout: JournalLayout,
    pub decoded_frames: u64,
    pub skipped_frames: u64,
    pub unreadable_records: u64,
    pub pending_updates: u64,
    pub pending_deletes: u64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectError {
    Unsupported,
    Malformed,
    Incomplete,
    ResourceLimit,
}
const MAX_BYTES: usize = 256 * 1024 * 1024;
const MAX_FRAMES: usize = 1_000_000;

pub fn inspect_journal(input: JournalInput<'_>) -> Result<JournalInspection, InspectError> {
    if input
        .snapshot
        .map_or(0, <[u8]>::len)
        .checked_add(input.tail.map_or(0, <[u8]>::len))
        .ok_or(InspectError::ResourceLimit)?
        > MAX_BYTES
    {
        return Err(InspectError::ResourceLimit);
    }
    std::panic::catch_unwind(AssertUnwindSafe(|| inspect(input))).unwrap_or(Err(InspectError::Malformed))
}

fn header(bytes: &[u8], kind: u8) -> Result<JournalMark, InspectError> {
    if bytes.len() < 22 {
        return Err(InspectError::Incomplete);
    }
    if &bytes[..4] != b"PLNJ" || bytes[5] != kind {
        return Err(InspectError::Malformed);
    }
    if bytes[4] > 1 {
        return Err(InspectError::Unsupported);
    }
    if bytes[4] != 1 {
        return Err(InspectError::Malformed);
    }
    let mut id = [0; 8];
    id.copy_from_slice(&bytes[6..14]);
    let mut seq = [0; 8];
    seq.copy_from_slice(&bytes[14..22]);
    let seq = i64::try_from(u64::from_le_bytes(seq)).map_err(|_| InspectError::Malformed)?;
    Ok(JournalMark { journal: i64::from_le_bytes(id), seq })
}

fn update(bytes: &[u8], v2: bool) -> Result<Update, InspectError> {
    if v2 {
        let mut decoder = DecoderV2::new(Cursor::new(bytes)).map_err(|_| InspectError::Malformed)?;
        let value = Update::decode(&mut decoder).map_err(|_| InspectError::Malformed)?;
        if !decoder.read_to_end().map_err(|_| InspectError::Malformed)?.is_empty() {
            return Err(InspectError::Malformed);
        }
        Ok(value)
    } else {
        let mut decoder = DecoderV1::from(bytes);
        let value = Update::decode(&mut decoder).map_err(|_| InspectError::Malformed)?;
        if !decoder.read_to_end().map_err(|_| InspectError::Malformed)?.is_empty() {
            return Err(InspectError::Malformed);
        }
        Ok(value)
    }
}

fn inspect(input: JournalInput<'_>) -> Result<JournalInspection, InspectError> {
    let snapshot = input.snapshot.ok_or(InspectError::Incomplete)?;
    let mut mark = header(snapshot, b'S')?;
    if snapshot.len() < 26 {
        return Err(InspectError::Incomplete);
    }
    if snapshot[22..26] != crc32fast::hash(&snapshot[26..]).to_le_bytes() {
        return Err(InspectError::Malformed);
    }
    let doc = Doc::new();
    let roots = Roots::new(&doc);
    if snapshot.len() > 26 {
        doc.transact_mut().apply_update(update(&snapshot[26..], true)?).map_err(|_| InspectError::Malformed)?;
    }
    let before = doc.transact().snapshot();
    let before_state = roots.state(&doc.transact());
    let mut layout = JournalLayout::SnapshotOnly;
    let mut decoded_frames = 0;
    if let Some(tail) = input.tail {
        let start = header(tail, b'T')?;
        if start.journal != mark.journal || start.seq > mark.seq {
            return Err(InspectError::Incomplete);
        }
        layout = if start.seq == mark.seq { JournalLayout::Ordinary } else { JournalLayout::AbsorbedOldTail };
        let mut rest = &tail[22..];
        let mut seq = start.seq;
        while !rest.is_empty() {
            if decoded_frames >= MAX_FRAMES {
                return Err(InspectError::ResourceLimit);
            }
            if rest.len() < 8 {
                return Err(InspectError::Incomplete);
            }
            let len = u32::from_le_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
            if len > MAX_BYTES {
                return Err(InspectError::ResourceLimit);
            }
            let end = 8_usize.checked_add(len).ok_or(InspectError::ResourceLimit)?;
            if rest.len() < end {
                return Err(InspectError::Incomplete);
            }
            let payload = &rest[8..end];
            if rest[4..8] != crc32fast::hash(payload).to_le_bytes() {
                return Err(InspectError::Malformed);
            }
            seq = seq.checked_add(1).ok_or(InspectError::Malformed)?;
            doc.transact_mut().apply_update(update(payload, false)?).map_err(|_| InspectError::Malformed)?;
            decoded_frames += 1;
            rest = &rest[end..];
        }
        if layout == JournalLayout::AbsorbedOldTail {
            if seq > mark.seq || doc.transact().snapshot() != before || roots.state(&doc.transact()) != before_state {
                return Err(InspectError::Incomplete);
            }
        } else {
            mark.seq = seq;
        }
    }
    let (state, projection) = inspect_state(&doc, &roots)?;
    let txn = doc.transact();
    Ok(JournalInspection {
        mark,
        projection,
        state,
        snapshot_v2: txn.encode_state_as_update_v2(&StateVector::default()),
        state_vector: txn.state_vector().encode_v1(),
        layout,
        decoded_frames: decoded_frames as u64,
        skipped_frames: 0,
        unreadable_records: 0,
        pending_updates: 0,
        pending_deletes: 0,
    })
}

/// Inspect a complete raw v2 snapshot independently of any neighboring files.
/// The caller guards the entire inspection path against Yrs panics.
pub(crate) fn inspect_snapshot_v2(bytes: &[u8]) -> Result<JournalState, InspectError> {
    let doc = Doc::new();
    let roots = Roots::new(&doc);
    let update = update(bytes, true)?;
    #[cfg(test)]
    inspect_plnm_panic_tests::before_apply();
    doc.transact_mut().apply_update(update).map_err(|_| InspectError::Malformed)?;
    inspect_state(&doc, &roots).map(|(state, _)| state)
}

fn inspect_state(doc: &Doc, roots: &Roots) -> Result<(JournalState, StartupProjection), InspectError> {
    let txn = doc.transact();
    // Dependencies may cross frames and are checked only after all frames.
    if txn.store().pending_update().is_some() || txn.store().pending_ds().is_some() {
        return Err(InspectError::Incomplete);
    }
    // A Yrs root can expose both map and sequence content regardless of the
    // representation selected by Roots. The tolerant domain reader sees one.
    for name in
        ["likes", "ratings", "playlists", "entries", "subscriptions", "blocks", "settings", "passports", "superseded"]
    {
        if txn.get_array(name).is_some_and(|array| array.len(&txn) != 0) {
            return Err(InspectError::Malformed);
        }
    }
    for name in ["plays", "decisions"] {
        if txn.get_map(name).is_some_and(|map| map.len(&txn) != 0) {
            return Err(InspectError::Malformed);
        }
    }
    let state = roots.state(&txn);
    if state.unreadable != 0 {
        return Err(InspectError::Malformed);
    }
    let projection = project(&state)?;
    Ok((state, projection))
}

fn blob(id: impl EntityId) -> V {
    V::Blob(id.as_bytes().to_vec())
}
fn optional_id(id: Option<impl EntityId>) -> V {
    id.map_or(V::Null, blob)
}
fn text(value: impl Into<String>) -> V {
    V::Text(value.into())
}
fn duration(value: Duration) -> Result<V, InspectError> {
    Ok(V::Integer(i64::try_from(value.as_millis()).map_err(|_| InspectError::Malformed)?))
}
fn optional_duration(value: Option<Duration>) -> Result<V, InspectError> {
    value.map(duration).transpose().map(|v| v.unwrap_or(V::Null))
}

fn project(state: &JournalState) -> Result<StartupProjection, InspectError> {
    let mut tables: BTreeMap<T, Vec<Vec<V>>> = BTreeMap::new();
    let mut users: BTreeMap<TrackId, TrackUserData> = BTreeMap::new();
    for track in &state.likes {
        users.entry(*track).or_insert_with(|| TrackUserData::empty(*track)).liked = true;
    }
    for (track, rating) in &state.ratings {
        users.entry(*track).or_insert_with(|| TrackUserData::empty(*track)).rating = Some(*rating);
    }
    let mut plays = BTreeSet::new();
    for play in &state.plays {
        if !plays.insert(play.id) {
            continue;
        }
        super::apply::count(users.entry(play.track).or_insert_with(|| TrackUserData::empty(play.track)), play);
        let output = match play.output {
            OutputDevice::Speaker => "speaker",
            OutputDevice::Headphones => "headphones",
            OutputDevice::Bluetooth => "bluetooth",
            OutputDevice::Car => "car",
            OutputDevice::Cast => "cast",
            OutputDevice::Unknown => "unknown",
        };
        tables.entry(T::PlayEvent).or_default().push(vec![
            blob(play.id),
            blob(play.track),
            optional_id(play.version),
            optional_id(play.source),
            V::Integer(play.started_at.as_millis()),
            V::Integer(i64::from(play.utc_offset_minutes)),
            duration(play.listened)?,
            optional_duration(play.track_length)?,
            optional_duration(play.skipped_at)?,
            text(output),
            optional_id(play.previous_track),
        ]);
    }
    for user in users.values() {
        tables.entry(T::TrackUser).or_default().push(vec![
            blob(user.track),
            V::Integer(i64::from(user.liked)),
            user.rating.map_or(V::Null, |v| V::Integer(i64::from(v.stars()))),
            V::Integer(i64::from(user.play_count)),
            user.last_played_at.map_or(V::Null, |v| V::Integer(v.as_millis())),
        ]);
    }
    let playlists: BTreeSet<_> = state.playlists.iter().map(|p| p.id).collect();
    for p in &state.playlists {
        tables.entry(T::Playlist).or_default().push(vec![
            blob(p.id),
            text(p.name.clone()),
            text("manual"),
            V::Integer(p.created_at.as_millis()),
        ]);
    }
    for e in &state.entries {
        if playlists.contains(&e.playlist) {
            tables.entry(T::PlaylistEntry).or_default().push(vec![
                blob(e.id),
                blob(e.playlist),
                blob(e.track),
                text(e.position.to_string()),
                V::Integer(e.added_at.as_millis()),
            ]);
        }
    }
    let mut decisions = BTreeSet::new();
    for d in &state.decisions {
        if !decisions.insert(d.id) {
            continue;
        }
        let (user, basis, confidence) = match d.by {
            DecidedBy::User => (V::Integer(1), V::Null, V::Null),
            DecidedBy::Auto { basis, confidence } => {
                if !confidence.is_finite() || !(0.0..=1.0).contains(&confidence) {
                    return Err(InspectError::Malformed);
                }
                let basis = match basis {
                    IdentityBasis::Mbid => "mbid",
                    IdentityBasis::Fingerprint => "fingerprint",
                    IdentityBasis::Normalized => "normalized",
                };
                let v = f64::from(confidence);
                (V::Integer(0), text(basis), V::RealBits(if v == 0.0 { 0.0_f64.to_bits() } else { v.to_bits() }))
            }
        };
        let (low, high) = d.pair.tracks();
        let verdict = match d.verdict {
            Verdict::Merge => "merge",
            Verdict::Split => "split",
        };
        tables.entry(T::MergeDecision).or_default().push(vec![
            blob(d.id),
            blob(low),
            blob(high),
            text(verdict),
            user,
            basis,
            confidence,
            V::Integer(d.decided_at.as_millis()),
        ]);
    }
    for s in &state.subscriptions {
        tables.entry(T::Subscription).or_default().push(vec![blob(s.artist), V::Integer(s.since.as_millis())]);
    }
    for b in &state.blocklist {
        let (kind, target) = match b.target {
            BlockTarget::Track(id) => ("track", blob(id)),
            BlockTarget::Artist(id) => ("artist", blob(id)),
        };
        tables.entry(T::BlockEntry).or_default().push(vec![text(kind), target, V::Integer(b.since.as_millis())]);
    }
    for s in &state.settings {
        let Setting::VersionPreference(p) = s;
        let value = match p {
            VersionPreference::Original => "original",
            VersionPreference::Clean => "clean",
            VersionPreference::Any => "any",
        };
        tables.entry(T::Setting).or_default().push(vec![text("version_preference"), text(value)]);
    }
    let mut projection = StartupProjection { tables };
    projection.canonicalize();
    Ok(projection)
}
