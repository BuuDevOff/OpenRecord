//! The folders scanned besides the recordings folder: those the recordings
//! of sources were written in (ADR-0465).

use std::io;
use std::path::PathBuf;

use tracing::{info, warn};

use super::{error_kind, StartupRecoveryService};
use crate::ports::recovery::RecoveryError;
use crate::services::recovery::RecoveryReport;

impl StartupRecoveryService {
    /// Scan `folders` too. One inside the recordings folder is scanned with
    /// it already. One that is not there, on a drive that is not connected or
    /// deleted since, is passed over.
    #[must_use]
    pub fn with_more_folders(mut self, folders: Vec<PathBuf>) -> Self {
        let main = self.folder.as_ref().ok();
        let mut more: Vec<PathBuf> = Vec::new();
        for folder in folders {
            let covered = main.into_iter().chain(&more);
            if !covered.into_iter().any(|kept| folder.starts_with(kept)) {
                more.push(folder);
            }
        }
        self.more = more;
        self
    }

    /// `outcome`, the scan of the recordings folder, with what the other
    /// folders hold. One of them that cannot be read hides nothing.
    pub(super) fn with_more(
        &self,
        outcome: Result<RecoveryReport, RecoveryError>,
    ) -> Result<RecoveryReport, RecoveryError> {
        let mut more = Vec::new();
        for folder in &self.more {
            match self.scan_folder(folder) {
                Ok(report) => more.push(report),
                Err(error) if is_missing(&error) => {
                    info!("a folder of recordings of sources is not there");
                }
                Err(error) => warn!(
                    error = error_kind(&error),
                    "a folder of recordings of sources could not be checked"
                ),
            }
        }
        let mut whole = match outcome {
            Ok(report) => report,
            // A default folder never made hides nothing of the others.
            Err(error) if is_missing(&error) && !self.chosen && !more.is_empty() => more.remove(0),
            Err(error) => return Err(error),
        };
        for report in more {
            whole.sessions.extend(report.sessions);
            whole.orphan_leftovers.extend(report.orphan_leftovers);
        }
        Ok(whole)
    }
}

fn is_missing(error: &RecoveryError) -> bool {
    matches!(
        error,
        RecoveryError::DirectoryUnreadable {
            kind: io::ErrorKind::NotFound,
            ..
        }
    )
}
