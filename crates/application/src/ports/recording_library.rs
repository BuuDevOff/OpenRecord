//! The recording library (ADR-0063, ADR-0228, `TASK.md` 8.7): what a
//! recordings folder holds, each recording with its size, duration,
//! tracks and state (finished, interrupted, repaired copy, being
//! recorded).
//!
//! [`RecordingLibrary::list`] reads the folder and its subfolders. The
//! adapter probes each container with the workspace's own readers (box
//! and cluster headers, never a decode) and never writes to the folder.
//! The folders are the truth: what a list read of the finished recordings
//! may be kept for the next one through
//! [`LibraryIndex`](super::library_index::LibraryIndex) (ADR-0322), and
//! every list is a refresh of it, so the port has no `refresh` of its own
//! (ADR-0228).
//!
//! The port is synchronous and reads the disk: call it from a background
//! thread. Paths reach the user's screen, never the logs.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use thiserror::Error;

use crate::ports::muxing::Container;
use crate::ports::recovery::UnrecoverableReason;

/// Where a file of the library stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryState {
    /// Finished and whole.
    Complete,
    /// Not finished cleanly (a crash, a power cut): a repair can copy
    /// what it holds to a new file.
    Interrupted,
    /// Nothing in it can be read.
    Unreadable(UnrecoverableReason),
    /// Being recorded right now; not read.
    Recording,
    /// Its journal was written by a newer version of Open Record; left
    /// alone.
    NewerVersion,
    /// A copy a repair made of another recording.
    RepairedCopy,
}

/// One file of the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryEntry {
    /// The file. For the user's screen, never for the logs.
    pub path: PathBuf,
    /// Its name, as shown.
    pub name: String,
    /// The container, from the file's extension and, for MP4, whether
    /// the scan found fragments; `None` for an extension Open Record
    /// does not write.
    pub container: Option<Container>,
    /// Length in bytes, when the file could be opened.
    pub bytes: Option<u64>,
    /// Last modification time, when the file could be opened and the
    /// system reports one.
    pub modified: Option<SystemTime>,
    /// Media time it holds: its longest track, less any gap a damaged
    /// fragment left. `None` when its samples were not read.
    pub duration: Option<Duration>,
    /// Video tracks found.
    pub video_tracks: usize,
    /// Audio tracks found.
    pub audio_tracks: usize,
    /// Codec labels of its tracks, in file order (`av01`, `Opus`…).
    pub codecs: Vec<String>,
    /// Where it stands.
    pub state: LibraryState,
    /// For a repaired copy, the recording it was made from.
    pub copy_of: Option<PathBuf>,
}

/// The library of one folder.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Library {
    /// The folder listed.
    pub folder: PathBuf,
    /// Newest first; files without a modification time last, by name.
    pub entries: Vec<LibraryEntry>,
    /// Subfolders that could not be read.
    pub unreadable_folders: usize,
}

impl Library {
    /// Bytes of every file whose length is known.
    #[must_use]
    pub fn total_bytes(&self) -> u64 {
        self.entries
            .iter()
            .filter_map(|entry| entry.bytes)
            .fold(0, u64::saturating_add)
    }
}

/// Why the library could not be listed. The sentence is for the user's
/// screen; it may hold the folder's name, never for the logs.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LibraryError {
    /// The folder could not be read.
    #[error("The recordings could not be listed: {0}.")]
    Scan(String),
    /// Nothing is where the folder should be, though the place it goes in
    /// is there: it was not made yet (the default folder before the first
    /// recording), or it was moved, renamed or deleted.
    #[error(
        "The recordings folder is no longer there: it was moved, renamed or deleted. Choose it again in Settings, Recording; otherwise the next recording makes it again, empty."
    )]
    Missing,
    /// The folder's drive or network share cannot be reached.
    #[error(
        "The recordings folder cannot be reached. Plug in its drive or connect to its network, then press Refresh."
    )]
    Unreachable,
    /// The system does not let this user read the folder.
    #[error(
        "You do not have permission to read the recordings folder. Change its permissions, or choose another one in Settings, Recording."
    )]
    Denied,
}

/// Lists the recordings of a folder.
pub trait RecordingLibrary: Send + Sync {
    /// The recordings of `folder` and of its subfolders, down to the
    /// adapter's depth limit, newest first. The files of `in_progress`
    /// are being recorded: listed as [`LibraryState::Recording`], not
    /// read. Never writes.
    ///
    /// # Errors
    ///
    /// When the folder cannot be read.
    fn list(&self, folder: &Path, in_progress: &[PathBuf]) -> Result<Library, LibraryError>;
}
