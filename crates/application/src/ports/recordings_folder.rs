//! The recordings folder: where the Record control writes its files, and
//! what the Recording page of Settings shows and changes (ADR-0027).
//!
//! [`crate::services::recordings_folder::RecordingsFolderService`] owns
//! the rule (in debug builds a folder named by the developer, else the
//! folder chosen in Settings, else the default the composition root
//! names) and implements both the recorder's
//! [`RecordingFolder`](crate::ports::recorder::RecordingFolder) and
//! [`RecordingsFolderSettings`] below. An adapter checks folders on disk
//! through [`FolderCheck`].
//!
//! Paths reach the UI, which shows them on the user's own screen, but
//! never the logs: a folder holds the account name.

use std::path::{Path, PathBuf};

use openrecord_domain::naming::FileNameTemplate;
use thiserror::Error;

/// Why a folder cannot take recordings.
///
/// The recorder shows each sentence after "Could not start recording: ",
/// so each stays within 31 characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum FolderProblem {
    /// No folder was chosen and the system names no Videos folder.
    #[error("There is no Videos folder.")]
    NoFolder,
    /// The folder setting could not be read, so nothing says where to go.
    #[error("Cannot read the folder setting.")]
    SettingUnreadable,
    /// The folder or the drive it is on cannot be reached: an unplugged
    /// drive, a share that is offline.
    #[error("The folder is not available.")]
    Unavailable,
    /// A file has the folder's name, or the name of a folder above it.
    #[error("A file has the folder's name.")]
    NotAFolder,
    /// The system refused to make the folder or to write in it.
    #[error("No permission for the folder.")]
    Denied,
    /// Windows' controlled folder access keeps programs it does not know
    /// out of the folder; the user can let Open Record in, or choose
    /// another one.
    #[error("Windows protects this folder.")]
    Protected,
    /// The folder is on a read-only volume.
    #[error("The folder is read-only.")]
    ReadOnly,
    /// The volume is full.
    #[error("The disk is full.")]
    Full,
    /// The folder could not be made, for another reason.
    #[error("The folder could not be made.")]
    NotMade,
    /// A file could not be written in the folder, for another reason.
    #[error("The folder cannot be written.")]
    NotWritable,
}

/// Checks folders on disk.
///
/// The check blocks on the disk: call it from a background executor.
pub trait FolderCheck: Send + Sync {
    /// Make `folder` and the folders above it if they are missing, then
    /// check that a file can be written in it: create a uniquely named
    /// temporary file inside it, never replacing one, and delete it.
    /// Nothing else in the folder is read or changed.
    ///
    /// # Errors
    ///
    /// Why the folder cannot take recordings.
    fn prepare(&self, folder: &Path) -> Result<(), FolderProblem>;
}

/// Which rule named the recordings folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FolderSource {
    /// The system's default: `Open Record` in the user's Videos folder.
    Default,
    /// The folder chosen in Settings.
    Chosen,
    /// A debug build's `OPENRECORD_RECORDINGS_DIR`, which wins over both.
    Override,
}

impl FolderSource {
    /// How the logs name the folder: they never carry its path.
    #[must_use]
    pub fn log_name(self) -> &'static str {
        match self {
            Self::Default => "default folder",
            Self::Chosen => "custom folder",
            Self::Override => "debug override folder",
        }
    }
}

/// The recordings folder as the Recording page of Settings shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordingsFolderState {
    /// Where the next recording goes; `None` when nothing names a folder
    /// (no folder chosen and no Videos folder).
    pub folder: Option<PathBuf>,
    /// Which rule named it.
    pub source: FolderSource,
    /// The folder chosen in Settings, kept while a debug override hides
    /// it.
    pub chosen: Option<PathBuf>,
}

/// Why the recordings folder could not be read, chosen or reset.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RecordingsFolderError {
    /// The folder cannot take recordings; nothing was saved.
    #[error("{0}")]
    Problem(FolderProblem),
    /// The choice could not be saved, for the reason given. The reason may
    /// hold a path: it is for the user's screen, never for the logs.
    #[error("{0}")]
    NotSaved(String),
    /// This build has no recordings folder to choose.
    #[error("Choosing a recordings folder is not available in this build.")]
    Unavailable,
}

/// The Recording page's port: the folder recordings go to, chosen or
/// reset to the default, and the pattern their files are named with.
///
/// `choose`, `reset` and `save_file_name_template` check the disk or save
/// the preferences: call them from a background executor.
pub trait RecordingsFolderSettings: Send + Sync {
    /// The folder as it stands. Nothing is created or checked.
    ///
    /// # Errors
    ///
    /// When the saved choice cannot be read.
    fn state(&self) -> Result<RecordingsFolderState, RecordingsFolderError>;

    /// Check `folder` (see [`FolderCheck::prepare`]) and keep it as the
    /// recordings folder. Nothing is saved when the check fails.
    ///
    /// # Errors
    ///
    /// Why the folder cannot be used, or why it could not be saved.
    fn choose(&self, folder: &Path) -> Result<RecordingsFolderState, RecordingsFolderError>;

    /// Go back to the default folder. Nothing is created or checked: the
    /// default folder is made when a recording starts.
    ///
    /// # Errors
    ///
    /// When the choice could not be saved.
    fn reset(&self) -> Result<RecordingsFolderState, RecordingsFolderError>;

    /// The pattern the next recording is named with: the one saved, else
    /// the default. A setting that cannot be read gives the default.
    fn file_name_template(&self) -> FileNameTemplate;

    /// Keep `template` as the pattern recordings are named with and
    /// return the pattern now used. The default is kept as no choice, so
    /// a later default applies.
    ///
    /// # Errors
    ///
    /// When the pattern could not be saved.
    fn save_file_name_template(
        &self,
        template: &FileNameTemplate,
    ) -> Result<FileNameTemplate, RecordingsFolderError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The recorder's prefix; each problem follows it on the status line.
    const PREFIX: &str = "Could not start recording: ";
    /// The status line's budget, in characters (ADR-0027).
    const STATUS_BUDGET: usize = 58;

    const ALL: [FolderProblem; 9] = [
        FolderProblem::NoFolder,
        FolderProblem::SettingUnreadable,
        FolderProblem::Unavailable,
        FolderProblem::NotAFolder,
        FolderProblem::Denied,
        FolderProblem::ReadOnly,
        FolderProblem::Full,
        FolderProblem::NotMade,
        FolderProblem::NotWritable,
    ];

    #[test]
    fn every_problem_is_one_short_sentence_that_fits_the_status_line() {
        for problem in ALL {
            let sentence = problem.to_string();
            assert!(sentence.ends_with('.'), "{sentence}");
            assert!(sentence.starts_with(char::is_uppercase), "{sentence}");
            assert_eq!(sentence.matches(". ").count(), 0, "{sentence}");
            let line = format!("{PREFIX}{sentence}");
            assert!(
                line.chars().count() <= STATUS_BUDGET,
                "{line:?} is longer than {STATUS_BUDGET} characters"
            );
        }
    }

    #[test]
    fn logs_name_the_rule_never_the_folder() {
        assert_eq!(FolderSource::Chosen.log_name(), "custom folder");
        assert_eq!(FolderSource::Default.log_name(), "default folder");
        assert!(FolderSource::Override.log_name().contains("override"));
    }
}
