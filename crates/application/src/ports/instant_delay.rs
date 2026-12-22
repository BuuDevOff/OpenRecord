//! Instant Delay as the interface drives it: the quick control of the
//! transport bar and its shortcuts (`TASK.md` 17.10a, 17.10d; ADR-0236).
//!
//! The UI polls a [`DelayReadout`] a few times a second and sends a
//! [`DelayCommand`]. Behind the port, the Instant Delay controller
//! (17.5) takes commands through its one-slot mailbox, where the latest
//! target wins, so [`InstantDelayControl::command`] never blocks and the
//! UI calls it on its own thread.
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
    /// in protection. Never blocks.
    ///
    /// # Errors
    ///
    /// [`DelayCommandError`]: nothing changed.
    fn command(&self, command: DelayCommand, confirmed: bool) -> Result<(), DelayCommandError>;

    /// How a lower delay is reached.
    fn lowering(&self) -> LoweringChoice {
        LoweringChoice::default()
    }

    /// Reach lower delays by `choice` from now on.
    fn set_lowering(&self, choice: LoweringChoice) {
        let _ = choice;
    }

    /// What each destination of the running stream plays, in the
    /// stream's order; empty while no stream runs or when this Instant
    /// Delay does not tell.
    fn destinations(&self) -> Vec<DestinationDelayReadout> {
        Vec::new()
    }

    /// What holding `delay` would take on the disk and in memory, by the
    /// settings saved now; `None` without a delay, or when this Instant
    /// Delay does not tell. Reads no disk.
    fn estimate(&self, delay: StreamDelay) -> Option<StorageEstimate> {
        let _ = delay;
        None
    }
}
