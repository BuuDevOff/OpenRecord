//! The lane that mixes the live part into the delayed audio (`TASK.md`
//! 17.9b, ADR-0243).
//!
//! [`LiveMixLane`] sits behind the leak guard
//! (`GuardedLane<LiveMixLane<L>>`), so every packet it is handed was
//! cleared: the delayed part never leaves early. For the packets of the
//! mixed track it:
//!
//! 1. decodes the stored frame (the destination's mix without the kept
//!    sources);
//! 2. reads the same span of the live mix (the kept sources only), taken
//!    from the moment the segment began to play, so the live part is as
//!    recent as the output allows and continuous within a segment;
//! 3. adds the two, sample by sample, clamped to full scale;
//! 4. encodes the sum with the connection's settings and hands the
//!    packets on with the stored frame's timestamps, so the delayed part
//!    keeps its place against the video.
//!
//! Video and the other tracks go through untouched.
//!
//! **A/V.** Encoded packets carry the encoder's timestamps (the timing
//! contract of [`AudioEncoder`]): decoded sample `n` of the segment stands
//! for the first stored frame's time plus `n`, as the stored track did.
//! Packets made only of the encoder's priming, before the segment's first
//! frame, are dropped. Each splice, slate, suspension or end closes the
//! segment: the encoder is flushed into the lane before the splice
//! reaches it, and the next segment opens a new decoder and encoder, so
//! no state and no timestamp crosses a splice.
//!
//! **Leaks.** The lane mixes in only a [`LiveMixFeed`] whose inputs are
//! exactly those of its [`LivePermit`], which only the plan
//! ([`super::plan`]) gives, after the privacy warning and never in the
//! Competitive profile. The live part is live by the user's choice; the
//! delayed part is what the guard cleared. Nothing else enters the mix.
//!
//! **Faults fail closed.** A frame that does not decode is mixed as
//! silence (the live part goes on, counted); an encoder that fails, or
//! one whose configuration record is not the one the connection
//! announced, refuses the packet as the guard would, so the controller
//! goes to its fallback and never to live.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use openrecord_media_core::{AudioFrame, ChannelLayout, SampleFormat, Timestamp};
use thiserror::Error;

use crate::ports::encoding::{AudioEncoder, EncodedPacket};
use crate::ports::live_audio::{AudioDecoder, LiveAudioError, LiveMixCodecs, LiveMixFeed};
use crate::ports::muxing::TrackIndex;
use crate::services::delay_controller::source::{
    Content, DelayLane, LaneRefusal, ProtectionChange, Segment,
};
use crate::services::delay_controller::store_source::StorePacket;

use super::plan::LivePermit;

/// The mixed track's audio format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MixFormat {
    /// Sample rate, in Hertz.
    pub sample_rate: u32,
    /// Channels, 1 or 2.
    pub channels: u8,
    /// Samples per channel of one encoded frame (1024 for AAC-LC).
    pub frame_samples: u32,
}

impl MixFormat {
    fn layout(self) -> Option<ChannelLayout> {
        match self.channels {
            1 => Some(ChannelLayout::Mono),
            2 => Some(ChannelLayout::Stereo),
            _ => None,
        }
    }

    fn frame_len(self) -> usize {
        self.frame_samples as usize * usize::from(self.channels)
    }

    /// Nanoseconds of `samples` samples (the start of sample `samples`
    /// counted from 0), rounded down to the nanosecond.
    fn nanos(self, samples: i64) -> i64 {
        let nanos = (i128::from(samples) * 1_000_000_000).div_euclid(i128::from(self.sample_rate));
        i64::try_from(nanos).unwrap_or(if samples < 0 { i64::MIN } else { i64::MAX })
    }

    /// The sample being captured at `ns`: the last one starting at or
    /// before it.
    fn sample_at(self, ns: i64) -> i64 {
        let index = (i128::from(ns) * i128::from(self.sample_rate)).div_euclid(1_000_000_000);
        i64::try_from(index).unwrap_or(if ns < 0 { i64::MIN } else { i64::MAX })
    }
}

/// Why a mixing lane could not be built.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LiveMixError {
    /// The live mix holds other inputs than the permit allows.
    #[error("the live mix holds other inputs than the permit allows")]
    InputsNotPermitted,
    /// The format is not one the lane mixes (1 or 2 channels, a rate and
    /// a frame size above 0).
    #[error("the mixed track's format is not supported")]
    Format,
    /// The live mix or the encoder has another rate or channel count.
    #[error("the live mix or the encoder does not match the mixed track")]
    Mismatch,
    /// The encoder could not be opened.
    #[error(transparent)]
    Codec(#[from] LiveAudioError),
}

