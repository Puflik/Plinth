//! Strict, read-only inspection of a whole named PLNM set.
//!
//! Relations describe CRDT history only: they authorize neither recovery nor
//! removal, and successful inspection does not prove a folder was fully captured.

use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};

use plinth_types::{DeviceId, Timestamp};

use super::format;
use crate::journal::contained_in;
use crate::journal::inspect::{InspectError, inspect_snapshot_v2};

/// One caller-supplied file, with its literal, unnormalized name.
pub struct NamedPlnm<'a> {
    pub name: &'a str,
    pub bytes: &'a [u8],
}

/// Caller budgets for the whole set, including PLNM headers and UTF-8 name bytes.
/// These do not promise a hard CPU or memory bound for Yrs decoding.
pub struct PlnmLimits {
    pub max_files: usize,
    pub max_total_bytes: usize,
    pub max_total_name_bytes: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlnmRelation {
    NamedSuperseded,
    ContainedInNamedSuperseded,
    Unclassified,
}

/// Counts and timestamp belonging to this file alone.
pub struct PlnmFileInspection<'a> {
    pub name: &'a str,
    pub written_at: Timestamp,
    pub likes: usize,
    pub playlists: usize,
    pub plays: usize,
    pub relation: PlnmRelation,
}

pub struct PlnmSetInspection<'a> {
    pub files: Vec<PlnmFileInspection<'a>>,
    pub superseded: BTreeSet<DeviceId>,
}

const MAX_BYTES: usize = 256 * 1024 * 1024;
const HEADER_LEN: usize = 17;

/// Inspect every supplied file or reject the entire set, without writing.
pub fn inspect_plnm<'a>(files: &[NamedPlnm<'a>], limits: PlnmLimits) -> Result<PlnmSetInspection<'a>, InspectError> {
    // Includes validation, independent snapshots and containment: no Yrs unwind
    // may escape this API. Allocator abort/OOM is not recoverable this way.
    catch_unwind(AssertUnwindSafe(|| inspect(files, limits))).unwrap_or(Err(InspectError::Malformed))
}

fn inspect<'a>(files: &[NamedPlnm<'a>], limits: PlnmLimits) -> Result<PlnmSetInspection<'a>, InspectError> {
    if files.is_empty() {
        return Err(InspectError::Incomplete);
    }
    if files.len() > limits.max_files {
        return Err(InspectError::ResourceLimit);
    }
    let mut total_bytes = 0_usize;
    let mut total_name_bytes = 0_usize;
    for file in files {
        total_bytes = total_bytes.checked_add(file.bytes.len()).ok_or(InspectError::ResourceLimit)?;
        total_name_bytes = total_name_bytes.checked_add(file.name.len()).ok_or(InspectError::ResourceLimit)?;
        if total_bytes > limits.max_total_bytes
            || total_bytes > MAX_BYTES
            || total_name_bytes > limits.max_total_name_bytes
        {
            return Err(InspectError::ResourceLimit);
        }
    }

    // No result collections, CRC or Yrs work precede aggregate budget checks.
    let mut ordered: Vec<_> = files.iter().collect();
    ordered.sort_unstable_by_key(|file| file.name);
    if ordered.iter().any(|file| file.name.is_empty()) || ordered.windows(2).any(|pair| pair[0].name == pair[1].name) {
        return Err(InspectError::Malformed);
    }
    let mut rows = Vec::with_capacity(files.len());
    let mut snapshots = Vec::with_capacity(files.len());
    let mut superseded = BTreeSet::new();
    for file in ordered {
        if file.bytes.len() < HEADER_LEN {
            return Err(InspectError::Incomplete);
        }
        if &file.bytes[..4] != b"PLNM" {
            return Err(InspectError::Malformed);
        }
        if file.bytes[4] > 1 {
            return Err(InspectError::Unsupported);
        }
        if file.bytes[4] != 1 {
            return Err(InspectError::Malformed);
        }
        if file.bytes.len() == HEADER_LEN {
            return Err(InspectError::Incomplete);
        }
        let copy = format::decode(file.bytes).map_err(|_| InspectError::Malformed)?;
        let state = inspect_snapshot_v2(copy.snapshot)?;
        // Never merge before collecting markers: colliding CRDT histories may
        // hide a marker that is readable in its independently complete file.
        superseded.extend(state.superseded);
        rows.push(PlnmFileInspection {
            name: file.name,
            written_at: copy.written_at,
            likes: state.likes.len(),
            playlists: state.playlists.len(),
            plays: state.plays.len(),
            relation: PlnmRelation::Unclassified,
        });
        snapshots.push(copy.snapshot);
    }
    let mut held = Vec::new();
    for (row, snapshot) in rows.iter_mut().zip(&snapshots) {
        if superseded.iter().any(|device| row.name.starts_with(&device.to_string())) {
            row.relation = PlnmRelation::NamedSuperseded;
            held.push(*snapshot);
        }
    }
    // Only the directly named set is held, in literal name order. Ancestors
    // discovered below never become containers for subsequent classifications.
    if !held.is_empty() {
        for (row, snapshot) in rows.iter_mut().zip(&snapshots) {
            if row.relation == PlnmRelation::Unclassified
                && contained_in(&held, snapshot).map_err(|_| InspectError::Malformed)?
            {
                row.relation = PlnmRelation::ContainedInNamedSuperseded;
            }
        }
    }
    Ok(PlnmSetInspection { files: rows, superseded })
}
