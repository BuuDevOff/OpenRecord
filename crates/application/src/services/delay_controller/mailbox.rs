//! The one-slot mailbox between the user's commands and the controller
//! (ADR-0089 § 6, `docs/architecture/instant-delay.md` § 3.6 and § 6.4).
//!
//! A target (a delay to reach, a return to live) takes the target slot;
//! a later one replaces it, so the latest target wins and no queue grows.
//! A stop takes the stop slot, where an emergency stop outranks every
//! other stop and is never replaced. The controller takes both slots at
//! its next tick.
//!
//! A lowering that is a large drop in protection
//! ([`is_large_drop`]) is refused at the post when the confirmation is
//! on and the command does not carry it: it leaves both slots as they
//! were, so a pending target is not lost to it. The controller checks
//! again when it applies the target.
//!
//! The mailbox also carries back what the controller reports
//! ([`DelayStatus`]) for the UI, and wakes the controller's thread when a
//! command arrives ([`DelayMailbox::wait`]).

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use openrecord_domain::stream::delay::StreamDelay;

use crate::ports::preferences::is_large_drop;

use super::DelayStatus;

/// How a lower target is reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Lowering {
    /// Instant Skip: jump to the keyframe that gives the new delay,
    /// rounded toward older content.
    #[default]
    Skip,
    /// GOP-tail catch-up: drop the last frames of GOPs until the delay is
    /// reached.
    Gradual,
}

/// A delay to reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TargetCommand {
    /// The delay; 0 is a return to live.
    pub delay: StreamDelay,
    /// How a lower delay is reached.
    pub lowering: Lowering,
    /// The user confirmed a large drop in protection.
    pub confirmed: bool,
    /// Save what an Instant Skip jumps over as a clip.
    pub save_skipped: bool,
    /// Emergency protection: from this command on nothing captured later
    /// leaves, whatever its age, until the next target. `delay` is the
    /// delay in force meanwhile, never less than the one before.
    pub hold: bool,
}

impl TargetCommand {
    /// Reach `delay`, by an Instant Skip if it is lower, unconfirmed.
    #[must_use]
    pub const fn to(delay: StreamDelay) -> Self {
        Self {
            delay,
            lowering: Lowering::Skip,
            confirmed: false,
            save_skipped: false,
            hold: false,
        }
    }

    /// Emergency protection over `delay`; see [`Self::hold`].
    #[must_use]
    pub const fn hold_back(delay: StreamDelay) -> Self {
        Self {
            hold: true,
            confirmed: true,
            ..Self::to(delay)
        }
    }

    /// Return to live, by `lowering`, unconfirmed.
    #[must_use]
    pub const fn return_to_live(lowering: Lowering) -> Self {
        Self {
            lowering,
            ..Self::to(StreamDelay::OFF)
        }
    }

    /// The same, reached by `lowering` if lower.
    #[must_use]
    pub const fn by(self, lowering: Lowering) -> Self {
        Self { lowering, ..self }
    }

    /// The same, confirmed by the user.
    #[must_use]
    pub const fn confirmed(self) -> Self {
        Self {
            confirmed: true,
            ..self
        }
    }

    /// The same, saving what an Instant Skip jumps over.
    #[must_use]
    pub const fn saving_skipped(self) -> Self {
        Self {
            save_skipped: true,
            ..self
        }
    }
}

/// How the output stops while delayed content is pending (spec § 13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StopChoice {
    /// Stop now; the delayed content is dropped.
    Now,
    /// Play out the content captured until the command, with a
    /// countdown, then stop.
    Finish,
    /// Stop now and save the content not played yet as a clip.
    SaveRemaining,
    /// Stop a [`Self::Finish`] in progress now, saving what is left if
    /// `save` is set. Nothing otherwise.
    CancelFinish {
        /// Save the content not played yet.
        save: bool,
    },
    /// Stop everything at once, before any other command.
    Emergency,
}

/// Why a command was not posted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PostError {
    /// The lowering is a large drop in protection and the confirmation is
    /// on: post it again confirmed.
    NeedsConfirmation {
        /// The delay in force.
        from: StreamDelay,
        /// The delay asked for.
        to: StreamDelay,
    },
}

/// What the controller takes at a tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Commands {
    /// The latest target posted.
    pub target: Option<TargetCommand>,
    /// The stop posted, an emergency stop first.
    pub stop: Option<StopChoice>,
    /// When a [`StopChoice::Finish`] was asked, in nanoseconds of the media
    /// clock: nothing captured later is played, however late it is taken.
    pub finish_asked_ns: Option<i64>,
}

#[derive(Debug, Default)]
struct Slots {
    commands: Commands,
    applied: StreamDelay,
    confirm_large_drop: bool,
    status: DelayStatus,
}

#[derive(Debug, Default)]
struct Shared {
    slots: Mutex<Slots>,
    posted: Condvar,
}