/// What the lane did so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LiveMixCounts {
    /// Frames of the delayed part mixed and encoded.
    pub mixed_frames: u64,
    /// Frames whose live part was not all there (left silent).
    pub live_short_frames: u64,
    /// Frames of the delayed part that did not decode (mixed as silence).
    pub decode_failures: u64,
    /// Frames that decoded to another length than one frame.
    pub odd_frames: u64,
    /// Encoded packets of priming only, dropped.
    pub priming_dropped: u64,
    /// Encoded packets the lane could not take before a splice, dropped.
    pub dropped_at_splice: u64,
    /// Packets refused because the encoder failed.
    pub encoder_failures: u64,
}

/// One segment's codecs and its place in time.
#[derive(Debug)]
struct Open {
    decoder: Box<dyn AudioDecoder>,
    encoder: Box<dyn AudioEncoder>,
    /// The first stored frame's time, in samples.
    origin_pts: i64,
    /// Its capture time, in nanoseconds.
    origin_capture_ns: i64,
    /// The live sample the first frame's live part starts at, counted on
    /// the media clock at the track's rate.
    live_origin: i64,
    /// What the segment plays.
    content: Content,
}

/// A packet waiting for the lane.
#[derive(Debug)]
struct Outgoing {
    packet: StorePacket,
    content: Content,
    capture_ns: i64,
}

/// The mixing lane; see the module documentation.
pub struct LiveMixLane<L> {
    inner: L,
    permit: LivePermit,
    track: TrackIndex,
    format: MixFormat,
    codecs: Box<dyn LiveMixCodecs>,
    feed: Box<dyn LiveMixFeed>,
    margin_ns: i64,
    sequence_header: Option<Bytes>,
    open: Option<Open>,
    outbox: VecDeque<Outgoing>,
    last_now_ns: i64,
    counts: LiveMixCounts,
    decoded: Vec<f32>,
    live: Vec<f32>,
    encoded: Vec<EncodedPacket>,
}

impl<L> std::fmt::Debug for LiveMixLane<L> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LiveMixLane")
            .field("track", &self.track)
            .field("format", &self.format)
            .field("counts", &self.counts)
            .finish_non_exhaustive()
    }
}

impl<L> LiveMixLane<L> {
    /// A lane mixing `feed` into track `track` of the stored packets in
    /// front of `inner`. `margin` is how far behind the output's clock the
    /// live part is read, to give the audio engine time to deliver it: more
    /// than the frame mixed at once and an engine block.
    ///
    /// # Errors
    ///
    /// The feed holds other inputs than `permit`, the format is not
    /// supported, the feed or the encoder does not match it, or the
    /// encoder does not open.
    pub fn new(
        inner: L,
        permit: LivePermit,
        track: TrackIndex,
        format: MixFormat,
        codecs: Box<dyn LiveMixCodecs>,
        feed: Box<dyn LiveMixFeed>,
        margin: Duration,
    ) -> Result<Self, LiveMixError> {
        if feed.inputs() != permit.inputs() {
            return Err(LiveMixError::InputsNotPermitted);
        }
        if format.layout().is_none() || format.sample_rate == 0 || format.frame_samples == 0 {
            return Err(LiveMixError::Format);
        }
        if feed.sample_rate() != format.sample_rate || feed.channels() != format.channels {
            return Err(LiveMixError::Mismatch);
        }
        let encoder = codecs.open_encoder()?;
        let config = encoder.config();
        if config.sample_rate != format.sample_rate || config.channels != format.channels {
            return Err(LiveMixError::Mismatch);
        }
        let sequence_header = encoder.codec_config();
        Ok(Self {
            inner,
            permit,
            track,
            format,
            codecs,
            feed,
            margin_ns: i64::try_from(margin.as_nanos()).unwrap_or(i64::MAX),
            sequence_header,
            open: None,
            outbox: VecDeque::new(),
            last_now_ns: 0,
            counts: LiveMixCounts::default(),
            decoded: Vec::new(),
            live: Vec::new(),
            encoded: Vec::new(),
        })
    }

