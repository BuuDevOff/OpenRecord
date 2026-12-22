//! The Instant Delay controller of one destination (`TASK.md` 17.5a to
//! 17.5e, ADR-0089 § 6 and § 7, `docs/architecture/instant-delay.md`
//! § 6, § 7 and § 13).
//!
//! **Sans I/O.** The controller has no clock, no thread and no I/O of its
//! own. The caller gives the media clock's `now` (nanoseconds) to every
//! call, takes the time of the next call from [`DelayController::tick`],
//! and wakes earlier when a command arrives ([`DelayMailbox::wait`]) or
//! new data is stored. Tests drive it with a manual clock.
//!
//! **State.** Three independent parts ([`DelayState`]): the output, the
//! protection and the storage health. Every change of the output follows
//! [`OutputState::allows`] and is reported as
//! [`DelayEvent::Output`].
//!
//! **Commands.** Through the [`DelayMailbox`]: the latest target wins, a
//! target equal to the one in force changes nothing, an emergency stop
//! goes before everything. A lowering that is a large drop in protection
//! needs the user's confirmation when the setting asks for it.
//!
//! **Playing.** While following, the cursor releases a packet captured at
//! `c` at `c + lag`; `lag` is fixed at each splice to `now - c_k` for the
//! keyframe `k` spliced at, and never below the target. So for content
//! captured at or after the protection boundary `T_a`, nothing leaves
//! before `capture + delay`.
//!
//! - **Activation and increase (17.5b).** The protection (boundary at the
//!   command, delay) applies at the command. The output switches at once
//!   to filler, and the cursor holds at the keyframe of the GOP it was
//!   playing (or the keyframe it was about to play), so the delayed
//!   content resumes there and nothing is lost. Filler is a Replay Loop
//!   of content already broadcast that the protection still lets out
//!   (captured before `T_a`, or at least the new delay ago), else the
//!   slate, else nothing (the lane is suspended). The cursor resumes once
//!   `now - c_hold` reaches the target.
//! - **Decrease (17.5c).** Instant Skip jumps to the latest keyframe
//!   captured at or before `now - target`, so the effective delay lies
//!   between the target and one GOP more; the span jumped over is
//!   reported ([`DelayEvent::Skipped`]) for a clip writer off the
//!   streaming threads. GOP-tail catch-up drops the end of GOPs
//!   ([`catch_up`]) until the lag is the target, or until less than one
//!   GOP is left.
//! - **Return to live (17.5d).** A decrease to 0, by a skip or gradual;
//!   protection is off at the command.
//! - **Stop (17.5e).** Stop now, finish the delayed content with a
//!   countdown (cancellable), save what is left, or an emergency stop.
//!   One controller per destination, so each destination stops on its
//!   own.
//! - **Faults.** A gap, an overrun, a corrupt record, a failed medium, an
//!   epoch change, a store that stopped receiving (its writer crashed or
//!   hangs: nothing new for [`ControllerSettings::stall`] past the time
//!   the next content was due) or a refusal of the leak guard put the
//!   output in
//!   [`OutputState::ProtectedFallback`]: filler (Replay Loop, then the
//!   slate) until a later keyframe is due at the lag kept, or
//!   [`OutputState::Failed`] with the lane suspended when there is no
//!   filler. Never a skip to newer content than the delay allows, never
//!   live.
//!
//! [`store_source`] reads the shared packet store of 17.2a; [`guarded`]
//! puts the leak guard of 17.6a in front of a lane.
//!
//! Not built here: the scheduler thread and the wiring of a real lane
//! (17.4c), the leak guard and slate behind [`DelayLane`] (17.6), the
//! clip writer that saves a reported span, several destinations on one
//! store (17.8).

pub mod catch_up;
pub mod guarded;
pub mod mailbox;
pub mod source;
pub mod store_source;

use std::time::Duration;

use openrecord_domain::stream::delay::state::{
    DelayState, OutputState, ProtectionState, StorageHealth,
};
use openrecord_domain::stream::delay::StreamDelay;

pub use catch_up::{catch_up_duration, TrimPercent};
pub use mailbox::{Commands, DelayMailbox, Lowering, PostError, StopChoice, TargetCommand};
pub use source::{
    Content, DelayLane, DelaySource, Keyframe, LaneRefusal, ProtectionChange, Segment, SourceError,
    SourceItem, SourceRead, SourceReader,
};

use mailbox::needs_confirmation;

const NANOS_PER_SECOND: i64 = 1_000_000_000;

/// How the controller plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControllerSettings {
    /// Share of each GOP dropped by a gradual decrease.
    pub trim: TrimPercent,
    /// How much content already broadcast a Replay Loop plays, at most
    /// (rounded to the keyframe at or before its start).
    pub replay_window: Duration,
    /// A Replay Loop shorter than this is not played; the slate is.
    pub min_replay: Duration,
    /// How far ahead the slate is played at each call.
    pub slate_step: Duration,
    /// When to offer a packet again after the lane said it was full.
    pub retry: Duration,
    /// How long, while protected, the cursor may find nothing new past
    /// the time the next content was due before the output falls back:
    /// the store's writer stopped (it crashed, or its disk hangs).
    pub stall: Duration,
}

impl ControllerSettings {
    /// 10 % trims, a 30 s Replay Loop of at least 1 s, the slate in steps
    /// of 100 ms, a full lane tried again after 10 ms, a stalled store
    /// noticed after 2 s.
    pub const DEFAULT: Self = Self {
        trim: TrimPercent::DEFAULT,
        replay_window: Duration::from_secs(30),
        min_replay: Duration::from_secs(1),
        slate_step: Duration::from_millis(100),
        retry: Duration::from_millis(10),
        stall: Duration::from_secs(2),
    };
}

impl Default for ControllerSettings {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// What plays while the delayed content does not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Filler {
    /// Nothing: the delayed content plays, or nothing is live.
    #[default]
    None,
    /// A Replay Loop of content already broadcast.
    Replay,
    /// The emergency slate.
    Slate,
    /// Nothing can play: the lane is suspended.
    Suspended,
}

