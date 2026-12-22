//! The folder of the Instant Delay ring file (`TASK.md` 17.3e,
//! ADR-0242): what the Instant Delay page of Settings shows and changes,
//! and where the composition root activates the ring.
//!
//! [`crate::services::delay_folder::DelayFolderService`] owns the rule
//! (the folder chosen in Settings, else the default folder in the
//! per-user cache the composition root names) and implements
//! [`DelayFolderSettings`].
//!
//! Paths reach the UI, which shows them on the user's own screen, but
//! never the logs: a folder holds the account name.

use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::ports::recordings_folder::FolderProblem;
use crate::ports::volume_space::VolumeSpace;

/// Which rule named the ring file's folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DelayFolderSource {
    /// The default: `delay` in Open Record's folder of the per-user cache.
    Default,
    /// The folder chosen in Settings.
    Chosen,
}

/// The ring file's folder as the Instant Delay page shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DelayFolderState {
    /// Where the next ring file goes; `None` when no folder was chosen and
    /// the system names no cache folder.
    pub folder: Option<PathBuf>,
    /// Which rule named it.
    pub source: DelayFolderSource,
    /// Free space on the folder's volume (on the nearest folder above it
    /// that exists while it is not made yet); `None` when it could not be
    /// read.
    pub space: Option<VolumeSpace>,
}

/// Why the ring file's folder could not be read, chosen or reset.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DelayFolderError {
    /// The folder cannot take the ring file; nothing was saved.
    #[error("{0}")]
    Problem(FolderProblem),
    /// The choice could not be saved or read, for the reason given. The
    /// reason may hold a path: it is for the user's screen, never for the
    /// logs.
    #[error("{0}")]
    NotSaved(String),
    /// This build has no folder to choose for the delay.
    #[error("Choosing a folder for the delay is not available in this build.")]
    Unavailable,
}

/// The Instant Delay page's port for the ring file's folder.
///
/// Every call reads free space, and `choose` checks the disk and saves
/// the preferences: call them from a background executor.
pub trait DelayFolderSettings: Send + Sync {
    /// The folder as it stands, with the free space on its volume.
    /// Nothing is created.
    ///
    /// # Errors
    ///
    /// When the saved choice cannot be read.
    fn state(&self) -> Result<DelayFolderState, DelayFolderError>;

    /// Check `folder` (made if missing, then a file written and deleted
    /// in it, as for the recordings folder) and keep it for the ring
    /// file. Nothing is saved when the check fails. The next activation
    /// uses it; a delay already running keeps its file where it is.
    ///
    /// # Errors
    ///
    /// Why the folder cannot be used, or why it could not be saved.
    fn choose(&self, folder: &Path) -> Result<DelayFolderState, DelayFolderError>;

    /// Go back to the default folder. Nothing is created or checked: the
    /// default folder is made when the delay is activated.
    ///
    /// # Errors
    ///
    /// When the choice could not be saved.
    fn reset(&self) -> Result<DelayFolderState, DelayFolderError>;
}

/// A build with no folder to choose for the delay: every call says so.
#[derive(Debug, Clone, Copy, Default)]
pub struct UnavailableDelayFolder;

impl DelayFolderSettings for UnavailableDelayFolder {
    fn state(&self) -> Result<DelayFolderState, DelayFolderError> {
        Err(DelayFolderError::Unavailable)
    }

    fn choose(&self, _folder: &Path) -> Result<DelayFolderState, DelayFolderError> {
        Err(DelayFolderError::Unavailable)
    }

    fn reset(&self) -> Result<DelayFolderState, DelayFolderError> {
        Err(DelayFolderError::Unavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unavailable_folder_refuses_every_call_with_one_sentence() {
        let folder = UnavailableDelayFolder;
        assert_eq!(folder.state(), Err(DelayFolderError::Unavailable));
        assert_eq!(
            folder.choose(Path::new("/elsewhere")),
            Err(DelayFolderError::Unavailable)
        );
        assert_eq!(folder.reset(), Err(DelayFolderError::Unavailable));
        assert_eq!(
            DelayFolderError::Problem(FolderProblem::Full).to_string(),
            FolderProblem::Full.to_string()
        );
    }
}
