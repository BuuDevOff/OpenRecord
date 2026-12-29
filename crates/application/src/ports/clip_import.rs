//! Clips made by another program, copied beside ours (ADR-0428).
//!
//! The originals are only read: nothing here moves, changes or deletes
//! one. Links and junctions are never followed out of the folder given.
//! The names of folders and files are the user's own: shown at most,
//! never logged.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::cancellation::CancellationToken;

/// A clip of another program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtherClip {
    /// The file.
    pub path: PathBuf,
    /// The folder it is in, below the one of the clips: its game.
    pub game: Option<String>,
    /// Its length in bytes.
    pub bytes: u64,
}

/// The clips of a folder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OtherClips {
    /// The clips, by path.
    pub clips: Vec<OtherClip>,
    /// Whether the folder holds more than one import takes.
    pub more: bool,
}

/// Why clips could not be brought.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ClipImportError {
    /// The folder of the clips cannot be read.
    #[error("This folder could not be read.")]
    Unreadable,
    /// The folder holds the one of our clips, or is in it.
    #[error("This folder is the one Open Record keeps its clips in, or holds it.")]
    OwnFolder,
    /// The recordings folder cannot be used.
    #[error("The recordings folder cannot be used.")]
    NoRecordingsFolder,
    /// The disk has too little space, the reserve kept for recordings
    /// included.
    #[error("There is not enough free space on the disk of the recordings folder.")]
    NoSpace,
    /// The import was cancelled.
    #[error("The import was cancelled.")]
    Cancelled,
    /// A clip changed or went since it was listed, or cannot be read.
    #[error("A clip could not be read.")]
    ClipUnreadable,
    /// A copy could not be written.
    #[error("A copy could not be written.")]
    NotWritten,
}

/// What an import would copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipsFound {
    /// The folder looked at.
    pub folder: PathBuf,
    /// Clips to copy.
    pub count: usize,
    /// Their size, in bytes.
    pub bytes: u64,
    /// Clips copied before.
    pub already: usize,
    /// Whether the folder holds more than one import takes.
    pub more: bool,
}

/// What an import copied.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ClipsBrought {
    /// Clips copied.
    pub copied: usize,
    /// Clips copied before, left alone.
    pub already: usize,
    /// Clips that could not be copied.
    pub failed: usize,
    /// Why it ended before the last clip, if it did. What was copied until
    /// then stays.
    pub stopped: Option<ClipImportError>,
}

/// The files of an import of clips. Touches the disk: call it from a
/// background thread.
pub trait OtherProgramClips: Send + Sync {
    /// Where Medal keeps its clips on this computer, when that folder is
    /// in one of the usual places.
    fn found(&self) -> Option<PathBuf>;

    /// The videos of `folder`.
    ///
    /// # Errors
    ///
    /// [`ClipImportError::Unreadable`].
    fn list(&self, folder: &Path) -> Result<OtherClips, ClipImportError>;

    /// Whether one of the two folders is the other, or holds it.
    fn overlap(&self, one: &Path, other: &Path) -> bool;

    /// The copy of `clip` already in the folder `into`: the same name, or
    /// that name with a number, and the same length. None of `taken`,
    /// which are copies of other clips.
    fn copy_of(&self, clip: &OtherClip, into: &Path, taken: &HashSet<PathBuf>) -> Option<PathBuf>;

    /// Copy `clip` into the folder `into`, made if it is missing, under a
    /// name nothing has there. `progress` is told of the bytes written
    /// since its last call. A copy that does not end leaves no file.
    ///
    /// # Errors
    ///
    /// [`ClipImportError::Cancelled`], [`ClipImportError::ClipUnreadable`],
    /// [`ClipImportError::NoSpace`] or [`ClipImportError::NotWritten`].
    fn copy(
        &self,
        clip: &OtherClip,
        into: &Path,
        progress: &mut dyn FnMut(u64),
        cancel: &CancellationToken,
    ) -> Result<PathBuf, ClipImportError>;
}

/// Brings the clips of another program, for the views.
pub trait ClipImporter: Send + Sync {
    /// Where the clips are, when they are in a usual place.
    fn found(&self) -> Option<PathBuf>;

    /// What copying the clips of `folder` would do. Copies nothing.
    ///
    /// # Errors
    ///
    /// Why they cannot be brought.
    fn look(&self, folder: &Path) -> Result<ClipsFound, ClipImportError>;

    /// Copy the clips of `folder` that were not copied before, telling
    /// `progress` the bytes copied so far and those to copy in all.
    ///
    /// # Errors
    ///
    /// Why nothing was copied. An import that ends early says so in its
    /// answer.
    fn bring(
        &self,
        folder: &Path,
        progress: &(dyn Fn(u64, u64) + Sync),
        cancel: &CancellationToken,
    ) -> Result<ClipsBrought, ClipImportError>;
}
