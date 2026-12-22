//! Fakes of the live mix: an exact PCM codec with a chosen priming, a
//! live mix whose samples count the media clock, and a lane that records
//! what it is handed.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use bytes::Bytes;
use openrecord_domain::audio_routing::InputId;
use openrecord_domain::ids::DestinationId;
use openrecord_media_core::{AudioFrame, Timestamp};

use crate::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, EncodedPacket, EncoderError, PacketFraming,
};
use crate::ports::live_audio::{AudioDecoder, LiveAudioError, LiveMixCodecs, LiveMixFeed};
use crate::services::delay_controller::source::{
    Content, DelayLane, LaneRefusal, ProtectionChange, Segment,
};
use crate::services::delay_controller::store_source::StorePacket;

use super::mix_lane::MixFormat;
use super::plan::LivePermit;

/// 48 kHz stereo, 1024 samples a frame.
pub const FORMAT: MixFormat = MixFormat {
    sample_rate: 48_000,
    channels: 2,
    frame_samples: 1024,
};

/// The mixed track.
pub const MIXED: usize = 1;

/// Nanoseconds of one frame at [`FORMAT`], rounded down.
pub const FRAME_NS: i64 = 1024 * 1_000_000_000 / 48_000;

/// The input kept live in the tests.
pub const MIC: InputId = InputId::from_raw(7);

/// A permit for [`MIC`].
pub fn permit() -> LivePermit {
    LivePermit::for_tests(DestinationId::from_raw(1), BTreeSet::from([MIC]))
}

fn samples_of(bytes: &[u8]) -> Vec<f32> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| f32::from_le_bytes(*c))
        .collect()
}

fn bytes_of(samples: &[f32]) -> Bytes {
    samples.iter().flat_map(|s| s.to_le_bytes()).collect()
}

/// A stored frame of the mixed track: `left` on the left channel,
/// silence on the right.
pub fn stored(pts: i64, left: impl Fn(i64) -> f32) -> StorePacket {
    let samples: Vec<f32> = (0..1024).flat_map(|i| [left(pts + i), 0.0]).collect();
    StorePacket {
        track: MIXED,
        packet: EncodedPacket {
            video_codec: None,
            framing: PacketFraming::Raw,
            data: bytes_of(&samples),
            pts: Timestamp::new(pts, 48_000),
            dts: Timestamp::new(pts, 48_000),
            is_keyframe: true,
        },
        origin: None,
    }
}

/// The delayed part's marker at sample time `t`.
#[allow(clippy::cast_precision_loss)] // below 2^21: exact in f32
pub fn delayed_marker(t: i64) -> f32 {
    // Exact in f32: at most 2^20 distinct steps below 0.5.
    (t.rem_euclid(1 << 20) as f32) / (1u32 << 21) as f32
}

/// What the PCM encoder and decoder share.
#[derive(Debug, Default)]
pub struct CodecLog {
    /// Frames decoded.
    pub decoded: AtomicU64,
    /// Encoders opened.
    pub encoders: AtomicU64,
}

/// An exact PCM "codec": a packet is a frame of little-endian `f32`, and
/// the encoder delays its input by `priming` samples as AAC encoders do.
#[derive(Debug, Clone)]
pub struct PcmCodecs {
    pub priming: u32,
    pub header: Bytes,
    /// Headers of the encoders opened after the first, if they change.
    pub later_header: Option<Bytes>,
    /// Decoding fails for frames whose first left sample is this.
    pub bad_frame: Option<f32>,
    /// Feeding fails on the n-th frame fed to any encoder.
    pub fail_feed_at: Option<u64>,
    pub log: Arc<CodecLog>,
    fed: Arc<AtomicU64>,
}

impl PcmCodecs {
    pub fn new(priming: u32) -> Self {
        Self {
            priming,
            header: Bytes::from_static(b"asc"),
            later_header: None,
            bad_frame: None,
            fail_feed_at: None,
            log: Arc::default(),
            fed: Arc::default(),
        }
    }
}

#[derive(Debug)]
struct PcmDecoder {
    bad_frame: Option<f32>,
    log: Arc<CodecLog>,
}

impl AudioDecoder for PcmDecoder {
    fn decode(&mut self, frame: &[u8], out: &mut Vec<f32>) -> Result<(), LiveAudioError> {
        self.log.decoded.fetch_add(1, Ordering::SeqCst);
        let samples = samples_of(frame);
        if self.bad_frame.is_some() && samples.first().copied() == self.bad_frame {
            return Err(LiveAudioError::Decode("bad frame".into()));
        }
        out.extend(samples);
        Ok(())
    }
}

