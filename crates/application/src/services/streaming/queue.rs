//! The queue of one destination and its congestion policy (ADR-0023).
//!
//! The queue is bounded by media duration and bytes, not by a packet
//! count: a channel with a fixed capacity cannot keep audio while it
//! drops video. Producers push without waiting; the destination's worker
//! pops. Every decision is made here, under the destination's lock, so
//! this structure is pure and tested on its own.
//!
//! The thresholds follow OBS' `rtmp-stream.c` (read for behaviour only,
//! no code copied): measured on the decoding-time span of the queued
//! video, 700 ms drops disposable frames and 900 ms (at least 200 ms
//! more) drops every queued inter frame and skips new ones until the next
//! keyframe. Audio is never dropped on its own.

use std::collections::VecDeque;
use std::time::Duration;

use crate::ports::streaming::{OutputCounters, StreamPacket, Track};
use crate::services::delay_timeline::TrackEnd;

/// When a destination's queue starts dropping.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CongestionPolicy {
    /// Above this span of queued video, disposable frames are dropped
    /// from the queue, and new ones until the next keyframe.
    pub drop_disposable_after: Duration,
    /// Above this span of queued video, every queued inter frame is
    /// dropped, and new ones until the next keyframe. Raised to at least
    /// `drop_disposable_after` + 200 ms.
    pub drop_gop_after: Duration,
    /// Above this many queued bytes the queue is cleared and the
    /// destination resumes at the next keyframe. Reached only when audio
    /// and keyframes alone pile up, because the network accepts nothing.
    pub max_queue_bytes: u64,
}

impl CongestionPolicy {
    /// Least distance between the two thresholds.
    pub const MIN_GOP_MARGIN: Duration = Duration::from_millis(200);

    /// 700 ms, 900 ms and 32 MiB.
    pub const DEFAULT: Self = Self {
        drop_disposable_after: Duration::from_millis(700),
        drop_gop_after: Duration::from_millis(900),
        max_queue_bytes: 32 * 1024 * 1024,
    };

    /// The policy with `drop_gop_after` raised to at least
    /// `drop_disposable_after` + [`Self::MIN_GOP_MARGIN`].
    #[must_use]
    pub fn normalized(self) -> Self {
        let floor = self
            .drop_disposable_after
            .saturating_add(Self::MIN_GOP_MARGIN);
        Self {
            drop_gop_after: self.drop_gop_after.max(floor),
            ..self
        }
    }
}

impl Default for CongestionPolicy {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// What happened to one pushed packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pushed {
    /// Queued for the worker.
    Queued,
    /// Not queued: the destination is not live, waits for a keyframe, or
    /// is congested. Counted.
    Dropped,
    /// Queued, then the queue held too many bytes and was cleared; the
    /// destination waits for the next keyframe. Counted.
    Resynced,
    /// Invalid: an audio track the layout does not have, a timestamp
    /// without a valid time base, or time going backwards. Counted.
    Rejected,
    /// An audio track the transport does not carry. Not counted.
    Ignored,
}

/// What the queue lets through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Gate {
    /// The destination is not live: every packet is discarded.
    Offline,
    /// Live, waiting for the first keyframe of the connection.
    AwaitingStart,
    /// Live, waiting for a keyframe after the queue was cleared.
    AwaitingResync,
    /// Live and accepting.
    Open,
}

/// How hard the policy is dropping video.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum DropLevel {
    None,
    Disposable,
    Gop,
}

/// Counters the queue owns; the worker owns the others.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct QueueCounters {
    pub dropped_disposable: u64,
    pub dropped_gop: u64,
    pub dropped_audio: u64,
    pub discarded_offline: u64,
    pub rejected: u64,
    pub congestion_events: u64,
    pub queued_ms: u64,
    pub queued_bytes: u64,
}

