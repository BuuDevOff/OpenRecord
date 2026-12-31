//! Fakes of the program pipeline's ports, for the tests of the program
//! outputs and of the Go Live service: frames fed by hand, a pass-through
//! canvas, an encoder that makes a keyframe every [`GOP`] frames or on
//! request, a muxer that keeps what it wrote, and a stream transport whose
//! destinations are healthy, stalled until released, or refusing. With
//! audio, an engine whose taps the test feeds by hand and an encoder that
//! makes one packet per block it is given (ADR-0075).

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use bytes::Bytes;
use crossbeam_channel::{bounded, Sender};
use futures::executor::block_on;
use openrecord_domain::ids::AudioTrackId;
use openrecord_domain::stream::{Protocol, ReconnectPolicy};
use openrecord_media_core::{
    AudioFrame, ChannelLayout, ColorSpace, FrameRate, ManualMediaClock, MediaClock, PixelFormat,
    SampleFormat, SystemMediaClock, Timestamp, VideoFrame,
};

use super::{ProgramAudio, ProgramLauncher, ProgramPipeline, ProgramPlan, ProgramRate};
use crate::errors::ApplicationError;
use crate::ports::audio::{AudioDeviceError, AudioEndpointInfo};
use crate::ports::audio_engine::{
    AudioEngineError, AudioEngineMetrics, AudioEnginePort, AudioMeterSource, AudioTapStream,
    MeterReading, MixPlan, TapConfig, TapId,
};
use crate::ports::capture::{
    CaptureError, CaptureSourceId, CapturedAudioFrame, CapturedVideoFrame, PermissionKind,
    PermissionState, VideoCaptureConfig, VideoCaptureMetricsSnapshot, VideoCaptureOpenResult,
    VideoCapturePort, VideoCaptureSession, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use crate::ports::compositor::{CanvasFormat, CompositorError, FrameConverter};
use crate::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, BackendDescriptor, BackendId, EncodedPacket,
    EncoderError, EncodingPort, GopConfig, LatencyMode, PacketFraming, QualityPreset,
    RateControlMode, VideoCodec, VideoEncoder, VideoEncoderConfig,
};
use crate::ports::muxing::{
    Checkpoint, Container, ContainerWriter, MuxError, MuxSink, MuxSummary, MuxingPort, TrackConfig,
    TrackIndex,
};
use crate::ports::streaming::{
    AbortSignal, NalFraming, PublishConnection, PublishError, PublishTransport, StreamFailure,
    StreamLayout, StreamPacket, TransportCaps,
};
use crate::services::audio_encode_hub::AudioEncodeHub;
use crate::services::audio_plan::outputs::StreamAudio;
use crate::services::delay_live_audio::kept_lane::KeptMix;
use crate::services::delay_protection::clip::ClipVideoParts;
use crate::services::destinations::PublishTarget;
use crate::services::game_picture::{GamePicture, GAME_FRAME};
use crate::services::recording_audio::AudioTrackPlan;
use crate::services::streaming::{FixedJitter, StreamingConfig, StreamingService};

/// Frames between scheduled keyframes: half a second at 30 fps.
pub(crate) const GOP: i64 = 15;

/// The canvas of every fake pipeline.
pub(crate) const CANVAS: CanvasFormat = CanvasFormat {
    width: 16,
    height: 16,
    pixel_format: PixelFormat::I420,
    color_space: ColorSpace::BT709_SDR,
};

/// How long a test waits for anything.
pub(crate) const WAIT: Duration = Duration::from_secs(10);

