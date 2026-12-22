//! The index of the recordings library (ADR-0063, ADR-0322, `TASK.md`
//! 8.7): what the last list of a folder found in its finished recordings,
//! so that the next one does not read their headers again.
//!
//! The index is a cache, never the truth. The folder is listed each time;
//! a recording is taken from the index only while its length, its
//! modification time and its recovery journal are those it was read with,
//! and one that is gone from the folder is dropped from the index. Losing
//! the index loses nothing: the next list reads every recording again.
//!
//! The calls may read and write a small file: make them from a background
//! thread, as [`RecordingLibrary::list`] is. Paths never reach the logs.
//!
//! [`RecordingLibrary::list`]: super::recording_library::RecordingLibrary::list

use std::fmt;
use std::path::Path;

use crate::ports::recording_library::LibraryEntry;
use crate::ports::recovery::FileFingerprint;

/// A finished recording, or a repaired copy, as it was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexedRecording {
    /// What the library lists for it. Its length and modification time
    /// say which file was read.
    pub entry: LibraryEntry,
    /// The recovery journal next to it when it was read; `None` when it
    /// had none.
    pub journal: Option<FileFingerprint>,
}

/// Keeps what was read of the recordings of each folder. It never fails:
/// an index that cannot be read or written only costs reading the
/// recordings again, and the adapter logs why.
pub trait LibraryIndex: fmt::Debug + Send + Sync {
    /// The recordings kept for `folder`, in no order; empty when there
    /// are none.
    fn recordings(&self, folder: &Path) -> Vec<IndexedRecording>;

    /// Keep `recordings`, and nothing else, for `folder`. A recording
    /// the index cannot keep is left out.
    fn replace(&self, folder: &Path, recordings: Vec<IndexedRecording>);
}
