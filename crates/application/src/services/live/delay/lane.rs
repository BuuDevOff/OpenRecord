//! One destination's lane as the Instant Delay controller plays it in a
//! stream (TASK.md 17.4a, 17.4b, 17.5b to 17.5e, 17.6a; ADR-0300).
//!
//! A [`StreamLane`] stands between a
//! [`DelayController`](crate::services::delay_controller::DelayController)
//! and the streaming lane of a destination ([`FedLane`]):
//!
//! - **Leak guard.** Every packet, the audio read back at a splice
//!   included, goes through one [`LeakGuard`] before the lane gets it. The
//!   guard follows the controller's changes of the protection, reads the
//!   media clock itself and the capture time the store holds: neither the
//!   scheduler's time nor the controller's word can move it.
//! - **Output timeline.** Each segment the controller begins (the delayed
//!   stream, a Replay Loop, the slate) is spliced at its keyframe into one
//!   [`OutputTimeline`], so the connection's times only grow, by whole
//!   frames. A lane taken over from the producers goes on after what they
//!   gave it.
//! - **The covering audio.** Audio that plays at the splice may be stored a
//!   little before the keyframe's record: it is read back from the store
//!   and sent right after the keyframe, or once content captured as late
//!   is due when it was captured after the keyframe.
//! - **The slate**, when one was prepared for this stream
//!   ([`StreamLane::with_slate`]), looped at the clock's pace.
//!
//! Tracks a lane cannot carry (no video first, audio other than AAC and
//! Opus) and a
//! slate that does not fit stop the lane: it sends nothing more
//! ([`StreamLane::is_broken`]), never something else.

#[cfg(test)]
pub(super) mod tests;

use std::fmt;
use std::sync::Arc;

use bytes::Bytes;
use openrecord_media_core::{MediaClock, Timestamp};
use tracing::warn;

use crate::ports::encoding::{AudioCodec, EncodedPacket};
use crate::ports::muxing::{TrackConfig, TrackIndex};
use crate::ports::streaming::StreamPacket;
use crate::services::delay_controller::store_source::{RecordOrigin, StorePacket};
use crate::services::delay_controller::{
    Content, DelayLane, LaneRefusal, ProtectionChange, Segment,
};
use crate::services::delay_protection::guard::{
    ActiveProtection, GuardCounts, LeakGuard, LoweringConfirmed, Origin,
};
use crate::services::delay_protection::slate::EmergencySlate;
use crate::services::delay_timeline::feed::FedLane;
use crate::services::delay_timeline::{
    Mapped, OutputTimeline, OutputTimes, TimelineError, TimelineLayout, TimelinePacket, Track,
    TrackTiming,
};
use crate::services::packet_store::{Epoch, PacketStore, Read};

use openrecord_domain::stream::delay::StreamDelay;

/// The timing of `configs`, the tracks the store keeps for `epoch`: the
/// video first, counted in `video_hz` (the time base of its stored
/// packets, as a stored keyframe carries it), then the audio tracks,
/// counted in their timescale, each frame as long as the track says. `None`
/// when a track is not one a delayed lane can time (no video first, audio
/// other than AAC and Opus).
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
            TrackConfig::Audio(audio)
                if matches!(audio.codec, AudioCodec::Aac | AudioCodec::Opus) =>
            {
                TrackTiming::new(audio.timescale, audio.frame_samples, audio.sample_rate).ok()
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

/// The stream's track of track `index` of the store: the video first, then
/// the stream's audio tracks in its order.
fn stream_track(index: TrackIndex) -> Option<Track> {
    match index.checked_sub(1) {
        None => Some(Track::Video),
        Some(audio) => u8::try_from(audio).ok().map(Track::Audio),
    }
}

/// The connection's timeline and the encoder session whose sequence
/// headers it sent.
struct Spliced {
    epoch: Epoch,
    timeline: OutputTimeline,
}

/// A packet of the slate, on the slate's own clock.
#[derive(Debug, Clone)]
struct SlatePacket {
    track: Track,
    /// Presentation time from the clip's start, in nanoseconds.
    at_ns: i64,
    timed: TimelinePacket,
    packet: EncodedPacket,
}

/// Audio read back at a splice that is not due yet.
#[derive(Debug)]
struct Early {
    track: Track,
    packet: EncodedPacket,
    timed: TimelinePacket,
}

/// The slate looping on the connection.
#[derive(Debug, Default)]
struct SlateLoop {
    /// The clip's packets in the order they leave.
    clip: Vec<SlatePacket>,
    /// How long the clip plays, in nanoseconds.
    length_ns: i64,
    /// The clock when the loop in progress began.
    from_ns: Option<i64>,
    /// The next packet of the clip.
    next: usize,
}

/// What the controller lets the lane send.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Output {
    /// What the controller gives it.
    Open,
    /// Nothing until the next splice.
    Held,
    /// Nothing until the next splice: the controller ended the output.
    Ended,
}