/// The mailbox of one controller; cloning gives another handle to it.
#[derive(Debug, Clone, Default)]
pub struct DelayMailbox {
    shared: Arc<Shared>,
}

impl DelayMailbox {
    /// An empty mailbox, asking confirmation of large drops if
    /// `confirm_large_drop`.
    #[must_use]
    pub fn new(confirm_large_drop: bool) -> Self {
        let mailbox = Self::default();
        mailbox.slots().confirm_large_drop = confirm_large_drop;
        mailbox
    }

    fn slots(&self) -> MutexGuard<'_, Slots> {
        // Every section leaves the slots whole before it can panic.
        self.shared
            .slots
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Ask (or stop asking) confirmation of large drops in protection.
    pub fn set_confirm_large_drop(&self, confirm: bool) {
        self.slots().confirm_large_drop = confirm;
    }

    /// Whether large drops in protection need the user's confirmation.
    #[must_use]
    pub fn confirms_large_drop(&self) -> bool {
        self.slots().confirm_large_drop
    }

    /// Post a target; it replaces a target not taken yet.
    ///
    /// # Errors
    ///
    /// [`PostError::NeedsConfirmation`] for an unconfirmed large drop
    /// from the delay in force while the confirmation is on; nothing
    /// changes then.
    pub fn post_target(&self, command: TargetCommand) -> Result<(), PostError> {
        let mut slots = self.slots();
        if let Some(error) = needs_confirmation(slots.confirm_large_drop, slots.applied, command) {
            return Err(error);
        }
        slots.commands.target = Some(command);
        drop(slots);
        self.shared.posted.notify_all();
        Ok(())
    }

    /// Post a stop. An emergency stop is kept over any other stop; any
    /// other replaces the stop not taken yet.
    pub fn post_stop(&self, choice: StopChoice) {
        self.post_stop_asked(choice, None);
    }

    /// Post a [`StopChoice::Finish`] asked at `asked_ns` of the media
    /// clock: the output plays what was captured until then, even if the
    /// controller takes the command later.
    pub fn post_finish(&self, asked_ns: i64) {
        self.post_stop_asked(StopChoice::Finish, Some(asked_ns));
    }

    fn post_stop_asked(&self, choice: StopChoice, finish_asked_ns: Option<i64>) {
        let mut slots = self.slots();
        if slots.commands.stop != Some(StopChoice::Emergency) {
            slots.commands.stop = Some(choice);
            slots.commands.finish_asked_ns = finish_asked_ns;
        }
        drop(slots);
        self.shared.posted.notify_all();
    }

    /// Whether a command waits to be taken.
    #[must_use]
    pub fn pending(&self) -> bool {
        let slots = self.slots();
        slots.commands.target.is_some() || slots.commands.stop.is_some()
    }

    /// Whether a command that waits asks to save content the output will
    /// not play: whoever saves it must keep it in the store before the
    /// controller takes the command.
    #[must_use]
    pub fn asks_to_save(&self) -> bool {
        let commands = self.slots().commands;
        commands.target.is_some_and(|target| target.save_skipped)
            || matches!(
                commands.stop,
                Some(StopChoice::SaveRemaining | StopChoice::CancelFinish { save: true })
            )
    }

    /// Wait until a command is posted, at most `timeout`. Returns at once
    /// when one waits already. Whether one waits on return.
    pub fn wait(&self, timeout: Duration) -> bool {
        let slots = self.slots();
        let (slots, _) = self
            .shared
            .posted
            .wait_timeout_while(slots, timeout, |slots| {
                slots.commands.target.is_none() && slots.commands.stop.is_none()
            })
            .unwrap_or_else(PoisonError::into_inner);
        slots.commands.target.is_some() || slots.commands.stop.is_some()
    }

    /// What the controller last reported.
    #[must_use]
    pub fn status(&self) -> DelayStatus {
        self.slots().status
    }

    /// The commands posted since the last take; both slots empty after.
    pub(super) fn take(&self) -> Commands {
        std::mem::take(&mut self.slots().commands)
    }

    /// The target posted since the last take, if any; a stop stays.
    pub(super) fn take_target(&self) -> Option<TargetCommand> {
        self.slots().commands.target.take()
    }

    /// The controller applied `delay`: large drops are measured from it.
    pub(super) fn set_applied(&self, delay: StreamDelay) {
        self.slots().applied = delay;
    }

    pub(super) fn publish(&self, status: DelayStatus) {
        self.slots().status = status;
    }
}

/// Whether `command` lowers `applied` by a large drop that needs a
/// confirmation it does not carry.
pub(super) fn needs_confirmation(
    confirm_large_drop: bool,
    applied: StreamDelay,
    command: TargetCommand,
) -> Option<PostError> {
    (confirm_large_drop && !command.confirmed && is_large_drop(applied, command.delay)).then_some(
        PostError::NeedsConfirmation {
            from: applied,
            to: command.delay,
        },
    )
}
