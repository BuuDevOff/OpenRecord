//! What the delay scheduler does at each step: run the controller of every
//! delayed lane at the media clock's `now`, tell it when its lane
//! connected again, collect what the user asked to save, and say what the
//! quick control shows (TASK.md 17.5b to 17.5e; ADR-0300).
//!
//! Each destination has a [`DelayController`] of its own over the shared
//! packet store and a [`StreamLane`]: the leak guard, the output timeline
//! and the streaming lane. A lane added when the stream starts delayed
//! gets nothing before its delay is built, and no content counts as
//! already public; one taken over while it streamed ([`Start::TakenOver`])
//! plays content already broadcast meanwhile when the store holds some.
//!
//! Sans I/O: no thread. The scheduler thread of [`super::InstantDelay`]
//! calls [`DelayPumps::step`]; tests call it with a simulated clock. The
//! guards read the media clock they are given, never the step's `now`.

#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::time::Duration;

use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::delay::state::{OutputState, ProtectionState, StorageHealth};
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::{MediaClock, Timestamp};
use tracing::{error, info, warn};

use super::clip::{ClipEnd, ClipSpan};
use super::fillers::LaneEffects;
use super::lane::StreamLane;
use crate::ports::instant_delay::{DelayReadout, DestinationDelayReadout};
use crate::services::delay_controller::store_source::StoreSource;
use crate::services::delay_controller::{
    DelayController, DelayEvent, DelayMailbox, DelayStatus, TargetCommand,
};
use crate::services::delay_protection::slate::EmergencySlate;
use crate::services::delay_timeline::feed::FedLane;
use crate::services::packet_store::PacketStore;

/// One destination's lane and the delay it plays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedLane<L> {
    /// The destination.
    pub destination: DestinationId,
    /// The delay it plays.
    pub delay: StreamDelay,
    /// Its lane.
    pub lane: L,
}

/// How a lane comes to the scheduler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    /// With the stream: nothing of it was ever public.
    WithStream,
    /// It streamed live between these times of the media clock, in
    /// nanoseconds: what was captured between them is public already.
    TakenOver {
        /// When the stream started.
        since_ns: i64,
        /// When the lane left the producers.
        until_ns: i64,
    },
}

/// A lane under its controller.
struct Controlled<L> {
    destination: DestinationId,
    mailbox: DelayMailbox,
    controller: DelayController<StoreSource, StreamLane<L>>,
}

/// The delayed lanes of one stream and their controllers; see the module
/// documentation.
pub struct DelayPumps<L> {
    store: PacketStore,
    clock: Arc<dyn MediaClock>,
    /// The audio tracks of the store the stream carries.
    audio: Option<usize>,
    /// What plays beside the delayed content, and how.
    effects: LaneEffects,
    lanes: Vec<Controlled<L>>,
    /// A lane could not be given a reader of the store.
    failed: bool,
    /// What the user asked to save, not handed over yet.
    clips: Vec<ClipSpan>,
    /// Destinations whose output ended, not told yet.
    ended: Vec<DestinationId>,
    /// See [`Self::next_due_ns`].
    next_due_ns: Option<i64>,
}

impl<L> std::fmt::Debug for DelayPumps<L> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DelayPumps")
            .field("lanes", &self.lanes.len())
            .field("failed", &self.failed)
            .finish_non_exhaustive()
    }
}

/// How much `output` matters when several lanes are told as one: the
/// highest is what the quick control shows.
fn weight(output: OutputState) -> u8 {
    match output {
        OutputState::Failed => 11,
        OutputState::ProtectedFallback => 10,
        OutputState::Priming => 9,
        OutputState::IncreasingDelay => 8,
        OutputState::Reconnecting => 7,
        OutputState::Stopping => 6,
        OutputState::ReturningToLive => 5,
        OutputState::DecreasingDelay => 4,
        OutputState::CatchingUp => 3,
        OutputState::Delayed => 2,
        OutputState::Armed => 1,
        OutputState::Disabled => 0,
    }
}

const fn storage_rank(health: StorageHealth) -> u8 {
    match health {
        StorageHealth::Healthy => 0,
        StorageHealth::Degraded => 1,
        StorageHealth::Failed => 2,
    }
}

const fn protection_rank(protection: ProtectionState) -> u8 {
    // The weakest of the protected lanes is what the user is told.
    match protection {
        ProtectionState::Off => 0,
        ProtectionState::Active => 1,
        ProtectionState::Requested => 2,
        ProtectionState::Violated => 3,
    }
}

impl<L: FedLane> DelayPumps<L> {
    /// The pumps of `lanes`, each delayed by its own delay from `store`,
    /// reading only what the store takes from now on. The guards read
    /// `clock`, the media clock the capture stamps frames on.
    #[must_use]
    pub fn new(
        store: PacketStore,
        lanes: Vec<PlannedLane<L>>,
        clock: &Arc<dyn MediaClock>,
    ) -> Self {
        let mut pumps = Self {
            store,
            clock: Arc::clone(clock),
            audio: None,
            effects: LaneEffects::default(),
            lanes: Vec::new(),
            failed: false,
            clips: Vec::new(),
            ended: Vec::new(),
            next_due_ns: None,
        };
        for planned in lanes {
            pumps.add(planned, Start::WithStream, DelayMailbox::new(false));
        }
        pumps
    }

