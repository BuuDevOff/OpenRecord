//! A program writing a packet store at a frame rate and sample rate of
//! choice, with its audio stored a little ahead of the video as the
//! encoders hand it over, and fake lanes that keep what they get.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use bytes::Bytes;
use openrecord_media_core::{ColorSpace, FrameRate, Timestamp};

use crate::ports::encoding::{AudioCodec, EncodedPacket, PacketFraming, VideoCodec};
use crate::ports::muxing::{AudioTrackConfig, TrackConfig, VideoTrackConfig};
use crate::ports::packet_store::{MediumError, PacketMedium};
use crate::ports::streaming::{StreamPacket, Track as StreamTrack};
use crate::services::delay_timeline::feed::FedLane;
use crate::services::delay_timeline::{TimelineLayout, TrackTiming, AAC_FRAME_SAMPLES};
use crate::services::packet_store::{Epoch, MemoryMedium, PacketStore, StoreSettings, StoreWriter};

/// The media clock when the program began.
pub const ORIGIN_NS: i64 = 5_000_000_000;
const NS: i128 = 1_000_000_000;

/// How the program encodes.
#[derive(Debug, Clone, Copy)]
pub struct Format {
    /// Video frame rate; the video counts in `rate.num` ticks per second.
    pub rate: FrameRate,
    /// Frames per GOP.
    pub gop: i64,
    /// Audio sample rate, also the audio time base.
    pub sample_rate: u32,
    /// Audio tracks stored with the video.
    pub audio_tracks: usize,
    /// How far ahead of the video the audio is stored, in ns.
    pub audio_lead_ns: i64,
}

impl Format {
    /// 30 fps, a GOP of one second, 48 kHz stereo AAC on one track, the
    /// audio stored 30 ms ahead.
    pub const DEFAULT: Self = Self {
        rate: FrameRate::FPS_30,
        gop: 30,
        sample_rate: 48_000,
        audio_tracks: 1,
        audio_lead_ns: 30_000_000,
    };

    /// Ticks of one video frame in the video time base.
    pub fn frame_ticks(self) -> i64 {
        i64::from(self.rate.den)
    }

    /// Start of video frame `frame`, in ns since the origin.
    pub fn video_ns(self, frame: i64) -> i64 {
        let ns = i128::from(frame) * i128::from(self.rate.den) * NS / i128::from(self.rate.num);
        i64::try_from(ns).expect("fits")
    }

    /// Start of audio frame `frame`, in ns since the origin.
    pub fn audio_ns(self, frame: i64) -> i64 {
        let ns =
            i128::from(frame) * i128::from(AAC_FRAME_SAMPLES) * NS / i128::from(self.sample_rate);
        i64::try_from(ns).expect("fits")
    }

    /// One AAC frame, in ns (rounded up).
    pub fn audio_frame_ns(self) -> i64 {
        self.audio_ns(1) + 1
    }

    /// One GOP, in ns.
    pub fn gop_ns(self) -> i64 {
        self.video_ns(self.gop)
    }

    /// The stored tracks: video, then the audio tracks.
    pub fn tracks(self) -> Vec<TrackConfig> {
        let mut tracks = vec![TrackConfig::Video(VideoTrackConfig {
            codec: VideoCodec::H264,
            width: 16,
            height: 16,
            frame_rate: self.rate,
            timescale: 90_000,
            codec_config: None,
            color_space: ColorSpace::BT709_SDR,
        })];
        for index in 0..self.audio_tracks {
            tracks.push(TrackConfig::Audio(AudioTrackConfig {
                codec: AudioCodec::Aac,
                sample_rate: self.sample_rate,
                channels: 2,
                timescale: self.sample_rate,
                codec_config: None,
                priming_samples: 0,
                frame_samples: AAC_FRAME_SAMPLES,
                name: format!("Mix {index}"),
                language: *b"und",
                default: index == 0,
                avg_bitrate: 160_000,
                max_bitrate: 160_000,
            }));
        }
        tracks
    }

