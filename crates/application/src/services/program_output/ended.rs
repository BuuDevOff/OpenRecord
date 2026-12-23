//! A recording on the program pipeline that ended on its own (TASK.md
//! 7.7): its muxer stopped, on a full disk or a write error, its muxer
//! stalled while a stream waited on it (ADR-0246), or the pipeline under
//! it ended, on a capture or encoder failure.
//!
//! The fan-out already detaches a recording whose muxer went away, so the
//! stream on the same pipeline keeps every packet; the recording still
//! waits for its stop to join its muxer and close its session.
//! [`RecordingClock::ended`] says, without the outputs' lock, that this
//! stop is due, so that the recorder can stop it at once rather than when
//! the user presses Stop. A failed stream never ends the recording: its
//! destinations fail in their own lanes (ADR-0023).

use std::sync::atomic::Ordering;

use super::{lock, RecordingClock};

/// Why a recording on the program pipeline ended before its stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RecordingEnd {
    /// Its muxer stopped: the file could not be written, as on a full
    /// disk. What was written before is kept.
    Write,
    /// Its muxer took no packet for the stall limit while a stream
    /// waited on it, so the fan-out cut it off and the stream went on.
    /// What was written before is kept.
    Stalled,
    /// The pipeline under it ended: the capture or the encoder failed.
    Pipeline,
}

impl RecordingEnd {
    /// Every reason.
    pub const ALL: [Self; 3] = [Self::Write, Self::Stalled, Self::Pipeline];

    /// The reason `sentence` says, as [`RecordingEnd::sentence`] writes
    /// it.
    #[must_use]
    pub fn of_sentence(sentence: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|end| end.sentence() == sentence)
    }

    /// What the user reads once the recording has stopped, in one
    /// sentence. It names no file and no folder.
    #[must_use]
    pub fn sentence(self) -> &'static str {
        match self {
            Self::Write => WRITE_FAILED,
            Self::Stalled => WRITE_STALLED,
            Self::Pipeline => PIPELINE_FAILED,
        }
    }
}

/// Why a recording whose file could not be written stopped.
pub const WRITE_FAILED: &str =
    "The recording stopped because its file could not be written; what was recorded was kept.";

/// Why a recording whose disk stopped taking data while live stopped.
pub const WRITE_STALLED: &str =
    "The recording stopped because its disk stopped taking data, so the stream could go on; what was recorded was kept.";

/// Why a recording whose capture or encoder failed stopped.
pub const PIPELINE_FAILED: &str =
    "The recording stopped because the capture or the encoder failed; what was recorded was kept.";

impl RecordingClock {
    /// Why the recording ended on its own, once it has: its muxer went
    /// away or stalled, or the pipeline it runs on ended. `None` while it runs. Only
    /// meaningful before its stop: a stop that closes the pipeline makes
    /// it say [`RecordingEnd::Pipeline`]. Reads a flag and the fan-out's
    /// lock, which is never held while anything waits, so it may be
    /// called under the recorder's lock while a stream joins.
    #[must_use]
    pub fn ended(&self) -> Option<RecordingEnd> {
        if self.counters.stalled.load(Ordering::Acquire) {
            return Some(RecordingEnd::Stalled);
        }
        if self.counters.lost_muxer.load(Ordering::Acquire) {
            return Some(RecordingEnd::Write);
        }
        lock(&self.branches)
            .closed
            .then_some(RecordingEnd::Pipeline)
    }
}