    /// The stream carries the first `audio` audio tracks of the store, for
    /// the lanes added from now on.
    #[must_use]
    pub fn with_stream_audio(mut self, audio: usize) -> Self {
        self.audio = Some(audio);
        self
    }

    /// Play `effects` on the lanes added from now on.
    #[must_use]
    pub fn with_effects(mut self, effects: LaneEffects) -> Self {
        self.effects = effects;
        self
    }

    /// Play `slate` on every lane, now and later, when nothing else can.
    pub fn set_slate(&mut self, slate: &Arc<EmergencySlate>) {
        // The lanes share the clips.
        if self.effects.clips.slate().is_none() {
            self.effects.clips.set_slate(Arc::clone(slate));
        }
    }

    /// Delay `planned` too, by a controller of its own that takes its
    /// commands from `mailbox`. When the store can give no reader, nothing
    /// is sent to it and the readout says it failed.
    pub fn add(&mut self, planned: PlannedLane<L>, start: Start, mailbox: DelayMailbox) {
        let mut lane = StreamLane::new(planned.lane, self.store.clone(), Arc::clone(&self.clock));
        if let Some(audio) = self.audio {
            lane = lane.with_stream_audio(audio);
        }
        lane = lane.with_clips(self.effects.clips.clone());
        if let Some(cinema) = &self.effects.cinema {
            lane = lane.with_cinema(Arc::clone(cinema));
        }
        let controller = DelayController::new(
            StoreSource::new(self.store.clone()),
            lane,
            mailbox.clone(),
            self.effects.settings(),
        );
        let mut controller = match controller {
            Ok(controller) => controller.with_director(self.effects.director(&self.store)),
            Err(error) => {
                warn!(
                    ?error,
                    "a delayed channel has no reader: nothing is sent to it"
                );
                self.failed = true;
                return;
            }
        };
        let now_ns = match start {
            Start::WithStream => self.clock.now().as_nanos().unwrap_or(0),
            Start::TakenOver { until_ns, .. } => until_ns,
        };
        // Asked by the user already: never a question here. A target posted
        // since is newer and wins.
        controller.arm(now_ns, TargetCommand::to(planned.delay).confirmed());
        match start {
            Start::WithStream => controller.went_live_unseen(now_ns),
            Start::TakenOver { since_ns, .. } => controller.took_over(since_ns, now_ns),
        }
        self.lanes.push(Controlled {
            destination: planned.destination,
            mailbox,
            controller,
        });
    }