    /// The layout of a connection carrying `audio` of the audio tracks.
    pub fn layout(self, epoch: Epoch, audio: usize) -> TimelineLayout {
        TimelineLayout {
            epoch: epoch.get(),
            video: TrackTiming::video(self.rate.num, self.rate).expect("video timing"),
            audio: (0..audio)
                .map(|_| TrackTiming::aac(self.sample_rate, self.sample_rate).expect("timing"))
                .collect(),
        }
    }
}

/// A payload naming its track (0 video, 1.. audio) and frame.
fn payload(track: u8, frame: i64) -> Bytes {
    let mut bytes = vec![track];
    bytes.extend_from_slice(&frame.to_le_bytes());
    bytes.resize(48, 0);
    Bytes::from(bytes)
}

/// The track and frame a payload names.
pub fn content(packet: &EncodedPacket) -> (u8, i64) {
    let mut frame = [0_u8; 8];
    frame.copy_from_slice(&packet.data[1..9]);
    (packet.data[0], i64::from_le_bytes(frame))
}

/// A medium whose reads fail once told to, as a removed disk.
#[derive(Debug)]
pub struct FailingMedium {
    inner: MemoryMedium,
    fail: Arc<AtomicBool>,
}

impl FailingMedium {
    /// A memory medium of `capacity` bytes, and the switch that fails it.
    pub fn new(capacity: u64) -> (Self, Arc<AtomicBool>) {
        let fail = Arc::new(AtomicBool::new(false));
        (
            Self {
                inner: MemoryMedium::new(capacity),
                fail: Arc::clone(&fail),
            },
            fail,
        )
    }
}

impl PacketMedium for FailingMedium {
    fn capacity(&self) -> u64 {
        self.inner.capacity()
    }

    fn allocated(&self) -> u64 {
        self.inner.allocated()
    }

    fn write_at(&self, position: u64, bytes: &[u8]) -> Result<(), MediumError> {
        self.inner.write_at(position, bytes)
    }

    fn read_at(&self, position: u64, out: &mut [u8]) -> Result<(), MediumError> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(MediumError::Failed("removed".into()));
        }
        self.inner.read_at(position, out)
    }
}

/// The program writing a store.
pub struct Program {
    pub format: Format,
    pub store: PacketStore,
    pub writer: StoreWriter,
    pub epoch: Epoch,
    /// The next video frame and audio frame.
    pub video: i64,
    pub audio: i64,
}

impl Program {
    /// A program over a memory store of `capacity` bytes.
    pub fn new(format: Format, capacity: u64, settings: StoreSettings) -> Self {
        Self::over(format, Box::new(MemoryMedium::new(capacity)), settings)
    }

    /// A program over `medium`.
    pub fn over(format: Format, medium: Box<dyn PacketMedium>, settings: StoreSettings) -> Self {
        Self::storing(format, format.tracks(), medium, settings)
    }

    /// A program over `medium` whose store describes `tracks`, one for
    /// each track of `format`.
    pub fn storing(
        format: Format,
        tracks: Vec<TrackConfig>,
        medium: Box<dyn PacketMedium>,
        settings: StoreSettings,
    ) -> Self {
        let (store, mut writer) = PacketStore::new(medium, settings);
        let epoch = writer.begin_epoch(tracks).expect("epoch");
        Self {
            format,
            store,
            writer,
            epoch,
            video: 0,
            audio: 0,
        }
    }

    /// The media clock once video frame `frame` is written.
    pub fn now(&self, frame: i64) -> i64 {
        ORIGIN_NS + self.format.video_ns(frame)
    }

    /// The capture time of video frame `frame`.
    pub fn video_capture(&self, frame: i64) -> i64 {
        ORIGIN_NS + self.format.video_ns(frame)
    }

    /// The capture time of audio frame `frame`.
    pub fn audio_capture(&self, frame: i64) -> i64 {
        ORIGIN_NS + self.format.audio_ns(frame)
    }