#[derive(Debug)]
struct PcmEncoder {
    config: AudioEncoderConfig,
    header: Bytes,
    priming: u32,
    /// Time of the first sample fed, once fed.
    first_pts: Option<i64>,
    /// Time of the sample after the last one fed.
    next: Option<i64>,
    queue: Vec<f32>,
    packets: i64,
    fail_feed_at: Option<u64>,
    fed: Arc<AtomicU64>,
}

impl PcmEncoder {
    fn emit(&mut self, out: &mut Vec<EncodedPacket>, all: bool) {
        let frame = 1024 * usize::from(self.config.channels);
        let Some(first) = self.first_pts else { return };
        while self.queue.len() >= frame || (all && !self.queue.is_empty()) {
            let take = frame.min(self.queue.len());
            let mut samples: Vec<f32> = self.queue.drain(..take).collect();
            samples.resize(frame, 0.0);
            let pts = first - i64::from(self.priming) + self.packets * 1024;
            self.packets += 1;
            out.push(EncodedPacket {
                video_codec: None,
                framing: PacketFraming::Raw,
                data: bytes_of(&samples),
                pts: Timestamp::new(pts, 48_000),
                dts: Timestamp::new(pts, 48_000),
                is_keyframe: true,
            });
        }
    }
}

impl AudioEncoder for PcmEncoder {
    fn feed(&mut self, frame: &AudioFrame) -> Result<(), EncoderError> {
        let count = self.fed.fetch_add(1, Ordering::SeqCst) + 1;
        if self.fail_feed_at == Some(count) {
            return Err(EncoderError::InvalidFrame("feed failed".into()));
        }
        let channels = usize::from(self.config.channels);
        let mut samples = samples_of(&frame.data);
        match self.next {
            None => {
                self.first_pts = Some(frame.pts.ticks);
                self.queue.resize(self.priming as usize * channels, 0.0);
            }
            // As AAC encoders do: a gap is filled with silence, an
            // overlap dropped, so the timestamps stay exact.
            Some(next) => {
                let gap = frame.pts.ticks - next;
                if gap > 0 {
                    let len = self.queue.len() + usize::try_from(gap).unwrap() * channels;
                    self.queue.resize(len, 0.0);
                } else {
                    let overlap = (usize::try_from(-gap).unwrap() * channels).min(samples.len());
                    samples.drain(..overlap);
                }
            }
        }
        self.next = Some(frame.pts.ticks + i64::from(frame.samples_per_channel));
        self.queue.extend(samples);
        Ok(())
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        self.emit(out, false);
        Ok(())
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        self.emit(out, true);
        Ok(())
    }

    fn config(&self) -> &AudioEncoderConfig {
        &self.config
    }

    fn codec_config(&self) -> Option<Bytes> {
        Some(self.header.clone())
    }

    fn delay_samples(&self) -> u32 {
        self.priming
    }
}

impl LiveMixCodecs for PcmCodecs {
    fn open_decoder(&self) -> Result<Box<dyn AudioDecoder>, LiveAudioError> {
        Ok(Box::new(PcmDecoder {
            bad_frame: self.bad_frame,
            log: Arc::clone(&self.log),
        }))
    }

    fn open_encoder(&self) -> Result<Box<dyn AudioEncoder>, LiveAudioError> {
        let opened = self.log.encoders.fetch_add(1, Ordering::SeqCst);
        let header = match (&self.later_header, opened) {
            (Some(later), 1..) => later.clone(),
            _ => self.header.clone(),
        };
        Ok(Box::new(PcmEncoder {
            config: AudioEncoderConfig {
                codec: AudioCodec::Aac,
                sample_rate: 48_000,
                channels: 2,
                bitrate_kbps: 160,
            },
            header,
            priming: self.priming,
            first_pts: None,
            next: None,
            queue: Vec::new(),
            packets: 0,
            fail_feed_at: self.fail_feed_at,
            fed: Arc::clone(&self.fed),
        }))
    }
}

/// The live part's marker of the live sample `index` (the sample captured
/// at `index / 48000` s on the media clock).
pub fn live_marker(index: i64) -> f32 {
    -delayed_marker(index)
}

/// A live mix on the right channel whose sample `j` (captured at
/// `j / 48000` s) is [`live_marker`]`(j)`, held up to `held_until_ns`.
#[derive(Debug, Clone)]
pub struct ClockFeed {
    pub inputs: BTreeSet<InputId>,
    pub rate: u32,
    pub channels: u8,
    pub held_until_ns: Arc<AtomicI64>,
    pub reads: Arc<Mutex<Vec<i64>>>,
}

