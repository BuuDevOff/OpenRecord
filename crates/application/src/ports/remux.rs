//! Remuxing a finished recording into another container (`TASK.md` 8.7).
//!
//! Recordings are written as fragmented MP4 so that a crash keeps what
//! was written (ADR-0010, ADR-0013). Some editors and players read a
//! classic MP4, whose sample tables sit in one `moov`, better. A
//! [`Remuxer`] copies the samples of a finished recording into a new
//! file of another container, without decoding them; the recording is
//! only read. The use case,
//! [`RemuxService`](crate::services::remux::RemuxService), checks free
//! space between [`Remuxer::plan`] and [`Remuxer::remux`].
//!
//! [`edit`] cuts to the exact frame and changes the shape of the picture,
//! which encodes some pictures again.
//!
//! [`stems`] exports a recording's audio tracks as WAV files, the other
//! kind of file the library makes from a recording.
//!
//! Paths reach the UI, never the logs.

pub mod edit;
pub mod stems;

use std::path::{Path, PathBuf};
use std::time::Duration;

use thiserror::Error;

use crate::cancellation::CancellationToken;
use crate::ports::muxing::Container;

/// What a remux will write, read from the recording before anything is
/// written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemuxPlan {
    /// The recording.
    pub source: PathBuf,
    /// The container of the new file.
    pub target: Container,
    /// Exact length of the new file, in bytes.
    pub output_len: u64,
    /// Tracks copied.
    pub tracks: usize,
    /// Samples copied, all tracks together.
    pub samples: u64,
    /// Presentation time of the longest track.
    pub duration: Duration,
}

/// A finished remux.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remuxed {
    /// The recording, unchanged.
    pub source: PathBuf,
    /// The new file.
    pub output: PathBuf,
    /// Its length in bytes.
    pub bytes: u64,
}

/// The part of a finished file a cut keeps, read from the file before
/// anything is written (`TASK.md` 18.4b, ADR-0390).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CutPlan {
    /// The file.
    pub source: PathBuf,
    /// The start and the end asked for.
    pub asked: (Duration, Duration),
    /// Where the part starts: at a keyframe, at or before the start asked
    /// for, as nothing is encoded again.
    pub start: Duration,
    /// Where it ends.
    pub end: Duration,
    /// Exact length of the new file, in bytes.
    pub output_len: u64,
}

/// Why a remux did not happen. Each sentence is for the user's screen and
/// holds no path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum RemuxError {
    /// This remuxer cannot write that container.
    #[error("This recording cannot be converted to that format.")]
    TargetUnsupported,
    /// The recording is not a fragmented MP4, or uses a structure the
    /// remuxer does not handle.
    #[error("This recording's format cannot be converted.")]
    SourceUnsupported,
    /// The recording ends inside a box or holds a damaged one: repair it
    /// first.
    #[error("The recording is not complete; repair it first.")]
    NotFinished,
    /// The recording leaves out time between two fragments (a repaired
    /// copy that skipped damage), which a classic MP4 cannot say.
    #[error("The recording has a gap and cannot be converted.")]
    Gap,
    /// The recording could not be opened or read.
    #[error("The recording could not be read.")]
    Unreadable,
    /// The folder or its drive cannot be reached.
    #[error("The folder is not available.")]
    Unavailable,
    /// The system refused to write in the folder.
    #[error("No permission for the folder.")]
    Denied,
    /// The volume is full.
    #[error("The disk is full.")]
    Full,
    /// Every name the remuxer tries is taken.
    #[error("Too many converted copies have the same name.")]
    NamesTaken,
    /// The remux was cancelled; nothing was left behind.
    #[error("The conversion was cancelled.")]
    Cancelled,
    /// The recording changed between the plan and the remux.
    #[error("The recording changed; try again.")]
    Changed,
    /// The pictures encoded for an exact cut do not have the codec
    /// configuration of the file's: they cannot follow one another.
    #[error("This video was encoded with other settings than those of now.")]
    Differs,
    /// The new file could not be written, for another reason.
    #[error("The converted file could not be written.")]
    Failed,
}

/// Copies a recording's samples into a file of another container.
///
/// Blocking: call it from a background thread.
pub trait Remuxer: Send + Sync {
    /// The containers it can write.
    fn targets(&self) -> Vec<Container>;

    /// Read `source` and say what remuxing it to `target` writes. Reads
    /// only.
    ///
    /// # Errors
    ///
    /// Why `source` cannot be remuxed to `target`.
    fn plan(&self, source: &Path, target: Container) -> Result<RemuxPlan, RemuxError>;

    /// Write the new file of `plan` next to its recording, never
    /// replacing a file, and return where it went. The recording is only
    /// read. On an error or a cancellation, nothing new is left behind.
    ///
    /// # Errors
    ///
    /// Why the new file was not written.
    fn remux(&self, plan: &RemuxPlan, cancel: &CancellationToken) -> Result<Remuxed, RemuxError>;

    /// Read `source` and say what keeping only its part from `start` to
    /// `end` writes. Reads only. A remuxer that cannot cut refuses.
    ///
    /// # Errors
    ///
    /// Why `source` cannot be cut there.
    fn plan_cut(
        &self,
        source: &Path,
        start: Duration,
        end: Duration,
    ) -> Result<CutPlan, RemuxError> {
        let _ = (source, start, end);
        Err(RemuxError::TargetUnsupported)
    }

    /// Write the part of `plan` as a new file next to its source, as
    /// [`Self::remux`] does.
    ///
    /// # Errors
    ///
    /// Why the new file was not written.
    fn cut(&self, plan: &CutPlan, cancel: &CancellationToken) -> Result<Remuxed, RemuxError> {
        let _ = (plan, cancel);
        Err(RemuxError::TargetUnsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_error_is_one_sentence_without_a_path() {
        for error in [
            RemuxError::TargetUnsupported,
            RemuxError::SourceUnsupported,
            RemuxError::NotFinished,
            RemuxError::Gap,
            RemuxError::Unreadable,
            RemuxError::Unavailable,
            RemuxError::Denied,
            RemuxError::Full,
            RemuxError::NamesTaken,
            RemuxError::Cancelled,
            RemuxError::Changed,
            RemuxError::Differs,
            RemuxError::Failed,
        ] {
            let sentence = error.to_string();
            assert!(sentence.ends_with('.'), "{sentence}");
            assert!(sentence.starts_with(char::is_uppercase), "{sentence}");
            assert!(!sentence.contains('/') && !sentence.contains('\\'));
        }
    }
}
