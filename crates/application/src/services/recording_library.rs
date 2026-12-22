//! The recording library's use cases (`TASK.md` 8.7, ADR-0063,
//! ADR-0228): the order and the filter the list is shown in, and the
//! move of a recording the user deletes to the recycle bin.
//!
//! The list itself comes from the [`RecordingLibrary`] port
//! (`crate::ports::recording_library`), whose adapter reads the folder.
//! [`arrange`] sorts and filters what it answered without reading the
//! disk again. [`RecordingTrash`] refuses a file being recorded and hands
//! the recording, with the files only it uses (its recovery journal, its
//! dismissal marker), to the [`RecycleBin`] port in one operation. Paths
//! reach the user's screen, never the logs.
//!
//! The library's types live with the port; they are named here too, where
//! they were first defined.
//!
//! [`RecordingLibrary`]: crate::ports::recording_library::RecordingLibrary

use std::cmp::Ordering;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use thiserror::Error;
use tracing::{info, warn};

pub use crate::ports::recording_library::{Library, LibraryEntry, LibraryError, LibraryState};
use crate::ports::recycle_bin::{RecycleBin, RecycleError};
use crate::ports::startup_recovery::ActiveOutputs;

/// The order the library lists its files in. Files whose value is not
/// known come last; ties go by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LibraryOrder {
    /// Most recently modified first.
    #[default]
    Newest,
    /// Least recently modified first.
    Oldest,
    /// By name, ignoring case.
    Name,
    /// Largest file first.
    Largest,
    /// Longest recording first.
    Longest,
}

impl LibraryOrder {
    /// Every order, in the order a control cycles through them.
    pub const ALL: [Self; 5] = [
        Self::Newest,
        Self::Oldest,
        Self::Name,
        Self::Largest,
        Self::Longest,
    ];

    /// The order after this one, back to the first after the last.
    #[must_use]
    pub fn next(self) -> Self {
        let at = Self::ALL
            .iter()
            .position(|order| *order == self)
            .unwrap_or(0);
        Self::ALL[(at + 1) % Self::ALL.len()]
    }

    /// How `a` and `b` compare in this order.
    #[must_use]
    pub fn compare(self, a: &LibraryEntry, b: &LibraryEntry) -> Ordering {
        let first = match self {
            Self::Newest => known_first(a.modified, b.modified, true),
            Self::Oldest => known_first(a.modified, b.modified, false),
            Self::Name => Ordering::Equal,
            Self::Largest => known_first(a.bytes, b.bytes, true),
            Self::Longest => known_first(a.duration, b.duration, true),
        };
        first
            .then_with(|| by_name(&a.name, &b.name))
            .then_with(|| a.path.cmp(&b.path))
    }
}

/// Which files the library shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LibraryFilter {
    /// Every file.
    #[default]
    All,
    /// Finished recordings.
    Finished,
    /// Copies a repair made.
    RepairedCopies,
    /// Recordings that need a look: interrupted, unreadable or written by
    /// a newer version.
    NeedsAttention,
    /// Files being recorded now.
    InProgress,
}

impl LibraryFilter {
    /// Every filter, in the order a control cycles through them.
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Finished,
        Self::RepairedCopies,
        Self::NeedsAttention,
        Self::InProgress,
    ];

    /// The filter after this one, back to the first after the last.
    #[must_use]
    pub fn next(self) -> Self {
        let at = Self::ALL
            .iter()
            .position(|filter| *filter == self)
            .unwrap_or(0);
        Self::ALL[(at + 1) % Self::ALL.len()]
    }

    /// Whether a file in `state` is shown.
    #[must_use]
    pub fn admits(self, state: LibraryState) -> bool {
        match self {
            Self::All => true,
            Self::Finished => state == LibraryState::Complete,
            Self::RepairedCopies => state == LibraryState::RepairedCopy,
            Self::NeedsAttention => matches!(
                state,
                LibraryState::Interrupted
                    | LibraryState::Unreadable(_)
                    | LibraryState::NewerVersion
            ),
            Self::InProgress => state == LibraryState::Recording,
        }
    }
}