impl ClockFeed {
    pub fn new() -> Self {
        Self {
            inputs: BTreeSet::from([MIC]),
            rate: 48_000,
            channels: 2,
            held_until_ns: Arc::new(AtomicI64::new(i64::MAX)),
            reads: Arc::default(),
        }
    }
}

/// The live sample being captured at `ns` (the last one starting at or
/// before it).
pub fn live_sample(ns: i64) -> i64 {
    i64::try_from((i128::from(ns) * 48_000).div_euclid(1_000_000_000)).unwrap()
}

/// The start of live sample `index`, rounded down to the nanosecond.
pub fn sample_start_ns(index: i64) -> i64 {
    i64::try_from((i128::from(index) * 1_000_000_000).div_euclid(48_000)).unwrap()
}

/// The first live sample captured at or after `ns`.
pub fn live_index(ns: i64) -> i64 {
    let scaled = i128::from(ns) * 48_000;
    let index = scaled.div_euclid(1_000_000_000);
    let exact = scaled.rem_euclid(1_000_000_000) == 0;
    i64::try_from(if exact { index } else { index + 1 }).unwrap()
}

impl LiveMixFeed for ClockFeed {
    fn inputs(&self) -> &BTreeSet<InputId> {
        &self.inputs
    }

    fn sample_rate(&self) -> u32 {
        self.rate
    }

    fn channels(&self) -> u8 {
        self.channels
    }

    fn read(&mut self, from_ns: i64, out: &mut [f32]) -> usize {
        self.reads.lock().unwrap().push(from_ns);
        let first = live_index(from_ns);
        let held_until = live_index(self.held_until_ns.load(Ordering::SeqCst));
        let mut copied = 0;
        for (i, frame) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let index = first + i64::try_from(i).unwrap();
            if index < held_until {
                frame[1] = live_marker(index);
                copied += 1;
            }
        }
        copied
    }
}

/// What the recording lane was handed.
#[derive(Debug, Clone)]
pub enum LaneEvent {
    Protect(ProtectionChange),
    Splice(Segment),
    Send {
        track: usize,
        packet: EncodedPacket,
        content: Content,
        capture_ns: i64,
        now_ns: i64,
    },
    Slate(i64),
    Suspend,
    End,
}

/// A lane that records everything; full while `full` is set.
#[derive(Debug, Default)]
pub struct RecLane {
    pub events: Vec<LaneEvent>,
    pub full: bool,
}

impl RecLane {
    /// The mixed packets sent, in order.
    pub fn mixed(&self) -> Vec<EncodedPacket> {
        self.events
            .iter()
            .filter_map(|event| match event {
                LaneEvent::Send { track, packet, .. } if *track == MIXED => Some(packet.clone()),
                _ => None,
            })
            .collect()
    }
}

impl DelayLane<StorePacket> for RecLane {
    fn protect(&mut self, change: ProtectionChange) {
        self.events.push(LaneEvent::Protect(change));
    }

    fn splice(&mut self, segment: Segment) {
        self.events.push(LaneEvent::Splice(segment));
    }

    fn send(
        &mut self,
        packet: StorePacket,
        content: Content,
        capture_ns: i64,
        now_ns: i64,
    ) -> Result<(), (StorePacket, LaneRefusal)> {
        if self.full {
            return Err((packet, LaneRefusal::Full));
        }
        self.events.push(LaneEvent::Send {
            track: packet.track,
            packet: packet.packet,
            content,
            capture_ns,
            now_ns,
        });
        Ok(())
    }

    fn slate_ready(&self) -> bool {
        true
    }

    fn slate(&mut self, until_ns: i64) {
        self.events.push(LaneEvent::Slate(until_ns));
    }

    fn suspend(&mut self) {
        self.events.push(LaneEvent::Suspend);
    }

    fn end(&mut self) {
        self.events.push(LaneEvent::End);
    }
}

/// The samples of `packets` laid out by time: `(time, left, right)` for
/// every sample, from each packet's own timestamp.
pub fn timed_samples(packets: &[EncodedPacket]) -> Vec<(i64, f32, f32)> {
    packets
        .iter()
        .flat_map(|packet| {
            let start = packet.pts.ticks;
            samples_of(&packet.data)
                .as_chunks::<2>()
                .0
                .iter()
                .enumerate()
                .map(|(i, pair)| (start + i64::try_from(i).unwrap(), pair[0], pair[1]))
                .collect::<Vec<_>>()
        })
        .collect()
}
