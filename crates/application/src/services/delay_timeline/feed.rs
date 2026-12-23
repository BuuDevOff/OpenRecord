//! A lane fed by a cursor of the packet store (TASK.md 17.4c, ADR-0231,
//! `docs/architecture/instant-delay.md` § 5.2).
//!
//! A [`CursorFeed`] reads the store of encoded packets
//! ([`crate::services::packet_store`]) at a delay and pushes what it reads
//! to one destination's lane ([`FedLane`]), through an
//! [`OutputTimeline`] that keeps the lane's DTS continuous and monotonic
//! across every splice.
//!
//! **Seeking instead of asking the encoder.** A lane fed live asks the
//! encoder for a keyframe when it connects, reconnects or clears its
//! queue. A lane fed by a cursor asks the feed instead
//! ([`FedLane::wants_seek`]): the feed seeks the latest keyframe of the
//! connection's epoch captured at or before `now − delay` and splices
//! there, so the lane starts at once, at a stored keyframe, with the
//! effective delay between the target and the target plus one GOP. When
//! no such keyframe exists the feed sends nothing and says why
//! ([`FeedState`]); it never falls back to newer content.
//!
//! **Release at wall pace.** At each splice the feed fixes its effective
//! delay (`now − keyframe capture`) and releases a record once its
//! capture time plus that delay is reached. A splice that goes back a
//! little therefore never sends a burst, and the lane's congestion
//! levels see the stream's own pace.
//!
//! **The covering audio frame.** Audio that plays at the splice may be
//! stored a little before the keyframe's record. The feed reads from the
//! keyframe before, maps that audio through the timeline (which keeps
//! the frame covering the splice and skips older ones) and sends it right
//! after the keyframe: a lane's queue drops everything until its first
//! keyframe, and each track keeps its order. Audio stored before the
//! keyframe may be captured after it (the audio encoder hands frames over
//! sooner than the video encoder): it waits after the keyframe until
//! due, like every record, so no audio leaves before its capture time
//! plus the effective delay.
//!
//! **What stops the feed.** A record of another epoch (a new encoder
//! session behind the delay) holds the feed: the connection's sequence
//! headers no longer match, and the fallback of TASK.md 17.6 decides. A
//! gap in the store makes the feed skip video until the next keyframe. A
//! cursor the writer went past (a feed that stalled) seeks again.
//!
//! The feed is a stepper: [`CursorFeed::pump`] does the work due at
//! `now`, on the caller's thread, and never waits. No thread, no clock.

#[cfg(test)]
mod tests;

use std::fmt;

use bytes::Bytes;
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::Timestamp;
use thiserror::Error;

use super::splice::release_bound_ns;
use super::{
    GivenBefore, Mapped, OutputTimeline, TimelineError, TimelineLayout, TimelinePacket, Track,
};
use crate::ports::encoding::EncodedPacket;
use crate::ports::muxing::TrackConfig;
use crate::ports::streaming::StreamPacket;
use crate::services::packet_store::{
    Cursor, Epoch, KeyframeEntry, PacketStore, Read, StoreError, StoredPacket,
};

/// One destination's lane, as a feed pushes to it.
pub trait FedLane {
    /// Offer `packet` to the lane. Never waits: the lane queues, drops
    /// or rejects it on its own and counts what it did.
    fn push(&self, packet: StreamPacket);

    /// Offer `packet`, whose content was captured at `capture_ns` on the
    /// media clock. The feed pushes every packet through this method, so
    /// a lane that checks capture times (the leak guard in front of a
    /// delayed lane, ADR-0282) sees each one; a lane that does not
    /// pushes it as [`Self::push`] does.
    fn push_captured(&self, packet: StreamPacket, capture_ns: i64) {
        let _ = capture_ns;
        self.push(packet);
    }

    /// What the lane's connection was given before a cursor took it over.
    fn given_before(&self) -> GivenBefore {
        GivenBefore::default()
    }

    /// What follows is the delayed stream (`content`), or a filler that
    /// plays in its place: a Replay Loop, the slate. Told at each splice; a
    /// lane that keeps sources live past the delay (ADR-0243) mixes them
    /// into the first only.
    fn begins(&self, content: bool) {
        let _ = content;
    }

    /// Whether the lane went live, reconnected or cleared its queue since
    /// the last call, so the feed must seek a stored keyframe. Reading
    /// clears it.
    fn wants_seek(&self) -> bool;
}

