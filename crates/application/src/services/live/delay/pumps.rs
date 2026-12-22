//! What the delay scheduler does at each step: make one [`CursorFeed`]
//! per delayed lane once the store holds a keyframe of the stream, pump
//! every feed at the media clock's `now`, and say what the quick control
//! shows (TASK.md 17.4c and 17.5, ADR-0231).
//!
//! Every lane is put behind the leak guard ([`ProtectedLane`]) when the
//! pumps are made, before any feed exists; a fault that leaves a lane's
//! delayed data unusable takes the fail-closed order of spec § 8.2
//! (TASK.md 17.6a, 17.6b; ADR-0282).
//!
//! Sans I/O: no thread. The scheduler thread of [`super::InstantDelay`]
//! calls [`DelayPumps::step`]; tests call it with a simulated clock. The
//! guards read the media clock they are given, never the step's `now`.

#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::time::Duration;

use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::delay::state::{
    DelayState, OutputState, ProtectionState, StorageHealth,
};
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::{MediaClock, Timestamp};
use tracing::warn;

use super::protected::ProtectedLane;

use crate::ports::encoding::AudioCodec;
use crate::ports::instant_delay::{DelayReadout, DestinationDelayReadout};
use crate::ports::muxing::TrackConfig;
use crate::services::delay_protection::fallback::Fault;
use crate::services::delay_timeline::feed::{CursorFeed, FedLane, FeedError, FeedState};
use crate::services::delay_timeline::{TimelineLayout, TrackTiming};
use crate::services::packet_store::{Cursor, Epoch, PacketStore};

/// How long content may be due and not stored before its lane is
/// suspended: the store stopped receiving (the pipeline ended, the
/// writer died or the disk refuses writes). As
/// [`ControllerSettings::stall`] by default.
///
/// [`ControllerSettings::stall`]: crate::services::delay_controller::ControllerSettings::stall
pub const STALL: Duration = Duration::from_secs(2);

/// The timing of `configs`, the tracks the store keeps for `epoch`: the
/// video first, counted in `video_hz` (the time base of its stored
/// packets, as a stored keyframe carries it), then the stream's audio
/// tracks, counted in their timescale. `None` when a track is not one a
/// delayed lane can time (no video first, audio other than AAC).
#[must_use]
pub fn timeline_layout(
    epoch: Epoch,
    video_hz: u32,
    configs: &[TrackConfig],
) -> Option<TimelineLayout> {
    let (TrackConfig::Video(video), audio) = configs.split_first()? else {
        return None;
    };
    let video = TrackTiming::video(video_hz, video.frame_rate).ok()?;
    let audio = audio
        .iter()
        .map(|track| match track {
            TrackConfig::Audio(audio) if audio.codec == AudioCodec::Aac => {
                TrackTiming::aac(audio.timescale, audio.sample_rate).ok()
            }
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    Some(TimelineLayout {
        epoch: epoch.get(),
        video,
        audio,
    })
}

/// One destination's lane and the delay it plays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedLane<L> {
    /// The destination.
    pub destination: DestinationId,
    /// The delay it plays; above 0, as a lane at 0 is not fed by a cursor.
    pub delay: StreamDelay,
    /// Its lane.
    pub lane: L,
}

/// A lane whose feed waits for the stream's first keyframe to be its
/// delay old.
struct Waiting<L> {
    destination: DestinationId,
    delay: StreamDelay,
    lane: ProtectedLane<L>,
}

/// The delayed lanes of one stream and their feeds; see the module
/// documentation.
pub struct DelayPumps<L> {
    store: PacketStore,
    /// The longest delay of the lanes: the readout's target.
    longest: StreamDelay,
    /// The store's newest position when the delay started: the feeds read
    /// the epoch of the first keyframe from there on.
    from: u64,
    waiting: Vec<Waiting<L>>,
    /// Keeps the longest delay of content in the store until the feeds'
    /// cursors do.
    keep: Option<Cursor>,
    feeds: Vec<CursorFeed<ProtectedLane<L>>>,
    /// The destination of each feed, in the same order.
    fed: Vec<DestinationId>,
    /// Capture time of the stream's first stored keyframe, in ns.
    first_ns: Option<i64>,
    /// No feed can be made or one cannot go on: nothing is sent.
    failed: bool,
    /// The last pump of a feed met a failed store.
    store_failed: bool,
}

impl<L> std::fmt::Debug for DelayPumps<L> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DelayPumps")
            .field("longest", &self.longest)
            .field("waiting", &self.waiting.len())
            .field("feeds", &self.feeds.len())
            .field("failed", &self.failed)
            .finish_non_exhaustive()
    }
}