/// Wait until `done` holds, at most [`WAIT`]; panics with `what`.
pub(crate) fn wait_until(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn descriptor() -> VideoCaptureSourceDescriptor {
    VideoCaptureSourceDescriptor {
        id: CaptureSourceId::new("test:manual"),
        kind: VideoSourceKind::SyntheticTest,
        display_name: "manual".into(),
        native_resolution: Some((CANVAS.width, CANVAS.height)),
        max_frame_rate: None,
        supports_hdr: false,
        has_audio: false,
    }
}

type FrameSender = Arc<Mutex<Option<Sender<CapturedVideoFrame>>>>;

/// A capture whose frames the test feeds; its stream closes on stop.
#[derive(Debug, Default)]
pub(crate) struct ManualCapture {
    sender: FrameSender,
    next: AtomicI64,
    /// Captures opened.
    pub(crate) opens: AtomicUsize,
    /// Times of the frames sent that show the game, in nanoseconds.
    pub(crate) of_the_game: Mutex<Vec<i64>>,
}

impl ManualCapture {
    /// The index the next frame fed gets.
    pub(crate) fn next_index(&self) -> i64 {
        self.next.load(Ordering::SeqCst)
    }

    /// Send `count` frames on the 30 fps grid, each blocking while the
    /// pipeline is full. Returns how many were sent before the capture
    /// closed.
    pub(crate) fn feed(&self, count: i64) -> i64 {
        self.feed_as("test:manual", count)
    }

    /// [`Self::feed`], the frames marked as `source`'s.
    pub(crate) fn feed_as(&self, source: &str, count: i64) -> i64 {
        let pixels: Arc<[u8]> = Arc::from(vec![0_u8; 4].into_boxed_slice());
        for sent in 0..count {
            let Some(sender) = self.sender.lock().unwrap().clone() else {
                return sent;
            };
            let index = self.next.fetch_add(1, Ordering::SeqCst);
            let pts = FrameRate::FPS_30.pts(index);
            let frame = VideoFrame::Cpu {
                format: PixelFormat::Bgra8,
                width: 1,
                height: 1,
                stride: 4,
                data: Arc::clone(&pixels),
                color_space: ColorSpace::SRGB,
                pts,
            };
            if source == GAME_FRAME {
                let at = pts.as_nanos().expect("a time");
                self.of_the_game.lock().unwrap().push(at);
            }
            let captured = CapturedVideoFrame {
                frame,
                source: CaptureSourceId::new(source),
                capture_pts: pts,
                dropped_since_last: 0,
            };
            if sender.send(captured).is_err() {
                return sent;
            }
        }
        count
    }
}

#[derive(Debug)]
struct ManualSession {
    descriptor: VideoCaptureSourceDescriptor,
    sender: FrameSender,
}

impl VideoCaptureSession for ManualSession {
    fn start(&mut self) -> Result<(), CaptureError> {
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        self.sender.lock().unwrap().take();
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.descriptor
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot::default()
    }
}

#[async_trait]
impl VideoCapturePort for ManualCapture {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Ok(vec![descriptor()])
    }

    async fn permission_state(
        &self,
        _kind: PermissionKind,
    ) -> Result<PermissionState, ApplicationError> {
        Ok(PermissionState::Granted)
    }

    async fn open(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        self.opens.fetch_add(1, Ordering::SeqCst);
        let (frames_tx, frames) = bounded(config.frame_queue_capacity);
        let (_events_tx, events) = bounded(config.event_queue_capacity);
        *self.sender.lock().unwrap() = Some(frames_tx);
        Ok(VideoCaptureOpenResult {
            session: Box::new(ManualSession {
                descriptor: source.clone(),
                sender: Arc::clone(&self.sender),
            }),
            frames,
            events,
        })
    }
}

/// A canvas that hands frames on unchanged.
#[derive(Debug)]
struct PassThrough;

impl FrameConverter for PassThrough {
    fn canvas(&self) -> CanvasFormat {
        CANVAS
    }

    fn convert(&mut self, frame: &VideoFrame) -> Result<VideoFrame, CompositorError> {
        Ok(frame.clone())
    }
}

/// The `avcC` of every fake H.264 stream.
pub(crate) const AVCC: &[u8] = &[
    0x01, 0x42, 0xC0, 0x1E, 0xFF, 0xE1, 0x00, 0x04, 0x67, 0x42, 0xC0, 0x1E, 0x01, 0x00, 0x02, 0x68,
    0xCE,
];

/// The payload of a fake frame captured at `time`, which its last eight
/// bytes say: what an output sends is known by it whatever its times are.
fn frame_data(keyframe: bool, time: Timestamp) -> Bytes {
    let mut data = if keyframe {
        vec![0x65; 4096]
    } else {
        vec![0x41; 512]
    };
    let said = data.len() - 8;
    data[said..].copy_from_slice(&captured_bytes(time));
    Bytes::from(data)
}

fn captured_bytes(time: Timestamp) -> [u8; 8] {
    time.as_nanos().unwrap_or(i64::MAX).to_le_bytes()
}

/// When the content of a fake video or audio packet was captured, in
/// nanoseconds of the media clock: its last eight bytes.
fn captured_ns(packet: &EncodedPacket) -> i64 {
    packet
        .data
        .last_chunk()
        .map_or(i64::MAX, |bytes| i64::from_le_bytes(*bytes))
}

/// One packet per frame, a keyframe every [`GOP`] frames or on request.
#[derive(Debug)]
struct FakeEncoder {
    config: VideoEncoderConfig,
    pending: Vec<EncodedPacket>,
    frames: i64,
    requested: bool,
    /// Frames it encodes before it fails, as a lost device does.
    fail_after: Option<i64>,
    /// Where its rate switches go, shared with [`FakeEncoding`].
    switches: Arc<Mutex<Vec<Switched>>>,
    /// Whether it refuses to switch its rate, as rav1e does.
    refuses_switch: bool,
    /// The frame whose packet repeats the time of the one before it, as
    /// a broken encoder or rebase does.
    repeat_time_at: Option<i64>,
    /// Time of the last packet it made.
    last_time: Option<Timestamp>,
    /// Newest packets it keeps until it is flushed or fed more.
    held: usize,
}

/// A rate switch a fake encoder made: before frame `frame`, to `mode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Switched {
    pub(crate) frame: i64,
    pub(crate) mode: RateControlMode,
    pub(crate) keyframe: bool,
}