/// One destination's lane behind the controller; see the module
/// documentation.
pub struct StreamLane<L> {
    lane: L,
    store: PacketStore,
    clock: Arc<dyn MediaClock>,
    guard: LeakGuard,
    /// The audio tracks of the store the stream carries; every one when
    /// `None`.
    audio: Option<usize>,
    spliced: Option<Spliced>,
    /// The next packet begins a segment.
    fresh: bool,
    /// Audio stored before the segment's keyframe and captured after it,
    /// in stored order.
    early: Vec<Early>,
    output: Output,
    /// Nothing more can be sent on this connection.
    broken: bool,
    slate: Option<Arc<EmergencySlate>>,
    looped: SlateLoop,
}

impl<L> fmt::Debug for StreamLane<L> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StreamLane")
            .field("guard", &self.guard)
            .field("output", &self.output)
            .field("broken", &self.broken)
            .finish_non_exhaustive()
    }
}

impl<L: FedLane> StreamLane<L> {
    /// `lane`, fed from `store` and guarded against `clock`, the media
    /// clock the capture stamps frames on. Unprotected until the controller
    /// protects it.
    #[must_use]
    pub fn new(lane: L, store: PacketStore, clock: Arc<dyn MediaClock>) -> Self {
        Self {
            lane,
            store,
            clock,
            guard: LeakGuard::unprotected(),
            audio: None,
            spliced: None,
            fresh: true,
            early: Vec::new(),
            output: Output::Open,
            broken: false,
            slate: None,
            looped: SlateLoop::default(),
        }
    }

    /// The stream carries the first `audio` of the store's audio tracks;
    /// the others are of the recording alone.
    #[must_use]
    pub fn with_stream_audio(mut self, audio: usize) -> Self {
        self.audio = Some(audio);
        self
    }

    /// Play `slate`, prepared with the live stream's own settings, when
    /// nothing else can.
    #[must_use]
    pub fn with_slate(mut self, slate: Arc<EmergencySlate>) -> Self {
        self.set_slate(slate);
        self
    }

    /// [`Self::with_slate`] for a slate that is ready only now.
    pub fn set_slate(&mut self, slate: Arc<EmergencySlate>) {
        self.slate = Some(slate);
    }

    /// The streaming lane.
    pub fn lane(&self) -> &L {
        &self.lane
    }

    /// Packets the guard let through and refused so far.
    pub fn counts(&self) -> GuardCounts {
        self.guard.counts()
    }

    /// Whether the connection can carry nothing more of this stream.
    pub fn is_broken(&self) -> bool {
        self.broken
    }

    /// Whether the controller ended the output and nothing began since.
    pub fn is_ended(&self) -> bool {
        self.output == Output::Ended
    }

    fn stop_for_good(&mut self, why: &str) {
        if !self.broken {
            warn!("{why}: nothing more is sent to a delayed channel");
            self.broken = true;
        }
    }

    /// The tracks of `epoch` this connection carries.
    fn configs(&self, epoch: Epoch) -> Option<Vec<TrackConfig>> {
        let configs = self.store.epoch_tracks(epoch)?;
        let carried = self
            .audio
            .map_or(configs.len(), |audio| configs.len().min(audio + 1));
        Some(configs[..carried].to_vec())
    }