/// `from` to `to` on the media clock, as a duration; 0 when `to` is not
/// later.
fn elapsed(from: i64, to: i64) -> Duration {
    Duration::from_nanos(u64::try_from(to.saturating_sub(from)).unwrap_or(0))
}

impl<L: FedLane> DelayPumps<L> {
    /// The pumps of `lanes`, each delayed by its own delay from `store`,
    /// reading only what the store takes from now on. Each lane is put
    /// behind a leak guard of its delay reading `clock`, the media clock
    /// the capture stamps frames on. A lane at 0 is protected by nothing:
    /// nothing is sent at all then.
    #[must_use]
    pub fn new(
        store: PacketStore,
        lanes: Vec<PlannedLane<L>>,
        clock: &Arc<dyn MediaClock>,
    ) -> Self {
        let longest = lanes
            .iter()
            .map(|planned| planned.delay)
            .max()
            .unwrap_or(StreamDelay::OFF);
        let from = store.stats().newest;
        let keep = store
            .open_cursor(longest)
            .inspect_err(|error| warn!(%error, "the delay store keeps no content yet"))
            .ok();
        let waiting: Option<Vec<_>> = lanes
            .into_iter()
            .map(|planned| {
                let lane = ProtectedLane::new(planned.lane, planned.delay, Arc::clone(clock));
                lane.ok().map(|lane| Waiting {
                    destination: planned.destination,
                    delay: planned.delay,
                    lane,
                })
            })
            .collect();
        let failed = waiting.is_none();
        if failed {
            warn!("a delay of 0 protects nothing: nothing is sent");
        }
        Self {
            store,
            longest,
            from,
            waiting: waiting.unwrap_or_default(),
            keep,
            feeds: Vec::new(),
            fed: Vec::new(),
            first_ns: None,
            failed,
            store_failed: false,
        }
    }

    /// The feeds made so far, each pushing to its lane behind the guard.
    #[must_use]
    pub fn feeds(&self) -> &[CursorFeed<ProtectedLane<L>>] {
        &self.feeds
    }