    /// Write the audio up to the lead past the next video frame, on every
    /// audio track, then that frame; returns the media clock then. The
    /// writer never waits, whoever reads.
    pub fn step(&mut self) -> i64 {
        let format = self.format;
        let frame = self.video;
        let at = format.video_ns(frame);
        while format.audio_ns(self.audio) <= at + format.audio_lead_ns {
            let ticks = self.audio * i64::from(AAC_FRAME_SAMPLES);
            let capture = Timestamp::from_nanos(self.audio_capture(self.audio));
            for track in 0..format.audio_tracks {
                let number = u8::try_from(track + 1).expect("few tracks");
                let packet = EncodedPacket {
                    video_codec: None,
                    framing: PacketFraming::Raw,
                    data: payload(number, self.audio),
                    pts: Timestamp::new(ticks, format.sample_rate),
                    dts: Timestamp::new(ticks, format.sample_rate),
                    is_keyframe: true,
                };
                self.writer
                    .append(track + 1, &packet, capture)
                    .expect("audio");
            }
            self.audio += 1;
        }
        let ticks = frame * format.frame_ticks();
        let packet = EncodedPacket {
            video_codec: Some(VideoCodec::H264),
            framing: PacketFraming::AnnexB,
            data: payload(0, frame),
            pts: Timestamp::new(ticks, format.rate.num),
            dts: Timestamp::new(ticks, format.rate.num),
            is_keyframe: frame % format.gop == 0,
        };
        let capture = self.video_capture(frame);
        self.writer
            .append(0, &packet, Timestamp::from_nanos(capture))
            .expect("video");
        self.video += 1;
        self.now(frame)
    }
}

/// What a fake lane received.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Received {
    pub track: StreamTrack,
    pub keyframe: bool,
    pub pts: Timestamp,
    pub dts: Timestamp,
    /// The stored frame it carries: (0 video or 1.. audio, index).
    pub content: (u8, i64),
    /// The media clock of the pump that pushed it.
    pub at_ns: i64,
}

/// A lane that keeps what it gets, checks each track's DTS strictly
/// increases, and may drop everything as a stalled destination does.
#[derive(Debug, Default)]
pub struct FakeLane {
    received: Mutex<Vec<Received>>,
    rejected: AtomicU64,
    dropped: AtomicU64,
    seek: AtomicBool,
    stalled: AtomicBool,
    now_ns: Mutex<i64>,
}

impl FakeLane {
    /// Reconnect: ask the feed for a seek.
    pub fn ask_seek(&self) {
        self.seek.store(true, Ordering::SeqCst);
    }

    /// Stall (drop every packet) or go on.
    pub fn stall(&self, stalled: bool) {
        self.stalled.store(stalled, Ordering::SeqCst);
    }

    pub fn set_now(&self, now: i64) {
        *self.now_ns.lock().unwrap() = now;
    }

    pub fn received(&self) -> Vec<Received> {
        self.received.lock().unwrap().clone()
    }

    pub fn rejected(&self) -> u64 {
        self.rejected.load(Ordering::SeqCst)
    }

    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::SeqCst)
    }
}

impl FedLane for FakeLane {
    fn push(&self, packet: StreamPacket) {
        if self.stalled.load(Ordering::SeqCst) {
            self.dropped.fetch_add(1, Ordering::SeqCst);
            return;
        }
        let mut received = self.received.lock().unwrap();
        let dts = packet.packet.dts.as_nanos().unwrap();
        let last = received
            .iter()
            .rev()
            .find(|seen| seen.track == packet.track)
            .map(|seen| seen.dts.as_nanos().unwrap());
        if last.is_some_and(|last| dts <= last) {
            self.rejected.fetch_add(1, Ordering::SeqCst);
            return;
        }
        received.push(Received {
            track: packet.track,
            keyframe: packet.packet.is_keyframe,
            pts: packet.packet.pts,
            dts: packet.packet.dts,
            content: content(&packet.packet),
            at_ns: *self.now_ns.lock().unwrap(),
        });
    }

    fn wants_seek(&self) -> bool {
        self.seek.swap(false, Ordering::SeqCst)
    }
}

impl FedLane for Arc<FakeLane> {
    fn push(&self, packet: StreamPacket) {
        (**self).push(packet);
    }

    fn wants_seek(&self) -> bool {
        (**self).wants_seek()
    }
}
