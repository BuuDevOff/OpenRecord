//! A stream whose pipeline ended on its own: a capture or encoder
//! failure closes the fan-out, and the destinations get nothing more
//! while their connections stay open. [`ProgramOutputs::stream_life`]
//! says so, as [`RecordingClock::ended`] does for a recording, so that
//! Go Live can end the stream instead of showing it live. A recording
//! started since runs on a pipeline of its own: the stream never joins
//! it, as its layout and its times are those of the pipeline that ended.
//!
//! [`RecordingClock::ended`]: super::RecordingClock::ended

use std::sync::TryLockError;

use super::{lock, OutputError, ProgramOutputs};
use crate::services::streaming::{StreamReport, StreamSession};

/// Whether the outputs stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamLife {
    /// No stream is attached.
    None,
    /// The stream gets the pipeline's packets.
    Running,
    /// The pipeline the stream was attached to ended: it gets nothing
    /// more and waits for its stop.
    Ended,
}

impl ProgramOutputs {
    /// Whether a stream is attached and its pipeline still runs. Never
    /// waits: while a start, a stop or a rate switch holds the outputs, it
    /// reads [`StreamLife::Running`].
    #[must_use]
    pub fn stream_life(&self) -> StreamLife {
        let outputs = match self.outputs.try_lock() {
            Ok(outputs) => outputs,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => return StreamLife::Running,
        };
        if outputs.stream.is_none() {
            return StreamLife::None;
        }
        let ended = outputs
            .stream_branches
            .as_ref()
            .is_some_and(|branches| lock(branches).closed);
        if ended {
            StreamLife::Ended
        } else {
            StreamLife::Running
        }
    }

    /// [`Self::stop_stream`] for a stream whose pipeline ended while
    /// others go on: the destinations that were on read as failed
    /// ([`StreamSession::fail`]).
    ///
    /// # Errors
    ///
    /// [`OutputError::NotStreaming`].
    pub fn fail_stream(&self) -> Result<StreamReport, OutputError> {
        self.end_stream(StreamSession::fail)
    }
}