impl VideoEncoder for FakeEncoder {
    fn feed(&mut self, frame: &VideoFrame) -> Result<(), EncoderError> {
        if self.fail_after.is_some_and(|after| self.frames >= after) {
            return Err(EncoderError::DeviceLost);
        }
        let keyframe = self.frames % GOP == 0 || self.requested;
        let time = match self.last_time {
            Some(last) if self.repeat_time_at == Some(self.frames) => last,
            _ => frame.pts(),
        };
        self.last_time = Some(time);
        self.requested = false;
        self.frames += 1;
        let data = frame_data(keyframe, time);
        self.pending.push(EncodedPacket {
            video_codec: Some(self.config.codec),
            framing: if self.config.codec == VideoCodec::Av1 {
                PacketFraming::Obu
            } else {
                PacketFraming::LengthPrefixed4
            },
            data,
            pts: time,
            dts: time,
            is_keyframe: keyframe,
        });
        Ok(())
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        let ready = self.pending.len().saturating_sub(self.held);
        out.extend(self.pending.drain(..ready));
        Ok(())
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        out.append(&mut self.pending);
        Ok(())
    }

    fn request_keyframe(&mut self) {
        self.requested = true;
    }

    fn config(&self) -> &VideoEncoderConfig {
        &self.config
    }

    fn switch_rate(&mut self, mode: RateControlMode, keyframe: bool) -> Result<(), EncoderError> {
        if self.refuses_switch {
            return Err(EncoderError::UnsupportedConfig("no rate switch".into()));
        }
        self.config.rate_control = mode;
        self.requested |= keyframe;
        self.switches.lock().unwrap().push(Switched {
            frame: self.frames,
            mode,
            keyframe,
        });
        Ok(())
    }

    fn codec_config(&self) -> Option<Bytes> {
        Some(Bytes::from_static(AVCC))
    }
}

/// Opens [`FakeEncoder`]s.
#[derive(Debug, Default)]
pub(crate) struct FakeEncoding {
    /// Encoders opened.
    pub(crate) opens: AtomicUsize,
    /// Frames each encoder opened from now on encodes before it fails;
    /// `None`, the default, never fails.
    pub(crate) fail_after: Mutex<Option<i64>>,
    /// Every rate switch of the encoders opened, in order.
    pub(crate) switches: Arc<Mutex<Vec<Switched>>>,
    /// Whether the encoders opened from now on refuse to switch.
    pub(crate) refuse_switch: AtomicBool,
    /// The frame whose packet the encoders opened from now on stamp with
    /// the previous packet's time; `None`, the default, never.
    pub(crate) repeat_time_at: Mutex<Option<i64>>,
    /// Audio encoders opened.
    pub(crate) audio_opens: AtomicUsize,
    /// Frames the video encoders opened from now on hold, as one with a
    /// lookahead or several frames in flight does; none by default.
    pub(crate) held_frames: AtomicUsize,
    /// Blocks the audio encoders opened from now on hold.
    pub(crate) held_blocks: AtomicUsize,
}

impl FakeEncoding {
    /// The rate switches so far.
    pub(crate) fn switched(&self) -> Vec<Switched> {
        self.switches.lock().unwrap().clone()
    }
}

#[async_trait]
impl EncodingPort for FakeEncoding {
    async fn describe_backends(&self) -> Result<Vec<BackendDescriptor>, ApplicationError> {
        Ok(Vec::new())
    }

    async fn open_video_encoder(
        &self,
        _backend: &BackendId,
        config: VideoEncoderConfig,
    ) -> Result<Box<dyn VideoEncoder + Send>, EncoderError> {
        self.opens.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(FakeEncoder {
            config,
            pending: Vec::new(),
            frames: 0,
            requested: false,
            fail_after: *self.fail_after.lock().unwrap(),
            switches: Arc::clone(&self.switches),
            refuses_switch: self.refuse_switch.load(Ordering::SeqCst),
            repeat_time_at: *self.repeat_time_at.lock().unwrap(),
            last_time: None,
            held: self.held_frames.load(Ordering::SeqCst),
        }))
    }

    async fn open_audio_encoder(
        &self,
        _backend: &BackendId,
        config: AudioEncoderConfig,
    ) -> Result<Box<dyn AudioEncoder + Send>, EncoderError> {
        self.audio_opens.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(EchoAudio {
            config,
            pending: Vec::new(),
            held: self.held_blocks.load(Ordering::SeqCst),
        }))
    }
}

/// One packet per block it is given, presented at the block's time: the
/// block's samples per channel, then its first sample's bits, which the
/// fake engine sets to its tap's [`tap_tag`], then [`captured_bytes`].
#[derive(Debug)]
struct EchoAudio {
    config: AudioEncoderConfig,
    pending: Vec<EncodedPacket>,
    /// Newest packets it keeps until it is flushed or fed more.
    held: usize,
}

impl AudioEncoder for EchoAudio {
    fn feed(&mut self, frame: &AudioFrame) -> Result<(), EncoderError> {
        let mut data = frame.samples_per_channel.to_le_bytes().to_vec();
        data.extend_from_slice(frame.data.get(..4).unwrap_or(&[0; 4]));
        data.extend_from_slice(&captured_bytes(frame.pts));
        self.pending.push(EncodedPacket {
            video_codec: None,
            framing: PacketFraming::Raw,
            data: Bytes::from(data),
            pts: frame.pts,
            dts: frame.pts,
            is_keyframe: true,
        });
        Ok(())
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        let ready = self.pending.len().saturating_sub(self.held);
        out.extend(self.pending.drain(..ready));
        Ok(())
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        out.append(&mut self.pending);
        Ok(())
    }

