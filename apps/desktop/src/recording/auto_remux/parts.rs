//! The later parts of a split recording in the automatic remux (TASK.md
//! 8.1f, ADR-0176, ADR-0122): the launcher wrapper is told of each part's
//! name through the split's own hook, before the part is created, and the
//! remux converts the first file and then each part, in order, on the
//! same thread, after the same free-space check per file.
//!
//! The hook is also told of a name the recording tried and found taken
//! (ADR-0176): such a file is another one's, never converted. A name is
//! kept only when nothing had it when the hook was told, and converted
//! only when the recording then created it.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use openrecord_application::cancellation::CancellationToken;
use openrecord_application::ports::recorder::SplitRequest;
use openrecord_application::ports::remux::RemuxError;
use openrecord_application::services::remux::{AutoRemux, RemuxFailure, RemuxService};
use tracing::{info, warn};

/// The later parts of one split recording, in the order it made them.
#[derive(Debug, Default, Clone)]
pub(super) struct Parts(Arc<Mutex<Vec<PathBuf>>>);

impl Parts {
    /// `split`, whose hook also tells these parts of each later file,
    /// before the hook it was given.
    pub(super) fn watch(&self, mut split: SplitRequest) -> SplitRequest {
        let given = split.before_part.take();
        let parts = self.clone();
        split.before_part = Some(Arc::new(move |part: &Path| {
            // Told before the file is created: a name taken already is
            // another file's.
            if !part.exists() {
                parts
                    .0
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(part.to_owned());
            }
            if let Some(given) = &given {
                given(part);
            }
        }));
        split
    }

    /// The parts the recording created, in order.
    pub(super) fn created(&self) -> Vec<PathBuf> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|part| part.is_file())
            .cloned()
            .collect()
    }
}

/// What the remux of a recording's files came to, for the hooks of
/// [`super::RemuxJobs`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Outcome {
    /// Every file that was converted was written, and one at least.
    Written,
    /// One file at least was not converted.
    Failed,
    /// The remux was cancelled, or nothing was converted.
    Nothing,
}

/// Convert each of `files` as `policy` says, in order, until `cancel`.
/// A file that fails does not stop the next ones. Logs no path.
pub(super) fn remux_each(
    service: &RemuxService,
    policy: AutoRemux,
    files: &[PathBuf],
    cancel: &CancellationToken,
) -> Outcome {
    let mut written = false;
    let mut failed = false;
    for (index, file) in files.iter().enumerate() {
        if cancel.is_cancelled() {
            info!("the remux was cancelled; the parts left are not converted");
            return Outcome::Nothing;
        }
        match service.after_recording(policy, file, cancel) {
            Ok(Some(remuxed)) => {
                info!(part = index + 1, bytes = remuxed.bytes, "recording remuxed");
                written = true;
            }
            Ok(None) => {}
            Err(RemuxFailure::Remux(RemuxError::Cancelled)) => {
                info!("the remux was cancelled; nothing was left behind");
                return Outcome::Nothing;
            }
            Err(error) => {
                warn!(part = index + 1, %error, "the recording was not remuxed");
                failed = true;
            }
        }
    }
    if failed {
        Outcome::Failed
    } else if written {
        Outcome::Written
    } else {
        Outcome::Nothing
    }
}

#[cfg(test)]
#[path = "parts_tests.rs"]
mod tests;