impl<L: FedLane + ?Sized> FedLane for Box<L> {
    fn push(&self, packet: StreamPacket) {
        (**self).push(packet);
    }

    fn push_captured(&self, packet: StreamPacket, capture_ns: i64) {
        (**self).push_captured(packet, capture_ns);
    }

    fn given_before(&self) -> GivenBefore {
        (**self).given_before()
    }

    fn begins(&self, content: bool) {
        (**self).begins(content);
    }

    fn wants_seek(&self) -> bool {
        (**self).wants_seek()
    }
}

/// Why a feed could not be made or went wrong.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum FeedError {
    /// The layout's epoch is not the one the feed reads.
    #[error("the timeline is for epoch {layout}, the feed reads epoch {epoch}")]
    Epoch {
        /// The layout's epoch.
        layout: u32,
        /// The epoch to read.
        epoch: u32,
    },
    /// The store no longer knows the epoch's tracks.
    #[error("the store does not know epoch {0}")]
    UnknownEpoch(u32),
    /// The timeline refused the layout, a splice or a packet.
    #[error(transparent)]
    Timeline(#[from] TimelineError),
    /// The store failed (its medium, or a cursor).
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// What a feed is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedState {
    /// Sending from a stored keyframe.
    Feeding,
    /// Waiting for a seek: no keyframe of the connection's epoch captured
    /// at or before `now − delay` is held yet, nor of any epoch.
    NoKeyframe,
    /// Waiting for a seek: only keyframes of another epoch qualify, which
    /// the connection's sequence headers do not describe.
    OtherEpochOnly,
    /// Held: the stored stream moved to `next`, a new encoder session,
    /// and the connection's epoch has nothing more to send.
    EpochEnded {
        /// The epoch the store went on with.
        next: Epoch,
    },
}

/// What a feed did since it was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FeedStats {
    /// Video packets pushed to the lane.
    pub video_sent: u64,
    /// Audio packets pushed to the lane.
    pub audio_sent: u64,
    /// Packets the timeline left out: before a splice, or audio that
    /// would overlap audio already sent.
    pub skipped: u64,
    /// Splices at a stored keyframe.
    pub seeks: u64,
    /// Seeks the lane asked for ([`FedLane::wants_seek`]).
    pub lane_seeks: u64,
    /// Gaps read: packets the store's hand-off dropped.
    pub gaps: u64,
    /// Video packets left out after a gap, until the next keyframe.
    pub after_gap: u64,
    /// Times the writer went past the cursor.
    pub overruns: u64,
    /// Records that failed their checks.
    pub corrupt: u64,
    /// Packets of a track the connection does not carry.
    pub untracked: u64,
}

/// One splice made by a pump.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seek {
    /// The keyframe the feed spliced at.
    pub keyframe: KeyframeEntry,
    /// The effective delay from then on: `now − keyframe capture`.
    pub effective: std::time::Duration,
    /// Whether the lane asked for it.
    pub asked: bool,
}

/// What one [`CursorFeed::pump`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pumped {
    /// Packets pushed to the lane.
    pub sent: usize,
    /// The last splice made, if any.
    pub seek: Option<Seek>,
    /// What the feed is doing now.
    pub state: FeedState,
}

/// The segment's keyframe, read from the index and not yet sent.
#[derive(Debug, Clone, Copy)]
struct Pending {
    key: KeyframeEntry,
}

/// A lane fed by a cursor; see the module documentation.
pub struct CursorFeed<L> {
    store: PacketStore,
    cursor: Cursor,
    epoch: Epoch,
    delay: StreamDelay,
    timeline: OutputTimeline,
    /// The stream track of each of the epoch's tracks, by store index.
    tracks: Box<[Option<Track>]>,
    lane: L,
    state: FeedState,
    seek_wanted: bool,
    /// The effective delay in ns, fixed at the last splice.
    lag: Option<i64>,
    /// Capture time (ns) of the newest record read since the last splice.
    read_ns: Option<i64>,
    /// The segment's keyframe while audio stored before it is read.
    pending: Option<Pending>,
    /// Audio mapped before the segment's keyframe was sent, with its
    /// capture time (ns): it leaves after the keyframe, once due.
    preroll: Vec<(i64, StreamPacket)>,
    /// A record read but not due yet; its payload is in `buffer`.
    held: Option<StoredPacket>,
    buffer: Vec<u8>,
    /// Skip video until a keyframe: a gap was read.
    awaiting_key: bool,
    stats: FeedStats,
}