    /// The connection's timeline, made at its first keyframe.
    fn spliced(&mut self, epoch: Epoch, video_hz: u32) -> Option<&mut Spliced> {
        if self.spliced.is_none() {
            let layout = self
                .configs(epoch)
                .and_then(|configs| timeline_layout(epoch, video_hz, &configs));
            let Some(layout) = layout else {
                self.stop_for_good("the stream's tracks cannot be delayed");
                return None;
            };
            match OutputTimeline::after(layout, &self.lane.given_before()) {
                Ok(timeline) => self.spliced = Some(Spliced { epoch, timeline }),
                Err(error) => {
                    warn!(%error, "a delayed channel's timeline could not be made");
                    self.stop_for_good("the stream's times cannot be continued");
                }
            }
        }
        self.spliced.as_mut()
    }

    /// Make the connection's timeline before its first packet, for the
    /// encoder session of the store's newest keyframe: the slate can play
    /// from then on.
    pub fn prepare(&mut self) {
        if self.spliced.is_some() || self.broken || self.slate.is_none() {
            return;
        }
        let newest = self
            .store
            .keyframe_at_or_before(Timestamp::from_nanos(i64::MAX), None);
        if let Some(key) = newest {
            let _ = self.spliced(key.epoch, key.pts.time_base_hz);
        }
    }

    /// Now on the media clock. One past 64 bits proves nothing: given the
    /// earliest time, the guard refuses.
    fn now_ns(&self) -> i64 {
        self.clock.now().as_nanos().unwrap_or(i64::MIN)
    }

    /// Map `packet` of `track` and push it. Whether it left.
    fn push(
        &mut self,
        track: Track,
        packet: EncodedPacket,
        timed: &TimelinePacket,
        capture_ns: i64,
    ) -> Result<bool, TimelineError> {
        let Some(spliced) = self.spliced.as_mut() else {
            return Ok(false);
        };
        let Mapped::Send(OutputTimes { pts, dts }) = spliced.timeline.map(timed)? else {
            return Ok(false);
        };
        let packet = EncodedPacket { pts, dts, ..packet };
        let packet = match track {
            Track::Video => StreamPacket::video(packet),
            Track::Audio(index) => StreamPacket::audio(index, packet),
        };
        self.lane.push_captured(packet, capture_ns);
        Ok(true)
    }

    /// Send `packet` the guard let through.
    fn forward(&mut self, packet: StorePacket, origin: RecordOrigin) -> Result<(), TimelineError> {
        let Some(track) = stream_track(packet.track) else {
            return Ok(());
        };
        if let (Track::Audio(index), Some(audio)) = (track, self.audio) {
            if usize::from(index) >= audio {
                return Ok(());
            }
        }
        let keyframe = track == Track::Video && packet.packet.is_keyframe;
        if self.fresh && !keyframe {
            // A segment begins at a keyframe, whatever comes before.
            return Ok(());
        }
        self.early_until(origin.capture.ticks);
        let (pts, dts) = (packet.packet.pts, packet.packet.dts);
        let Some(spliced) = self.spliced(origin.epoch, pts.time_base_hz) else {
            return Ok(());
        };
        let timed = TimelinePacket::from_timestamps(
            spliced.timeline.layout(),
            origin.epoch.get(),
            track,
            packet.packet.is_keyframe,
            pts,
            dts,
            origin.capture,
        )?;
        let begins = self.fresh;
        if begins {
            if let Some(spliced) = self.spliced.as_mut() {
                spliced.timeline.splice(&timed)?;
            }
            self.fresh = false;
        }
        self.push(track, packet.packet, &timed, timed.capture_ns)?;
        if begins {
            self.covering_audio(origin);
        }
        Ok(())
    }

    /// Send the audio read back at the splice that was captured at or
    /// before `capture_ns`, the time of what the guard just let through.
    fn early_until(&mut self, capture_ns: i64) {
        let due = self
            .early
            .iter()
            .take_while(|early| early.timed.capture_ns <= capture_ns)
            .count();
        let due: Vec<Early> = self.early.drain(..due).collect();
        for early in due {
            self.guarded(early.track, early.packet, &early.timed);
        }
    }