    fn config(&self) -> &AudioEncoderConfig {
        &self.config
    }

    fn codec_config(&self) -> Option<Bytes> {
        Some(Bytes::from_static(&[0x11, 0x90]))
    }

    fn delay_samples(&self) -> u32 {
        0
    }
}

/// Samples per channel of each block the fake taps deliver: 10 ms.
pub(crate) const AUDIO_BLOCK: i64 = 480;

/// The value every sample of a fake tap's blocks holds, so that an
/// encoded packet says which mix it came from: 1 to 99 for a track, 101
/// up for a bus, 201 up for a destination's own mix.
pub(crate) fn tap_tag(tap: TapId) -> f32 {
    let (base, raw) = match tap {
        TapId::Track(id) => (0, id.get()),
        TapId::Bus(id) => (100, id.get()),
        TapId::Destination(id) => (200, id.get()),
        TapId::Master => (300, 0),
        TapId::Input(key) => (400, key.0),
    };
    // Small identifiers in tests: exact in an f32.
    #[allow(clippy::cast_precision_loss)]
    let tag = (base + raw) as f32;
    tag
}

/// An engine whose taps deliver the blocks the test feeds, stereo at
/// 48 kHz, stamped from zero; every sample of a tap's blocks is its
/// [`tap_tag`].
#[derive(Debug, Default)]
pub(crate) struct FakeEngine {
    taps: Mutex<Vec<(f32, Sender<CapturedAudioFrame>)>>,
    /// Samples fed to every tap so far.
    fed: AtomicI64,
}

impl FakeEngine {
    /// Feed every open tap blocks until `samples` per channel are fed.
    pub(crate) fn feed_until(&self, samples: i64) {
        let taps = self.taps.lock().unwrap();
        while self.fed.load(Ordering::SeqCst) < samples {
            let at = self.fed.fetch_add(AUDIO_BLOCK, Ordering::SeqCst);
            let pts = Timestamp::new(at, 48_000);
            for (tag, tap) in taps.iter() {
                let samples = usize::try_from(AUDIO_BLOCK).unwrap() * 2;
                let data: Vec<u8> = std::iter::repeat_n(tag.to_le_bytes(), samples)
                    .flatten()
                    .collect();
                let frame = CapturedAudioFrame {
                    frame: AudioFrame {
                        format: SampleFormat::F32Interleaved,
                        layout: ChannelLayout::Stereo,
                        sample_rate: 48_000,
                        samples_per_channel: u32::try_from(AUDIO_BLOCK).unwrap(),
                        data: Arc::from(data),
                        pts,
                    },
                    source: CaptureSourceId::new("fake-tap"),
                    capture_pts: pts,
                    dropped_since_last: 0,
                };
                let _ = tap.send(frame);
            }
        }
    }

    /// Taps opened so far.
    pub(crate) fn taps(&self) -> usize {
        self.taps.lock().unwrap().len()
    }
}

#[derive(Debug)]
struct Silent;

impl AudioMeterSource for Silent {
    fn read(&self, out: &mut Vec<MeterReading>) {
        out.clear();
    }
}

impl AudioEnginePort for FakeEngine {
    fn apply(&self, _plan: MixPlan) -> Result<(), AudioEngineError> {
        Ok(())
    }

    fn open_tap(&self, tap: TapId, _config: TapConfig) -> Result<AudioTapStream, AudioEngineError> {
        let (sender, frames) = bounded(4_096);
        self.taps.lock().unwrap().push((tap_tag(tap), sender));
        Ok(AudioTapStream {
            tap,
            sample_rate: 48_000,
            layout: ChannelLayout::Stereo,
            frames,
        })
    }

    fn meters(&self) -> Arc<dyn AudioMeterSource> {
        Arc::new(Silent)
    }

    fn metrics(&self) -> AudioEngineMetrics {
        AudioEngineMetrics::default()
    }

    fn endpoints(&self) -> Result<Vec<AudioEndpointInfo>, AudioDeviceError> {
        Ok(Vec::new())
    }
}

/// The audio a [`FakeLauncher`] gives each pipeline: `tracks` stereo
/// AAC tracks at 160 kbps reading the taps of tracks 1 to `tracks`, the
/// first `recorded` recorded, `streamed` streamed; or, with `plan`, the
/// tracks of that plan.
#[derive(Debug)]
pub(crate) struct FakeAudio {
    pub(crate) engine: Arc<FakeEngine>,
    pub(crate) tracks: usize,
    pub(crate) recorded: usize,
    pub(crate) streamed: Option<usize>,
    /// The stream's tracks per destination ([`ProgramAudio::routed`]).
    pub(crate) routed: Option<StreamAudio>,
    /// Tracks in place of the `tracks` default ones.
    pub(crate) plan: Option<Vec<AudioTrackPlan>>,
}

impl FakeAudio {
    /// The program audio a pipeline of this launcher gets.
    pub(crate) fn program_for_tests(&self, encoding: &Arc<FakeEncoding>) -> ProgramAudio {
        self.program(encoding)
    }

