//! The Go Live control's port (ADR-0072).
//!
//! The UI sees [`GoLive`]: a status it can show and three blocking calls,
//! start, stop and a retry of one failed destination, that it runs on the
//! background executor, as it does
//! for the [`Recorder`](crate::ports::recorder::Recorder). Behind it,
//! [`crate::services::live::LiveService`] resolves the enabled
//! destinations, starts or joins the program pipeline and fans its
//! packets out to every destination, or to the user's relay
//! ([`upload`], ADR-0179). Before a start, the UI can ask whether the
//! stream fits the upload ([`GoLive::upload_check`]). While live, one
//! channel can be stopped and started again alone
//! ([`GoLive::stop_destination`], [`GoLive::start_destination`],
//! ADR-0234).

pub mod upload;

use openrecord_domain::ids::DestinationId;
use thiserror::Error;

use self::upload::UploadCheck;
use crate::ports::instant_delay::DelayedStop;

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

impl LiveStatus {
    /// Whether a stream starts or runs: while its channels connect or
    /// connect again, and while it plays out what Instant Delay holds too.
    /// Not one that was ended and sends its last packets.
    #[must_use]
    pub const fn is_on_air(&self) -> bool {
        matches!(self, Self::Starting | Self::Live { .. })
    }
}

/// How the program side of a running stream fares, the same for every
/// destination (ADR-0100, ADR-0132). Each destination's own connection,
/// congestion and reconnections are in its status
/// ([`StreamStatusPort`](crate::ports::streaming::StreamStatusPort)).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LiveHealth {
    /// Video frames the program lost between the capture and the encoder
    /// since the stream started: no destination got them.
    pub frames_lost: u64,
    /// Packets the stream's timestamp guard left out before any
    /// destination saw them: a time that did not move forward or could
    /// not be read, and the pictures after such a video packet up to the
    /// next keyframe.
    pub packets_left_out: u64,
    /// Forward jumps of a track's time beyond the guard's bound (the
    /// packets were sent).
    pub time_jumps: u64,
    /// Times the audio came apart from the video beyond the guard's
    /// bound.
    pub drift_episodes: u64,
}

impl LiveHealth {
    /// Whether nothing was lost, left out or reported.
    #[must_use]
    pub const fn clean(&self) -> bool {
        self.frames_lost == 0
            && self.packets_left_out == 0
            && self.time_jumps == 0
            && self.drift_episodes == 0
    }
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
    /// There is no scene to stream.
    #[error("Add a scene first.")]
    NoScene,
    /// The stream could not start, in one sentence for the user.
    #[error("{0}")]
    Failed(String),
    /// Retry was asked for a channel that has not failed: it is
    /// connecting, live, reconnecting or stopping.
    #[error("That channel has not failed.")]
    NotFailed,
}

/// Why a stop or a start of one channel is refused by an implementation
/// that cannot do it.
pub const ONE_CHANNEL_UNSUPPORTED: &str = "This stream cannot stop or start one channel alone.";

/// Why a delayed stop is refused by an implementation without a delay.
pub const NOT_DELAYED: &str = "This stream is not delayed.";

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

    /// End a delayed stream, or `destination` alone, with the content its
    /// viewers did not see yet (ADR-0300): [`DelayedStop::Finish`] plays it
    /// out first and returns at once, the stream or the channel ending on
    /// its own afterwards ([`Self::stop`] ends it sooner);
    /// [`DelayedStop::SaveRemaining`] stops now and saves it as a clip. What
    /// is not delayed stops at once. Blocks as [`Self::stop`] does.
    ///
    /// # Errors
    ///
    /// [`LiveError::NotLive`] while no stream runs; by default,
    /// [`LiveError::Failed`]: this implementation has no delayed stream.
    fn stop_delayed(
        &self,
        stop: DelayedStop,
        destination: Option<DestinationId>,
    ) -> Result<(), LiveError> {
        let _ = (stop, destination);
        Err(LiveError::Failed(NOT_DELAYED.to_owned()))
    }

    /// Connect `destination` again after it failed, while the stream
    /// runs. The other destinations, and a recording, go on untouched.
    /// It reads the destination's key again, which can block on the
    /// credential store, so callers on a UI thread run it on a background
    /// executor too.
    fn retry(&self, destination: DestinationId) -> Result<(), LiveError>;

    /// Stop `destination` alone while the stream runs: it sends what is
    /// queued and unpublishes; the other destinations, and a recording,
    /// go on untouched. It stays part of the stream, stopped, until
    /// [`Self::start_destination`] or the end of the stream. Blocks while
    /// it drains, so callers on a UI thread run it on a background
    /// executor.
    ///
    /// # Errors
    ///
    /// [`LiveError::NotLive`] while no stream runs; by default,
    /// [`LiveError::Failed`] with [`ONE_CHANNEL_UNSUPPORTED`].
    fn stop_destination(&self, destination: DestinationId) -> Result<(), LiveError> {
        let _ = destination;
        Err(LiveError::Failed(ONE_CHANNEL_UNSUPPORTED.to_owned()))
    }

    /// Start `destination` again while the stream runs, after
    /// [`Self::stop_destination`] stopped it or after it failed: it
    /// connects from the beginning, with its key, server and stream
    /// profile read again, and starts at a keyframe. Can block on the
    /// credential store, like [`Self::retry`].
    ///
    /// # Errors
    ///
    /// [`LiveError::NotLive`] while no stream runs; by default,
    /// [`LiveError::Failed`] with [`ONE_CHANNEL_UNSUPPORTED`].
    fn start_destination(&self, destination: DestinationId) -> Result<(), LiveError> {
        let _ = destination;
        Err(LiveError::Failed(ONE_CHANNEL_UNSUPPORTED.to_owned()))
    }

    /// Set the saved title and category of `destination` on its platform
    /// again, after they changed while the stream runs. Returns at once;
    /// what the platform answers is told as at Go Live. A destination
    /// without a title, or switched off, sends nothing.
    ///
    /// # Errors
    ///
    /// [`LiveError::NotLive`] while no stream runs, and by default.
    fn set_title(&self, destination: DestinationId) -> Result<(), LiveError> {
        let _ = destination;
        Err(LiveError::NotLive)
    }

    /// How the program side of the running stream fares; `None` while
    /// no stream runs, or when the implementation cannot tell. Never
    /// waits on a start or a stop, so it can be polled with
    /// [`Self::status`].
    fn health(&self) -> Option<LiveHealth> {
        None
    }

    /// Whether the stream a start would send now fits the upload, so the
    /// UI can warn before going live (ADR-0179). It may measure the
    /// upload and reads the stored settings, so it blocks: callers on a UI
    /// thread run it on a background executor. It never starts anything.
    /// [`UploadCheck::Unknown`] when the implementation cannot tell.
    fn upload_check(&self) -> UploadCheck {
        UploadCheck::Unknown {
            need: None,
            capacity: None,
        }
    }
}