    /// The configuration record of the mixed track (the
    /// `AudioSpecificConfig` for AAC), which the connection announces.
    #[must_use]
    pub const fn sequence_header(&self) -> Option<&Bytes> {
        self.sequence_header.as_ref()
    }

    /// The permit the lane mixes under.
    #[must_use]
    pub const fn permit(&self) -> &LivePermit {
        &self.permit
    }

    /// What the lane did so far.
    #[must_use]
    pub const fn counts(&self) -> LiveMixCounts {
        self.counts
    }

    /// The lane behind.
    #[must_use]
    pub const fn inner(&self) -> &L {
        &self.inner
    }

    /// The same lane in front of what `behind` makes of the one behind.
    #[must_use]
    pub fn map_inner<M>(self, behind: impl FnOnce(L) -> M) -> LiveMixLane<M> {
        LiveMixLane {
            inner: behind(self.inner),
            permit: self.permit,
            track: self.track,
            format: self.format,
            codecs: self.codecs,
            feed: self.feed,
            margin_ns: self.margin_ns,
            sequence_header: self.sequence_header,
            open: self.open,
            outbox: self.outbox,
            last_now_ns: self.last_now_ns,
            counts: self.counts,
            decoded: self.decoded,
            live: self.live,
            encoded: self.encoded,
        }
    }

    /// The lane behind, to change it.
    pub fn inner_mut(&mut self) -> &mut L {
        &mut self.inner
    }
}

impl<L: DelayLane<StorePacket>> LiveMixLane<L> {
    /// Hand the waiting packets on, in order, until the lane is full.
    fn push_outbox(&mut self, now_ns: i64) -> Result<(), LaneRefusal> {
        while let Some(next) = self.outbox.pop_front() {
            match self
                .inner
                .send(next.packet, next.content, next.capture_ns, now_ns)
            {
                Ok(()) => {}
                Err((packet, LaneRefusal::Full)) => {
                    self.outbox.push_front(Outgoing { packet, ..next });
                    return Err(LaneRefusal::Full);
                }
                Err((_, LaneRefusal::Refused)) => return Err(LaneRefusal::Refused),
            }
        }
        Ok(())
    }

    /// End the segment: flush its encoder into the lane, and drop what
    /// the lane cannot take now, so nothing of it follows a splice.
    fn close(&mut self) {
        if let Some(mut open) = self.open.take() {
            self.encoded.clear();
            if open.encoder.flush(&mut self.encoded).is_err() {
                self.counts.encoder_failures += 1;
            }
            self.queue_encoded(&open);
        }
        if self.push_outbox(self.last_now_ns).is_err() {
            self.counts.dropped_at_splice += self.outbox.len() as u64;
            self.outbox.clear();
        }
    }

    /// Drop the segment and what waits, without sending.
    fn discard(&mut self) {
        self.open = None;
        self.outbox.clear();
    }

    /// Queue the packets in `self.encoded`, stamped for `open`.
    fn queue_encoded(&mut self, open: &Open) {
        let frame = i64::from(self.format.frame_samples);
        for packet in self.encoded.drain(..) {
            let pts = packet
                .pts
                .rescale(self.format.sample_rate)
                .map_or(open.origin_pts, |t| t.ticks);
            if pts.saturating_add(frame) <= open.origin_pts {
                self.counts.priming_dropped += 1;
                continue;
            }
            let after = pts.saturating_sub(open.origin_pts).max(0);
            let capture_ns = open
                .origin_capture_ns
                .saturating_add(self.format.nanos(after));
            self.outbox.push_back(Outgoing {
                packet: StorePacket {
                    track: self.track,
                    packet,
                    origin: None,
                },
                content: open.content,
                capture_ns,
            });
        }
    }

    /// Open a segment at the stored frame `pts` (in samples), captured at
    /// `capture_ns`, played at `now_ns`.
    fn open_segment(
        &mut self,
        pts: i64,
        capture_ns: i64,
        now_ns: i64,
        content: Content,
    ) -> Result<Open, LiveAudioError> {
        let decoder = self.codecs.open_decoder()?;
        let encoder = self.codecs.open_encoder()?;
        if encoder.codec_config() != self.sequence_header {
            return Err(LiveAudioError::Open(
                "the encoder's configuration record changed".into(),
            ));
        }
        Ok(Open {
            decoder,
            encoder,
            origin_pts: pts,
            origin_capture_ns: capture_ns,
            live_origin: self.format.sample_at(now_ns.saturating_sub(self.margin_ns)),
            content,
        })
    }

