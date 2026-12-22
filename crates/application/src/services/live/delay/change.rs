//! The delay changed, taken on or let go while the stream runs, and the
//! ways a delayed stream stops (TASK.md 17.5b to 17.5e; ADR-0300).
//!
//! A command is judged here, on the caller's thread: the confirmation, the
//! free space, the plan of the destinations (ADR-0282). It then reaches each
//! destination's controller through its mailbox, which never waits. Making
//! storage waits for its disk, seconds for one that slept: the readouts and
//! the stops do not wait with it, so the stream may end meanwhile.

use std::sync::atomic::Ordering;

use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::delay::StreamDelay;
use tracing::{info, warn};

use super::pumps::{PlannedLane, Start};
use super::{
    in_words, lock, plan, DelayedLane, InstantDelay, Joining, Phase, Running, StreamShape,
    CHANGE_WHILE_FINISHING, EMERGENCY_UNAVAILABLE, NOT_SAVED, PER_DESTINATION, SET_BEFORE_LIVE,
};
use crate::ports::instant_delay::{DelayCommand, DelayCommandError, DelayedStop, LoweringChoice};
use crate::ports::packet_store::DelaySizing;
use crate::ports::preferences::is_large_drop;
use crate::services::delay_controller::{DelayMailbox, Lowering, StopChoice, TargetCommand};
use crate::services::streaming::LiveLane;

/// The lane of a destination that streams live, which a delay asked while
/// the stream runs can take over.
pub trait Handover: Send {
    /// The destination.
    fn destination(&self) -> DestinationId;

    /// Leave the producers' packets out from now on: only what is pushed
    /// to the lane returned reaches the destination.
    fn take_over(self: Box<Self>) -> DelayedLane;
}

impl Handover for LiveLane {
    fn destination(&self) -> DestinationId {
        Self::destination(self)
    }

    fn take_over(self: Box<Self>) -> DelayedLane {
        Box::new(Self::take_over(*self))
    }
}

/// The stream that runs.
#[derive(Default)]
pub(super) struct Stream {
    /// When it started, in nanoseconds of the media clock.
    pub(super) since_ns: i64,
    /// `None` when its lanes cannot be delayed while it runs.
    pub(super) shape: Option<StreamShape>,
    /// The longest delay in force.
    pub(super) target: StreamDelay,
    /// The lanes the producers feed.
    pub(super) live: Vec<Box<dyn Handover>>,
    pub(super) running: Option<Running>,
    /// The whole stream stops once the delayed lanes played out.
    pub(super) finishing: bool,
}

/// Storage a command needs before it is done.
struct Need {
    sizing: DelaySizing,
    /// The audio tracks of a stream no delay runs in yet.
    audio: Option<usize>,
}

/// What [`InstantDelay::make_storage`] made.
enum Made {
    /// The store moves to a medium for this delay.
    Larger(StreamDelay),
    /// The store woke, with a scheduler that has no lane yet.
    Woken(Running),
}

/// What the stream's owner closes: see [`InstantDelay::played_out`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayedOut {
    /// The destinations whose output ended.
    pub destinations: Vec<DestinationId>,
    /// The whole stream is to stop with them.
    pub whole: bool,
}

impl InstantDelay {
    /// Stop the delayed lanes, or that of `destination` alone, as `stop`
    /// says. Returns whether `destination`, or any lane, plays from the
    /// store: the caller stops at once what does not.
    pub fn stop_lanes(&self, stop: DelayedStop, destination: Option<DestinationId>) -> bool {
        let choice = match stop {
            DelayedStop::Finish => StopChoice::Finish,
            DelayedStop::SaveRemaining => StopChoice::SaveRemaining,
        };
        let mut phase = lock(&self.phase);
        let Phase::Live(stream) = &mut *phase else {
            return false;
        };
        let Some(running) = &stream.running else {
            return false;
        };
        let mut any = false;
        for (id, mailbox) in &running.mailboxes {
            if destination.is_none_or(|destination| destination == *id) {
                mailbox.post_stop(choice);
                any = true;
            }
        }
        if any && destination.is_none() && stop == DelayedStop::Finish {
            stream.finishing = true;
        }
        any
    }