    fn program(&self, encoding: &Arc<FakeEncoding>) -> ProgramAudio {
        use crate::services::recording_audio::{
            AudioRecordingPlan, RecordingAudio, AAC_FRAME_SAMPLES,
        };
        let tracks = self.plan.clone().unwrap_or_else(|| {
            (1..=self.tracks)
                .map(|number| AudioTrackPlan {
                    tap: TapId::Track(AudioTrackId::from_raw(u64::try_from(number).unwrap())),
                    name: format!("Track {number}"),
                    language: *b"und",
                    default: number == 1,
                    encoder: AudioEncoderConfig {
                        codec: AudioCodec::Aac,
                        sample_rate: 48_000,
                        channels: 2,
                        bitrate_kbps: 160,
                    },
                    frame_samples: AAC_FRAME_SAMPLES,
                })
                .collect()
        });
        ProgramAudio {
            audio: RecordingAudio {
                plan: AudioRecordingPlan::new(BackendId::new("fake"), tracks),
                engine: Arc::clone(&self.engine) as Arc<dyn AudioEnginePort>,
                hub: Arc::new(AudioEncodeHub::new(
                    Arc::clone(encoding) as Arc<dyn EncodingPort>
                )),
            },
            recorded: self.recorded,
            streamed: self.streamed,
            routed: self.routed.clone(),
            kept: Vec::new(),
        }
    }
}

/// What one fake file holds: `(dts ticks, keyframe)` per packet.
pub(crate) type Written = Arc<Mutex<Vec<(i64, bool)>>>;

/// One audio packet as a fake output saw it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct AudioSeen {
    /// The track, in the container's numbering.
    pub(crate) track: TrackIndex,
    /// Presentation time, in samples.
    pub(crate) pts: i64,
    /// Samples per channel it carries.
    pub(crate) samples: i64,
    /// The [`tap_tag`] of the mix it was encoded from.
    pub(crate) tag: f32,
    /// Where its bytes are: equal for two outputs that hold the same
    /// encoded packet, not a copy.
    pub(crate) bytes: usize,
}

impl AudioSeen {
    fn of(track: TrackIndex, packet: &EncodedPacket) -> Self {
        let samples = packet
            .data
            .get(..4)
            .and_then(|bytes| bytes.try_into().ok())
            .map_or(0, |bytes| i64::from(u32::from_le_bytes(bytes)));
        let tag = packet
            .data
            .get(4..8)
            .and_then(|bytes| bytes.try_into().ok())
            .map_or(0.0, f32::from_le_bytes);
        Self {
            track,
            pts: packet.pts.ticks,
            samples,
            tag,
            bytes: packet.data.as_ptr() as usize,
        }
    }
}

/// What the audio tracks of one fake file hold, in the order written.
pub(crate) type AudioWritten = Arc<Mutex<Vec<AudioSeen>>>;

#[derive(Debug)]
struct KeepingWriter {
    written: Written,
    contents: Arc<Mutex<Vec<i64>>>,
    audio: AudioWritten,
}