    /// Each lane behind its controller, in the order they came.
    pub fn lanes(&self) -> impl Iterator<Item = &StreamLane<L>> + '_ {
        self.lanes.iter().map(|lane| lane.controller.lane())
    }

    /// Do what is due at `now` on the media clock, and say what the quick
    /// control shows.
    pub fn step(&mut self, now: Timestamp) -> DelayReadout {
        self.next_due_ns = None;
        let Ok(now_ns) = now.as_nanos() else {
            return self.readout(now);
        };
        let mut asked: Option<ClipSpan> = None;
        // Until a lane cannot tell.
        let mut next_due_ns = (!self.lanes.is_empty()).then_some(i64::MAX);
        for lane in &mut self.lanes {
            // What is about to be skipped or left leaves the store as soon
            // as the controller lets go of it: held first, as long as the
            // storage goes. A clip is read much faster than it was
            // captured, so what it still has to read is not pushed out.
            let mut pinned = lane
                .mailbox
                .asks_to_save()
                .then(|| self.store.open_cursor(StreamDelay::MAX).ok())
                .flatten();
            if lane.controller.lane().lane().wants_seek() {
                if lane.controller.lane().is_ended() && !lane.controller.is_live() {
                    // Started again alone: behind its delay, from now on.
                    lane.controller.went_live_unseen(now_ns);
                } else {
                    lane.controller.connection_lost(now_ns);
                    lane.controller.reconnected(now_ns);
                }
            }
            lane.controller.lane_mut().prepare();
            let due = lane.controller.tick(now_ns);
            let plays = lane.controller.status(now_ns).state.output == OutputState::Delayed;
            next_due_ns = next_due_ns
                .zip(due.filter(|_| plays))
                .map(|(next, due)| next.min(due));
            let events: Vec<DelayEvent> = lane.controller.events().collect();
            for event in events {
                let (from, end) = match event {
                    DelayEvent::Skipped(span) if span.save => {
                        (span.from_position, ClipEnd::Position(span.to_position))
                    }
                    DelayEvent::SaveRemaining {
                        from_position,
                        until_ns,
                    } => (from_position, ClipEnd::Captured(until_ns)),
                    DelayEvent::Fault(fault) => {
                        error!(
                            reason = %fault.log_name(),
                            "a delayed channel fell back"
                        );
                        continue;
                    }
                    DelayEvent::Stopped => {
                        self.ended.push(lane.destination);
                        continue;
                    }
                    _ => continue,
                };
                let cursor = pinned
                    .take()
                    .or_else(|| self.store.open_cursor(StreamDelay::MAX).ok());
                let Some(cursor) = cursor else {
                    warn!("no reader is free to save the skipped content");
                    continue;
                };
                // The channels play the same content: one clip, of the
                // longest span.
                if asked.as_ref().is_none_or(|clip| from < clip.from()) {
                    asked = Some(ClipSpan::new(cursor, from, end, self.audio));
                }
            }
        }
        if let Some(clip) = asked {
            info!("content the viewers do not see is to be saved");
            self.clips.push(clip);
        }
        self.next_due_ns = next_due_ns;
        self.readout(now)
    }

    /// When the next packet is due, on the media clock, in nanoseconds,
    /// while every lane plays at its delay. `None` when one does anything
    /// else: it fills, catches up, waits or connects again, and is looked at
    /// as often as before.
    #[must_use]
    pub fn next_due_ns(&self) -> Option<i64> {
        self.next_due_ns
    }

    /// The spans to save since the last call.
    pub fn take_clips(&mut self) -> Vec<ClipSpan> {
        std::mem::take(&mut self.clips)
    }

    /// The destinations whose output ended since the last call, on the
    /// user's stop or once their delayed content played out.
    pub fn take_ended(&mut self) -> Vec<DestinationId> {
        std::mem::take(&mut self.ended)
    }

    /// Whether every lane's output ended; `false` with no lane.
    #[must_use]
    pub fn all_ended(&self) -> bool {
        !self.lanes.is_empty()
            && self
                .lanes
                .iter()
                .all(|lane| !lane.controller.is_live() && lane.controller.lane().is_ended())
    }

    /// What each lane plays at `now`, into `out` (cleared first), each
    /// with its own delay. Competitive Protection is not the pumps' to
    /// tell: `below_minimum` is left `None`.
    pub fn destinations(&self, now: Timestamp, out: &mut Vec<DestinationDelayReadout>) {
        out.clear();
        let now_ns = now.as_nanos().unwrap_or(0);
        out.extend(self.lanes.iter().map(|lane| {
            let status = lane.controller.status(now_ns);
            let broken = lane.controller.lane().is_broken();
            DestinationDelayReadout {
                destination: lane.destination,
                target: status.target,
                current: if broken { Duration::ZERO } else { status.built },
                output: if broken {
                    OutputState::Failed
                } else {
                    status.state.output
                },
                below_minimum: None,
            }
        }));
    }

    /// The readout at `now`: the lanes told as one, by the one whose state
    /// matters most, at the longest target. A channel whose output ended
    /// says nothing of those that still play; alone, it is what is told.
    fn readout(&self, now: Timestamp) -> DelayReadout {
        let now_ns = now.as_nanos().unwrap_or(0);
        let mut told: Option<DelayReadout> = None;
        let mut ended: Option<DelayReadout> = None;
        for lane in &self.lanes {
            let status = lane.controller.status(now_ns);
            let broken = lane.controller.lane().is_broken();
            let delayed = !status.target.is_off() || status.state.output != OutputState::Disabled;
            if !delayed && !broken {
                // A lane back to live says nothing for the others.
                continue;
            }
            let mut one = of_status(&status);
            if broken {
                one.state.output = OutputState::Failed;
                one.current = Duration::ZERO;
                one.build_left = None;
            }
            let over = !lane.controller.is_live() && lane.controller.lane().is_ended();
            let with = if over { &mut ended } else { &mut told };
            *with = Some(match *with {
                None => one,
                Some(told) => worse(told, one),
            });
        }
        let mut told = told.or(ended).unwrap_or(DelayReadout::OFF);
        if self.failed {
            told.state.output = OutputState::Failed;
            told.current = Duration::ZERO;
            told.build_left = None;
        }
        told
    }
}

fn of_status(status: &DelayStatus) -> DelayReadout {
    DelayReadout {
        state: status.state,
        target: status.target,
        current: match status.state.output {
            OutputState::Failed => Duration::ZERO,
            _ => status.built,
        },
        build_left: status.build_left,
        catch_up_left: status.catch_up_left,
        countdown: status.countdown,
    }
}

/// `a` and `b` told as one: the state that matters most, the least delay
/// played, the longest time left.
fn worse(a: DelayReadout, b: DelayReadout) -> DelayReadout {
    let mut state = if weight(b.state.output) > weight(a.state.output) {
        b.state
    } else {
        a.state
    };
    if storage_rank(b.state.storage) > storage_rank(state.storage) {
        state.storage = b.state.storage;
    }
    if storage_rank(a.state.storage) > storage_rank(state.storage) {
        state.storage = a.state.storage;
    }
    for protection in [a.state.protection, b.state.protection] {
        if protection_rank(protection) > protection_rank(state.protection) {
            state.protection = protection;
        }
    }
    DelayReadout {
        state,
        target: a.target.max(b.target),
        current: a.current.min(b.current),
        build_left: a.build_left.max(b.build_left),
        catch_up_left: a.catch_up_left.max(b.catch_up_left),
        countdown: a.countdown.max(b.countdown),
    }
}