    /// The destinations the producers feed: they stream live.
    #[must_use]
    pub fn live_destinations(&self) -> Vec<DestinationId> {
        match &*lock(&self.phase) {
            Phase::Live(stream) => stream.live.iter().map(|lane| lane.destination()).collect(),
            Phase::Idle | Phase::Starting(_) => Vec::new(),
        }
    }

    /// The destinations whose delayed content played out, or whose output
    /// the user stopped, until [`Self::closed`] is told; `None` when there
    /// is none.
    #[must_use]
    pub fn played_out(&self) -> Option<PlayedOut> {
        let phase = lock(&self.phase);
        let Phase::Live(stream) = &*phase else {
            return None;
        };
        let shared = &stream.running.as_ref()?.shared;
        let destinations = lock(&shared.ended).clone();
        if destinations.is_empty() {
            return None;
        }
        Some(PlayedOut {
            destinations,
            whole: stream.finishing && shared.all_ended.load(Ordering::Acquire),
        })
    }

    /// `destinations`, told by [`Self::played_out`], are being closed.
    pub fn closed(&self, destinations: &[DestinationId]) {
        if let Phase::Live(Stream {
            running: Some(running),
            ..
        }) = &*lock(&self.phase)
        {
            lock(&running.shared.ended).retain(|id| !destinations.contains(id));
        }
    }

    /// Do `command` on the running stream: reach a delay on every
    /// destination, or take the delay off, each destination's own delay
    /// included. The caller holds the commands' lock, which a start waits
    /// for: a stream that still runs once the storage is made is the same.
    pub(super) fn change(
        &self,
        command: DelayCommand,
        confirmed: bool,
    ) -> Result<(), DelayCommandError> {
        let refused = |words: &str| Err(DelayCommandError::Refused(words.to_owned()));
        let mut settings = self.settings().map_err(DelayCommandError::Refused)?;
        let mut plan = self.plan_settings().map_err(DelayCommandError::Refused)?;
        let each = plan.per_destination;
        let target = match command {
            DelayCommand::EmergencyProtection => return refused(EMERGENCY_UNAVAILABLE),
            DelayCommand::Target(_) if each => return refused(PER_DESTINATION),
            DelayCommand::Target(target) => target,
            DelayCommand::ReturnToLive => {
                plan.per_destination = false;
                StreamDelay::OFF
            }
        };
        let mut phase = lock(&self.phase);
        let Phase::Live(stream) = &mut *phase else {
            // It ended just now: the next one starts with the delay.
            drop(phase);
            return self.set_target(target, confirmed);
        };
        if stream.finishing {
            return refused(CHANGE_WHILE_FINISHING);
        }
        if settings.confirm_large_drop && !confirmed && is_large_drop(stream.target, target) {
            return Err(DelayCommandError::NeedsConfirmation);
        }
        let saved = std::mem::replace(&mut settings.target, target);
        let resolved = plan::resolve(&settings, &plan, &lock(&self.streamed));
        let longest = plan::longest(&resolved);
        let need = self.storage_needed(stream, longest)?;
        drop(phase);
        let made = need.map(|need| self.make_storage(&need)).transpose()?;
        let mut phase = lock(&self.phase);
        let stream = match &mut *phase {
            Phase::Live(stream) => Some(stream),
            Phase::Idle | Phase::Starting(_) => None,
        };
        if stream.as_ref().is_some_and(|stream| stream.finishing) {
            return refused(CHANGE_WHILE_FINISHING);
        }
        if !each && saved != target {
            self.preferences
                .save_delay_preferences(&settings)
                .map_err(|_| {
                    // The error may name the preferences file: never logged.
                    warn!("the delay could not be saved");
                    DelayCommandError::Refused(NOT_SAVED.to_owned())
                })?;
        }
        let Some(stream) = stream else {
            // The next stream starts with the delay.
            return Ok(());
        };
        match (made, &mut stream.running) {
            (Some(Made::Larger(sized)), Some(running)) => running.sized = sized,
            (Some(Made::Woken(running)), none) => *none = Some(running),
            _ => {}
        }
        let choice = *lock(&self.lowering);
        for planned in &resolved.delays {
            self.reach(stream, planned.destination, planned.target, choice);
        }
        stream.target = longest;
        *lock(&self.plan) = Some(resolved);
        info!(
            delay_seconds = longest.seconds(),
            "the delay changes while the stream runs"
        );
        Ok(())
    }