impl ContainerWriter for KeepingWriter {
    fn write_packet(&mut self, track: TrackIndex, packet: &EncodedPacket) -> Result<(), MuxError> {
        if track == 0 {
            self.written
                .lock()
                .unwrap()
                .push((packet.dts.ticks, packet.is_keyframe));
            self.contents.lock().unwrap().push(captured_ns(packet));
        } else {
            self.audio
                .lock()
                .unwrap()
                .push(AudioSeen::of(track, packet));
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<MuxSummary, MuxError> {
        let samples = self.written.lock().unwrap().len() as u64;
        Ok(MuxSummary {
            samples,
            ..MuxSummary::default()
        })
    }

    fn checkpoint(&self) -> Checkpoint {
        Checkpoint::default()
    }

    fn sync(&mut self) -> Result<(), MuxError> {
        Ok(())
    }
}

/// A muxer that keeps what each file received.
#[derive(Debug, Default)]
pub(crate) struct KeepingMuxing {
    files: Mutex<Vec<Written>>,
    audio: Mutex<Vec<AudioWritten>>,
    tracks: Mutex<Vec<Vec<TrackConfig>>>,
    /// When the content of every picture written was captured, in
    /// nanoseconds, whatever the file.
    pub(crate) contents: Arc<Mutex<Vec<i64>>>,
}

impl KeepingMuxing {
    /// The audio packets file `index` received so far.
    pub(crate) fn audio(&self, index: usize) -> Vec<AudioSeen> {
        self.audio.lock().unwrap()[index].lock().unwrap().clone()
    }

    /// The tracks file `index` was opened with.
    pub(crate) fn tracks(&self, index: usize) -> Vec<TrackConfig> {
        self.tracks.lock().unwrap()[index].clone()
    }

    /// What file `index` (from 0, in opening order) received so far.
    pub(crate) fn file(&self, index: usize) -> Vec<(i64, bool)> {
        self.files.lock().unwrap()[index].lock().unwrap().clone()
    }

    /// Packets file `index` received so far.
    pub(crate) fn len(&self, index: usize) -> usize {
        self.files
            .lock()
            .unwrap()
            .get(index)
            .map_or(0, |file| file.lock().unwrap().len())
    }

    /// Files opened.
    pub(crate) fn opened(&self) -> usize {
        self.files.lock().unwrap().len()
    }
}

impl MuxingPort for KeepingMuxing {
    fn supported_containers(&self) -> Vec<Container> {
        vec![Container::FMp4]
    }

    fn open(
        &self,
        _container: Container,
        tracks: Vec<TrackConfig>,
        _sink: MuxSink,
    ) -> Result<Box<dyn ContainerWriter>, MuxError> {
        let written = Written::default();
        let audio = AudioWritten::default();
        self.files.lock().unwrap().push(Arc::clone(&written));
        self.audio.lock().unwrap().push(Arc::clone(&audio));
        self.tracks.lock().unwrap().push(tracks);
        Ok(Box::new(KeepingWriter {
            written,
            contents: Arc::clone(&self.contents),
            audio,
        }))
    }
}

/// Starts fake pipelines over one [`ManualCapture`] and one
/// [`FakeEncoding`], and remembers what each launch was for.
#[derive(Debug)]
pub(crate) struct FakeLauncher {
    pub(crate) capture: Arc<ManualCapture>,
    pub(crate) encoding: Arc<FakeEncoding>,
    codec: VideoCodec,
    setup: Result<String, String>,
    /// The rate of every launch, in order.
    pub(crate) rates: Mutex<Vec<ProgramRate>>,
    /// The audio of every pipeline launched, if any.
    pub(crate) audio: Option<FakeAudio>,
    /// Whether it tells the pipeline the rate of each output, so that the
    /// encoder can switch (ADR-0090).
    pub(crate) switches: bool,
    /// The most an encoder that cannot switch streams at, when it says
    /// it before a start, as the software encoder does.
    starts_at: Option<u32>,
    /// The clock its pipelines run on: the system's by default, a manual
    /// one for tests that place a pause on the frames' grid.
    pub(crate) clock: Option<Arc<ManualMediaClock>>,
    /// Whether its pipelines say how a clip is encoded (ADR-0301).
    pub(crate) clips: bool,
    /// What channels that keep sources live mix in
    /// ([`ProgramAudio::kept`]).
    pub(crate) kept: Vec<KeptMix>,
    /// The hub every pipeline encodes its audio through, as in the app.
    hub: OnceLock<Arc<AudioEncodeHub>>,
    /// Whether the picture and the sound of a pipeline launched now would
    /// differ from the last one's; `None`: not known.
    pub(crate) changed: Mutex<Option<(bool, bool)>>,
    /// Why a stream may not join what was launched.
    pub(crate) refusal: Mutex<Option<String>>,
    /// What tells its pipelines to show the game.
    pub(crate) game: Option<Arc<GamePicture>>,
}

/// The rate control of the fake launcher's encoder for `rate`.
pub(crate) fn fake_rate(rate: ProgramRate) -> RateControlMode {
    match rate {
        ProgramRate::Recording => RateControlMode::ConstantQuality { quality: 23 },
        ProgramRate::Stream { max_kbps } => RateControlMode::ConstantBitrate {
            bitrate_kbps: max_kbps.unwrap_or(6_000),
            buffer_ms: 2_000,
        },
    }
}

impl FakeLauncher {
    /// A launcher encoding `codec`.
    pub(crate) fn new(codec: VideoCodec) -> Self {
        Self {
            capture: Arc::default(),
            encoding: Arc::default(),
            codec,
            setup: Ok("Test pattern.".into()),
            rates: Mutex::default(),
            audio: None,
            switches: true,
            starts_at: None,
            clock: None,
            clips: false,
            kept: Vec::new(),
            hub: OnceLock::new(),
            changed: Mutex::default(),
            refusal: Mutex::default(),
            game: None,
        }
    }

    /// A launcher encoding H.264 with the audio of `audio`.
    pub(crate) fn with_audio(audio: FakeAudio) -> Self {
        Self {
            audio: Some(audio),
            ..Self::new(VideoCodec::H264)
        }
    }

    /// A launcher encoding AV1 at a rate it cannot switch, saying before
    /// a start that it streams at `starts_at` at most, if anything.
    pub(crate) fn that_never_switches(starts_at: Option<u32>) -> Self {
        Self {
            switches: false,
            starts_at,
            ..Self::new(VideoCodec::Av1)
        }
    }

    /// A launcher that cannot capture anything.
    pub(crate) fn unavailable(reason: &str) -> Self {
        Self {
            setup: Err(reason.into()),
            ..Self::new(VideoCodec::H264)
        }
    }

    /// Launches so far.
    pub(crate) fn launches(&self) -> Vec<ProgramRate> {
        self.rates.lock().unwrap().clone()
    }
}

impl ProgramLauncher for FakeLauncher {
    fn setup(&self) -> Result<String, String> {
        self.setup.clone()
    }

    fn rate_control(&self, rate: ProgramRate) -> Option<RateControlMode> {
        self.switches.then(|| fake_rate(rate))
    }

    fn start_rate(&self, rate: ProgramRate) -> Option<RateControlMode> {
        match (rate, self.starts_at) {
            (ProgramRate::Stream { max_kbps }, Some(most)) => {
                Some(fake_rate(ProgramRate::Stream {
                    max_kbps: Some(max_kbps.map_or(most, |max| max.min(most))),
                }))
            }
            _ => self.rate_control(rate),
        }
    }

    fn picture_changed(&self) -> Option<bool> {
        self.changed.lock().unwrap().map(|(picture, _)| picture)
    }

    fn stream_refusal(&self) -> Option<String> {
        self.refusal.lock().unwrap().clone()
    }

    fn game_picture(&self) -> Option<Arc<GamePicture>> {
        self.game.clone()
    }

    fn sound_changed(&self) -> Option<bool> {
        self.changed.lock().unwrap().map(|(_, sound)| sound)
    }

    /// Its own codec, and AV1 for an encode of its own.
    fn stream_codecs(&self) -> Vec<VideoCodec> {
        vec![self.codec, VideoCodec::Av1]
    }

    fn launch(&self, rate: ProgramRate) -> Result<ProgramPipeline, String> {
        self.rates.lock().unwrap().push(rate);
        if let Some(changed) = self.changed.lock().unwrap().as_mut() {
            *changed = (false, false);
        }
        let rate_control = fake_rate(rate);
        let plan = ProgramPlan {
            source: descriptor(),
            capture: VideoCaptureConfig {
                frame_rate: FrameRate::FPS_30,
                frame_queue_capacity: 4,
                ..VideoCaptureConfig::default()
            },
            encoder_backend: BackendId::new("fake"),
            encoder: VideoEncoderConfig {
                codec: self.codec,
                input_pixel_format: CANVAS.pixel_format,
                width: CANVAS.width,
                height: CANVAS.height,
                frame_rate: FrameRate::FPS_30,
                color_space: CANVAS.color_space,
                rate_control,
                gop: GopConfig {
                    keyframe_interval_frames: u32::try_from(GOP).unwrap(),
                    max_b_frames: 0,
                    scene_cut_detection: false,
                },
                preset: QualityPreset::Balanced,
                latency: LatencyMode::LowLatency,
            },
            repeat_after: None,
            nal_framing: NalFraming::LengthPrefixed,
            packet_queue_capacity: 8,
            drain_timeout: Duration::from_secs(5),
        };
        let audio = self
            .audio
            .as_ref()
            .map(|audio| audio.program(&self.encoding))
            .map(|mut program| {
                program.audio.hub = Arc::clone(self.hub.get_or_init(|| program.audio.hub.clone()));
                program.kept.clone_from(&self.kept);
                program
            });
        let clock: Arc<dyn MediaClock> = match &self.clock {
            Some(clock) => Arc::clone(clock) as Arc<dyn MediaClock>,
            None => Arc::new(SystemMediaClock::new()),
        };
        block_on(ProgramPipeline::start_with_audio(
            plan,
            audio,
            clock,
            self.capture.as_ref(),
            self.encoding.as_ref(),
            Box::new(PassThrough),
        ))
        .map(|pipeline| {
            if !self.clips {
                return pipeline;
            }
            let encoding = Arc::clone(&self.encoding);
            pipeline.with_clip_video(Arc::new(move || {
                Ok(ClipVideoParts {
                    encoding: Arc::clone(&encoding) as Arc<dyn EncodingPort>,
                    converter: Box::new(PassThrough),
                })
            }))
        })
        .map_err(|error| error.to_string())
    }
}

/// What a fake destination received: `(dts ticks, keyframe)` per video
/// packet, per destination, over every connection.
pub(crate) type Received = Arc<Mutex<HashMap<u64, Vec<(i64, bool)>>>>;

/// Destinations by identifier: healthy unless listed as stalled (every
/// send waits until [`LaneTransport::release`] or the abort) or refusing
/// (every connection fails).
#[derive(Debug, Default)]
pub(crate) struct LaneTransport {
    pub(crate) stalled: HashSet<u64>,
    pub(crate) refusing: HashSet<u64>,
    pub(crate) released: Arc<AtomicBool>,
    pub(crate) connects: Mutex<HashMap<u64, usize>>,
    pub(crate) received: Received,
    /// The audio packets of each destination.
    pub(crate) received_audio: Arc<Mutex<HashMap<u64, Vec<AudioSeen>>>>,
    /// Carry two audio tracks per destination rather than one.
    pub(crate) two_audio_tracks: bool,
    pub(crate) contents: Contents,
    /// Destinations whose connection is lost at their next packet.
    pub(crate) dropping: Arc<Mutex<HashSet<u64>>>,
}

/// Whether each packet a destination received is video, and when its
/// content was captured, in nanoseconds of the media clock.
pub(crate) type Contents = Arc<Mutex<HashMap<u64, Vec<(bool, i64)>>>>;

impl LaneTransport {
    /// The audio `destination` received so far.
    pub(crate) fn received_audio(&self, destination: u64) -> Vec<AudioSeen> {
        self.received_audio
            .lock()
            .unwrap()
            .get(&destination)
            .cloned()
            .unwrap_or_default()
    }

    /// What `destination` received after its first `from` packets: whether
    /// each is video, and when its content was captured, in nanoseconds of
    /// the media clock, whatever times it was sent with.
    pub(crate) fn contents(&self, destination: u64, from: usize) -> Vec<(bool, i64)> {
        self.contents
            .lock()
            .unwrap()
            .get(&destination)
            .and_then(|all| all.get(from..))
            .map_or_else(Vec::new, <[_]>::to_vec)
    }

    /// Lose the connection of `destination` at its next packet.
    pub(crate) fn drop_connection(&self, destination: u64) {
        self.dropping.lock().unwrap().insert(destination);
    }

    /// Let stalled destinations send again.
    pub(crate) fn release(&self) {
        self.released.store(true, Ordering::SeqCst);
    }

    /// Connections attempted for `destination`.
    pub(crate) fn connects(&self, destination: u64) -> usize {
        self.connects
            .lock()
            .unwrap()
            .get(&destination)
            .copied()
            .unwrap_or(0)
    }

    /// What `destination` received so far.
    pub(crate) fn received(&self, destination: u64) -> Vec<(i64, bool)> {
        self.received
            .lock()
            .unwrap()
            .get(&destination)
            .cloned()
            .unwrap_or_default()
    }
}

const CAPS: TransportCaps = TransportCaps {
    video: &[VideoCodec::H264, VideoCodec::Av1],
    audio: &[AudioCodec::Aac],
    max_audio_tracks: 1,
};

impl PublishTransport for LaneTransport {
    fn capabilities(&self, protocol: Protocol) -> Option<TransportCaps> {
        let caps = TransportCaps {
            max_audio_tracks: if self.two_audio_tracks { 2 } else { 1 },
            ..CAPS
        };
        matches!(protocol, Protocol::Rtmp | Protocol::Rtmps).then_some(caps)
    }

    fn connect(
        &self,
        target: &PublishTarget,
        _layout: &StreamLayout,
        abort: &AbortSignal,
    ) -> Result<Box<dyn PublishConnection>, PublishError> {
        let destination = target.destination.get();
        *self
            .connects
            .lock()
            .unwrap()
            .entry(destination)
            .or_default() += 1;
        if self.refusing.contains(&destination) {
            return Err(PublishError::retryable(StreamFailure::ConnectionRefused));
        }
        Ok(Box::new(LaneConnection {
            destination,
            stalled: self.stalled.contains(&destination),
            released: Arc::clone(&self.released),
            abort: abort.clone(),
            received: Arc::clone(&self.received),
            received_audio: Arc::clone(&self.received_audio),
            contents: Arc::clone(&self.contents),
            dropping: Arc::clone(&self.dropping),
        }))
    }
}

#[derive(Debug)]
struct LaneConnection {
    destination: u64,
    stalled: bool,
    released: Arc<AtomicBool>,
    abort: AbortSignal,
    received: Received,
    received_audio: Arc<Mutex<HashMap<u64, Vec<AudioSeen>>>>,
    contents: Contents,
    dropping: Arc<Mutex<HashSet<u64>>>,
}

impl PublishConnection for LaneConnection {
    fn send(&mut self, packet: &StreamPacket) -> Result<(), PublishError> {
        if self.stalled {
            while !self.released.load(Ordering::SeqCst) {
                if self.abort.is_aborted() {
                    return Err(PublishError::fatal(StreamFailure::ConnectionLost));
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        if self.dropping.lock().unwrap().remove(&self.destination) {
            return Err(PublishError::retryable(StreamFailure::ConnectionLost));
        }
        self.contents
            .lock()
            .unwrap()
            .entry(self.destination)
            .or_default()
            .push((
                packet.track == crate::ports::streaming::Track::Video,
                captured_ns(&packet.packet),
            ));
        let track = match packet.track {
            crate::ports::streaming::Track::Audio(index) => usize::from(index),
            crate::ports::streaming::Track::Video => 0,
        };
        if packet.track == crate::ports::streaming::Track::Video {
            self.received
                .lock()
                .unwrap()
                .entry(self.destination)
                .or_default()
                .push((packet.packet.dts.ticks, packet.packet.is_keyframe));
        } else {
            self.received_audio
                .lock()
                .unwrap()
                .entry(self.destination)
                .or_default()
                .push(AudioSeen::of(track, &packet.packet));
        }
        Ok(())
    }

    fn service(&mut self) -> Result<(), PublishError> {
        Ok(())
    }

    fn finish(self: Box<Self>) -> Result<(), PublishError> {
        Ok(())
    }

    fn bytes_sent(&self) -> u64 {
        0
    }
}

/// A streaming service over `transport`: one quick retry, 2 s to drain.
pub(crate) fn streaming(transport: Arc<LaneTransport>) -> StreamingService {
    StreamingService::new(
        transport,
        StreamingConfig {
            reconnect: ReconnectPolicy {
                initial_delay: Duration::from_millis(10),
                max_delay: Duration::from_millis(20),
                max_attempts: 1,
            },
            status_interval: Duration::from_millis(50),
            idle_interval: Duration::from_millis(10),
            ..StreamingConfig::DEFAULT
        },
    )
    .with_jitter(Arc::new(FixedJitter(u16::MAX)))
}
