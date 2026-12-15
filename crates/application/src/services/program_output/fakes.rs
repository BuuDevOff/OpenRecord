//! Fakes of the program pipeline's ports, for the tests of the program
//! outputs and of the Go Live service: frames fed by hand, a pass-through
//! canvas, an encoder that makes a keyframe every [`GOP`] frames or on
//! request, a muxer that keeps what it wrote, and a stream transport whose
//! destinations are healthy, stalled until released, or refusing.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use bytes::Bytes;
use crossbeam_channel::{bounded, Sender};
use futures::executor::block_on;
use openrecord_domain::stream::{Protocol, ReconnectPolicy};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, SystemMediaClock, VideoFrame};

use super::{ProgramLauncher, ProgramPipeline, ProgramPlan, ProgramRate};
use crate::errors::ApplicationError;
use crate::ports::capture::{
    CaptureError, CaptureSourceId, CapturedVideoFrame, PermissionKind, PermissionState,
    VideoCaptureConfig, VideoCaptureMetricsSnapshot, VideoCaptureOpenResult, VideoCapturePort,
    VideoCaptureSession, VideoCaptureSourceDescriptor, VideoSourceKind,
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
use crate::services::destinations::PublishTarget;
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
}

impl ManualCapture {
    /// Send `count` frames on the 30 fps grid, each blocking while the
    /// pipeline is full. Returns how many were sent before the capture
    /// closed.
    pub(crate) fn feed(&self, count: i64) -> i64 {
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
            let captured = CapturedVideoFrame {
                frame,
                source: CaptureSourceId::new("test:manual"),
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

const KEY_DATA: [u8; 4096] = [0x65; 4096];
const INTER_DATA: [u8; 512] = [0x41; 512];

/// One packet per frame, a keyframe every [`GOP`] frames or on request.
#[derive(Debug)]
struct FakeEncoder {
    config: VideoEncoderConfig,
    pending: Vec<EncodedPacket>,
    frames: i64,
    requested: bool,
    /// Frames it encodes before it fails, as a lost device does.
    fail_after: Option<i64>,
}

impl VideoEncoder for FakeEncoder {
    fn feed(&mut self, frame: &VideoFrame) -> Result<(), EncoderError> {
        if self.fail_after.is_some_and(|after| self.frames >= after) {
            return Err(EncoderError::DeviceLost);
        }
        let keyframe = self.frames % GOP == 0 || self.requested;
        self.requested = false;
        self.frames += 1;
        let data = if keyframe {
            Bytes::from_static(&KEY_DATA)
        } else {
            Bytes::from_static(&INTER_DATA)
        };
        self.pending.push(EncodedPacket {
            video_codec: Some(self.config.codec),
            framing: if self.config.codec == VideoCodec::Av1 {
                PacketFraming::Obu
            } else {
                PacketFraming::LengthPrefixed4
            },
            data,
            pts: frame.pts(),
            dts: frame.pts(),
            is_keyframe: keyframe,
        });
        Ok(())
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        out.append(&mut self.pending);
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
        }))
    }

    async fn open_audio_encoder(
        &self,
        _backend: &BackendId,
        _config: AudioEncoderConfig,
    ) -> Result<Box<dyn AudioEncoder + Send>, EncoderError> {
        Err(EncoderError::UnsupportedConfig("no audio".into()))
    }
}

/// What one fake file holds: `(dts ticks, keyframe)` per packet.
pub(crate) type Written = Arc<Mutex<Vec<(i64, bool)>>>;

#[derive(Debug)]
struct KeepingWriter {
    written: Written,
}

impl ContainerWriter for KeepingWriter {
    fn write_packet(&mut self, _track: TrackIndex, packet: &EncodedPacket) -> Result<(), MuxError> {
        self.written
            .lock()
            .unwrap()
            .push((packet.dts.ticks, packet.is_keyframe));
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
}

impl KeepingMuxing {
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
        _tracks: Vec<TrackConfig>,
        _sink: MuxSink,
    ) -> Result<Box<dyn ContainerWriter>, MuxError> {
        let written = Written::default();
        self.files.lock().unwrap().push(Arc::clone(&written));
        Ok(Box::new(KeepingWriter { written }))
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

    fn launch(&self, rate: ProgramRate) -> Result<ProgramPipeline, String> {
        self.rates.lock().unwrap().push(rate);
        let rate_control = match rate {
            ProgramRate::Recording => RateControlMode::ConstantQuality { quality: 23 },
            ProgramRate::Stream { max_kbps } => RateControlMode::ConstantBitrate {
                bitrate_kbps: max_kbps.unwrap_or(6_000),
                buffer_ms: 2_000,
            },
        };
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
        block_on(ProgramPipeline::start(
            plan,
            Arc::new(SystemMediaClock::new()),
            self.capture.as_ref(),
            self.encoding.as_ref(),
            Box::new(PassThrough),
        ))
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
}

impl LaneTransport {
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
        matches!(protocol, Protocol::Rtmp | Protocol::Rtmps).then_some(CAPS)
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
        self.received
            .lock()
            .unwrap()
            .entry(self.destination)
            .or_default()
            .push((packet.packet.dts.ticks, packet.packet.is_keyframe));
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