    /// Make the feed of each waiting lane once the stream's first stored
    /// keyframe is that lane's delay old at `now_ns`. Each feed's first
    /// splice is at the latest keyframe its delay old, so never at
    /// content stored before the delay started.
    fn make_feeds(&mut self, now_ns: i64) {
        if self.waiting.is_empty() || self.failed {
            return;
        }
        let Some(key) = self.store.keyframe_from(self.from, None) else {
            return;
        };
        let Ok(first_ns) = key.capture.as_nanos() else {
            return;
        };
        self.first_ns = Some(first_ns);
        let built = elapsed(first_ns, now_ns);
        if self
            .waiting
            .iter()
            .all(|waiting| built < waiting.delay.duration())
        {
            return;
        }
        let layout = self
            .store
            .epoch_tracks(key.epoch)
            .and_then(|configs| timeline_layout(key.epoch, key.pts.time_base_hz, &configs));
        let Some(layout) = layout else {
            warn!("the stream's tracks cannot be delayed: nothing is sent");
            self.waiting.clear();
            self.failed = true;
            return;
        };
        let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.waiting)
            .into_iter()
            .partition(|waiting| built >= waiting.delay.duration());
        self.waiting = later;
        for waiting in due {
            match CursorFeed::new(
                &self.store,
                key.epoch,
                layout.clone(),
                waiting.delay,
                waiting.lane,
            ) {
                Ok(feed) => {
                    self.feeds.push(feed);
                    self.fed.push(waiting.destination);
                }
                Err(error) => {
                    warn!(%error, "a delayed channel could not be fed: nothing is sent to it");
                    self.failed = true;
                }
            }
        }
        if self.waiting.is_empty() {
            self.keep = None;
        }
    }

    /// Do what is due at `now` on the media clock, and say what the quick
    /// control shows.
    pub fn step(&mut self, now: Timestamp) -> DelayReadout {
        if let Ok(now_ns) = now.as_nanos() {
            self.make_feeds(now_ns);
        }
        self.store_failed = false;
        for feed in &mut self.feeds {
            if feed.lane().suspended().is_some() {
                continue;
            }
            match feed.pump(now) {
                Ok(pumped) => {
                    if matches!(pumped.state, FeedState::EpochEnded { .. }) {
                        // The connection's sequence headers no longer
                        // describe what the store holds.
                        feed.lane().fault(Fault::ProfileChanged);
                    } else if feed.overdue(now) >= STALL {
                        warn!("the delay store stopped receiving: a delayed channel ran dry");
                        feed.lane().fault(Fault::WorkerCrashed);
                    }
                }
                Err(FeedError::Store(error)) => {
                    warn!(%error, "the delay store could not be read");
                    self.store_failed = true;
                    feed.lane().fault(Fault::of_store_error(&error));
                }
                // The feed seeks a stored keyframe again: the delayed data
                // stays valid.
                Err(error) => warn!(%error, "a delayed channel skipped what it could not send"),
            }
        }
        self.readout(now)
    }

    /// The faults that suspended lanes, one per suspended lane, waiting
    /// lanes included.
    pub fn suspended(&self) -> impl Iterator<Item = Fault> + '_ {
        self.waiting
            .iter()
            .map(|waiting| &waiting.lane)
            .chain(self.feeds.iter().map(CursorFeed::lane))
            .filter_map(ProtectedLane::suspended)
    }

    /// What each lane plays at `now`, into `out` (cleared first): the
    /// waiting lanes, then the fed ones, each with its own delay. A
    /// suspended lane reads as failed. Competitive Protection is not the
    /// pumps' to tell: `below_minimum` is left `None`.
    pub fn destinations(&self, now: Timestamp, out: &mut Vec<DestinationDelayReadout>) {
        out.clear();
        let built = match (self.first_ns, now.as_nanos()) {
            (Some(first), Ok(now)) => elapsed(first, now),
            _ => Duration::ZERO,
        };
        let failed = self.failed;
        out.extend(self.waiting.iter().map(|waiting| DestinationDelayReadout {
            destination: waiting.destination,
            target: waiting.delay,
            current: built.min(waiting.delay.duration()),
            output: if failed || waiting.lane.suspended().is_some() {
                OutputState::Failed
            } else {
                OutputState::Priming
            },
            below_minimum: None,
        }));
        out.extend(
            self.feeds
                .iter()
                .zip(&self.fed)
                .map(|(feed, &destination)| {
                    let suspended = feed.lane().suspended();
                    let (output, current) = match feed.state() {
                        _ if failed || suspended.is_some() => (OutputState::Failed, Duration::ZERO),
                        FeedState::EpochEnded { .. } => (OutputState::Failed, Duration::ZERO),
                        FeedState::Feeding => (
                            OutputState::Delayed,
                            feed.effective_delay().unwrap_or_default(),
                        ),
                        FeedState::NoKeyframe | FeedState::OtherEpochOnly => {
                            (OutputState::Reconnecting, Duration::ZERO)
                        }
                    };
                    DestinationDelayReadout {
                        destination,
                        target: feed.delay(),
                        current,
                        output,
                        below_minimum: None,
                    }
                }),
        );
    }

    fn storage(&self) -> StorageHealth {
        if self.store_failed {
            return StorageHealth::Failed;
        }
        let degraded = self.feeds.iter().any(|feed| {
            let stats = feed.stats();
            stats.gaps > 0
                || stats.overruns > 0
                || stats.corrupt > 0
                || feed.lane().suspended() == Some(Fault::WorkerCrashed)
        });
        if degraded {
            StorageHealth::Degraded
        } else {
            StorageHealth::Healthy
        }
    }

    /// The readout at `now`: the stream as a whole, at its longest delay.
    fn readout(&self, now: Timestamp) -> DelayReadout {
        let storage = self.storage();
        let state = |output, protection| DelayState {
            output,
            protection,
            storage,
        };
        // Nothing reaches a lane before its feed spliced at a keyframe
        // captured at least its delay ago: a failed feed sends nothing.
        let ended = self
            .feeds
            .iter()
            .any(|feed| matches!(feed.state(), FeedState::EpochEnded { .. }));
        if self.failed || ended || self.suspended().next().is_some() {
            return DelayReadout {
                state: state(OutputState::Failed, ProtectionState::Active),
                target: self.longest,
                current: Duration::ZERO,
                build_left: None,
            };
        }
        let delayed: Option<Vec<Duration>> = (!self.feeds.is_empty() && self.waiting.is_empty())
            .then(|| {
                self.feeds
                    .iter()
                    .map(|feed| {
                        (feed.state() == FeedState::Feeding)
                            .then(|| feed.effective_delay())
                            .flatten()
                    })
                    .collect()
            })
            .flatten();
        if let Some(effective) = delayed {
            return DelayReadout {
                state: state(OutputState::Delayed, ProtectionState::Active),
                target: self.longest,
                current: effective.into_iter().min().unwrap_or_default(),
                build_left: None,
            };
        }
        let target = self.longest.duration();
        let built = match (self.first_ns, now.as_nanos()) {
            (Some(first), Ok(now)) => elapsed(first, now).min(target),
            _ => Duration::ZERO,
        };
        DelayReadout {
            state: state(OutputState::Priming, ProtectionState::Requested),
            target: self.longest,
            current: built,
            build_left: Some(target.saturating_sub(built)),
        }
    }
}