    /// Mix and encode one stored frame of the mixed track.
    fn mix(&mut self, stored: &EncodedPacket, pts: i64, open: &mut Open) -> Result<(), ()> {
        let length = self.format.frame_len();
        self.decoded.clear();
        if open
            .decoder
            .decode(&stored.data, &mut self.decoded)
            .is_err()
        {
            self.counts.decode_failures += 1;
            self.decoded.clear();
            self.decoded.resize(length, 0.0);
        } else if self.decoded.len() != length {
            self.counts.odd_frames += 1;
            self.decoded.resize(length, 0.0);
        }
        self.live.clear();
        self.live.resize(length, 0.0);
        // The start of the live sample, rounded down: the first sample
        // captured at or after it is that very sample.
        let from_ns = self.format.nanos(
            open.live_origin
                .saturating_add(pts.saturating_sub(open.origin_pts)),
        );
        let held = self.feed.read(from_ns, &mut self.live);
        if held < self.format.frame_samples as usize {
            self.counts.live_short_frames += 1;
        }
        let mut bytes = Vec::with_capacity(length * 4);
        for (delayed, live) in self.decoded.iter().zip(&self.live) {
            let sum = (delayed + live).clamp(-1.0, 1.0);
            bytes.extend_from_slice(&sum.to_le_bytes());
        }
        let frame = AudioFrame {
            format: SampleFormat::F32Interleaved,
            layout: self.format.layout().unwrap_or(ChannelLayout::Stereo),
            sample_rate: self.format.sample_rate,
            samples_per_channel: self.format.frame_samples,
            data: Arc::from(bytes.into_boxed_slice()),
            pts: Timestamp::new(pts, self.format.sample_rate),
        };
        self.encoded.clear();
        open.encoder.feed(&frame).map_err(|_| ())?;
        open.encoder.drain(&mut self.encoded).map_err(|_| ())?;
        self.counts.mixed_frames += 1;
        Ok(())
    }
}

impl<L: DelayLane<StorePacket>> DelayLane<StorePacket> for LiveMixLane<L> {
    fn protect(&mut self, change: ProtectionChange) {
        self.inner.protect(change);
    }

    fn splice(&mut self, segment: Segment) {
        self.close();
        self.inner.splice(segment);
    }

    fn send(
        &mut self,
        packet: StorePacket,
        content: Content,
        capture_ns: i64,
        now_ns: i64,
    ) -> Result<(), (StorePacket, LaneRefusal)> {
        self.last_now_ns = now_ns;
        if packet.track != self.track || packet.packet.video_codec.is_some() {
            return self.inner.send(packet, content, capture_ns, now_ns);
        }
        // Earlier mixed packets first, so the track stays in order.
        if let Err(refusal) = self.push_outbox(now_ns) {
            return Err((packet, refusal));
        }
        let Ok(pts) = packet.packet.pts.rescale(self.format.sample_rate) else {
            self.counts.encoder_failures += 1;
            return Err((packet, LaneRefusal::Refused));
        };
        let pts = pts.ticks;
        let mut open = if let Some(open) = self.open.take() {
            open
        } else if let Ok(open) = self.open_segment(pts, capture_ns, now_ns, content) {
            open
        } else {
            self.counts.encoder_failures += 1;
            return Err((packet, LaneRefusal::Refused));
        };
        if self.mix(&packet.packet, pts, &mut open).is_err() {
            // The segment cannot go on: the next packet opens a new one.
            self.counts.encoder_failures += 1;
            return Err((packet, LaneRefusal::Refused));
        }
        self.queue_encoded(&open);
        self.open = Some(open);
        match self.push_outbox(now_ns) {
            // The frame is taken: what the lane could not take waits.
            Ok(()) | Err(LaneRefusal::Full) => Ok(()),
            Err(LaneRefusal::Refused) => Err((packet, LaneRefusal::Refused)),
        }
    }

    fn slate_ready(&self) -> bool {
        self.inner.slate_ready()
    }

    fn slate(&mut self, until_ns: i64) {
        self.close();
        self.inner.slate(until_ns);
    }

    fn suspend(&mut self) {
        self.discard();
        self.inner.suspend();
    }

    fn end(&mut self) {
        self.discard();
        self.inner.end();
    }
}
