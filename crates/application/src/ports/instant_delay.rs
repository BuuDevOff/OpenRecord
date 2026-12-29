//! Instant Delay as the interface drives it: the quick control of the
//! transport bar and its shortcuts (`TASK.md` 17.10a, 17.10d; ADR-0236).
//!
//! The UI polls a [`DelayReadout`] a few times a second and sends a
//! [`DelayCommand`]. Behind the port, the Instant Delay controller
//! (17.5) takes commands through its one-slot mailbox, where the latest
//! target wins. Before that, a longer delay may need storage made on a disk
//! that sleeps or answers slowly, so the UI calls
//! [`InstantDelayControl::command`] off its own thread, one command after
//! the other.
//!
//! The protection the readout reports is the controller's
//! ([`ProtectionState`](openrecord_domain::stream::delay::state::ProtectionState)):
//! the interface never shows a delay as protecting while it is only
//! requested.

use std::time::Duration;

use super::packet_store::StorageEstimate;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::delay::state::{DelayState, OutputState};
use openrecord_domain::stream::delay::StreamDelay;
use thiserror::Error;

use crate::services::delay_flashback::spans::MarkKind;
use crate::services::delay_multistream::MinimumNote;

/// What the quick control shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DelayReadout {
    /// The output, the protection and the storage health.
    pub state: DelayState,
    /// The delay the user asked for.
    pub target: StreamDelay,
    /// How far behind capture the output is now.
    pub current: Duration,
    /// Time left until the target is built, while it builds.
    pub build_left: Option<Duration>,
    /// Estimated time a gradual decrease still takes.
    pub catch_up_left: Option<Duration>,
    /// Time left of a delayed stream that plays out what it holds before
    /// it stops.
    pub countdown: Option<Duration>,
}

impl DelayReadout {
    /// No delay, nothing asked, nothing built.
    pub const OFF: Self = Self {
        state: DelayState::OFF,
        target: StreamDelay::OFF,
        current: Duration::ZERO,
        build_left: None,
        catch_up_left: None,
        countdown: None,
    };
}

/// How a lower delay, or a return to live, is reached (TASK.md 17.5c,
/// 17.5d).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct LoweringChoice {
    /// Catch up little by little, by dropping the end of each group of
    /// frames, instead of skipping ahead at once.
    pub gradual: bool,
    /// Save what a skip jumps over as a clip in the recordings folder.
    pub save_skipped: bool,
}

/// How a delayed stream stops while content waits to be played (TASK.md
/// 17.5e). Stopping at once is the stream's own stop
/// ([`GoLive::stop`](crate::ports::live::GoLive::stop)).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DelayedStop {
    /// Capture nothing more for the viewers, play out what waits, then
    /// stop.
    Finish,
    /// Stop now and save what the viewers did not see as a clip.
    SaveRemaining,
}

/// What the user says of the content being captured, for when it is played
/// later (`TASK.md` 17.7a, 17.7c; ADR-0301).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DelayMark {
    /// It may be jumped over while a stream catches up.
    Skip(MarkKind),
    /// It is never replayed.
    NeverReplay,
}

/// The marks open now: they hold everything captured until they end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct OpenMarks {
    /// What may be jumped over.
    pub skip: Option<MarkKind>,
    /// Whether what is captured now is never replayed.
    pub never_replay: bool,
}

/// Why a mark is refused while nothing is delayed.
pub const NOTHING_TO_MARK: &str =
    "Marks are for a delayed stream: go live with a delay, then mark what you play.";

/// What one destination of the stream plays (ADR-0282): its own delay
/// when each destination has one, and the Competitive Protection
/// warning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DestinationDelayReadout {
    /// The destination.
    pub destination: DestinationId,
    /// The delay it plays; 0 for a destination that streams live.
    pub target: StreamDelay,
    /// How far behind capture it plays, or how much of its delay is built
    /// while it waits.
    pub current: Duration,
    /// What it plays: [`OutputState::Failed`] when it was suspended rather
    /// than sent anything early, [`OutputState::Disabled`] when it streams
    /// live.
    pub output: OutputState,
    /// The Competitive Protection minimum this public destination plays
    /// below because the user allowed it: the warning to show.
    pub below_minimum: Option<StreamDelay>,
}

/// The delay of one channel, as the Instant Delay panel lists it
/// (`TASK.md` 17.12a, ADR-0420). Its name and platform are read from the
/// channels by its identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChannelDelayReadout {
    /// The channel.
    pub destination: DestinationId,
    /// It is on: Go Live starts it.
    pub enabled: bool,
    /// The running stream goes to it. The rest is then about that stream,
    /// and about the next one otherwise.
    pub in_stream: bool,
    /// The delay it was asked.
    pub asked: StreamDelay,
    /// The delay it plays: another than [`Self::asked`] when
    /// [`Self::minimum`] says so, to stay in step with the others, and
    /// during an emergency.
    pub played: StreamDelay,
    /// As [`DestinationDelayReadout::current`].
    pub current: Duration,
    /// As [`DestinationDelayReadout::output`];
    /// [`OutputState::Disabled`] outside a stream.
    pub output: OutputState,
    /// Whether the Competitive Protection minimum raises it, or it plays
    /// below because the user allowed it.
    pub minimum: Option<MinimumNote>,
}