impl QueueCounters {
    /// Copy these counters into `counters`.
    pub(crate) fn apply(&self, counters: &mut OutputCounters) {
        counters.dropped_disposable = self.dropped_disposable;
        counters.dropped_gop = self.dropped_gop;
        counters.dropped_audio = self.dropped_audio;
        counters.discarded_offline = self.discarded_offline;
        counters.rejected = self.rejected;
        counters.congestion_events = self.congestion_events;
        counters.queued_ms = self.queued_ms;
        counters.queued_bytes = self.queued_bytes;
    }
}

#[derive(Debug)]
struct Entry {
    packet: StreamPacket,
    /// Track slot: 0 for video, `1 + index` for audio.
    slot: usize,
    dts_ns: i64,
    size: u64,
}

/// The queue of one destination. Not thread-safe by itself: the session
/// keeps it under a mutex.
#[derive(Debug)]
pub(crate) struct PacketQueue {
    policy: CongestionPolicy,
    /// Audio tracks of the stream layout.
    layout_audio: usize,
    /// Audio tracks the transport carries: the first ones.
    carried_audio: usize,
    entries: VecDeque<Entry>,
    bytes: u64,
    /// Decoding times of the queued packets, per carried track slot.
    queued_dts: Vec<VecDeque<i64>>,
    /// Last decoding time pushed, per layout track slot.
    last_dts: Vec<Option<i64>>,
    /// Last times pushed, per layout track slot, in their own time bases.
    given: Vec<Option<TrackEnd>>,
    gate: Gate,
    level: DropLevel,
    closed: bool,
    counters: QueueCounters,
}

fn slot_of(track: Track) -> usize {
    match track {
        Track::Video => 0,
        Track::Audio(index) => 1 + usize::from(index),
    }
}

impl PacketQueue {
    /// An offline queue for a layout with `layout_audio` audio tracks, of
    /// which the transport carries the first `carried_audio`.
    pub(crate) fn new(policy: CongestionPolicy, layout_audio: usize, carried_audio: usize) -> Self {
        let carried_audio = carried_audio.min(layout_audio);
        Self {
            policy: policy.normalized(),
            layout_audio,
            carried_audio,
            entries: VecDeque::new(),
            bytes: 0,
            queued_dts: vec![VecDeque::new(); 1 + carried_audio],
            last_dts: vec![None; 1 + layout_audio],
            given: vec![None; 1 + layout_audio],
            gate: Gate::Offline,
            level: DropLevel::None,
            closed: false,
            counters: QueueCounters::default(),
        }
    }

    /// Audio tracks of the lane's layout.
    pub(crate) fn layout_audio(&self) -> usize {
        self.layout_audio
    }

    /// The last times pushed on layout track slot `slot` (0 for the video,
    /// 1 + the index for audio).
    pub(crate) fn given(&self, slot: usize) -> Option<TrackEnd> {
        self.given.get(slot).copied().flatten()
    }

