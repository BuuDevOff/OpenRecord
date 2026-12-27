//! The folder of repaired copies (ADR-0344): what the Recovery page of
//! Settings shows and changes.
//!
//! [`crate::services::copies_folder::CopiesFolderService`] implements it.
//! Paths reach the UI, which shows them on the user's own screen, but
//! never the logs: a folder holds the account name.

use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::ports::recordings_folder::FolderProblem;
use crate::ports::volume_space::VolumeSpace;

/// The folder chosen for repaired copies, as the page shows it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CopiesFolderState {
    /// The folder chosen; `None` while copies go next to their recording.
    pub folder: Option<PathBuf>,
    /// Free space in it; `None` when it cannot be reached now, and copies
    /// go next to their recording until it can.
    pub space: Option<VolumeSpace>,
}

/// Why the folder could not be read, chosen or given up.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CopiesFolderError {
    /// The folder cannot take copies; nothing was saved.
    #[error("{0}")]
    Problem(FolderProblem),
    /// The choice could not be saved or read, for the reason given. The
    /// reason may hold a path: for the user's screen, never for the logs.
    #[error("{0}")]
    NotSaved(String),
    /// This build has no folder to choose for repaired copies.
    #[error("this build has no folder to choose for repaired copies")]
    Unavailable,
}

/// The Recovery page's port for the folder of repaired copies. Every call
/// reads the disk: call it from a background executor.
pub trait CopiesFolderSettings: Send + Sync {
    /// The folder as it stands. Nothing is created.
    ///
    /// # Errors
    ///
    /// When the saved choice cannot be read.
    fn state(&self) -> Result<CopiesFolderState, CopiesFolderError>;

    /// Check `folder` (made if missing, then a file written and deleted in
    /// it, as for the recordings folder) and keep it for the next copies.
    /// Copies made before stay where they are.
    ///
    /// # Errors
    ///
    /// Why the folder cannot be used or saved; nothing changes then.
    fn choose(&self, folder: &Path) -> Result<CopiesFolderState, CopiesFolderError>;

    /// Write copies next to their recording again.
    ///
    /// # Errors
    ///
    /// When the choice could not be saved.
    fn reset(&self) -> Result<CopiesFolderState, CopiesFolderError>;
}

/// A build with no folder to choose for repaired copies.
#[derive(Debug, Clone, Copy, Default)]
pub struct UnavailableCopiesFolder;

impl CopiesFolderSettings for UnavailableCopiesFolder {
    fn state(&self) -> Result<CopiesFolderState, CopiesFolderError> {
        Err(CopiesFolderError::Unavailable)
    }

    fn choose(&self, _folder: &Path) -> Result<CopiesFolderState, CopiesFolderError> {
        Err(CopiesFolderError::Unavailable)
    }

    fn reset(&self) -> Result<CopiesFolderState, CopiesFolderError> {
        Err(CopiesFolderError::Unavailable)
    }
}
