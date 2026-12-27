//! Where a repaired copy is written (ADR-0344): next to its recording, or
//! in the folder chosen in Settings > Recovery.
//!
//! The folder is read as each repair starts, never made here: one that is
//! gone, such as an unplugged disk, stays gone. When it cannot take the
//! copy, the copy is written next to the recording instead and the report
//! says why, so a repair the user asked for is never lost to a setting.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tracing::warn;

use super::{error_kind, io_kind, StartupRecoveryService};
use crate::cancellation::cancellation_pair;
use crate::ports::recovery::{RecoveryError, RepairExtent, SessionScan};
use crate::ports::startup_recovery::{CopiesFolderProblem, CopyPlace};
use crate::services::recovery::RepairResult;

/// Gives the folder chosen for repaired copies, `None` for next to each
/// recording.
pub type CopiesFolderSource = Arc<dyn Fn() -> Option<PathBuf> + Send + Sync>;

impl StartupRecoveryService {
    /// Write repaired copies into the folder `source` gives as each repair
    /// starts (ADR-0344).
    #[must_use]
    pub fn with_copies_folder(mut self, source: CopiesFolderSource) -> Self {
        self.copies = Some(source);
        self
    }

    /// The folder chosen for the copy of `session`, `None` when it goes
    /// next to its recording.
    pub(super) fn folder_for_copy(&self, session: &SessionScan) -> Option<PathBuf> {
        let folder = self.copies.as_ref()?()?;
        (session.media.parent() != Some(folder.as_path())).then_some(folder)
    }

    /// The copies earlier sessions made of `session`: those the scan found
    /// next to it, then those in `folder`.
    pub(super) fn earlier_copies(
        &self,
        session: &SessionScan,
        folder: Option<&Path>,
    ) -> Vec<(PathBuf, CopyPlace)> {
        let mut copies: Vec<_> = session
            .outputs
            .iter()
            .map(|output| (output.clone(), CopyPlace::BesideRecording))
            .collect();
        if let Some(folder) = folder {
            let there = self.recovery.copies_in(session, folder);
            copies.extend(
                there
                    .into_iter()
                    .map(|copy| (copy, CopyPlace::ChosenFolder)),
            );
        }
        copies
    }

    /// Copy `session` into `folder`, or next to the recording without one
    /// or when `folder` cannot take the copy, then check the copy.
    pub(super) fn copy_to(
        &self,
        session: &SessionScan,
        extent: RepairExtent,
        folder: Option<&Path>,
    ) -> (Option<RepairResult>, CopyPlace) {
        let (_canceller, cancel) = cancellation_pair();
        let beside = || self.recovery.repair(&[session], extent, &cancel).pop();
        let Some(folder) = folder else {
            return (beside(), CopyPlace::BesideRecording);
        };
        let result = self.recovery.repair_into(session, extent, folder, &cancel);
        match result.repair.as_ref().err().and_then(folder_problem) {
            None => (Some(result), CopyPlace::ChosenFolder),
            Some(problem) => {
                if let Err(error) = &result.repair {
                    warn!(
                        error = error_kind(error),
                        io = ?io_kind(error),
                        "the folder of repaired copies could not be used; copying next to the \
                         recording"
                    );
                }
                (beside(), CopyPlace::BesideInstead(problem))
            }
        }
    }
}

/// What `error` says of the folder a copy was to go to; `None` when
/// writing next to the recording would fail the same way.
fn folder_problem(error: &RecoveryError) -> Option<CopiesFolderProblem> {
    match error {
        RecoveryError::DirectoryUnreadable { kind, .. } if *kind == io::ErrorKind::NotFound => {
            Some(CopiesFolderProblem::Missing)
        }
        RecoveryError::InsufficientSpace { .. }
        | RecoveryError::Io {
            kind:
                io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded | io::ErrorKind::FileTooLarge,
            ..
        } => Some(CopiesFolderProblem::Full),
        // An error on the recording itself comes back from the second try,
        // which is then the one shown.
        RecoveryError::DirectoryUnreadable { .. }
        | RecoveryError::FreeSpaceUnknown { .. }
        | RecoveryError::NoOutputName { .. }
        | RecoveryError::CopyCheckFailed { .. }
        | RecoveryError::Io { .. } => Some(CopiesFolderProblem::Unusable),
        _ => None,
    }
}