    /// Send audio `packet` of a splice if the guard lets it through.
    fn guarded(&mut self, track: Track, packet: EncodedPacket, timed: &TimelinePacket) {
        let capture_ns = timed.capture_ns;
        let now_ns = self.now_ns();
        if let Ok(cleared) = self
            .guard
            .clear(packet, Origin::Captured { capture_ns }, now_ns)
        {
            let _ = self.push(track, cleared.into_inner(), timed, capture_ns);
        }
    }

    /// Send the audio stored before the keyframe at `key` that plays from
    /// it on: read back from the keyframe before.
    fn covering_audio(&mut self, key: RecordOrigin) {
        // Closed at the end: a lane reads back only at a splice.
        let Ok(mut cursor) = self.store.open_cursor(StreamDelay::OFF) else {
            return;
        };
        let before = Timestamp::from_nanos(key.capture.ticks.saturating_sub(1));
        match self.store.keyframe_at_or_before(before, None) {
            Some(entry) if entry.position < key.position => {
                cursor.seek_keyframe_from(entry.position, None);
            }
            _ => cursor.seek_oldest(),
        }
        let mut payload = Vec::new();
        while cursor.position() < key.position {
            let record = match cursor.next(&mut payload) {
                Ok(Read::Packet(record)) => record,
                Ok(Read::Epoch(_) | Read::Gap(_)) => continue,
                Ok(Read::Pending) | Err(_) => return,
            };
            let Some(track @ Track::Audio(index)) = stream_track(record.track) else {
                continue;
            };
            if record.epoch != key.epoch
                || self.audio.is_some_and(|audio| usize::from(index) >= audio)
            {
                continue;
            }
            let Some(spliced) = self.spliced.as_ref() else {
                return;
            };
            let Ok(timed) = TimelinePacket::from_timestamps(
                spliced.timeline.layout(),
                record.epoch.get(),
                track,
                true,
                record.pts,
                record.dts,
                record.capture,
            ) else {
                continue;
            };
            let packet = record.packet(Bytes::copy_from_slice(&payload));
            // Captured before the keyframe that just passed: due with it.
            if self.early.is_empty() && timed.capture_ns <= key.capture.ticks {
                self.guarded(track, packet, &timed);
            } else {
                self.early.push(Early {
                    track,
                    packet,
                    timed,
                });
            }
        }
    }

    /// The slate's packets on the connection's tracks, in the order they
    /// leave; `None` when the slate does not fit them.
    fn slate_clip(&self) -> Option<SlateLoop> {
        let (slate, spliced) = (self.slate.as_ref()?, self.spliced.as_ref()?);
        let configs = self.configs(spliced.epoch)?;
        let (TrackConfig::Video(video), audio) = configs.split_first()? else {
            return None;
        };
        // New sequence headers in mid-connection are ADR-0089's open
        // question 2: only a slate the connection's headers describe.
        if slate.video().codec_config() != video.codec_config.as_ref()
            || slate.video().config().codec != video.codec
        {
            return None;
        }
        let layout = spliced.timeline.layout();
        let timed = |track, packet: &EncodedPacket| {
            let hz = layout.timing(track)?.time_base_hz();
            let (pts, dts) = (packet.pts.rescale(hz).ok()?, packet.dts.rescale(hz).ok()?);
            Some(SlatePacket {
                track,
                at_ns: packet.pts.as_nanos().ok()?,
                timed: TimelinePacket {
                    epoch: layout.epoch,
                    track,
                    keyframe: packet.is_keyframe,
                    pts: pts.ticks,
                    dts: dts.ticks,
                    capture_ns: 0,
                },
                packet: packet.clone(),
            })
        };
        let mut clip = slate
            .video()
            .packets()
            .iter()
            .map(|packet| timed(Track::Video, packet))
            .collect::<Option<Vec<_>>>()?;
        let frame_ns = i64::try_from(
            slate
                .video()
                .config()
                .frame_rate
                .frame_duration()?
                .as_nanos(),
        )
        .ok()?;
        let length_ns = clip
            .iter()
            .map(|packet| packet.at_ns)
            .max()?
            .checked_add(frame_ns)?;
        for (index, track) in audio.iter().enumerate() {
            let TrackConfig::Audio(config) = track else {
                return None;
            };
            if slate.audio().codec_config() != config.codec_config.as_ref() {
                return None;
            }
            let track = Track::Audio(u8::try_from(index).ok()?);
            for packet in slate.audio().packets() {
                let packet = timed(track, packet)?;
                if packet.at_ns < length_ns {
                    clip.push(packet);
                }
            }
        }
        // Stable: the video first at a tie, each track in its own order.
        clip.sort_by_key(|packet| packet.at_ns);
        (length_ns > 0).then_some(SlateLoop {
            clip,
            length_ns,
            from_ns: None,
            next: 0,
        })
    }
}