    /// Offer one packet. Never waits.
    pub(crate) fn push(&mut self, packet: StreamPacket) -> Pushed {
        let slot = slot_of(packet.track);
        if slot > self.layout_audio {
            return self.reject();
        }
        let Ok(dts_ns) = packet.packet.dts.as_nanos() else {
            return self.reject();
        };
        if self.last_dts[slot].is_some_and(|last| dts_ns < last) {
            return self.reject();
        }
        self.last_dts[slot] = Some(dts_ns);
        let (pts, dts) = (packet.packet.pts, packet.packet.dts);
        self.given[slot] = Some(TrackEnd {
            pts: self.given[slot].map_or(pts, |given| {
                if given.pts.time_base_hz == pts.time_base_hz && given.pts.ticks > pts.ticks {
                    given.pts
                } else {
                    pts
                }
            }),
            dts,
        });
        if slot > self.carried_audio {
            return Pushed::Ignored;
        }
        if self.closed || self.gate == Gate::Offline {
            self.counters.discarded_offline += 1;
            return Pushed::Dropped;
        }
        let keyframe = packet.is_video_keyframe();
        match self.gate {
            Gate::AwaitingStart if !keyframe => {
                self.counters.discarded_offline += 1;
                return Pushed::Dropped;
            }
            Gate::AwaitingResync if !keyframe => {
                if slot == 0 {
                    self.counters.dropped_gop += 1;
                } else {
                    self.counters.dropped_audio += 1;
                }
                return Pushed::Dropped;
            }
            Gate::AwaitingStart | Gate::AwaitingResync => self.gate = Gate::Open,
            Gate::Open | Gate::Offline => {}
        }
        if slot == 0 && !self.admit_video(&packet, keyframe) {
            return Pushed::Dropped;
        }
        let size = packet.packet.data.len() as u64;
        self.bytes += size;
        self.queued_dts[slot].push_back(dts_ns);
        self.entries.push_back(Entry {
            packet,
            slot,
            dts_ns,
            size,
        });
        if self.bytes > self.policy.max_queue_bytes {
            self.resync();
            return Pushed::Resynced;
        }
        Pushed::Queued
    }

    fn reject(&mut self) -> Pushed {
        self.counters.rejected += 1;
        Pushed::Rejected
    }

    /// Apply the drop levels before a video packet joins the queue;
    /// `false` drops the packet.
    fn admit_video(&mut self, packet: &StreamPacket, keyframe: bool) -> bool {
        let span = self.video_span();
        if span > self.policy.drop_disposable_after {
            self.raise(DropLevel::Disposable);
            self.drop_queued_video(|entry| entry.packet.disposable);
        }
        if span > self.policy.drop_gop_after {
            self.raise(DropLevel::Gop);
            self.drop_queued_video(|entry| !entry.packet.packet.is_keyframe);
        }
        match self.level {
            DropLevel::Gop if !keyframe => {
                self.counters.dropped_gop += 1;
                false
            }
            DropLevel::Disposable if packet.disposable && !keyframe => {
                self.counters.dropped_disposable += 1;
                false
            }
            _ => {
                // A keyframe ends a drop: decoders can start again there.
                if keyframe {
                    self.level = DropLevel::None;
                }
                true
            }
        }
    }

    fn raise(&mut self, level: DropLevel) {
        if self.level == DropLevel::None {
            self.counters.congestion_events += 1;
        }
        self.level = self.level.max(level);
    }

    /// Remove the queued video entries `drop` selects and count them.
    fn drop_queued_video(&mut self, drop: impl Fn(&Entry) -> bool) {
        let level = self.level;
        let before = self.entries.len();
        let mut freed = 0;
        self.entries.retain(|entry| {
            let gone = entry.slot == 0 && drop(entry);
            if gone {
                freed += entry.size;
            }
            !gone
        });
        let dropped = (before - self.entries.len()) as u64;
        if dropped == 0 {
            return;
        }
        self.bytes -= freed;
        match level {
            DropLevel::Gop => self.counters.dropped_gop += dropped,
            DropLevel::Disposable | DropLevel::None => {
                self.counters.dropped_disposable += dropped;
            }
        }
        self.queued_dts[0] = self
            .entries
            .iter()
            .filter(|entry| entry.slot == 0)
            .map(|entry| entry.dts_ns)
            .collect();
    }

    /// Clear the queue because it holds too many bytes; resume at the
    /// next keyframe.
    fn resync(&mut self) {
        for entry in self.entries.drain(..) {
            if entry.slot == 0 {
                self.counters.dropped_gop += 1;
            } else {
                self.counters.dropped_audio += 1;
            }
        }
        self.clear_tracking();
        self.gate = Gate::AwaitingResync;
        self.level = DropLevel::None;
        self.counters.congestion_events += 1;
    }

    fn clear_tracking(&mut self) {
        self.bytes = 0;
        for times in &mut self.queued_dts {
            times.clear();
        }
    }