/// What the controller reports, for the UI (spec § 1.4 and § 12).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DelayStatus {
    /// The three parts of the state.
    pub state: DelayState,
    /// The delay the user asked for.
    pub target: StreamDelay,
    /// How far behind capture the output is now.
    pub built: Duration,
    /// The delay at the last splice into the delayed content.
    pub effective: Option<Duration>,
    /// What plays in place of the delayed content.
    pub filler: Filler,
    /// Time left until the target is built.
    pub build_left: Option<Duration>,
    /// Estimated time a gradual decrease still takes.
    pub catch_up_left: Option<Duration>,
    /// Time left of a finishing stop.
    pub countdown: Option<Duration>,
}

/// A span an Instant Skip jumped over; a clip writer may save it, off the
/// streaming threads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SkippedSpan {
    /// The first position not played.
    pub from_position: u64,
    /// The keyframe played next.
    pub to_position: u64,
    /// The capture time of that keyframe, in nanoseconds.
    pub to_capture_ns: i64,
    /// The user asked to save it.
    pub save: bool,
}

/// What the controller did that the caller may act on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DelayEvent {
    /// The output changed.
    Output {
        /// The state left.
        from: OutputState,
        /// The state entered.
        to: OutputState,
    },
    /// A lowering waits for the user's confirmation; nothing changed.
    NeedsConfirmation {
        /// The delay in force.
        from: StreamDelay,
        /// The delay asked for.
        to: StreamDelay,
    },
    /// A target arrived while the output finishes; it was not applied.
    Ignored(TargetCommand),
    /// An Instant Skip jumped over a span.
    Skipped(SkippedSpan),
    /// Save the content not played, from `from_position` up to what was
    /// captured at `until_ns`, as a clip.
    SaveRemaining {
        /// The first position not played.
        from_position: u64,
        /// Capture time of the last content to save, in nanoseconds.
        until_ns: i64,
    },
    /// A read failed or the store holds a gap: the output fell back.
    Fault(SourceFault),
    /// The leak guard refused a packet captured at `capture_ns`.
    Violation {
        /// The packet's capture time, in nanoseconds.
        capture_ns: i64,
    },
    /// A finishing stop played everything out.
    Finished,
    /// The output stopped.
    Stopped,
}

