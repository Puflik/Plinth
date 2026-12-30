//! Read-only preview of an already captured returned PLNJ source.

use std::sync::Arc;

use plinth_sync::journal::inspect::{InspectError, JournalInput, inspect_journal};
use plinth_types::CoreError;

use crate::panic;

const MAX_FILES: usize = 2;
const MAX_BYTES: usize = 256 * 1024 * 1024;
const MAX_STRING_BYTES: usize = 4096;

#[derive(uniffi::Record)]
pub struct ReturnedJournalFile {
    pub name: String,
    pub content: Vec<u8>,
}

#[derive(uniffi::Record)]
pub struct ReturnedJournalInput {
    pub source_id: String,
    pub files: Vec<ReturnedJournalFile>,
}

#[derive(Clone, Copy, uniffi::Record)]
pub struct ReturnedJournalSummary {
    pub likes: u64,
    pub playlists: u64,
    pub plays: u64,
    pub latest_changes_may_be_missing: bool,
}

/// Owns the original capture, without opening its opaque source identifier.
#[derive(uniffi::Object)]
pub struct ReturnedJournalPreview {
    input: ReturnedJournalInput,
    summary: ReturnedJournalSummary,
}

#[uniffi::export]
impl ReturnedJournalPreview {
    #[uniffi::constructor]
    pub fn inspect(input: ReturnedJournalInput) -> Result<Arc<Self>, CoreError> {
        panic::guard(|| {
            let summary = inspect_input(&input)?;
            Ok(Arc::new(Self { input, summary }))
        })
    }

    pub fn summary(&self) -> Result<ReturnedJournalSummary, CoreError> {
        panic::guard(|| Ok(self.summary))
    }

    /// Compares a strictly inspected capture; this never grants write authority.
    /// A mismatch or error requires a fresh preview for any future confirmation.
    pub fn recheck(&self, current: ReturnedJournalInput) -> Result<bool, CoreError> {
        panic::guard(|| {
            inspect_input(&current)?;
            Ok(self.input.source_id == current.source_id
                && self.input.files.len() == current.files.len()
                && self.input.files.iter().all(|original| {
                    current.files.iter().any(|file| file.name == original.name && file.content == original.content)
                }))
        })
    }
}

fn inspect_input(input: &ReturnedJournalInput) -> Result<ReturnedJournalSummary, CoreError> {
    // UniFFI already owns the incoming allocation. Bound it before parsing or
    // making any further copies, including captures with an invalid shape.
    if input.files.len() > MAX_FILES {
        return Err(CoreError::storage("returned journal file count limit exceeded"));
    }
    let mut bytes = 0_usize;
    let mut string_bytes = input.source_id.len();
    for file in &input.files {
        bytes = bytes.checked_add(file.content.len()).ok_or_else(input_limit)?;
        string_bytes = string_bytes.checked_add(file.name.len()).ok_or_else(input_limit)?;
    }
    if bytes > MAX_BYTES || string_bytes > MAX_STRING_BYTES {
        return Err(input_limit());
    }

    if input.source_id.is_empty() {
        return Err(CoreError::parse("returned journal source identifier is empty"));
    }
    let mut snapshot = None;
    let mut tail = None;
    for file in &input.files {
        let slot = match file.name.as_str() {
            "snapshot" => &mut snapshot,
            "tail" => &mut tail,
            _ => return Err(CoreError::parse("unexpected returned journal file name")),
        };
        if slot.is_some() {
            return Err(CoreError::parse("duplicate returned journal file name"));
        }
        *slot = Some(file.content.as_slice());
    }

    let inspection = inspect_journal(JournalInput { snapshot, tail }).map_err(|error| match error {
        InspectError::Malformed => CoreError::unavailable("returned journal is malformed"),
        InspectError::Incomplete => CoreError::unavailable("returned journal is incomplete"),
        InspectError::Unsupported => CoreError::storage("returned journal version is unsupported"),
        InspectError::ResourceLimit => CoreError::storage("returned journal inspection resource limit exceeded"),
    })?;
    Ok(ReturnedJournalSummary {
        likes: inspection.state.likes.len() as u64,
        playlists: inspection.state.playlists.len() as u64,
        plays: inspection.state.plays.len() as u64,
        latest_changes_may_be_missing: true,
    })
}

fn input_limit() -> CoreError {
    CoreError::storage("returned journal input resource limit exceeded")
}
