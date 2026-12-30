//! Read-only preview of an already captured, whole named PLNM set.

use std::sync::Arc;

use plinth_sync::journal::inspect::InspectError;
use plinth_sync::mirror::strict::{self, NamedPlnm, PlnmLimits};
use plinth_types::CoreError;

use crate::panic;

const MAX_BYTES: usize = 256 * 1024 * 1024;

#[derive(uniffi::Record)]
pub struct PlnmFile {
    pub name: String,
    pub content: Vec<u8>,
}

#[derive(uniffi::Record)]
pub struct PlnmInput {
    pub source_id: String,
    pub files: Vec<PlnmFile>,
}

#[derive(Clone, Copy, uniffi::Record)]
pub struct PlnmPreviewLimits {
    pub max_files: u64,
    pub max_total_bytes: u64,
    pub max_total_name_bytes: u64,
    pub max_source_id_bytes: u64,
}

#[derive(Clone, Copy, uniffi::Enum)]
pub enum PlnmRelation {
    NamedSuperseded,
    ContainedInNamedSuperseded,
    Unclassified,
}

#[derive(Clone, uniffi::Record)]
pub struct PlnmFileSummary {
    pub name: String,
    pub written_at_millis: i64,
    pub likes: u64,
    pub playlists: u64,
    pub plays: u64,
    pub relation: PlnmRelation,
}

#[derive(Clone, uniffi::Record)]
pub struct PlnmSummary {
    pub files: Vec<PlnmFileSummary>,
    pub superseded: Vec<String>,
}

/// Owns the entire capture; its opaque source identifier is never opened.
/// Neither a summary nor a successful recheck grants recovery authority.
#[derive(uniffi::Object)]
pub struct PlnmPreview {
    input: PlnmInput,
    limits: PlnmPreviewLimits,
    summary: PlnmSummary,
}

#[uniffi::export]
impl PlnmPreview {
    #[uniffi::constructor]
    pub fn inspect(input: PlnmInput, limits: PlnmPreviewLimits) -> Result<Arc<Self>, CoreError> {
        panic::guard(|| {
            let summary = inspect_input(&input, limits)?;
            Ok(Arc::new(Self { input, limits, summary }))
        })
    }

    pub fn summary(&self) -> Result<PlnmSummary, CoreError> {
        panic::guard(|| Ok(self.summary.clone()))
    }

    /// Strictly validates the whole new set before comparing every original byte.
    pub fn recheck(&self, current: PlnmInput) -> Result<bool, CoreError> {
        panic::guard(|| {
            inspect_input(&current, self.limits)?;
            Ok(self.input.source_id == current.source_id
                && self.input.files.len() == current.files.len()
                && self.input.files.iter().all(|original| {
                    current.files.iter().any(|file| file.name == original.name && file.content == original.content)
                }))
        })
    }
}

fn inspect_input(input: &PlnmInput, limits: PlnmPreviewLimits) -> Result<PlnmSummary, CoreError> {
    // UniFFI already owns the incoming data. Check every aggregate budget before
    // allocating the borrowed NamedPlnm vector, copying strings or decoding Yrs.
    let max_files = platform_limit(limits.max_files);
    let max_total_bytes = platform_limit(limits.max_total_bytes).min(MAX_BYTES);
    let max_total_name_bytes = platform_limit(limits.max_total_name_bytes);
    if input.files.len() > max_files || input.source_id.len() > platform_limit(limits.max_source_id_bytes) {
        return Err(input_limit());
    }
    let mut total_bytes = 0_usize;
    let mut total_name_bytes = 0_usize;
    for file in &input.files {
        total_bytes = total_bytes.checked_add(file.content.len()).ok_or_else(input_limit)?;
        total_name_bytes = total_name_bytes.checked_add(file.name.len()).ok_or_else(input_limit)?;
        if total_bytes > max_total_bytes || total_name_bytes > max_total_name_bytes {
            return Err(input_limit());
        }
    }
    if input.source_id.is_empty() {
        return Err(CoreError::parse("PLNM source identifier is empty"));
    }

    let files: Vec<_> =
        input.files.iter().map(|file| NamedPlnm { name: file.name.as_str(), bytes: file.content.as_slice() }).collect();
    let inspection = strict::inspect_plnm(&files, PlnmLimits { max_files, max_total_bytes, max_total_name_bytes })
        .map_err(|error| match error {
            InspectError::Malformed => CoreError::unavailable("PLNM set is malformed"),
            InspectError::Incomplete => CoreError::unavailable("PLNM set is incomplete"),
            InspectError::Unsupported => CoreError::storage("PLNM version is unsupported"),
            InspectError::ResourceLimit => CoreError::storage("PLNM inspection resource limit exceeded"),
        })?;
    Ok(PlnmSummary {
        files: inspection
            .files
            .into_iter()
            .map(|file| PlnmFileSummary {
                name: file.name.to_owned(),
                written_at_millis: file.written_at.as_millis(),
                likes: file.likes as u64,
                playlists: file.playlists as u64,
                plays: file.plays as u64,
                relation: match file.relation {
                    strict::PlnmRelation::NamedSuperseded => PlnmRelation::NamedSuperseded,
                    strict::PlnmRelation::ContainedInNamedSuperseded => PlnmRelation::ContainedInNamedSuperseded,
                    strict::PlnmRelation::Unclassified => PlnmRelation::Unclassified,
                },
            })
            .collect(),
        superseded: inspection.superseded.into_iter().map(|device| device.to_string()).collect(),
    })
}

fn platform_limit(limit: u64) -> usize {
    usize::try_from(limit).unwrap_or(usize::MAX)
}

fn input_limit() -> CoreError {
    CoreError::storage("PLNM input resource limit exceeded")
}