impl<L> fmt::Debug for CursorFeed<L> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CursorFeed")
            .field("epoch", &self.epoch)
            .field("delay", &self.delay)
            .field("state", &self.state)
            .field("lag", &self.lag)
            .field("stats", &self.stats)
            .finish_non_exhaustive()
    }
}

impl<L: FedLane> CursorFeed<L> {
    /// A feed of `lane` from `store` at `delay`, for a connection that
    /// sent the sequence headers of `epoch`, whose tracks `layout` times.
    /// It opens a cursor, so the store keeps `delay` of content (plus its
    /// GOP margin), and seeks at its first pump.
    ///
    /// # Errors
    ///
    /// [`FeedError::Epoch`] when `layout` is for another epoch,
    /// [`FeedError::UnknownEpoch`] when the store forgot `epoch`'s tracks,
    /// [`FeedError::Timeline`] when the timeline refuses `layout`, and
    /// [`FeedError::Store`] when no cursor is free.
    pub fn new(
        store: &PacketStore,
        epoch: Epoch,
        layout: TimelineLayout,
        delay: StreamDelay,
        lane: L,
    ) -> Result<Self, FeedError> {
        if layout.epoch != epoch.get() {
            return Err(FeedError::Epoch {
                layout: layout.epoch,
                epoch: epoch.get(),
            });
        }
        let configs = store
            .epoch_tracks(epoch)
            .ok_or(FeedError::UnknownEpoch(epoch.get()))?;
        let tracks = stream_tracks(&configs, layout.audio.len());
        let timeline = OutputTimeline::new(layout)?;
        let cursor = store.open_cursor(delay)?;
        Ok(Self {
            store: store.clone(),
            cursor,
            epoch,
            delay,
            timeline,
            tracks,
            lane,
            state: FeedState::NoKeyframe,
            seek_wanted: true,
            lag: None,
            read_ns: None,
            pending: None,
            preroll: Vec::new(),
            held: None,
            buffer: Vec::new(),
            awaiting_key: false,
            stats: FeedStats::default(),
        })
    }

    /// The lane fed.
    pub fn lane(&self) -> &L {
        &self.lane
    }

    /// The target delay.
    pub fn delay(&self) -> StreamDelay {
        self.delay
    }

    /// The delay the lane gets since the last splice: between the target
    /// and the target plus one GOP. `None` before the first splice.
    pub fn effective_delay(&self) -> Option<std::time::Duration> {
        self.lag
            .and_then(|lag| u64::try_from(lag).ok())
            .map(std::time::Duration::from_nanos)
    }

    /// How long the content after the last record read has been due at
    /// `now` without being stored: 0 while the feed reads ahead of what is
    /// due, or waits for a seek. A store that receives holds content
    /// within a frame of its capture, so a feed at least a second behind
    /// is overdue only when the store stopped receiving.
    pub fn overdue(&self, now: Timestamp) -> std::time::Duration {
        if self.state != FeedState::Feeding {
            return std::time::Duration::ZERO;
        }
        let (Some(lag), Some(read), Ok(now)) = (self.lag, self.read_ns, now.as_nanos()) else {
            return std::time::Duration::ZERO;
        };
        let late = now.saturating_sub(lag).saturating_sub(read);
        std::time::Duration::from_nanos(u64::try_from(late).unwrap_or(0))
    }

    /// What the feed is doing.
    pub fn state(&self) -> FeedState {
        self.state
    }

    /// What the feed did so far.
    pub fn stats(&self) -> FeedStats {
        self.stats
    }

    /// Do what is due at `now` (media clock): seek when the lane asked
    /// or nothing was sent yet, then push every record captured at or
    /// before `now` minus the effective delay. Never waits.
    ///
    /// # Errors
    ///
    /// [`FeedError::Store`] when the store's medium fails;
    /// [`FeedError::Timeline`] when the timeline refuses a packet
    /// (a timestamp past 64 bits, or one in another time base than its
    /// track's). The feed then waits for a seek.
    pub fn pump(&mut self, now: Timestamp) -> Result<Pumped, FeedError> {
        let mut pumped = Pumped {
            sent: 0,
            seek: None,
            state: self.state,
        };
        if matches!(self.state, FeedState::EpochEnded { .. }) {
            return Ok(pumped);
        }
        let now_ns = now.as_nanos().map_err(|_| TimelineError::Overflow)?;
        let asked = self.lane.wants_seek();
        if asked {
            self.stats.lane_seeks += 1;
        }
        self.seek_wanted |= asked;
        let result = self.run(now_ns, asked, &mut pumped);
        if result.is_err() {
            self.seek_wanted = true;
        }
        pumped.state = self.state;
        result.map(|()| pumped)
    }

