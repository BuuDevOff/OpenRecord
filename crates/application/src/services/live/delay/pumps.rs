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

use openrecord_domain::stream::delay::state::{
    DelayState, OutputState, ProtectionState, StorageHealth,
};
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::{MediaClock, Timestamp};
use tracing::warn;

use super::protected::ProtectedLane;

use crate::ports::encoding::AudioCodec;
use crate::ports::instant_delay::DelayReadout;
use crate::ports::muxing::TrackConfig;
use crate::services::delay_protection::fallback::Fault;
use crate::services::delay_timeline::feed::{CursorFeed, FedLane, FeedError, FeedState};
use crate::services::delay_timeline::{TimelineLayout, TrackTiming};
use crate::services::packet_store::{Cursor, Epoch, PacketStore};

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

/// The delayed lanes of one stream and their feeds; see the module
/// documentation.
pub struct DelayPumps<L> {
    store: PacketStore,
    delay: StreamDelay,
    /// The store's newest position when the delay started: the feeds read
    /// the epoch of the first keyframe from there on.
    from: u64,
    /// Lanes whose feed waits for the stream's first keyframe to be the
    /// delay old.
    waiting: Vec<ProtectedLane<L>>,
    /// Keeps the delay of content in the store until the feeds' cursors
    /// do.
    keep: Option<Cursor>,
    feeds: Vec<CursorFeed<ProtectedLane<L>>>,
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
            .field("delay", &self.delay)
            .field("waiting", &self.waiting.len())
            .field("feeds", &self.feeds.len())
            .field("failed", &self.failed)
            .finish_non_exhaustive()
    }
}

impl<L: FedLane> DelayPumps<L> {
    /// The pumps of `lanes`, delayed by `delay` from `store`, reading only
    /// what the store takes from now on. Each lane is put behind a leak
    /// guard reading `clock`, the media clock the capture stamps frames
    /// on. A delay of 0 protects nothing: nothing is sent then.
    #[must_use]
    pub fn new(
        store: PacketStore,
        delay: StreamDelay,
        lanes: Vec<L>,
        clock: &Arc<dyn MediaClock>,
    ) -> Self {
        let from = store.stats().newest;
        let keep = store
            .open_cursor(delay)
            .inspect_err(|error| warn!(%error, "the delay store keeps no content yet"))
            .ok();
        let waiting: Option<Vec<_>> = lanes
            .into_iter()
            .map(|lane| ProtectedLane::new(lane, delay, Arc::clone(clock)).ok())
            .collect();
        let failed = waiting.is_none();
        if failed {
            warn!("a delay of 0 protects nothing: nothing is sent");
        }
        Self {
            store,
            delay,
            from,
            waiting: waiting.unwrap_or_default(),
            keep,
            feeds: Vec::new(),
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

    /// Make the feeds of the waiting lanes once the stream's first stored
    /// keyframe is the delay old at `now_ns`. Each feed's first splice is
    /// at the latest keyframe the delay old, so never at content stored
    /// before the delay started.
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
        let delay_ns = i64::from(self.delay.seconds()) * 1_000_000_000;
        if now_ns.saturating_sub(first_ns) < delay_ns {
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
        for lane in self.waiting.drain(..) {
            match CursorFeed::new(&self.store, key.epoch, layout.clone(), self.delay, lane) {
                Ok(feed) => self.feeds.push(feed),
                Err(error) => {
                    warn!(%error, "a delayed channel could not be fed: nothing is sent to it");
                    self.failed = true;
                }
            }
        }
        self.keep = None;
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
            .chain(self.feeds.iter().map(CursorFeed::lane))
            .filter_map(ProtectedLane::suspended)
    }

    fn storage(&self) -> StorageHealth {
        if self.store_failed {
            return StorageHealth::Failed;
        }
        let degraded = self.feeds.iter().any(|feed| {
            let stats = feed.stats();
            stats.gaps > 0 || stats.overruns > 0 || stats.corrupt > 0
        });
        if degraded {
            StorageHealth::Degraded
        } else {
            StorageHealth::Healthy
        }
    }

    /// The readout at `now`.
    fn readout(&self, now: Timestamp) -> DelayReadout {
        let storage = self.storage();
        let state = |output, protection| DelayState {
            output,
            protection,
            storage,
        };
        // Nothing reaches a lane before its feed spliced at a keyframe
        // captured at least the delay ago: a failed feed sends nothing.
        let ended = self
            .feeds
            .iter()
            .any(|feed| matches!(feed.state(), FeedState::EpochEnded { .. }));
        if self.failed || ended || self.suspended().next().is_some() {
            return DelayReadout {
                state: state(OutputState::Failed, ProtectionState::Active),
                target: self.delay,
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
                target: self.delay,
                current: effective.into_iter().min().unwrap_or_default(),
                build_left: None,
            };
        }
        let target = self.delay.duration();
        let built = match (self.first_ns, now.as_nanos()) {
            (Some(first), Ok(now)) => {
                Duration::from_nanos(u64::try_from(now.saturating_sub(first)).unwrap_or(0))
                    .min(target)
            }
            _ => Duration::ZERO,
        };
        DelayReadout {
            state: state(OutputState::Priming, ProtectionState::Requested),
            target: self.delay,
            current: built,
            build_left: Some(target.saturating_sub(built)),
        }
    }
}