/// What made the delayed content unusable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourceFault {
    /// The store holds a gap at the position.
    Gap(u64),
    /// The store let go of the position.
    Overrun(u64),
    /// The record at the position is corrupt.
    Corrupt(u64),
    /// The medium failed.
    Failed,
    /// The content at the position is of another encoder session.
    Epoch(u64),
    /// Nothing was stored at the position long after it was due: the
    /// store's writer stopped.
    Stalled(u64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Protection {
    boundary_ns: i64,
    delay_ns: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hold<E> {
    /// Resume at this keyframe.
    At(Keyframe<E>),
    /// Resume at the first keyframe at or after this position.
    From(u64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Resume {
    /// Once the target is built.
    Build,
    /// Once the keyframe is due at this lag (or the target, if longer).
    Keep(i64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode<E> {
    /// Not live, or stopped.
    Idle,
    /// Releasing the cursor's content at `capture + lag`.
    Follow,
    /// Playing filler while the cursor holds.
    Fill { hold: Hold<E>, resume: Resume },
    /// The connection is lost.
    Reconnecting,
    /// Nothing can play until a stop.
    Suspended,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Reduce {
    lowering: Lowering,
    save: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Trim {
    cut_ns: i64,
    next_position: u64,
    next_lag_ns: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ReplayLoop<E> {
    start: Keyframe<E>,
    end_ns: i64,
    offset_ns: i64,
}

enum Step {
    Again,
    Wake(Option<i64>),
}

type Item<S> = SourceItem<<S as DelaySource>::Packet, <S as DelaySource>::Epoch>;

fn seconds_ns(delay: StreamDelay) -> i64 {
    i64::from(delay.seconds()) * NANOS_PER_SECOND
}

fn duration_of(ns: i64) -> Duration {
    Duration::from_nanos(u64::try_from(ns).unwrap_or(0))
}

fn duration_ns(duration: Duration) -> i64 {
    i64::try_from(duration.as_nanos()).unwrap_or(i64::MAX)
}

/// The whole seconds that cover `ns`, within the delay's limit.
fn covering_delay(ns: i64) -> StreamDelay {
    let ns = ns.max(0);
    let seconds = ns / NANOS_PER_SECOND + i64::from(ns % NANOS_PER_SECOND != 0);
    let seconds = u32::try_from(seconds).unwrap_or(u32::MAX);
    StreamDelay::from_seconds(seconds.min(StreamDelay::MAX_SECONDS)).unwrap_or(StreamDelay::MAX)
}

fn earliest(a: Option<i64>, b: Option<i64>) -> Option<i64> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// The Instant Delay controller of one destination; see the module
/// documentation.
pub struct DelayController<S: DelaySource, L> {
    source: S,
    lane: L,
    mailbox: DelayMailbox,
    settings: ControllerSettings,
    playhead: S::Reader,
    replay: S::Reader,
    ahead: Option<Item<S>>,
    replay_ahead: Option<Item<S>>,
    live: bool,
    state: DelayState,
    target: StreamDelay,
    protection: Option<Protection>,
    epoch: Option<S::Epoch>,
    mode: Mode<S::Epoch>,
    lag_ns: i64,
    effective_ns: Option<i64>,
    last_key: Option<Keyframe<S::Epoch>>,
    last_sent_ns: Option<i64>,
    reduce: Option<Reduce>,
    trim: Option<Trim>,
    finish_ns: Option<i64>,
    filler: Filler,
    replay_loop: Option<ReplayLoop<S::Epoch>>,
    retained: Option<StreamDelay>,
    events: Vec<DelayEvent>,
}

impl<S: DelaySource, L> std::fmt::Debug for DelayController<S, L> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DelayController")
            .field("state", &self.state)
            .field("target", &self.target)
            .field("live", &self.live)
            .field("mode", &self.mode)
            .field("lag_ns", &self.lag_ns)
            .finish_non_exhaustive()
    }
}

impl<S: DelaySource, L: DelayLane<S::Packet>> DelayController<S, L> {
    /// A controller for one destination, with no delay and the stream not
    /// live; it opens its two readers of `source`.
    ///
    /// # Errors
    ///
    /// The source's error when it cannot give a reader.
    pub fn new(
        source: S,
        lane: L,
        mailbox: DelayMailbox,
        settings: ControllerSettings,
    ) -> Result<Self, SourceError> {
        let playhead = source.open_reader()?;
        let replay = source.open_reader()?;
        mailbox.set_applied(StreamDelay::OFF);
        Ok(Self {
            source,
            lane,
            mailbox,
            settings,
            playhead,
            replay,
            ahead: None,
            replay_ahead: None,
            live: false,
            state: DelayState::OFF,
            target: StreamDelay::OFF,
            protection: None,
            epoch: None,
            mode: Mode::Idle,
            lag_ns: 0,
            effective_ns: None,
            last_key: None,
            last_sent_ns: None,
            reduce: None,
            trim: None,
            finish_ns: None,
            filler: Filler::None,
            replay_loop: None,
            retained: None,
            events: Vec::new(),
        })
    }

    /// The three parts of the state.
    pub fn state(&self) -> DelayState {
        self.state
    }

    /// The delay the user asked for.
    pub fn target(&self) -> StreamDelay {
        self.target
    }

    /// Whether the output runs: the stream went live and did not stop.
    pub fn is_live(&self) -> bool {
        self.live
    }

    /// The lane.
    pub fn lane(&self) -> &L {
        &self.lane
    }

    /// The lane, to change it.
    pub fn lane_mut(&mut self) -> &mut L {
        &mut self.lane
    }

    /// The events since the last call, oldest first.
    pub fn events(&mut self) -> std::vec::Drain<'_, DelayEvent> {
        self.events.drain(..)
    }

    /// The stream went live at `now_ns`. With a delay set, protection
    /// starts here: filler plays until the target is built from the
    /// first keyframe stored from now on.
    pub fn went_live(&mut self, now_ns: i64) {
        self.go_live(now_ns, now_ns);
    }

    /// [`Self::went_live`] when nothing of the stream was public before:
    /// the protection covers content whatever its capture time.
    pub fn went_live_unseen(&mut self, now_ns: i64) {
        self.go_live(now_ns, i64::MIN);
    }

    fn go_live(&mut self, now_ns: i64, boundary_ns: i64) {
        if self.live {
            return;
        }
        self.live = true;
        self.playhead.seek_newest();
        self.ahead = None;
        self.lag_ns = 0;
        self.effective_ns = None;
        self.epoch = None;
        self.last_key = None;
        self.last_sent_ns = None;
        if self.target.is_off() {
            self.mode = Mode::Follow;
        } else {
            self.protect_from(boundary_ns);
            let hold = Hold::From(self.playhead.position());
            self.enter_fill(hold, Resume::Build, Some(OutputState::Priming));
        }
        self.publish(now_ns);
    }

    /// The controller takes over at `now_ns` a destination that streamed
    /// live until then, whose content of the running encoder session the
    /// store may hold already (the replay buffer kept it). With a delay
    /// set, protection starts here as in [`Self::went_live`], and what was
    /// captured before is content already broadcast, which a Replay Loop
    /// may play while the target is built.
    pub fn took_over(&mut self, now_ns: i64) {
        if self.live {
            return;
        }
        self.go_live(now_ns, now_ns);
        if self.protection.is_some() {
            self.epoch = self
                .source
                .keyframe_at_or_before(now_ns, None)
                .map(|key| key.epoch);
            self.last_sent_ns = now_ns.checked_sub(1);
            self.publish(now_ns);
        }
    }

    /// The destination's connection was lost at `now_ns`.
    pub fn connection_lost(&mut self, now_ns: i64) {
        if self.mode != Mode::Follow {
            return;
        }
        self.mode = Mode::Reconnecting;
        self.ahead = None;
        self.trim = None;
        if self.finish_ns.is_some() {
            // A finishing output shows the countdown until it stops.
        } else if self.protection.is_some() {
            self.lead_to(OutputState::Reconnecting);
        } else if self.state.output == OutputState::ReturningToLive {
            self.reduce = None;
            self.go(OutputState::Disabled);
        }
        self.publish(now_ns);
    }

    /// The destination reconnected at `now_ns`: it resumes at a stored
    /// keyframe at least the delay old, never at live; the fallback when
    /// there is none.
    pub fn reconnected(&mut self, now_ns: i64) {
        if self.mode != Mode::Reconnecting {
            return;
        }
        // A decrease that waits or runs keeps the delay it has; else the
        // target, so that reconnections never add up to a longer delay.
        let need = if self.reduce.is_some() {
            self.lag_ns.max(seconds_ns(self.target))
        } else {
            seconds_ns(self.target)
        };
        let key = now_ns
            .checked_sub(need)
            .and_then(|bound| self.source.keyframe_at_or_before(bound, self.epoch));
        if let Some(key) = key {
            self.resume_at(now_ns, key);
            self.settle();
        } else {
            let hold = Hold::From(self.playhead.position());
            let output = self.fallback_output();
            self.enter_fill(hold, Resume::Keep(need), output);
        }
        self.publish(now_ns);
    }

    /// Take the target that waits, or `first` when none does, before the
    /// output runs. A stop that waits stays: it stops an output that runs,
    /// at its next tick, and would be lost on one that does not.
    pub fn arm(&mut self, now_ns: i64, first: TargetCommand) {
        let target = self.mailbox.take_target().unwrap_or(first);
        self.apply_target(now_ns, target);
        self.publish(now_ns);
    }

    /// Take the mailbox's commands and play everything due at `now_ns`.
    /// Returns when to call again: `None` when only a command or new data
    /// can change anything.
    pub fn tick(&mut self, now_ns: i64) -> Option<i64> {
        let commands = self.mailbox.take();
        if commands.stop == Some(StopChoice::Emergency) {
            self.stop_now(now_ns, false);
            self.publish(now_ns);
            return None;
        }
        if let Some(stop) = commands.stop {
            self.apply_stop(now_ns, stop);
        }
        if let Some(target) = commands.target {
            self.apply_target(now_ns, target);
        }
        let wake = self.run(now_ns);
        self.settle();
        self.publish(now_ns);
        wake
    }

    /// What the controller reports at `now_ns`.
    pub fn status(&self, now_ns: i64) -> DelayStatus {
        let target_ns = seconds_ns(self.target);
        let hold_ns = match self.mode {
            Mode::Fill {
                hold: Hold::At(key),
                ..
            } => Some(key.capture_ns),
            _ => None,
        };
        let built = match self.mode {
            Mode::Follow | Mode::Reconnecting => self.lag_ns,
            Mode::Fill { .. } => hold_ns.map_or(0, |hold| now_ns.saturating_sub(hold)),
            Mode::Idle | Mode::Suspended => 0,
        };
        let build_left = match self.mode {
            Mode::Fill {
                resume: Resume::Build,
                ..
            } => Some(duration_of(hold_ns.map_or(target_ns, |hold| {
                hold.saturating_add(target_ns).saturating_sub(now_ns)
            }))),
            _ => None,
        };
        let catch_up_left = matches!(
            self.reduce,
            Some(Reduce {
                lowering: Lowering::Gradual,
                ..
            })
        )
        .then(|| {
            catch_up_duration(
                duration_of(self.lag_ns.saturating_sub(target_ns)),
                self.settings.trim,
            )
        });
        let countdown = self.finish_ns.map(|end| {
            let lag = match self.mode {
                Mode::Fill {
                    resume: Resume::Keep(lag),
                    ..
                } => lag.max(target_ns),
                Mode::Fill { .. } => target_ns,
                _ => self.lag_ns,
            };
            duration_of(end.saturating_add(lag).saturating_sub(now_ns))
        });
        DelayStatus {
            state: self.state,
            target: self.target,
            built: duration_of(built),
            effective: match self.mode {
                Mode::Follow => self.effective_ns.map(duration_of),
                _ => None,
            },
            filler: match self.mode {
                Mode::Fill { .. } | Mode::Suspended => self.filler,
                _ => Filler::None,
            },
            build_left,
            catch_up_left,
            countdown,
        }
    }

    fn publish(&mut self, now_ns: i64) {
        self.update_retention();
        self.mailbox.publish(self.status(now_ns));
    }

    fn update_retention(&mut self) {
        let lag = match self.mode {
            Mode::Fill {
                resume: Resume::Keep(lag),
                ..
            } => lag,
            _ => self.lag_ns,
        };
        let delay = covering_delay(lag.max(seconds_ns(self.target)));
        if self.retained != Some(delay) {
            self.retained = Some(delay);
            self.playhead.retain(delay);
        }
    }

    fn go(&mut self, next: OutputState) {
        let from = self.state.output;
        if from == next {
            return;
        }
        debug_assert!(from.allows(next), "{from:?} -> {next:?}");
        self.state.output = next;
        self.events.push(DelayEvent::Output { from, to: next });
    }

    /// Go to `next`, through [`OutputState::Delayed`] when `next` cannot
    /// be reached at once (a decrease or a reconnection that ends in a
    /// return to live).
    fn lead_to(&mut self, next: OutputState) {
        if self.state.output != next && !self.state.output.allows(next) {
            self.go(OutputState::Delayed);
        }
        self.go(next);
    }

    fn protect_from(&mut self, boundary_ns: i64) {
        self.protection = Some(Protection {
            boundary_ns,
            delay_ns: seconds_ns(self.target),
        });
        self.lane.protect(ProtectionChange::Activate {
            boundary_ns,
            delay: self.target,
        });
        self.state.protection = ProtectionState::Requested;
    }

    /// Whether the protection lets content captured at `capture_ns` out
    /// at `now_ns`.
    fn allowed(&self, capture_ns: i64, now_ns: i64) -> bool {
        self.protection.is_none_or(|protection| {
            capture_ns < protection.boundary_ns
                || now_ns
                    .checked_sub(protection.delay_ns)
                    .is_some_and(|bound| capture_ns <= bound)
        })
    }

    fn apply_target(&mut self, now_ns: i64, command: TargetCommand) {
        if self.finish_ns.is_some() {
            self.events.push(DelayEvent::Ignored(command));
            return;
        }
        let from = self.target;
        let confirm = self.mailbox.confirms_large_drop();
        if let Some(PostError::NeedsConfirmation { from, to }) =
            needs_confirmation(confirm, from, command)
        {
            self.events.push(DelayEvent::NeedsConfirmation { from, to });
            return;
        }
        if command.delay == from {
            // The same target changes nothing, except that a skip may cut
            // a gradual decrease short.
            if command.lowering == Lowering::Skip
                && self
                    .reduce
                    .is_some_and(|reduce| reduce.lowering == Lowering::Gradual)
            {
                self.reduce = Some(Reduce {
                    lowering: Lowering::Skip,
                    save: command.save_skipped,
                });
                self.trim = None;
            }
            return;
        }
        self.target = command.delay;
        self.mailbox.set_applied(command.delay);
        if !self.live {
            self.protection = None;
            if command.delay.is_off() {
                self.go(OutputState::Disabled);
                self.state.protection = ProtectionState::Off;
            } else {
                self.go(OutputState::Armed);
                self.state.protection = ProtectionState::Requested;
            }
            return;
        }
        if command.delay > from {
            if self.protection.is_some() {
                self.raise(command);
            } else {
                self.activate(now_ns, command);
            }
        } else {
            self.lower(now_ns, command);
        }
    }

    /// The decrease left to do when `command` raises the target while a
    /// decrease runs: the lag may still be above the new target, and goes
    /// on down to it, as `command` says.
    fn decrease_left(&self, command: TargetCommand) -> Option<Reduce> {
        let lag_ns = match self.mode {
            Mode::Follow => self.lag_ns,
            Mode::Fill {
                resume: Resume::Keep(lag),
                ..
            } => lag,
            _ => return None,
        };
        (self.reduce.is_some() && lag_ns > seconds_ns(command.delay)).then_some(Reduce {
            lowering: command.lowering,
            save: command.save_skipped,
        })
    }

    /// Protection on while live: filler from now, the cursor held at the
    /// GOP it plays.
    fn activate(&mut self, now_ns: i64, command: TargetCommand) {
        self.protect_from(now_ns);
        self.reduce = self.decrease_left(command);
        let hold = self.hold_point();
        self.enter_fill(hold, Resume::Build, Some(OutputState::Priming));
    }

    fn raise(&mut self, command: TargetCommand) {
        let delay = command.delay;
        if let Some(protection) = self.protection.as_mut() {
            protection.delay_ns = seconds_ns(delay);
        }
        self.lane.protect(ProtectionChange::Raise(delay));
        self.reduce = self.decrease_left(command);
        self.trim = None;
        if self.mode == Mode::Follow && self.lag_ns < seconds_ns(delay) {
            let hold = self.hold_point();
            self.enter_fill(hold, Resume::Build, Some(OutputState::IncreasingDelay));
        }
    }

    fn lower(&mut self, now_ns: i64, command: TargetCommand) {
        let delay = command.delay;
        if delay.is_off() {
            self.protection = None;
            self.state.protection = ProtectionState::Off;
        } else if let Some(protection) = self.protection.as_mut() {
            protection.delay_ns = seconds_ns(delay);
        }
        self.lane.protect(ProtectionChange::Lower(delay));
        self.trim = None;
        let reduce = Reduce {
            lowering: command.lowering,
            save: command.save_skipped,
        };
        let target_ns = seconds_ns(delay);
        match self.mode {
            Mode::Follow => {
                self.reduce = (self.lag_ns > target_ns).then_some(reduce);
                self.show_reduce();
            }
            Mode::Fill {
                hold,
                resume: Resume::Build,
            } => match hold {
                Hold::At(key) if now_ns.saturating_sub(key.capture_ns) >= target_ns => {
                    // Built already: resume at the hold, then decrease.
                    self.resume_at(now_ns, key);
                    self.reduce = (self.lag_ns > target_ns).then_some(reduce);
                    self.show_reduce();
                }
                _ if delay.is_off() => self.lead_to(OutputState::ReturningToLive),
                _ => {}
            },
            Mode::Fill { .. } | Mode::Reconnecting => {
                self.reduce = Some(reduce);
                if delay.is_off() && self.state.output.allows(OutputState::ReturningToLive) {
                    self.go(OutputState::ReturningToLive);
                }
            }
            Mode::Idle | Mode::Suspended => {}
        }
    }

    /// Show the decrease in progress, or its end.
    fn show_reduce(&mut self) {
        let next = match (self.target.is_off(), self.reduce) {
            (true, _) => OutputState::ReturningToLive,
            (false, Some(reduce)) if reduce.lowering == Lowering::Gradual => {
                OutputState::CatchingUp
            }
            (false, Some(_)) => OutputState::DecreasingDelay,
            (false, None) => return,
        };
        self.lead_to(next);
    }

    /// Where the cursor holds while filler plays: the keyframe about to
    /// be played, else the keyframe of the GOP being played, else the
    /// first keyframe from the next position.
    fn hold_point(&self) -> Hold<S::Epoch> {
        if let Some(key) = self.ahead.as_ref().and_then(SourceItem::keyframe) {
            return Hold::At(key);
        }
        if let Some(key) = self.last_key {
            return Hold::At(key);
        }
        Hold::From(
            self.ahead
                .as_ref()
                .map_or_else(|| self.playhead.position(), |item| item.position),
        )
    }

    fn enter_fill(&mut self, hold: Hold<S::Epoch>, resume: Resume, output: Option<OutputState>) {
        self.mode = Mode::Fill { hold, resume };
        self.ahead = None;
        self.trim = None;
        self.filler = Filler::None;
        self.replay_loop = None;
        self.replay_ahead = None;
        if let Some(output) = output {
            self.lead_to(output);
        }
    }

    /// Splice into the delayed content at `key`, at `now_ns`.
    fn resume_at(&mut self, now_ns: i64, key: Keyframe<S::Epoch>) {
        self.playhead.seek(&key);
        self.ahead = None;
        self.last_key = None;
        self.epoch = Some(key.epoch);
        self.lag_ns = now_ns.saturating_sub(key.capture_ns).max(0);
        self.effective_ns = Some(self.lag_ns);
        self.mode = Mode::Follow;
        self.filler = Filler::None;
        self.replay_loop = None;
        self.replay_ahead = None;
        self.lane.splice(Segment::Delayed);
        if self.state.storage == StorageHealth::Degraded {
            self.state.storage = StorageHealth::Healthy;
        }
        if self.protection.is_some() && self.state.protection == ProtectionState::Requested {
            self.state.protection = ProtectionState::Active;
        }
    }

    /// End a transition whose work is done: the output shows what plays.
    fn settle(&mut self) {
        if self.finish_ns.is_some() || self.mode != Mode::Follow {
            return;
        }
        if self.reduce.is_some() {
            self.show_reduce();
        } else if self.target.is_off() {
            if self.state.output != OutputState::Disabled {
                self.lead_to(OutputState::ReturningToLive);
                self.go(OutputState::Disabled);
            }
        } else {
            self.go(OutputState::Delayed);
        }
    }

    fn run(&mut self, now_ns: i64) -> Option<i64> {
        // Each step either waits or changes the mode; a fault and a resume
        // in one call take a few steps, never many.
        for _ in 0..8 {
            let step = match self.mode {
                Mode::Idle | Mode::Suspended | Mode::Reconnecting => return None,
                Mode::Follow => self.follow(now_ns),
                Mode::Fill { hold, resume } => self.fill(now_ns, hold, resume),
            };
            match step {
                Step::Again => {}
                Step::Wake(wake) => return wake,
            }
        }
        Some(now_ns)
    }

    fn follow(&mut self, now_ns: i64) -> Step {
        if let Some(Reduce {
            lowering: Lowering::Skip,
            save,
        }) = self.reduce
        {
            self.reduce = None;
            self.skip(now_ns, save);
        }
        loop {
            let item = match self.ahead.take() {
                Some(item) => item,
                None => match self.playhead.next() {
                    Err(error) => {
                        self.fault(error.into());
                        return Step::Again;
                    }
                    Ok(SourceRead::Pending) => return self.at_newest(now_ns),
                    Ok(SourceRead::Gap { position, .. }) => {
                        self.fault(SourceFault::Gap(position));
                        return Step::Again;
                    }
                    Ok(SourceRead::Item(item)) => item,
                },
            };
            match self.epoch {
                None => self.epoch = Some(item.epoch),
                Some(epoch) if epoch != item.epoch => {
                    self.fault(SourceFault::Epoch(item.position));
                    return Step::Again;
                }
                Some(_) => {}
            }
            if self.finish_ns.is_some_and(|end| item.capture_ns > end) {
                self.finished(now_ns);
                return Step::Wake(None);
            }
            if let Some(trim) = self.trim {
                if item.position >= trim.next_position {
                    self.trim = None;
                    self.lag_ns = trim.next_lag_ns;
                    self.effective_ns = Some(self.lag_ns);
                    self.lane.splice(Segment::Delayed);
                    if self.lag_ns <= seconds_ns(self.target) {
                        self.reduce = None;
                    }
                } else if item.capture_ns >= trim.cut_ns {
                    continue;
                }
            }
            let due = item.capture_ns.saturating_add(self.lag_ns);
            if due > now_ns {
                self.ahead = Some(item);
                return Step::Wake(Some(due));
            }
            if let Some(key) = item.keyframe() {
                self.last_key = Some(key);
                self.plan_trim(key);
            }
            let SourceItem {
                position,
                epoch,
                capture_ns,
                is_video,
                is_keyframe,
                packet,
            } = item;
            match self.lane.send(packet, Content::Delayed, capture_ns, now_ns) {
                Ok(()) => self.last_sent_ns = Some(capture_ns),
                Err((packet, LaneRefusal::Full)) => {
                    self.ahead = Some(SourceItem {
                        position,
                        epoch,
                        capture_ns,
                        is_video,
                        is_keyframe,
                        packet,
                    });
                    return Step::Wake(Some(
                        now_ns.saturating_add(duration_ns(self.settings.retry)),
                    ));
                }
                Err((_, LaneRefusal::Refused)) => {
                    self.violation(capture_ns, position);
                    return Step::Again;
                }
            }
        }
    }

    /// The cursor read everything stored.
    fn at_newest(&mut self, now_ns: i64) -> Step {
        match self.finish_ns {
            Some(end) => {
                let done_at = end.saturating_add(self.lag_ns);
                if now_ns >= done_at {
                    self.finished(now_ns);
                    Step::Wake(None)
                } else {
                    Step::Wake(Some(done_at))
                }
            }
            None => match self.stall_at() {
                Some(at) if now_ns >= at => {
                    self.fault(SourceFault::Stalled(self.playhead.position()));
                    Step::Again
                }
                wake => Step::Wake(wake),
            },
        }
    }

    /// When the store counts as stalled, while protected: content
    /// captured after the last packet played was due at `capture + lag`
    /// and is still not stored [`ControllerSettings::stall`] later. A
    /// writer that runs stores content within a frame of its capture, so
    /// a cursor at least a second behind never waits that long.
    fn stall_at(&self) -> Option<i64> {
        self.protection?;
        let last = self.last_sent_ns?;
        Some(
            last.saturating_add(self.lag_ns)
                .saturating_add(duration_ns(self.settings.stall)),
        )
    }

    /// Plan the GOP-tail cut of the GOP starting at `key` while a gradual
    /// decrease runs. With no next keyframe stored yet, less than one GOP
    /// of delay is left above the target: the decrease ends.
    fn plan_trim(&mut self, key: Keyframe<S::Epoch>) {
        let gradual = self
            .reduce
            .is_some_and(|reduce| reduce.lowering == Lowering::Gradual);
        if !gradual || self.trim.is_some() {
            return;
        }
        let excess = self.lag_ns.saturating_sub(seconds_ns(self.target));
        let next = self
            .source
            .keyframe_from(key.position.saturating_add(1), Some(key.epoch));
        let cut = next.and_then(|next| {
            catch_up::plan_cut(key.capture_ns, next.capture_ns, excess, self.settings.trim).map(
                |(cut_ns, removed)| Trim {
                    cut_ns,
                    next_position: next.position,
                    next_lag_ns: self.lag_ns - removed,
                },
            )
        });
        match cut {
            Some(trim) => self.trim = Some(trim),
            None => self.reduce = None,
        }
    }

    /// Instant Skip to the latest keyframe at least the target old, if
    /// it is ahead of the cursor.
    fn skip(&mut self, now_ns: i64, save: bool) {
        let from_position = self
            .ahead
            .as_ref()
            .map_or_else(|| self.playhead.position(), |item| item.position);
        let key = now_ns
            .checked_sub(seconds_ns(self.target))
            .and_then(|bound| self.source.keyframe_at_or_before(bound, self.epoch));
        if let Some(key) = key.filter(|key| key.position >= from_position) {
            if key.position > from_position {
                self.events.push(DelayEvent::Skipped(SkippedSpan {
                    from_position,
                    to_position: key.position,
                    to_capture_ns: key.capture_ns,
                    save,
                }));
            }
            self.resume_at(now_ns, key);
        }
    }

    fn fill(&mut self, now_ns: i64, hold: Hold<S::Epoch>, resume: Resume) -> Step {
        let key = match hold {
            Hold::At(key) => Some(key),
            Hold::From(position) => {
                let key = self.source.keyframe_from(position, self.epoch);
                if let Some(key) = key {
                    self.mode = Mode::Fill {
                        hold: Hold::At(key),
                        resume,
                    };
                }
                key
            }
        };
        let mut wake = None;
        // A failed medium gives nothing valid to resume with.
        if let Some(key) = key.filter(|_| self.state.storage != StorageHealth::Failed) {
            let need = match resume {
                Resume::Build => seconds_ns(self.target),
                Resume::Keep(lag) => lag.max(seconds_ns(self.target)),
            };
            let at = key.capture_ns.saturating_add(need);
            if now_ns >= at {
                self.resume_at(now_ns, key);
                return Step::Again;
            }
            wake = Some(at);
        }
        let filler = self.play_filler(now_ns, key, resume);
        if self.mode == Mode::Suspended {
            // A finishing stop with nothing left to play stops now.
            if self.finish_ns.is_some() {
                self.stop_now(now_ns, false);
            }
            return Step::Wake(None);
        }
        Step::Wake(earliest(wake, filler))
    }

    fn play_filler(
        &mut self,
        now_ns: i64,
        hold: Option<Keyframe<S::Epoch>>,
        resume: Resume,
    ) -> Option<i64> {
        // A slate prepared since: nothing need stay silent.
        if self.filler == Filler::Suspended && self.lane.slate_ready() {
            self.filler = Filler::None;
        }
        if self.filler == Filler::None {
            match self.replay_window(now_ns, hold) {
                Some(replay) => self.start_replay(replay),
                None => self.slate_or_suspend(resume),
            }
        }
        if self.filler == Filler::Replay {
            match self.play_replay(now_ns, hold) {
                Ok(wake) => return wake,
                Err(()) => self.slate_or_suspend(resume),
            }
        }
        match self.filler {
            Filler::Slate => {
                self.lane.slate(now_ns);
                Some(now_ns.saturating_add(duration_ns(self.settings.slate_step)))
            }
            _ => None,
        }
    }

    fn slate_or_suspend(&mut self, resume: Resume) {
        self.replay_loop = None;
        self.replay_ahead = None;
        if self.lane.slate_ready() {
            self.filler = Filler::Slate;
            self.lane.splice(Segment::Slate);
            return;
        }
        self.filler = Filler::Suspended;
        self.lane.suspend();
        // A fault with nothing to play in its place leaves no fallback.
        if matches!(resume, Resume::Keep(_)) && self.protection.is_some() {
            self.mode = Mode::Suspended;
            if self.finish_ns.is_none() {
                self.lead_to(OutputState::ProtectedFallback);
                self.go(OutputState::Failed);
            }
        }
    }

    /// The Replay Loop the protection allows now: content before the hold
    /// (already broadcast), captured before the boundary or at least the
    /// delay ago, at most the window long.
    fn replay_window(
        &self,
        now_ns: i64,
        hold: Option<Keyframe<S::Epoch>>,
    ) -> Option<ReplayLoop<S::Epoch>> {
        let epoch = self.epoch?;
        let mut end = match hold {
            Some(key) => key.capture_ns,
            None => self.last_sent_ns?.checked_add(1)?,
        };
        if let Some(protection) = self.protection {
            let old_enough = now_ns.checked_sub(protection.delay_ns)?.saturating_add(1);
            end = end.min(protection.boundary_ns.max(old_enough));
        }
        let from = end.saturating_sub(duration_ns(self.settings.replay_window));
        let start = self
            .source
            .keyframe_at_or_before(from, Some(epoch))
            .or_else(|| self.source.keyframe_from(0, Some(epoch)))?;
        let length = end.checked_sub(start.capture_ns)?;
        (length >= duration_ns(self.settings.min_replay)).then_some(ReplayLoop {
            start,
            end_ns: end,
            offset_ns: now_ns.saturating_sub(start.capture_ns),
        })
    }

    fn start_replay(&mut self, replay: ReplayLoop<S::Epoch>) {
        self.replay.seek(&replay.start);
        self.replay_ahead = None;
        self.replay_loop = Some(replay);
        self.filler = Filler::Replay;
        self.lane.splice(Segment::Replay);
    }

    /// Play the Replay Loop up to `now_ns`, looping at its end. `Err` when
    /// it cannot go on: the slate takes over.
    fn play_replay(
        &mut self,
        now_ns: i64,
        hold: Option<Keyframe<S::Epoch>>,
    ) -> Result<Option<i64>, ()> {
        let mut restarted = false;
        loop {
            let replay = self.replay_loop.ok_or(())?;
            let item = match self.replay_ahead.take() {
                Some(item) => item,
                None => match self.replay.next() {
                    // The store let go of what the loop stood at: it plays
                    // on from what is still held.
                    Err(SourceError::Overrun { .. })
                    | Ok(SourceRead::Pending | SourceRead::Gap { .. }) => {
                        self.restart_replay(now_ns, hold, &mut restarted)?;
                        continue;
                    }
                    Err(_) => {
                        self.state.storage = worse(self.state.storage, StorageHealth::Degraded);
                        return Err(());
                    }
                    Ok(SourceRead::Item(item)) => item,
                },
            };
            if item.epoch != replay.start.epoch
                || item.capture_ns >= replay.end_ns
                || !self.allowed(item.capture_ns, now_ns)
            {
                self.restart_replay(now_ns, hold, &mut restarted)?;
                continue;
            }
            let due = item.capture_ns.saturating_add(replay.offset_ns);
            if due > now_ns {
                self.replay_ahead = Some(item);
                return Ok(Some(due));
            }
            let SourceItem {
                position,
                epoch,
                capture_ns,
                is_video,
                is_keyframe,
                packet,
            } = item;
            match self.lane.send(packet, Content::Replay, capture_ns, now_ns) {
                Ok(()) => restarted = false,
                Err((packet, LaneRefusal::Full)) => {
                    self.replay_ahead = Some(SourceItem {
                        position,
                        epoch,
                        capture_ns,
                        is_video,
                        is_keyframe,
                        packet,
                    });
                    return Ok(Some(
                        now_ns.saturating_add(duration_ns(self.settings.retry)),
                    ));
                }
                Err((_, LaneRefusal::Refused)) => {
                    self.note_violation(capture_ns);
                    return Err(());
                }
            }
        }
    }

    /// Loop back to the start of a Replay Loop chosen again now. `Err`
    /// when none is allowed, or when the loop came round without playing
    /// anything.
    fn restart_replay(
        &mut self,
        now_ns: i64,
        hold: Option<Keyframe<S::Epoch>>,
        restarted: &mut bool,
    ) -> Result<(), ()> {
        if *restarted {
            return Err(());
        }
        *restarted = true;
        let replay = self.replay_window(now_ns, hold).ok_or(())?;
        self.start_replay(replay);
        Ok(())
    }

    fn fault(&mut self, fault: SourceFault) {
        self.events.push(DelayEvent::Fault(fault));
        let from = match fault {
            SourceFault::Gap(position) | SourceFault::Corrupt(position) => {
                position.saturating_add(1)
            }
            SourceFault::Overrun(position)
            | SourceFault::Epoch(position)
            | SourceFault::Stalled(position) => position,
            SourceFault::Failed => self.playhead.position(),
        };
        self.state.storage = worse(
            self.state.storage,
            match fault {
                SourceFault::Failed => StorageHealth::Failed,
                _ => StorageHealth::Degraded,
            },
        );
        let keep = self.lag_ns.max(seconds_ns(self.target));
        let output = self.fallback_output();
        self.enter_fill(Hold::From(from), Resume::Keep(keep), output);
    }

    /// The output a fault leads to: the fallback while protected; no
    /// change while unprotected or stopping.
    fn fallback_output(&self) -> Option<OutputState> {
        (self.protection.is_some() && self.finish_ns.is_none())
            .then_some(OutputState::ProtectedFallback)
    }

    fn note_violation(&mut self, capture_ns: i64) {
        self.state.protection = ProtectionState::Violated;
        self.events.push(DelayEvent::Violation { capture_ns });
    }

    /// The leak guard refused the delayed packet at `position`: fall
    /// back, and resume at the next keyframe after it at the lag kept, so
    /// that the guard is not offered the same content again at once.
    fn violation(&mut self, capture_ns: i64, position: u64) {
        self.note_violation(capture_ns);
        let keep = self.lag_ns.max(seconds_ns(self.target));
        let output = self.fallback_output();
        self.enter_fill(
            Hold::From(position.saturating_add(1)),
            Resume::Keep(keep),
            output,
        );
    }

    fn apply_stop(&mut self, now_ns: i64, choice: StopChoice) {
        match choice {
            StopChoice::Now | StopChoice::Emergency => self.stop_now(now_ns, false),
            StopChoice::SaveRemaining => self.stop_now(now_ns, true),
            StopChoice::Finish => {
                if !self.live || matches!(self.mode, Mode::Idle | Mode::Suspended) {
                    self.stop_now(now_ns, false);
                } else if self.finish_ns.is_none() {
                    self.finish_ns = Some(now_ns);
                    self.lead_to(OutputState::Stopping);
                }
            }
            StopChoice::CancelFinish { save } => {
                if self.finish_ns.is_some() {
                    self.stop_now(now_ns, save);
                }
            }
        }
    }

    /// The first position not played yet.
    fn next_position(&self) -> u64 {
        match self.mode {
            Mode::Fill {
                hold: Hold::At(key),
                ..
            } => key.position,
            Mode::Fill {
                hold: Hold::From(position),
                ..
            } => position,
            _ => self
                .ahead
                .as_ref()
                .map_or_else(|| self.playhead.position(), |item| item.position),
        }
    }

    fn finished(&mut self, now_ns: i64) {
        self.events.push(DelayEvent::Finished);
        self.stop_now(now_ns, false);
    }

    fn stop_now(&mut self, now_ns: i64, save: bool) {
        let was_live = self.live;
        if save && was_live {
            self.events.push(DelayEvent::SaveRemaining {
                from_position: self.next_position(),
                until_ns: self.finish_ns.unwrap_or(now_ns),
            });
        }
        if was_live {
            self.lane.end();
            self.events.push(DelayEvent::Stopped);
            if self.state.output != OutputState::Stopping {
                self.lead_to(OutputState::Stopping);
            }
            self.go(OutputState::Disabled);
            if !self.target.is_off() {
                self.go(OutputState::Armed);
            }
        }
        self.live = false;
        self.mode = Mode::Idle;
        self.ahead = None;
        self.replay_ahead = None;
        self.reduce = None;
        self.trim = None;
        self.finish_ns = None;
        self.filler = Filler::None;
        self.replay_loop = None;
        self.protection = None;
        self.epoch = None;
        self.lag_ns = 0;
        self.effective_ns = None;
        self.last_key = None;
        self.last_sent_ns = None;
        self.state.storage = StorageHealth::Healthy;
        self.state.protection = if self.target.is_off() {
            ProtectionState::Off
        } else {
            ProtectionState::Requested
        };
    }
}

impl From<SourceError> for SourceFault {
    fn from(error: SourceError) -> Self {
        match error {
            SourceError::Overrun { position } => Self::Overrun(position),
            SourceError::Corrupt { position } => Self::Corrupt(position),
            SourceError::Failed => Self::Failed,
        }
    }
}

/// The worse of two storage healths.
fn worse(a: StorageHealth, b: StorageHealth) -> StorageHealth {
    let rank = |health| match health {
        StorageHealth::Healthy => 0,
        StorageHealth::Degraded => 1,
        StorageHealth::Failed => 2,
    };
    if rank(b) > rank(a) {
        b
    } else {
        a
    }
}

#[cfg(test)]
mod tests;
