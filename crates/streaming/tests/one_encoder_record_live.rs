//! Record and Go Live on one capture and one encoder (TASK.md 9.6c,
//! ADR-0090, ADR-0262), end to end over loopback: the program pipeline of
//! the application (fake capture, pass-through canvas, a fake H.264
//! encoder whose every packet is unique) feeds a recording (a muxer that
//! keeps the bytes it was given) and a stream, through `StreamingService`
//! and `RtmpTransport`, to an in-process RTMP server.
//!
//! - Record then Go Live, and Go Live then Record: the sharing check
//!   places the recording on the program, one capture and one encoder
//!   serve both, the file and the wire hold the same packets byte for
//!   byte while both run, and stopping either one leaves the other
//!   running.
//! - An encoder that cannot switch its rate: the check gives the
//!   recording an encoder of its own, and the stream keeps its own.
#![allow(clippy::too_many_lines)]

// The benchmark reads the app's log for what a run lost (ADR-0326): these
// tests check it reads the lines the pipeline and the stream really log.
#[allow(dead_code)]
#[path = "../../../tests/examples/bench/results.rs"]
mod results;
#[allow(dead_code)]
#[path = "../../../tests/src/bench.rs"]
mod stats;
mod support;

use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use bytes::Bytes;
use crossbeam_channel::{bounded, Sender};
use futures::executor::block_on;
use openrecord_application::ports::capture::{
    CaptureError, CaptureSourceId, CapturedVideoFrame, PermissionKind, PermissionState,
    VideoCaptureConfig, VideoCaptureMetricsSnapshot, VideoCaptureOpenResult, VideoCapturePort,
    VideoCaptureSession, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use openrecord_application::ports::compositor::{CanvasFormat, CompositorError, FrameConverter};
use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::encoding::{
    AudioEncoder, AudioEncoderConfig, BackendDescriptor, BackendId, EncodedPacket, EncoderError,
    EncodingPort, GopConfig, LatencyMode, PacketFraming, QualityPreset, RateControlMode,
    VideoCodec, VideoEncoder, VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{
    Checkpoint, Container, ContainerWriter, MuxError, MuxSink, MuxSummary, MuxingPort, TrackConfig,
    TrackIndex,
};
use openrecord_application::ports::streaming::{LinkStatus, NalFraming, StreamStatusPort};
use openrecord_application::services::destinations::{PublishTarget, ResolvedTarget};
use openrecord_application::services::encoder_profiles::{
    place_recording, RecordingPlacement, RecordingVideo, SharingMismatch, VideoProfile,
};
use openrecord_application::services::mux_loop::SyncPolicy;
use openrecord_application::services::program_output::{
    ProgramLauncher, ProgramOutputs, ProgramPipeline, ProgramPlan, ProgramRate, RecordingTarget,
};
use openrecord_application::services::recording::RecordingOutput;
use openrecord_application::services::streaming::{StreamingConfig, StreamingService};
use openrecord_application::ApplicationError;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::recording::RecordingState;
use openrecord_domain::stream::Protocol;
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, SystemMediaClock, VideoFrame};
use openrecord_streaming::{RtmpTransport, TlsTrust};

use support::fake_rtmp::{Behavior, FakeRtmp, Session};
use support::{config, AVCC, KEY};

const DESTINATION: u64 = 1;

/// Frames between scheduled keyframes: half a second at 30 fps.
const GOP: i64 = 15;

/// The stream's rate cap.
const STREAM_KBPS: u32 = 4_000;

/// How long any wait may take on a loaded machine.
const PATIENCE: Duration = Duration::from_secs(60);

const CANVAS: CanvasFormat = CanvasFormat {
    width: 1280,
    height: 720,
    pixel_format: PixelFormat::Nv12,
    color_space: ColorSpace::BT709_SDR,
};

// --- capture: frames fed by the test, on the 30 fps grid -----------------

type FrameSender = Arc<Mutex<Option<Sender<CapturedVideoFrame>>>>;

#[derive(Debug, Default)]
struct ManualCapture {
    sender: FrameSender,
    next: AtomicI64,
    opens: AtomicUsize,
}

impl ManualCapture {
    /// Send one frame, blocking while the pipeline is full.
    fn feed_one(&self) -> bool {
        let Some(sender) = self.sender.lock().unwrap().clone() else {
            return false;
        };
        let index = self.next.fetch_add(1, Ordering::SeqCst);
        let pts = FrameRate::FPS_30.pts(index);
        let frame = VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width: 1,
            height: 1,
            stride: 4,
            data: Arc::from(vec![0_u8; 4].into_boxed_slice()),
            color_space: ColorSpace::SRGB,
            pts,
        };
        sender
            .send(CapturedVideoFrame {
                frame,
                source: CaptureSourceId::new("test:manual"),
                capture_pts: pts,
                dropped_since_last: 0,
            })
            .is_ok()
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

// --- encoder: one length-prefixed slice per picture, each unique ---------

/// One picture as an H.264 encoder writing 4-byte lengths hands it out:
/// one slice NAL unit carrying `index`, so no two packets are equal.
fn numbered_slice(index: i64, keyframe: bool) -> Vec<u8> {
    let size = if keyframe { 2_048 } else { 256 } + usize::try_from(index % 97).unwrap();
    let mut nal = vec![if keyframe { 0x65 } else { 0x41 }];
    nal.extend_from_slice(&index.to_be_bytes());
    nal.extend(std::iter::repeat_n(
        u8::try_from(index % 251).unwrap(),
        size,
    ));
    let mut data = u32::try_from(nal.len()).unwrap().to_be_bytes().to_vec();
    data.extend_from_slice(&nal);
    data
}

#[derive(Debug)]
struct NumberedH264 {
    config: VideoEncoderConfig,
    pending: Vec<EncodedPacket>,
    frames: i64,
    requested: bool,
    switches: Arc<AtomicUsize>,
}

impl VideoEncoder for NumberedH264 {
    fn feed(&mut self, frame: &VideoFrame) -> Result<(), EncoderError> {
        let keyframe = self.frames % GOP == 0 || self.requested;
        self.requested = false;
        self.pending.push(EncodedPacket {
            video_codec: Some(VideoCodec::H264),
            framing: PacketFraming::LengthPrefixed4,
            data: Bytes::from(numbered_slice(self.frames, keyframe)),
            pts: frame.pts(),
            dts: frame.pts(),
            is_keyframe: keyframe,
        });
        self.frames += 1;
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

    fn switch_rate(&mut self, mode: RateControlMode, keyframe: bool) -> Result<(), EncoderError> {
        self.config.rate_control = mode;
        self.requested |= keyframe;
        self.switches.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn codec_config(&self) -> Option<Bytes> {
        Some(Bytes::from_static(AVCC))
    }
}

/// Opens [`NumberedH264`] encoders and counts them.
#[derive(Debug, Default)]
struct FakeEncoding {
    opens: AtomicUsize,
    switches: Arc<AtomicUsize>,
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
        Ok(Box::new(NumberedH264 {
            config,
            pending: Vec::new(),
            frames: 0,
            requested: false,
            switches: Arc::clone(&self.switches),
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

// --- muxer: keeps the bytes of every packet written ----------------------

type Written = Arc<Mutex<Vec<(bool, Bytes)>>>;

#[derive(Debug)]
struct KeepingWriter(Written);

impl ContainerWriter for KeepingWriter {
    fn write_packet(&mut self, _track: TrackIndex, packet: &EncodedPacket) -> Result<(), MuxError> {
        self.0
            .lock()
            .unwrap()
            .push((packet.is_keyframe, packet.data.clone()));
        Ok(())
    }

    fn finish(&mut self) -> Result<MuxSummary, MuxError> {
        Ok(MuxSummary {
            samples: self.0.lock().unwrap().len() as u64,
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

#[derive(Debug, Default)]
struct KeepingMuxing(Written);

impl KeepingMuxing {
    fn written(&self) -> Vec<(bool, Bytes)> {
        self.0.lock().unwrap().clone()
    }

    fn count(&self) -> usize {
        self.0.lock().unwrap().len()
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
        Ok(Box::new(KeepingWriter(Arc::clone(&self.0))))
    }
}

// --- the launcher of the composition root, over the fakes ----------------

/// The encoder's rate for `rate`, as the app's NVENC path sets it.
fn rate_of(rate: ProgramRate) -> RateControlMode {
    match rate {
        ProgramRate::Recording => RateControlMode::ConstantQuality { quality: 23 },
        ProgramRate::Stream { max_kbps } => RateControlMode::ConstantBitrate {
            bitrate_kbps: max_kbps.unwrap_or(6_000),
            buffer_ms: 2_000,
        },
    }
}

fn encoder_config(rate_control: RateControlMode) -> VideoEncoderConfig {
    VideoEncoderConfig {
        codec: VideoCodec::H264,
        input_pixel_format: CANVAS.pixel_format,
        width: CANVAS.width,
        height: CANVAS.height,
        frame_rate: FrameRate::FPS_30,
        color_space: CANVAS.color_space,
        rate_control,
        gop: GopConfig {
            keyframe_interval_frames: 15,
            max_b_frames: 0,
            scene_cut_detection: false,
        },
        preset: QualityPreset::Balanced,
        latency: LatencyMode::LowLatency,
    }
}

/// The program's launcher: its own capture, encoders from `encoding`,
/// whose rate switches while they run when `switches` holds (NVENC) and
/// is fixed otherwise (rav1e).
#[derive(Debug)]
struct Launcher {
    capture: Arc<ManualCapture>,
    encoding: Arc<FakeEncoding>,
    switches: bool,
}

impl Launcher {
    fn new(encoding: &Arc<FakeEncoding>, switches: bool) -> Self {
        Self {
            capture: Arc::default(),
            encoding: Arc::clone(encoding),
            switches,
        }
    }

    /// Where a recording of the program's picture into fragmented MP4
    /// runs next to this program's stream encode.
    fn placement(&self) -> RecordingPlacement {
        let stream = VideoProfile::new(
            "program",
            BackendId::new("fake"),
            &encoder_config(rate_of(ProgramRate::Stream {
                max_kbps: Some(STREAM_KBPS),
            })),
        );
        let recording = RecordingVideo {
            source: "program".into(),
            container: Container::FMp4,
            codec: None,
            size: None,
            frame_rate: None,
            rate_control: rate_of(ProgramRate::Recording),
        };
        place_recording(&stream, &recording, self.switches)
    }
}

impl ProgramLauncher for Launcher {
    fn setup(&self) -> Result<String, String> {
        Ok("Test pattern, 1280×720 at 30 fps.".into())
    }

    fn rate_control(&self, rate: ProgramRate) -> Option<RateControlMode> {
        self.switches.then(|| rate_of(rate))
    }

    fn launch(&self, rate: ProgramRate) -> Result<ProgramPipeline, String> {
        let plan = ProgramPlan {
            source: descriptor(),
            capture: VideoCaptureConfig {
                frame_rate: FrameRate::FPS_30,
                frame_queue_capacity: 8,
                ..VideoCaptureConfig::default()
            },
            encoder_backend: BackendId::new("fake"),
            encoder: encoder_config(rate_of(rate)),
            repeat_after: None,
            nal_framing: NalFraming::LengthPrefixed,
            packet_queue_capacity: 64,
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

// --- helpers ---------------------------------------------------------------

fn service() -> StreamingService {
    StreamingService::new(
        Arc::new(RtmpTransport::new(config(TlsTrust::Platform))),
        StreamingConfig {
            status_interval: Duration::from_millis(100),
            idle_interval: Duration::from_millis(50),
            ..StreamingConfig::DEFAULT
        },
    )
}

fn resolved(server: &FakeRtmp) -> Vec<ResolvedTarget> {
    let id = DestinationId::from_raw(DESTINATION);
    vec![(
        id,
        Ok(PublishTarget {
            destination: id,
            platform: PlatformId::custom(),
            protocol: Protocol::Rtmp,
            server_url: server.url("rtmp", "127.0.0.1", "live"),
            stream_key: Some(Secret::new(KEY)),
            srt_passphrase: None,
        }),
    )]
}

fn recording_target() -> RecordingTarget {
    RecordingTarget {
        container: Container::FMp4,
        sync_policy: SyncPolicy::Never,
        output: RecordingOutput {
            sink: Box::new(Vec::<u8>::new()),
            journal: None,
        },
    }
}

/// Video frames the destination sent so far.
fn sent(service: &StreamingService) -> u64 {
    service
        .statuses()
        .into_iter()
        .find(|status| status.destination.get() == DESTINATION)
        .map_or(0, |status| status.counters.video_frames_sent)
}

fn is_live(service: &StreamingService) -> bool {
    service
        .statuses()
        .iter()
        .any(|status| matches!(status.status, LinkStatus::Live { .. }))
}

/// Feed `capture` in real time, at 30 fps, until `done` holds.
fn feed_until(capture: &ManualCapture, what: &str, mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    let mut frames = 0_u32;
    while !done() {
        assert!(started.elapsed() < PATIENCE, "timed out waiting for {what}");
        assert!(capture.feed_one(), "the capture is open");
        frames += 1;
        let next = started + Duration::from_millis(u64::from(frames) * 1_000 / 30);
        if let Some(wait) = next.checked_duration_since(Instant::now()) {
            std::thread::sleep(wait);
        }
    }
}

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The coded frames the server received, as (keyframe, the FLV body
/// after its 5-byte header: the packet's own length-prefixed units).
fn on_the_wire(session: &Session) -> Vec<(bool, Vec<u8>)> {
    session
        .of_type(9)
        .into_iter()
        .filter(|message| message.payload.get(1) == Some(&1))
        .map(|message| (message.payload[0] == 0x17, message.payload[5..].to_vec()))
        .collect()
}

/// Where `inner` sits in `outer`, entry for entry, byte for byte; it
/// must be whole there.
fn position_of(outer: &[(bool, Vec<u8>)], inner: &[(bool, Vec<u8>)]) -> usize {
    assert!(!inner.is_empty(), "nothing to find");
    let start = outer
        .iter()
        .position(|entry| entry == &inner[0])
        .expect("the first packet is in the other output");
    assert!(
        start + inner.len() <= outer.len(),
        "{} packets from {start} in {}",
        inner.len(),
        outer.len()
    );
    for (offset, (expected, got)) in inner.iter().zip(&outer[start..]).enumerate() {
        assert_eq!(expected, got, "packet {offset} after {start}");
    }
    start
}

fn as_vectors(written: &[(bool, Bytes)]) -> Vec<(bool, Vec<u8>)> {
    written
        .iter()
        .map(|(keyframe, data)| (*keyframe, data.to_vec()))
        .collect()
}

// --- log ------------------------------------------------------------------

#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// What this thread logs while `run` runs, in the format of the app's
/// own log.
///
/// Every other thread logs too, to nowhere. `tracing` keeps for a line
/// whether anyone wants it, and the first thread to reach the line answers:
/// a test without a log beside this one would answer no for both.
fn logged<T>(run: impl FnOnce() -> T) -> (T, String) {
    static NOWHERE: std::sync::Once = std::sync::Once::new();
    NOWHERE.call_once(|| {
        let nowhere = tracing_subscriber::fmt()
            .with_writer(std::io::sink)
            .finish();
        tracing::subscriber::set_global_default(nowhere).expect("no other log for every thread");
    });
    let captured = Captured::default();
    let writer = captured.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    let out = tracing::subscriber::with_default(subscriber, run);
    let text = String::from_utf8(captured.0.lock().unwrap().clone()).unwrap();
    (out, text)
}

// --- tests ---------------------------------------------------------------

/// Record, then Go Live joins the recording's encoder (switched to the
/// stream's rate), then the stream stops and the recording goes on.
#[test]
fn a_stream_joining_a_recording_sends_the_files_packets_and_stopping_it_keeps_the_recording() {
    let server = FakeRtmp::start(vec![Behavior::default()]);
    let service = service();
    let encoding = Arc::new(FakeEncoding::default());
    let launcher = Arc::new(Launcher::new(&encoding, true));
    assert_eq!(launcher.placement(), RecordingPlacement::Program);
    let muxing = Arc::new(KeepingMuxing::default());
    let outputs = ProgramOutputs::new(
        Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
        Arc::clone(&muxing) as Arc<dyn MuxingPort>,
    );

    let recording = outputs
        .start_recording(recording_target())
        .expect("the recording starts");
    feed_until(&launcher.capture, "the file's first packets", || {
        muxing.count() >= 20
    });
    // Going live switches the encoder between two frames: frames are fed
    // meanwhile, one at a time, until the switch lands.
    let switches = Arc::clone(&encoding.switches);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while switches.load(Ordering::SeqCst) == 0 {
                assert!(launcher.capture.feed_one(), "the capture is open");
                let waited = Instant::now();
                while switches.load(Ordering::SeqCst) == 0
                    && waited.elapsed() < Duration::from_millis(100)
                {
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
        });
        outputs
            .start_stream(Some(STREAM_KBPS), |layout| {
                service.start(resolved(&server), layout)
            })
            .expect("the stream joins the recording");
    });
    wait_until("the server to accept", || is_live(&service));
    feed_until(&launcher.capture, "two seconds on the wire", || {
        sent(&service) >= 60
    });

    // The stream stops; the recording goes on, back at its own rate.
    let (stream, stream_log) = logged(|| outputs.stop_stream());
    let stream = stream.expect("the stream stops");
    assert!(outputs.is_recording(), "the recording goes on");
    assert_eq!(recording.ended(), None);
    let on_air = muxing.count();
    feed_until(&launcher.capture, "the recording to go on", || {
        muxing.count() >= on_air + 30 && switches.load(Ordering::SeqCst) == 2
    });
    let (report, recording_log) = logged(|| outputs.stop_recording());
    let report = report.expect("the recording stops");
    assert_eq!(report.state, RecordingState::Stopped);

    // What each output did is on its own line of the log, and the
    // benchmark reads it there.
    let sent_and_lost = stream.destinations[0].counters;
    let counts = results::app_log(&(stream_log.clone() + &recording_log));
    assert_eq!(
        counts["destinations"].as_array().unwrap().len(),
        1,
        "{stream_log}"
    );
    assert_eq!(
        counts["pipelines"].as_array().unwrap().len(),
        1,
        "{recording_log}"
    );
    let count = |name: &str| counts[name].as_f64().unwrap_or(f64::NAN);
    #[allow(clippy::cast_precision_loss)] // small counts
    {
        assert_eq!(count("bytes_sent"), sent_and_lost.bytes_sent as f64);
        assert_eq!(
            count("frames_encoded"),
            muxing.count() as f64,
            "{recording_log}"
        );
    }
    assert_eq!(count("frames_dropped_network"), 0.0);
    assert_eq!(count("frames_skipped_encoding"), 0.0);
    assert!(count("encode_latency_p99_ms") >= count("encode_latency_p50_ms"));
    assert!(
        !stream_log.contains(KEY) && !stream_log.contains("rtmp"),
        "{stream_log}"
    );

    // One capture and one encoder for both, started by the recording.
    assert_eq!(launcher.capture.opens.load(Ordering::SeqCst), 1);
    assert_eq!(encoding.opens.load(Ordering::SeqCst), 1);

    // The wire: every frame sent, none dropped, from a keyframe on.
    let status = stream.destinations[0];
    assert_eq!(status.status, LinkStatus::Stopped);
    assert_eq!(status.counters.dropped_frames(), 0);
    let sessions = server.wait_until(PATIENCE, |s| s.len() == 1 && s[0].ended);
    let wire = on_the_wire(&sessions[0]);
    assert_eq!(wire.len() as u64, status.counters.video_frames_sent);
    assert!(wire[0].0, "the stream starts on a keyframe");

    // The file holds those very packets, in order, between what was
    // recorded before the stream and after it.
    let file = as_vectors(&muxing.written());
    assert!(file[0].0, "the file starts on a keyframe");
    let start = position_of(&file, &wire);
    assert!(start >= 20, "recorded before the stream: {start}");
    assert!(
        file.len() >= start + wire.len() + 30,
        "recorded after the stream: {} of {}",
        file.len() - start - wire.len(),
        file.len()
    );
    println!(
        "file: {} packets; wire: {} packets, the file's {start} to {}",
        file.len(),
        wire.len(),
        start + wire.len() - 1
    );
}

/// Go Live, then Record joins the stream's running encode, then the
/// recording stops and the stream goes on.
#[test]
fn a_recording_joining_a_stream_writes_the_wires_packets_and_stopping_it_keeps_the_stream() {
    let server = FakeRtmp::start(vec![Behavior::default()]);
    let service = service();
    let encoding = Arc::new(FakeEncoding::default());
    let launcher = Arc::new(Launcher::new(&encoding, true));
    assert_eq!(launcher.placement(), RecordingPlacement::Program);
    let muxing = Arc::new(KeepingMuxing::default());
    let outputs = ProgramOutputs::new(
        Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
        Arc::clone(&muxing) as Arc<dyn MuxingPort>,
    );

    outputs
        .start_stream(Some(STREAM_KBPS), |layout| {
            service.start(resolved(&server), layout)
        })
        .expect("the stream starts");
    wait_until("the server to accept", || is_live(&service));
    feed_until(&launcher.capture, "a second on the wire", || {
        sent(&service) >= 30
    });

    let recording = outputs
        .start_recording(recording_target())
        .expect("the recording joins the stream");
    feed_until(&launcher.capture, "two seconds in the file", || {
        muxing.count() >= 60
    });
    let report = outputs.stop_recording().expect("the recording stops");
    assert_eq!(report.state, RecordingState::Stopped);
    assert_eq!(recording.ended(), None);
    assert!(outputs.is_streaming(), "the stream goes on");
    let recorded = muxing.count();
    let before = sent(&service);
    feed_until(&launcher.capture, "the stream to go on", || {
        sent(&service) >= before + 30
    });
    let stream = outputs.stop_stream().expect("the stream stops");

    // One capture and one encoder, started by the stream, never switched.
    assert_eq!(launcher.capture.opens.load(Ordering::SeqCst), 1);
    assert_eq!(encoding.opens.load(Ordering::SeqCst), 1);
    assert_eq!(encoding.switches.load(Ordering::SeqCst), 0);

    let status = stream.destinations[0];
    assert_eq!(status.status, LinkStatus::Stopped);
    assert_eq!(status.counters.dropped_frames(), 0);
    let sessions = server.wait_until(PATIENCE, |s| s.len() == 1 && s[0].ended);
    let wire = on_the_wire(&sessions[0]);
    assert_eq!(wire.len() as u64, status.counters.video_frames_sent);

    // The file holds the wire's packets from its first keyframe on, byte
    // for byte, and nothing written after its stop.
    let file = as_vectors(&muxing.written());
    assert_eq!(file.len(), recorded);
    assert!(file[0].0, "the file starts on a keyframe");
    let start = position_of(&wire, &file);
    assert!(start >= 30, "streamed before the recording: {start}");
    assert!(
        wire.len() >= start + file.len() + 30,
        "streamed after the recording: {} of {}",
        wire.len() - start - file.len(),
        wire.len()
    );
    println!(
        "wire: {} packets; file: {} packets, the wire's {start} to {}",
        wire.len(),
        file.len(),
        start + file.len() - 1
    );
}

/// An encoder whose rate cannot switch: the check gives the recording an
/// encoder of its own, so the stream and the recording each open one,
/// and stopping the stream leaves the recording running.
#[test]
fn a_fixed_rate_encoder_gives_the_recording_an_encoder_of_its_own() {
    let server = FakeRtmp::start(vec![Behavior::default()]);
    let service = service();
    let encoding = Arc::new(FakeEncoding::default());
    let program = Arc::new(Launcher::new(&encoding, false));
    assert_eq!(
        program.placement(),
        RecordingPlacement::OwnEncoder(vec![SharingMismatch::FixedRate])
    );
    let streamed = ProgramOutputs::new(
        Arc::clone(&program) as Arc<dyn ProgramLauncher>,
        Arc::new(KeepingMuxing::default()),
    );
    // The recording's own pipeline, as the app's launcher of its own.
    let own = Arc::new(Launcher::new(&encoding, false));
    let muxing = Arc::new(KeepingMuxing::default());
    let recorded = ProgramOutputs::new(
        Arc::clone(&own) as Arc<dyn ProgramLauncher>,
        Arc::clone(&muxing) as Arc<dyn MuxingPort>,
    );

    streamed
        .start_stream(Some(STREAM_KBPS), |layout| {
            service.start(resolved(&server), layout)
        })
        .expect("the stream starts");
    recorded
        .start_recording(recording_target())
        .expect("the recording starts on its own encoder");
    assert_eq!(encoding.opens.load(Ordering::SeqCst), 2);
    wait_until("the server to accept", || is_live(&service));
    std::thread::scope(|scope| {
        scope.spawn(|| feed_until(&own.capture, "the file", || muxing.count() >= 30));
        feed_until(&program.capture, "the wire", || sent(&service) >= 30);
    });

    streamed.stop_stream().expect("the stream stops");
    assert!(recorded.is_recording(), "the recording goes on");
    let before = muxing.count();
    feed_until(&own.capture, "the recording to go on", || {
        muxing.count() >= before + 15
    });
    let report = recorded.stop_recording().expect("the recording stops");
    assert_eq!(report.state, RecordingState::Stopped);
    assert_eq!(encoding.switches.load(Ordering::SeqCst), 0);
    assert_eq!(encoding.opens.load(Ordering::SeqCst), 2);
}
