//! The files Open Record writes for its own use and nobody asked for
//! (ADR-0344): the crash logs of the settings folder and the update
//! installers it downloaded. Settings > Privacy shows and deletes the
//! crash logs, and removes both once they are old when the user turned
//! that on.
//!
//! Nothing here is ever a recording, a repaired copy, a recovery journal,
//! a setting or a backup of one: a store only lists the names it gives
//! its own files, in its own folder. Paths reach the UI, which shows the
//! crash logs' folder on the user's screen, never the logs: a folder
//! holds the account name.

use std::io;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use thiserror::Error;

/// A kind of file Open Record writes for itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OwnFileKind {
    /// The redacted crash logs (ADR-0219).
    CrashLogs,
    /// The update installers downloaded and not installed (ADR-0036).
    UpdateInstallers,
}

/// How many files, and what they take.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FileTally {
    /// Files.
    pub files: u32,
    /// Bytes they hold together.
    pub bytes: u64,
}

impl FileTally {
    /// One more file of `bytes`.
    pub fn add(&mut self, bytes: u64) {
        self.files = self.files.saturating_add(1);
        self.bytes = self.bytes.saturating_add(bytes);
    }

    /// No file at all.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.files == 0
    }
}

/// Files of one kind that can be removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OwnFiles {
    /// What they are.
    pub kind: OwnFileKind,
    /// How many, and what they take.
    pub tally: FileTally,
}

/// One kind of file, on disk. An adapter lists only the regular files it
/// named itself in its own folder, never follows a link, and leaves a file
/// in use alone. Every call reads the disk.
pub trait OwnFileStore: Send + Sync {
    /// What the files are.
    fn kind(&self) -> OwnFileKind;

    /// The files made at least `age` before `now`. A folder not made yet
    /// holds none.
    ///
    /// # Errors
    ///
    /// When the folder cannot be read.
    fn older_than(&self, age: Duration, now: SystemTime) -> io::Result<FileTally>;

    /// Delete the files [`Self::older_than`] counts, and say what was
    /// deleted: a file that could not be is not counted, and stays.
    ///
    /// # Errors
    ///
    /// When the folder cannot be read.
    fn remove_older_than(&self, age: Duration, now: SystemTime) -> io::Result<FileTally>;
}

/// The crash logs kept on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrashLogsKept {
    /// Their folder; not made until the first crash.
    pub folder: PathBuf,
    /// How many there are.
    pub tally: FileTally,
}

/// What the Privacy page shows of Open Record's own files.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OwnFilesState {
    /// How many days files are kept; `None` while none is removed by age.
    pub keep_days: Option<u32>,
    /// The crash logs, `None` when this run writes none.
    pub crash_logs: Option<CrashLogsKept>,
}

/// Why Open Record's own files could not be shown, kept or removed.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum OwnFilesError {
    /// The files could not be read.
    #[error("the folder could not be read ({0})")]
    NotRead(io::ErrorKind),
    /// Some files could not be deleted.
    #[error("{0} could not be deleted")]
    NotDeleted(u32),
    /// The choice could not be read or saved, for the reason given, which
    /// may hold a path: for the screen, never for the logs.
    #[error("{0}")]
    NotSaved(String),
    /// This build keeps no such file.
    #[error("not available in this build")]
    Unavailable,
}

/// The Privacy page's port for Open Record's own files. Every call reads
/// the disk: call it from a background executor.
pub trait OwnFilesSettings: Send + Sync {
    /// The choice kept and the crash logs. Changes nothing.
    ///
    /// # Errors
    ///
    /// When either cannot be read.
    fn state(&self) -> Result<OwnFilesState, OwnFilesError>;

    /// What keeping files `days` days would remove now, a line for each
    /// kind this build writes, empty ones included. Removes nothing.
    ///
    /// # Errors
    ///
    /// When a folder cannot be read.
    fn would_remove(&self, days: u32) -> Result<Vec<OwnFiles>, OwnFilesError>;

    /// Keep files `days` days from now on, and remove the older ones now;
    /// with `None`, remove none by age any more. Returns what was removed.
    ///
    /// # Errors
    ///
    /// When the choice is not valid or could not be saved: nothing is
    /// removed then.
    fn keep(&self, days: Option<u32>) -> Result<Vec<OwnFiles>, OwnFilesError>;

    /// Delete every crash log. Returns what was deleted.
    ///
    /// # Errors
    ///
    /// When the folder cannot be read, or some stay.
    fn delete_crash_logs(&self) -> Result<FileTally, OwnFilesError>;
}

/// A build that keeps no file of its own: nothing to show or remove.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoOwnFiles;

impl OwnFilesSettings for NoOwnFiles {
    fn state(&self) -> Result<OwnFilesState, OwnFilesError> {
        Err(OwnFilesError::Unavailable)
    }

    fn would_remove(&self, _days: u32) -> Result<Vec<OwnFiles>, OwnFilesError> {
        Err(OwnFilesError::Unavailable)
    }

    fn keep(&self, _days: Option<u32>) -> Result<Vec<OwnFiles>, OwnFilesError> {
        Err(OwnFilesError::Unavailable)
    }

    fn delete_crash_logs(&self) -> Result<FileTally, OwnFilesError> {
        Err(OwnFilesError::Unavailable)
    }
}