    /// The storage `longest` needs that what runs does not have, `None`
    /// when it has enough.
    fn storage_needed(
        &self,
        stream: &mut Stream,
        longest: StreamDelay,
    ) -> Result<Option<Need>, DelayCommandError> {
        if longest.is_off() {
            return Ok(None);
        }
        if let Some(running) = &mut stream.running {
            running.moved(self.hook.move_progress());
            if longest <= running.sized {
                return Ok(None);
            }
        }
        let Some(shape) = stream.shape else {
            return Err(DelayCommandError::Refused(SET_BEFORE_LIVE.to_owned()));
        };
        Ok(Some(Need {
            sizing: DelaySizing {
                delay: longest,
                ..shape.sizing
            },
            audio: stream.running.is_none().then_some(shape.audio),
        }))
    }

    /// Make what `need` says: wake the store, or have it move to a larger
    /// medium. Waits for the disk; the phase is not held.
    fn make_storage(&self, need: &Need) -> Result<Made, DelayCommandError> {
        let refused = DelayCommandError::Refused;
        self.media.storage.check(&need.sizing).map_err(refused)?;
        if need.audio.is_some() {
            return self
                .run(need.sizing, need.audio, Vec::new())
                .map(Made::Woken)
                .map_err(refused);
        }
        let before = lock(&self.media.sizing).replace(need.sizing);
        if let Err(error) = self.hook.refit() {
            *lock(&self.media.sizing) = before;
            return Err(refused(in_words(error)));
        }
        Ok(Made::Larger(need.sizing.delay))
    }

    /// Have `destination` play `target`, going down by `choice`.
    fn reach(
        &self,
        stream: &mut Stream,
        destination: DestinationId,
        target: StreamDelay,
        choice: LoweringChoice,
    ) {
        let Some(running) = &mut stream.running else {
            return;
        };
        let delayed = running
            .mailboxes
            .iter()
            .find(|(id, _)| *id == destination)
            .map(|(_, mailbox)| mailbox);
        if let Some(mailbox) = delayed {
            let lowering = if choice.gradual {
                Lowering::Gradual
            } else {
                Lowering::Skip
            };
            let mut command = TargetCommand::to(target).by(lowering).confirmed();
            if choice.save_skipped {
                command = command.saving_skipped();
            }
            // Confirmed already: never refused.
            let _ = mailbox.post_target(command);
            return;
        }
        if target.is_off() {
            return;
        }
        let Some(at) = stream
            .live
            .iter()
            .position(|lane| lane.destination() == destination)
        else {
            return;
        };
        // The producers are left out first, so everything the destination
        // was given was captured before the boundary.
        let lane = stream.live.swap_remove(at).take_over();
        let boundary_ns = self.clock.now().as_nanos().unwrap_or(i64::MIN);
        let mailbox = DelayMailbox::new(false);
        running.mailboxes.push((destination, mailbox.clone()));
        lock(&running.shared.joining).push(Joining {
            planned: PlannedLane {
                destination,
                delay: target,
                lane,
            },
            mailbox,
            start: Start::TakenOver {
                since_ns: stream.since_ns,
                until_ns: boundary_ns,
            },
        });
    }
}