    /// Decoding-time span of the queued video.
    fn video_span(&self) -> Duration {
        let times = &self.queued_dts[0];
        match (times.front(), times.back()) {
            (Some(first), Some(last)) => nanos_between(*first, *last),
            _ => Duration::ZERO,
        }
    }

    /// Decoding-time span of everything queued.
    fn queued_span(&self) -> Duration {
        let first = self.queued_dts.iter().filter_map(VecDeque::front).min();
        let last = self.queued_dts.iter().filter_map(VecDeque::back).max();
        match (first, last) {
            (Some(first), Some(last)) => nanos_between(*first, *last),
            _ => Duration::ZERO,
        }
    }

    /// The oldest queued packet.
    pub(crate) fn pop(&mut self) -> Option<StreamPacket> {
        let entry = self.entries.pop_front()?;
        self.bytes -= entry.size;
        self.queued_dts[entry.slot].pop_front();
        Some(entry.packet)
    }

    /// The destination is live: accept packets from the next video
    /// keyframe on.
    pub(crate) fn go_live(&mut self) {
        self.discard_queued();
        self.gate = Gate::AwaitingStart;
        self.level = DropLevel::None;
    }

    /// The destination is not live: discard what is queued and every
    /// packet until [`Self::go_live`].
    pub(crate) fn go_offline(&mut self) {
        self.discard_queued();
        self.gate = Gate::Offline;
        self.level = DropLevel::None;
    }

    fn discard_queued(&mut self) {
        self.counters.discarded_offline += self.entries.len() as u64;
        self.entries.clear();
        self.clear_tracking();
    }

    /// Carry the first `carried` audio tracks from now on, discarding what
    /// is queued: the destination connects again, maybe over another
    /// protocol.
    pub(crate) fn carry_audio(&mut self, carried: usize) {
        self.go_offline();
        self.carried_audio = carried.min(self.layout_audio);
        self.queued_dts = vec![VecDeque::new(); 1 + self.carried_audio];
    }

    /// Accept nothing more; the worker drains what is queued.
    pub(crate) fn close(&mut self) {
        self.closed = true;
    }

    /// Whether [`Self::close`] was called.
    pub(crate) fn is_closed(&self) -> bool {
        self.closed
    }

    /// Accept packets again after [`Self::close`], offline until the next
    /// [`Self::go_live`]: the destination was stopped alone and its worker
    /// ended, the stream goes on.
    pub(crate) fn reopen(&mut self) {
        self.closed = false;
        self.go_offline();
    }

    /// Whether the destination is live (including while it waits for a
    /// keyframe).
    pub(crate) fn is_live(&self) -> bool {
        self.gate != Gate::Offline
    }

    /// Whether the policy is dropping video right now.
    pub(crate) fn congested(&self) -> bool {
        self.level != DropLevel::None || self.gate == Gate::AwaitingResync
    }

    /// The queue's counters, with its current size.
    pub(crate) fn counters(&self) -> QueueCounters {
        let span = self.queued_span();
        QueueCounters {
            queued_ms: u64::try_from(span.as_millis()).unwrap_or(u64::MAX),
            queued_bytes: self.bytes,
            ..self.counters
        }
    }

    /// Number of queued packets.
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }
}

