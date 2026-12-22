//! The system's recycle bin (ADR-0228): files the user deletes from the
//! recordings library go there, so they can be restored.
//!
//! On Windows the adapter hands the files to the shell's file operation
//! with undo. Where Open Record cannot reach a recycle bin yet, the
//! adapter refuses by naming the system ([`RecycleBin::unsupported_on`]);
//! it never falls back to removing the files for good.
//!
//! The port is synchronous and may wait on the disk: call it from a
//! background thread. No error message holds a path.

use std::path::PathBuf;

use thiserror::Error;

/// Why files did not go to the recycle bin. The sentences are for the
/// user's screen and name no file.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RecycleError {
    /// This system has no recycle bin Open Record can reach yet.
    #[error("Moving files to the trash is not available on {system} yet.")]
    Unsupported {
        /// The system, as its users name it (`macOS`, `Linux`).
        system: &'static str,
    },
    /// None of the files is there any more.
    #[error("The file is no longer there.")]
    Gone,
    /// The system could not recycle the files and the user kept them
    /// when it asked whether to delete them for good, or the operation
    /// was cancelled.
    #[error("The file was kept.")]
    Kept,
    /// The system refused: the file is open in another program, or this
    /// user may not remove it.
    #[error("The system did not move the file. It may be open in another program.")]
    Refused,
}

/// Moves files to the system's recycle bin.
pub trait RecycleBin: Send + Sync {
    /// The system's name when it has no recycle bin Open Record can
    /// reach; `None` where [`RecycleBin::recycle`] works.
    fn unsupported_on(&self) -> Option<&'static str>;

    /// Move `files` to the recycle bin in one operation, so one undo
    /// brings them all back. A file that is not there is skipped. Blocks
    /// until the system answers.
    ///
    /// # Errors
    ///
    /// [`RecycleError::Gone`] when none of `files` is there; otherwise
    /// why the files that were there stay.
    fn recycle(&self, files: &[PathBuf]) -> Result<(), RecycleError>;
}