/// The entries `filter` admits, in `order`. Reads nothing from the disk.
#[must_use]
pub fn arrange(
    entries: &[LibraryEntry],
    order: LibraryOrder,
    filter: LibraryFilter,
) -> Vec<&LibraryEntry> {
    let mut shown: Vec<&LibraryEntry> = entries
        .iter()
        .filter(|entry| filter.admits(entry.state))
        .collect();
    shown.sort_by(|a, b| order.compare(a, b));
    shown
}

/// `a` before `b` when it is known and `b` is not; both known, by value,
/// largest first when `descending`.
fn known_first<T: Ord>(a: Option<T>, b: Option<T>, descending: bool) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) if descending => b.cmp(&a),
        (Some(a), Some(b)) => a.cmp(&b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// Names compared without regard to case, then as written.
fn by_name(a: &str, b: &str) -> Ordering {
    a.chars()
        .flat_map(char::to_lowercase)
        .cmp(b.chars().flat_map(char::to_lowercase))
        .then_with(|| a.cmp(b))
}

/// Why a recording was not moved to the recycle bin. The sentences are
/// for the user's screen and name no file.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TrashFailure {
    /// The file is being recorded.
    #[error("This recording is still being written.")]
    StillRecording,
    /// The recycle bin did not take it.
    #[error(transparent)]
    Bin(#[from] RecycleError),
}

/// Moves a recording the user chose to delete from the library to the
/// recycle bin, with the files only it uses.
pub struct RecordingTrash {
    bin: Arc<dyn RecycleBin>,
    in_progress: Arc<dyn ActiveOutputs>,
    companions: Vec<String>,
}

impl std::fmt::Debug for RecordingTrash {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecordingTrash")
            .field("companions", &self.companions)
            .finish_non_exhaustive()
    }
}

impl RecordingTrash {
    /// Moves recordings to `bin`, never one `in_progress` lists.
    #[must_use]
    pub fn new(bin: Arc<dyn RecycleBin>, in_progress: Arc<dyn ActiveOutputs>) -> Self {
        Self {
            bin,
            in_progress,
            companions: Vec::new(),
        }
    }

    /// Moves with each recording the files named after it with one of
    /// `extensions` added (`orjournal` takes `clip.mp4.orjournal` with
    /// `clip.mp4`).
    #[must_use]
    pub fn with_companions(mut self, extensions: &[&str]) -> Self {
        self.companions = extensions
            .iter()
            .map(|extension| (*extension).to_owned())
            .collect();
        self
    }

    /// The system's name when it has no recycle bin Open Record can
    /// reach: the library then offers no Delete.
    #[must_use]
    pub fn unsupported_on(&self) -> Option<&'static str> {
        self.bin.unsupported_on()
    }

    /// The files moved with `recording`: itself first, then each
    /// companion, whether it is there or not (the recycle bin skips the
    /// missing ones).
    #[must_use]
    pub fn files_of(&self, recording: &Path) -> Vec<PathBuf> {
        let name = recording
            .file_name()
            .map_or_else(OsString::new, OsString::from);
        let mut files = vec![recording.to_path_buf()];
        files.extend(self.companions.iter().map(|extension| {
            let mut companion = name.clone();
            companion.push(".");
            companion.push(extension);
            recording.with_file_name(companion)
        }));
        files
    }

    /// Move `recording` and its companions to the recycle bin in one
    /// operation. Blocks until the system answers: call it from a
    /// background thread.
    ///
    /// # Errors
    ///
    /// [`TrashFailure::StillRecording`] for a file being written; the
    /// recycle bin's refusal otherwise.
    pub fn recycle(&self, recording: &Path) -> Result<(), TrashFailure> {
        let files = self.files_of(recording);
        let writing = self.in_progress.in_progress().files;
        if files.iter().any(|file| writing.contains(file)) {
            warn!("a recording being written was not moved to the recycle bin");
            return Err(TrashFailure::StillRecording);
        }
        match self.bin.recycle(&files) {
            Ok(()) => {
                info!("a recording was moved to the recycle bin");
                Ok(())
            }
            Err(error) => {
                warn!(?error, "a recording was not moved to the recycle bin");
                Err(error.into())
            }
        }
    }
}

#[cfg(test)]
#[path = "recording_library/tests.rs"]
mod tests;
