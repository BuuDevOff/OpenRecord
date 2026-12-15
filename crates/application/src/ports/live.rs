//! The Go Live control's port (ADR-0072).
//!
//! The UI sees [`GoLive`]: a status it can show and three blocking calls,
//! start, stop and a retry of one failed destination, that it runs on the
//! background executor, as it does
//! for the [`Recorder`](crate::ports::recorder::Recorder). Behind it,
//! [`crate::services::live::LiveService`] resolves the enabled
//! destinations, starts or joins the program pipeline and fans its
//! packets out to every destination.

use openrecord_domain::ids::DestinationId;
use thiserror::Error;

/// What the Go Live control can show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiveStatus {
    /// Nothing can be streamed in this build or on this computer.
    Unavailable {
        /// Why, in one sentence for the user.
        reason: String,
    },
    /// Ready to go live.
    Ready {
        /// Why the last start or stop failed, until the next one.
        problem: Option<String>,
    },
    /// Resolving the destinations and opening the pipeline.
    Starting,
    /// Streaming.
    Live {
        /// Destinations the stream was started for, refused ones
        /// included: each reports its own status.
        destinations: usize,
    },
    /// Sending what is queued and unpublishing.
    Stopping,
}

/// Errors of [`GoLive`]. No variant carries a URL or a key.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LiveError {
    /// Nothing can be streamed here.
    #[error("{0}")]
    Unavailable(String),
    /// A start or stop is in progress, or the stream already runs.
    #[error("a stream is already starting, running or stopping")]
    Busy,
    /// Stop was asked while nothing was streaming.
    #[error("no stream is running")]
    NotLive,
    /// No destination is switched on.
    #[error("Turn on a channel first.")]
    NoDestination,
    /// The stream could not start, in one sentence for the user.
    #[error("{0}")]
    Failed(String),
    /// Retry was asked for a channel that has not failed: it is
    /// connecting, live, reconnecting or stopping.
    #[error("That channel has not failed.")]
    NotFailed,
}

/// The Go Live control's port.
///
/// `start` and `stop` block (opening the encoder, draining the
/// destinations), so callers on a UI thread run them on a background
/// executor.
pub trait GoLive: Send + Sync {
    /// The current status. Cheap enough to poll a few times a second.
    fn status(&self) -> LiveStatus;

    /// Go live on every enabled destination. Returns how many.
    fn start(&self) -> Result<usize, LiveError>;

    /// End the stream on every destination.
    fn stop(&self) -> Result<(), LiveError>;

    /// Connect `destination` again after it failed, while the stream
    /// runs. The other destinations, and a recording, go on untouched.
    /// It reads the destination's key again, which can block on the
    /// credential store, so callers on a UI thread run it on a background
    /// executor too.
    fn retry(&self, destination: DestinationId) -> Result<(), LiveError>;
}