    fn run(&mut self, now: i64, asked: bool, pumped: &mut Pumped) -> Result<(), FeedError> {
        // A seek may be needed again within one pump (an overrun or a
        // damaged record); a few are enough, the next pump goes on.
        for _ in 0..4 {
            if self.seek_wanted {
                match self.seek(now)? {
                    Some(keyframe) => {
                        pumped.seek = Some(Seek {
                            keyframe,
                            effective: self.effective_delay().unwrap_or_default(),
                            asked,
                        });
                    }
                    None => return Ok(()),
                }
            }
            match self.send_due(now, pumped) {
                Ok(()) => return Ok(()),
                Err(StoreError::Overrun { .. }) => {
                    self.stats.overruns += 1;
                    self.seek_wanted = true;
                }
                Err(StoreError::Corrupt { .. }) => {
                    self.stats.corrupt += 1;
                    self.seek_wanted = true;
                }
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }

    /// Splice at the latest keyframe of the epoch captured at or before
    /// `now − delay`; `None` (and the reason in the state) when there is
    /// none.
    fn seek(&mut self, now: i64) -> Result<Option<KeyframeEntry>, FeedError> {
        let bound = release_bound_ns(now, self.delay).ok_or(TimelineError::Overflow)?;
        let at = Timestamp::from_nanos(bound);
        let Some(key) = self.store.keyframe_at_or_before(at, Some(self.epoch)) else {
            self.state = if self.store.keyframe_at_or_before(at, None).is_some() {
                FeedState::OtherEpochOnly
            } else {
                FeedState::NoKeyframe
            };
            return Ok(None);
        };
        // Read from the keyframe before, for the audio that covers the
        // splice. At the epoch's first keyframe that is the keyframe
        // before of any epoch, or the oldest record held, and what is not
        // of this epoch is passed over.
        let before = Timestamp::from_nanos(key.capture.ticks.saturating_sub(1));
        let start = if let Some(entry) = self.store.keyframe_at_or_before(before, None) {
            self.cursor
                .seek_keyframe_from(entry.position, None)
                .map(|start| start.position)
        } else {
            self.cursor.seek_oldest();
            Some(self.cursor.position())
        };
        if start.is_none_or(|start| start > key.position) {
            // The keyframe was let go meanwhile: try again next time.
            self.state = FeedState::NoKeyframe;
            return Ok(None);
        }
        let packet = TimelinePacket::from_timestamps(
            self.timeline.layout(),
            self.epoch.get(),
            Track::Video,
            true,
            key.pts,
            key.dts,
            key.capture,
        )?;
        self.timeline.splice(&packet)?;
        self.lag = Some(now.saturating_sub(key.capture.ticks));
        self.read_ns = Some(key.capture.ticks);
        self.pending = Some(Pending { key });
        self.preroll.clear();
        self.held = None;
        self.awaiting_key = false;
        self.seek_wanted = false;
        self.state = FeedState::Feeding;
        self.stats.seeks += 1;
        Ok(Some(key))
    }

    /// Push every record due at `now`.
    fn send_due(&mut self, now: i64, pumped: &mut Pumped) -> Result<(), StoreError> {
        let Some(lag) = self.lag else {
            return Ok(());
        };
        let due = now.saturating_sub(lag);
        loop {
            // Audio read with the keyframe and not due yet goes first:
            // what is read next on its track is newer still.
            if self.pending.is_none() && !self.preroll.is_empty() {
                pumped.sent += self.flush_preroll(due);
                if !self.preroll.is_empty() {
                    return Ok(());
                }
            }
            let record = match self.held.take() {
                Some(record) => record,
                None => match self.cursor.next(&mut self.buffer)? {
                    Read::Pending => return Ok(()),
                    Read::Epoch(epoch) if epoch == self.epoch => continue,
                    // Before the segment's keyframe, read for its audio.
                    Read::Epoch(_) if self.pending.is_some() => continue,
                    Read::Epoch(next) => {
                        self.state = FeedState::EpochEnded { next };
                        return Ok(());
                    }
                    Read::Gap(gap) => {
                        self.read_ns = self.read_ns.max(Some(gap.capture.ticks));
                        self.stats.gaps += 1;
                        self.awaiting_key = true;
                        continue;
                    }
                    Read::Packet(record) => {
                        self.read_ns = self.read_ns.max(Some(record.capture.ticks));
                        record
                    }
                },
            };
            // What is stored before the segment's keyframe is read with
            // it: the audio that covers the splice may lead the video. It
            // waits in the preroll until due.
            let preroll = self
                .pending
                .is_some_and(|pending| record.position < pending.key.position);
            if preroll && record.epoch != self.epoch {
                continue;
            }
            if record.capture.ticks > due && !preroll {
                self.held = Some(record);
                return Ok(());
            }
            match self.forward(&record, due) {
                Ok(sent) => pumped.sent += sent,
                // A packet the timeline refuses (a timestamp in another
                // time base, or past 64 bits) is left out.
                Err(_) => self.stats.skipped += 1,
            }
        }
    }

    /// Push the audio of the preroll captured at or before `due`, in the
    /// order it was read; the rest waits. Returns the packets pushed.
    fn flush_preroll(&mut self, due: i64) -> usize {
        let ready = self
            .preroll
            .iter()
            .take_while(|(capture, _)| *capture <= due)
            .count();
        for (capture_ns, audio) in self.preroll.drain(..ready) {
            self.lane.push_captured(audio, capture_ns);
            self.stats.audio_sent += 1;
        }
        ready
    }

    /// Map `record` (its payload in the buffer) and push it, holding
    /// audio until the segment's keyframe went and it is due at `due`.
    /// Returns the packets pushed.
    fn forward(&mut self, record: &StoredPacket, due: i64) -> Result<usize, TimelineError> {
        let Some(track) = self.tracks.get(record.track).copied().flatten() else {
            self.stats.untracked += 1;
            return Ok(0);
        };
        let video = track == Track::Video;
        if let Some(pending) = self.pending {
            if video && record.position < pending.key.position {
                self.stats.skipped += 1;
                return Ok(0);
            }
        }
        if video && self.awaiting_key {
            if !record.is_keyframe {
                self.stats.after_gap += 1;
                return Ok(0);
            }
            self.awaiting_key = false;
        }
        let packet = TimelinePacket::from_timestamps(
            self.timeline.layout(),
            record.epoch.get(),
            track,
            record.is_keyframe,
            record.pts,
            record.dts,
            record.capture,
        )?;
        let Mapped::Send(times) = self.timeline.map(&packet)? else {
            self.stats.skipped += 1;
            return Ok(0);
        };
        let encoded = EncodedPacket {
            video_codec: record.video_codec,
            framing: record.framing,
            data: Bytes::copy_from_slice(&self.buffer),
            pts: times.pts,
            dts: times.dts,
            is_keyframe: record.is_keyframe,
        };
        match track {
            Track::Video => {
                self.lane
                    .push_captured(StreamPacket::video(encoded), packet.capture_ns);
                self.stats.video_sent += 1;
                let mut sent = 1;
                if self.pending.take().is_some() {
                    sent += self.flush_preroll(due);
                }
                Ok(sent)
            }
            Track::Audio(index) => {
                let audio = StreamPacket::audio(index, encoded);
                if self.pending.is_some() {
                    self.preroll.push((packet.capture_ns, audio));
                    return Ok(0);
                }
                self.lane.push_captured(audio, packet.capture_ns);
                self.stats.audio_sent += 1;
                Ok(1)
            }
        }
    }
}

/// The stream track of each of an epoch's tracks: the first video track
/// is [`Track::Video`], the audio tracks are [`Track::Audio`] in order, up
/// to `audio` of them; anything else is not carried.
fn stream_tracks(configs: &[TrackConfig], audio: usize) -> Box<[Option<Track>]> {
    let mut video = false;
    let mut next_audio = 0_usize;
    configs
        .iter()
        .map(|config| match config {
            TrackConfig::Video(_) if !video => {
                video = true;
                Some(Track::Video)
            }
            TrackConfig::Video(_) => None,
            TrackConfig::Audio(_) => {
                let index = next_audio;
                next_audio += 1;
                (index < audio)
                    .then(|| u8::try_from(index).ok())
                    .flatten()
                    .map(Track::Audio)
            }
        })
        .collect()
}