/// `last - first` as a duration, zero when `last` is earlier.
fn nanos_between(first: i64, last: i64) -> Duration {
    u64::try_from(i128::from(last) - i128::from(first)).map_or(Duration::ZERO, Duration::from_nanos)
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;
    use openrecord_media_core::Timestamp;

    use super::*;
    use crate::ports::encoding::{EncodedPacket, PacketFraming, VideoCodec};

    fn packet(ms: i64, size: usize) -> EncodedPacket {
        EncodedPacket {
            video_codec: None,
            framing: PacketFraming::Raw,
            data: Bytes::from(vec![0; size]),
            pts: Timestamp::new(ms, 1_000),
            dts: Timestamp::new(ms, 1_000),
            is_keyframe: false,
        }
    }

    fn key(ms: i64) -> StreamPacket {
        let mut packet = packet(ms, 1_000);
        packet.video_codec = Some(VideoCodec::H264);
        packet.is_keyframe = true;
        StreamPacket::video(packet)
    }

    fn inter(ms: i64) -> StreamPacket {
        let mut packet = packet(ms, 100);
        packet.video_codec = Some(VideoCodec::H264);
        StreamPacket::video(packet)
    }

    fn disposable(ms: i64) -> StreamPacket {
        StreamPacket {
            disposable: true,
            ..inter(ms)
        }
    }

    fn sound(track: u8, ms: i64) -> StreamPacket {
        StreamPacket::audio(track, packet(ms, 10))
    }

    /// A live queue for one audio track, started with a keyframe at 0.
    fn live() -> PacketQueue {
        let mut queue = PacketQueue::new(CongestionPolicy::DEFAULT, 1, 1);
        queue.go_live();
        assert_eq!(queue.push(key(0)), Pushed::Queued);
        queue
    }

    fn popped(queue: &mut PacketQueue) -> Vec<(Track, i64, bool)> {
        std::iter::from_fn(|| queue.pop())
            .map(|packet| {
                (
                    packet.track,
                    packet.packet.dts.ticks,
                    packet.packet.is_keyframe,
                )
            })
            .collect()
    }

    #[test]
    fn the_gop_threshold_keeps_a_margin_above_the_first_one() {
        let close = CongestionPolicy {
            drop_disposable_after: Duration::from_millis(800),
            drop_gop_after: Duration::from_millis(850),
            max_queue_bytes: 1,
        };
        assert_eq!(
            close.normalized().drop_gop_after,
            Duration::from_millis(1_000)
        );
        assert_eq!(
            CongestionPolicy::DEFAULT.normalized(),
            CongestionPolicy::DEFAULT
        );
        let saturated = CongestionPolicy {
            drop_disposable_after: Duration::MAX,
            ..close
        };
        assert_eq!(saturated.normalized().drop_gop_after, Duration::MAX);
    }

    #[test]
    fn packets_come_out_in_order_with_their_size_and_span() {
        let mut queue = live();
        assert_eq!(queue.push(sound(0, 10)), Pushed::Queued);
        assert_eq!(queue.push(inter(33)), Pushed::Queued);
        assert_eq!(queue.push(sound(0, 31)), Pushed::Queued);
        let counters = queue.counters();
        assert_eq!(counters.queued_bytes, 1_000 + 10 + 100 + 10);
        assert_eq!(counters.queued_ms, 33);
        assert_eq!(
            popped(&mut queue),
            [
                (Track::Video, 0, true),
                (Track::Audio(0), 10, false),
                (Track::Video, 33, false),
                (Track::Audio(0), 31, false),
            ]
        );
        assert_eq!(queue.counters().queued_bytes, 0);
        assert_eq!(queue.counters().queued_ms, 0);
        assert!(!queue.congested());
    }

    #[test]
    fn disposable_frames_are_dropped_above_700_ms() {
        let mut queue = live();
        for ms in (33..=700).step_by(33) {
            let frame = if ms % 66 == 0 {
                disposable(ms)
            } else {
                inter(ms)
            };
            assert_eq!(queue.push(frame), Pushed::Queued, "{ms}");
        }
        // The queued video spans 693 ms: still below the threshold.
        assert!(!queue.congested());
        assert_eq!(queue.push(inter(726)), Pushed::Queued);
        // 726 ms now: the queued disposable frames go, and new ones too.
        assert_eq!(queue.push(disposable(759)), Pushed::Dropped);
        assert!(queue.congested());
        let counters = queue.counters();
        assert_eq!(counters.dropped_disposable, 10 + 1);
        assert_eq!(counters.dropped_gop, 0);
        assert_eq!(counters.congestion_events, 1);
        // Reference frames still pass at this level.
        assert_eq!(queue.push(inter(792)), Pushed::Queued);
        // Below 900 ms nothing else is dropped.
        assert_eq!(queue.counters().dropped_gop, 0);
        // Left: the keyframe, the 11 frames at odd multiples of 33 ms,
        // then 726 and 792; no disposable frame.
        let left: Vec<i64> = popped(&mut queue).iter().map(|(_, ms, _)| *ms).collect();
        assert_eq!(
            left,
            [0, 33, 99, 165, 231, 297, 363, 429, 495, 561, 627, 693, 726, 792]
        );
        // A keyframe ends the drop.
        assert_eq!(queue.push(key(825)), Pushed::Queued);
        assert!(!queue.congested());
        assert_eq!(queue.push(disposable(858)), Pushed::Queued);
    }

    #[test]
    fn the_gop_level_drops_queued_inter_frames_and_skips_to_the_next_keyframe() {
        let mut queue = live();
        let mut audio = 0;
        for ms in (33..=900).step_by(33) {
            assert_eq!(queue.push(inter(ms)), Pushed::Queued, "{ms}");
            assert_eq!(queue.push(sound(0, ms)), Pushed::Queued);
            audio += 1;
        }
        assert_eq!(queue.push(key(924)), Pushed::Queued);
        // 924 ms of queued video: every queued inter frame goes.
        assert_eq!(queue.push(inter(957)), Pushed::Dropped);
        assert_eq!(queue.push(sound(0, 957)), Pushed::Queued);
        audio += 1;
        assert_eq!(queue.push(inter(990)), Pushed::Dropped);
        assert!(queue.congested());
        let counters = queue.counters();
        assert_eq!(counters.dropped_gop, 27 + 2);
        // The disposable level started a first event at 759 ms (726 ms
        // queued) and the keyframe at 924 ms ended it; 957 ms started the
        // second. Nothing was disposable, so nothing went then.
        assert_eq!(counters.congestion_events, 2);
        assert_eq!(counters.dropped_disposable, 0);
        assert_eq!(counters.dropped_audio, 0);

        let left = popped(&mut queue);
        let video: Vec<(i64, bool)> = left
            .iter()
            .filter(|(track, _, _)| *track == Track::Video)
            .map(|(_, ms, key)| (*ms, *key))
            .collect();
        assert_eq!(video, [(0, true), (924, true)]);
        let sounds = left
            .iter()
            .filter(|(track, _, _)| *track == Track::Audio(0))
            .count();
        assert_eq!(sounds, audio, "audio is never dropped by the policy");

        // The next keyframe opens the gate again.
        assert_eq!(queue.push(key(1_023)), Pushed::Queued);
        assert!(!queue.congested());
        assert_eq!(queue.push(inter(1_056)), Pushed::Queued);
    }

    #[test]
    fn audio_is_never_dropped_by_the_drop_levels() {
        let mut queue = live();
        for ms in 1..=5_000 {
            assert_eq!(queue.push(sound(0, ms)), Pushed::Queued);
        }
        assert_eq!(queue.counters().dropped_audio, 0);
        assert_eq!(queue.counters().queued_ms, 5_000);
        assert!(
            !queue.congested(),
            "the span of queued video is what counts"
        );
    }

    #[test]
    fn the_byte_cap_clears_the_queue_and_waits_for_a_keyframe() {
        let policy = CongestionPolicy {
            max_queue_bytes: 2_000,
            ..CongestionPolicy::DEFAULT
        };
        let mut queue = PacketQueue::new(policy, 1, 1);
        queue.go_live();
        assert_eq!(queue.push(key(0)), Pushed::Queued);
        assert_eq!(queue.push(inter(33)), Pushed::Queued);
        for ms in 0..90 {
            assert_eq!(queue.push(sound(0, ms)), Pushed::Queued, "{ms}");
        }
        // 1000 + 100 + 90 * 10 = 2000 bytes, the cap; one more byte tips
        // it.
        assert_eq!(queue.counters().queued_bytes, 2_000);
        assert_eq!(queue.push(sound(0, 90)), Pushed::Resynced);
        assert_eq!(queue.len(), 0);
        assert!(queue.congested());
        let counters = queue.counters();
        assert_eq!(counters.dropped_gop, 2);
        assert_eq!(counters.dropped_audio, 91);
        assert_eq!(counters.congestion_events, 1);
        assert_eq!(counters.queued_bytes, 0);

        // Until the next keyframe, everything is dropped.
        assert_eq!(queue.push(sound(0, 91)), Pushed::Dropped);
        assert_eq!(queue.push(inter(66)), Pushed::Dropped);
        assert_eq!(queue.counters().dropped_audio, 92);
        assert_eq!(queue.counters().dropped_gop, 3);
        // The first packet accepted after the resync is a keyframe.
        assert_eq!(queue.push(key(99)), Pushed::Queued);
        assert!(!queue.congested());
        assert_eq!(queue.push(sound(0, 92)), Pushed::Queued);
        assert_eq!(
            popped(&mut queue),
            [(Track::Video, 99, true), (Track::Audio(0), 92, false)]
        );
    }

    #[test]
    fn an_offline_queue_discards_and_counts_everything() {
        let mut queue = PacketQueue::new(CongestionPolicy::DEFAULT, 1, 1);
        assert!(!queue.is_live());
        assert_eq!(queue.push(key(0)), Pushed::Dropped);
        assert_eq!(queue.push(sound(0, 0)), Pushed::Dropped);
        assert_eq!(queue.counters().discarded_offline, 2);
        assert_eq!(queue.len(), 0);

        queue.go_live();
        assert_eq!(queue.push(key(33)), Pushed::Queued);
        assert_eq!(queue.push(sound(0, 21)), Pushed::Queued);
        // Losing the connection discards what is queued.
        queue.go_offline();
        assert_eq!(queue.counters().discarded_offline, 4);
        assert_eq!(queue.counters().queued_bytes, 0);
        assert_eq!(queue.push(inter(66)), Pushed::Dropped);
        assert_eq!(queue.counters().discarded_offline, 5);

        // A closed queue accepts nothing, even live.
        queue.go_live();
        queue.close();
        assert!(queue.is_closed());
        assert_eq!(queue.push(key(99)), Pushed::Dropped);
        assert_eq!(queue.counters().discarded_offline, 6);
    }

    #[test]
    fn a_reopened_queue_waits_offline_for_its_next_connection() {
        let mut queue = PacketQueue::new(CongestionPolicy::DEFAULT, 1, 1);
        queue.go_live();
        assert_eq!(queue.push(key(0)), Pushed::Queued);
        queue.close();
        queue.reopen();
        assert!(!queue.is_closed());
        assert!(!queue.is_live(), "offline until a worker connects it");
        assert_eq!(
            queue.len(),
            0,
            "what the stopped connection left is dropped"
        );
        assert_eq!(queue.push(key(33)), Pushed::Dropped);
        queue.go_live();
        assert_eq!(queue.push(key(66)), Pushed::Queued);
        assert_eq!(popped(&mut queue), [(Track::Video, 66, true)]);
    }

    #[test]
    fn each_connection_starts_at_a_video_keyframe() {
        let mut queue = PacketQueue::new(CongestionPolicy::DEFAULT, 1, 1);
        queue.go_live();
        assert_eq!(queue.push(sound(0, 0)), Pushed::Dropped);
        assert_eq!(queue.push(inter(0)), Pushed::Dropped);
        assert_eq!(queue.counters().discarded_offline, 2);
        assert_eq!(queue.push(key(33)), Pushed::Queued);
        assert_eq!(queue.push(sound(0, 21)), Pushed::Queued);

        // A reconnection waits for a keyframe again.
        queue.go_offline();
        queue.go_live();
        assert_eq!(queue.push(inter(66)), Pushed::Dropped);
        assert_eq!(queue.push(key(99)), Pushed::Queued);
        assert_eq!(popped(&mut queue), [(Track::Video, 99, true)]);
    }

    #[test]
    fn invalid_packets_are_rejected_and_counted() {
        let mut queue = live();
        // The layout has one audio track.
        assert_eq!(queue.push(sound(1, 0)), Pushed::Rejected);
        // Time going backwards, per track.
        assert_eq!(queue.push(inter(33)), Pushed::Queued);
        assert_eq!(queue.push(inter(20)), Pushed::Rejected);
        assert_eq!(queue.push(sound(0, 50)), Pushed::Queued);
        assert_eq!(queue.push(sound(0, 40)), Pushed::Rejected);
        // Equal times are allowed; other tracks keep their own clock.
        assert_eq!(queue.push(sound(0, 50)), Pushed::Queued);
        assert_eq!(queue.push(inter(33)), Pushed::Queued);
        // A timestamp without a time base.
        let mut broken = inter(40);
        broken.packet.dts = Timestamp::new(40, 0);
        assert_eq!(queue.push(broken), Pushed::Rejected);
        assert_eq!(queue.counters().rejected, 4);
        assert_eq!(queue.len(), 5);
    }

    #[test]
    fn time_is_checked_even_while_offline() {
        let mut queue = PacketQueue::new(CongestionPolicy::DEFAULT, 1, 1);
        assert_eq!(queue.push(inter(100)), Pushed::Dropped);
        queue.go_live();
        assert_eq!(queue.push(key(50)), Pushed::Rejected);
        assert_eq!(queue.counters().rejected, 1);
    }

    #[test]
    fn audio_tracks_past_the_carried_ones_are_not_queued() {
        let mut queue = PacketQueue::new(CongestionPolicy::DEFAULT, 3, 1);
        queue.go_live();
        assert_eq!(queue.push(key(0)), Pushed::Queued);
        assert_eq!(queue.push(sound(0, 0)), Pushed::Queued);
        assert_eq!(queue.push(sound(1, 0)), Pushed::Ignored);
        assert_eq!(queue.push(sound(2, 0)), Pushed::Ignored);
        // Still checked: a fourth track does not exist, and time must
        // not go backwards on an ignored track either.
        assert_eq!(queue.push(sound(3, 0)), Pushed::Rejected);
        assert_eq!(queue.push(sound(2, 0)), Pushed::Ignored);
        assert_eq!(queue.push(sound(1, -5)), Pushed::Rejected);
        assert_eq!(queue.len(), 2);
        let counters = queue.counters();
        assert_eq!(counters.rejected, 2);
        assert_eq!(counters.discarded_offline, 0);

        // A transport that carries no audio.
        let mut silent = PacketQueue::new(CongestionPolicy::DEFAULT, 1, 0);
        silent.go_live();
        assert_eq!(silent.push(key(0)), Pushed::Queued);
        assert_eq!(silent.push(sound(0, 0)), Pushed::Ignored);
        assert_eq!(silent.len(), 1);
    }

    #[test]
    fn counters_fill_the_output_counters() {
        let mut queue = live();
        assert_eq!(queue.push(sound(0, 5)), Pushed::Queued);
        let mut counters = OutputCounters {
            bytes_sent: 9,
            ..OutputCounters::default()
        };
        queue.counters().apply(&mut counters);
        assert_eq!(counters.bytes_sent, 9);
        assert_eq!(counters.queued_bytes, 1_010);
        assert_eq!(counters.queued_ms, 5);
    }
}