impl<L: FedLane> DelayLane<StorePacket> for StreamLane<L> {
    fn protect(&mut self, change: ProtectionChange) {
        let applied = match change {
            ProtectionChange::Activate { boundary_ns, delay } => {
                ActiveProtection::new(boundary_ns, delay)
                    .map(|protection| self.guard.activate(protection))
            }
            ProtectionChange::Raise(delay) => self.guard.raise(delay),
            ProtectionChange::Lower(delay) => self.guard.lower(delay, LoweringConfirmed::by_user()),
        };
        // A change the guard refuses leaves it as strict as it was.
        debug_assert!(applied.is_ok(), "{change:?}: {applied:?}");
    }

    fn splice(&mut self, segment: Segment) {
        self.fresh = true;
        self.early.clear();
        self.output = Output::Open;
        if segment == Segment::Slate {
            self.looped = self.slate_clip().unwrap_or_default();
        }
    }

    fn send(
        &mut self,
        packet: StorePacket,
        _content: Content,
        _capture_ns: i64,
        _now_ns: i64,
    ) -> Result<(), (StorePacket, LaneRefusal)> {
        if self.output != Output::Open || self.broken {
            return Ok(());
        }
        // The store's own capture time and the clock itself, not what the
        // controller says of either. A packet of no record proves nothing.
        let origin = packet.origin;
        let capture_ns = origin
            .and_then(|origin| origin.capture.as_nanos().ok())
            .unwrap_or(i64::MAX);
        let now_ns = self.now_ns();
        let cleared = self
            .guard
            .clear(packet, Origin::Captured { capture_ns }, now_ns);
        let packet = match cleared {
            Ok(cleared) => cleared.into_inner(),
            Err(refused) => {
                warn!(reason = ?refused.reason, "the leak guard refused a delayed packet");
                return Err((refused.packet, LaneRefusal::Refused));
            }
        };
        if let Some(origin) = origin {
            if let Err(error) = self.forward(packet, origin) {
                // Left out: the timeline is as it was, and the segment
                // begins at the next keyframe if this was one.
                warn!(%error, "a delayed packet was left out");
            }
        }
        Ok(())
    }

    fn slate_ready(&self) -> bool {
        !self.broken && self.slate_clip().is_some()
    }

    fn slate(&mut self, until_ns: i64) {
        if self.output != Output::Open || self.broken || self.looped.clip.is_empty() {
            return;
        }
        let Some(mark) = self.slate.as_ref().map(|slate| slate.mark()) else {
            return;
        };
        loop {
            let from = *self.looped.from_ns.get_or_insert(until_ns);
            let Some(next) = self.looped.clip.get(self.looped.next).cloned() else {
                // Played to its end: again, on the same clock.
                self.looped.from_ns = from.checked_add(self.looped.length_ns);
                self.looped.next = 0;
                self.fresh = true;
                continue;
            };
            if from.saturating_add(next.at_ns) > until_ns {
                return;
            }
            self.looped.next += 1;
            if self.fresh {
                if let Some(spliced) = self.spliced.as_mut() {
                    if spliced.timeline.splice(&next.timed).is_err() {
                        self.stop_for_good("the slate does not fit the stream");
                        return;
                    }
                }
                self.fresh = false;
            }
            let now_ns = self.now_ns();
            if let Ok(cleared) = self
                .guard
                .clear(next.packet, Origin::Synthetic(mark), now_ns)
            {
                let _ = self.push(next.track, cleared.into_inner(), &next.timed, now_ns);
            }
        }
    }

    fn suspend(&mut self) {
        if self.output == Output::Open {
            self.output = Output::Held;
        }
    }

    fn end(&mut self) {
        self.guard = LeakGuard::unprotected();
        self.output = Output::Ended;
    }
}