/// The delay of every channel.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChannelDelays {
    /// Each channel has its own delay, rather than one for all.
    pub separate: bool,
    /// The stream goes through a relay, or the next one would: one delay
    /// for all its channels.
    pub relayed: bool,
    /// Every channel, on or off, in the user's order.
    pub channels: Vec<ChannelDelayReadout>,
}

/// What the user asks of Instant Delay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DelayCommand {
    /// Reach this delay; [`StreamDelay::OFF`] turns the delay off.
    Target(StreamDelay),
    /// Back to no delay, as the return policy says (immediate or
    /// gradual).
    ReturnToLive,
    /// Emergency protection: from the command on, the output plays the
    /// filler (a Replay Loop of content already broadcast, or the
    /// emergency slate) and nothing captured after the command leaves,
    /// until the user sets a delay or returns to live. The stream, its
    /// connections and the encoder go on. It never lowers the protection
    /// and never stops the stream.
    EmergencyProtection,
}

/// Why a command was not taken.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DelayCommandError {
    /// No Instant Delay runs in this build.
    #[error("Instant Delay does not run in this build")]
    Unavailable,
    /// The command lowers the protection by a large drop and the user's
    /// setting asks first; nothing changed.
    #[error("this lowers the delay a lot: it needs a confirmation")]
    NeedsConfirmation,
    /// The controller refused it, for the reason given.
    #[error("{0}")]
    Refused(String),
}

/// Instant Delay as the interface sees it; see the module documentation.
pub trait InstantDelayControl: Send + Sync {
    /// What the quick control shows now. Cheap enough to poll a few times
    /// a second.
    fn readout(&self) -> DelayReadout;

    /// Send `command`; `confirmed` when the user confirmed a large drop
    /// in protection. May wait for the disk the delay is kept on: call it
    /// off the UI thread. The readouts do not wait with it.
    ///
    /// # Errors
    ///
    /// [`DelayCommandError`]: nothing changed.
    fn command(&self, command: DelayCommand, confirmed: bool) -> Result<(), DelayCommandError>;

    /// Give `destination` alone the delay `delay`, before or during a
    /// stream (ADR-0420); the others keep theirs. The first one gives every
    /// channel its own; [`Self::command`] gives them one again. `confirmed`,
    /// and the wait, as for [`Self::command`].
    ///
    /// # Errors
    ///
    /// [`DelayCommandError`]: nothing changed.
    fn set_channel(
        &self,
        destination: DestinationId,
        delay: StreamDelay,
        confirmed: bool,
    ) -> Result<(), DelayCommandError> {
        let _ = (destination, delay, confirmed);
        Err(DelayCommandError::Unavailable)
    }

    /// How a lower delay is reached.
    fn lowering(&self) -> LoweringChoice {
        LoweringChoice::default()
    }

    /// Reach lower delays by `choice` from now on.
    fn set_lowering(&self, choice: LoweringChoice) {
        let _ = choice;
    }

    /// Begin `mark` on what is captured from now on, or end it when it is
    /// open. A stream has one skip mark at a time: another kind ends it.
    /// Returns the marks open afterwards.
    ///
    /// # Errors
    ///
    /// [`DelayCommandError::Refused`] while no stream is delayed, or when
    /// this Instant Delay keeps no marks, which is the default.
    fn mark(&self, mark: DelayMark) -> Result<OpenMarks, DelayCommandError> {
        let _ = mark;
        Err(DelayCommandError::Refused(NOTHING_TO_MARK.to_owned()))
    }

    /// The marks open now; none by default.
    fn open_marks(&self) -> OpenMarks {
        OpenMarks::default()
    }

    /// Whether emergency protection holds everything back now: from
    /// [`DelayCommand::EmergencyProtection`] to the next delay or return to
    /// live.
    fn holds_back(&self) -> bool {
        false
    }

    /// Time left before the whole stream ends on its own, once it was asked
    /// to play out what its viewers did not see ([`DelayedStop::Finish`]);
    /// `None` otherwise, one channel finishing alone included.
    fn finishing(&self) -> Option<Duration> {
        None
    }

    /// What each destination of the running stream plays, in the
    /// stream's order; empty while no stream runs or when this Instant
    /// Delay does not tell.
    fn destinations(&self) -> Vec<DestinationDelayReadout> {
        Vec::new()
    }

    /// The delay of every channel, on or off, in the stream or not; none
    /// when this Instant Delay does not tell. Reads the settings and the
    /// channels: for a panel that is open.
    fn channels(&self) -> ChannelDelays {
        ChannelDelays::default()
    }

    /// The delay `destination` would play if [`Self::set_channel`] gave it
    /// `delay`: more under Competitive Protection. What the question of a
    /// large drop names.
    fn would_play(&self, destination: DestinationId, delay: StreamDelay) -> StreamDelay {
        let _ = destination;
        delay
    }

    /// What holding `delay` would take on the disk and in memory, by the
    /// settings saved now; `None` without a delay, or when this Instant
    /// Delay does not tell. Reads no disk.
    fn estimate(&self, delay: StreamDelay) -> Option<StorageEstimate> {
        let _ = delay;
        None
    }
}
