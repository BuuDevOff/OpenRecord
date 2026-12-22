//! Per-track channel layouts through whole recordings (TASK.md 6.1f,
//! 6.1k; ADR-0081, ADR-0138): the routing service, the audio engine on
//! the fake device backend, the audio encoders and the Matroska writer.
//!
//! - `a_recording_keeps_each_track_layout_and_the_next_one_takes_a_change`
//!   (Windows, Media Foundation AAC): three recorded tracks, stereo, mono
//!   and 5.1, each fed by a tone endpoint, go into one MKV file next to
//!   the video. Halfway through, the 5.1 track is set to stereo through
//!   the routing service. The running recording keeps its tracks as they
//!   started: the file still has a 5.1 track that spans the video to the
//!   sample, and its front channels carry the tone before and after the
//!   change. The next recording takes the stereo track, at the bitrate the
//!   layout change gave it.
//! - `a_track_the_encoder_refuses_stops_record_before_anything_opens`
//!   (every platform): a 7.1 recorded track is a valid routing that the
//!   engine runs, the service reports it, and a recording of it fails
//!   naming the track before the capture, an encoder or the muxer opens.
//!
//! The files go to the Cargo target temporary directory and are deleted
//! at the end. ffprobe and ffmpeg read them back when they are on `PATH`
//! (else `SKIPPED`, unless `OPENRECORD_REQUIRE_FFPROBE=1`); the crate's
//! Matroska reader always does.

#[cfg(windows)]
use std::sync::atomic::AtomicBool;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use async_trait::async_trait;
use crossbeam_channel::{bounded, Sender};
use futures::executor::block_on;
use openrecord_application::in_memory::{InMemoryAudioRoutingRepository, UnavailablePresetCodec};
#[cfg(windows)]
use openrecord_application::ports::audio::PacketFlags;
use openrecord_application::ports::audio::{AudioFlow, NoRealtimeThreads};
use openrecord_application::ports::audio_engine::AudioEnginePort;
use openrecord_application::ports::capture::{
    CaptureError, CaptureEvent, CaptureSourceId, CapturedVideoFrame, PermissionKind,
    PermissionState, VideoCaptureConfig, VideoCaptureMetricsSnapshot, VideoCaptureOpenResult,
    VideoCapturePort, VideoCaptureSession, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use openrecord_application::ports::compositor::CanvasFormat;
use openrecord_application::ports::encoding::{
    AudioEncoder, AudioEncoderConfig, BackendDescriptor, BackendId, EncoderError, EncodingPort,
    GopConfig, LatencyMode, QualityPreset, RateControlMode, VideoCodec, VideoEncoder,
    VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{
    Container, ContainerWriter, MuxError, MuxSink, MuxingPort, TrackConfig,
};
use openrecord_application::services::audio_encode_hub::AudioEncodeHub;
use openrecord_application::services::audio_routing::{AudioRoutingService, EditOutcome};
use openrecord_application::services::mux_loop::SyncPolicy;
use openrecord_application::services::recording::{
    Recording, RecordingError, RecordingOutput, RecordingPlan,
};
use openrecord_application::services::recording_audio::{AudioRecordingPlan, RecordingAudio};
use openrecord_application::ApplicationError;
#[cfg(windows)]
use openrecord_audio::testing::fake_backend::FakeStream;
use openrecord_audio::testing::fake_backend::{default_format, FakeDeviceBackend};
#[cfg(windows)]
use openrecord_audio::testing::sim_device::SimDevice;
use openrecord_audio::{AudioEngine, AudioEngineConfig};
use openrecord_compositor::CpuConverter;
use openrecord_domain::audio_routing::{
    default_document, validate, AudioRoutingState, DeviceRef, InputKind, NodeRef, RoutingDocument,
    RoutingIssue, TapPoint,
};
use openrecord_domain::ids::{AudioTrackId, RecordingSessionId};
use openrecord_media_core::{
    ChannelLayout, ColorSpace, FrameRate, MediaClock, PixelFormat, SystemMediaClock, Timestamp,
    VideoFrame, NANOSECOND_TIME_BASE,
};

const RATE: u32 = 48_000;
const SIZE: (u32, u32) = (160, 90);
/// Endpoints and their tones: the first is the default render endpoint
/// (Desktop Audio through the Master bus into Track 1), the others feed
/// tracks 2 and 3.
const TONES: [(&str, f64); 3] = [("speakers", 300.0), ("voice", 500.0), ("bed", 700.0)];
#[cfg(windows)]
const TONE_LEVEL: f64 = 0.25;

// ---------------------------------------------------------------------------
// Synthetic devices
// ---------------------------------------------------------------------------

/// Plays the device thread of every running fake stream: a tone each,
/// in 10 ms packets as the media clock reaches them.
#[cfg(windows)]
struct Feeder {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

#[cfg(windows)]
impl Feeder {
    fn start(backend: FakeDeviceBackend, clock: Arc<dyn MediaClock>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let stop = Arc::clone(&stop);
            std::thread::spawn(move || {
                let mut devices: Vec<(FakeStream, SimDevice)> = Vec::new();
                while !stop.load(Ordering::Acquire) {
                    let now = clock.now().as_nanos().unwrap();
                    for stream in backend.running_streams() {
                        if devices.iter().any(|(known, _)| known.same_stream(&stream)) {
                            continue;
                        }
                        let id = stream.endpoint().as_str().to_owned();
                        let Some(&(_, freq)) = TONES.iter().find(|(name, _)| *name == id) else {
                            continue;
                        };
                        let format = stream.format();
                        let device =
                            SimDevice::new(RATE, format.channels, 480, now, freq, TONE_LEVEL);
                        devices.push((stream, device));
                    }
                    for (stream, device) in &mut devices {
                        if !stream.is_running() {
                            continue;
                        }
                        while device.next_ready_ns() <= now {
                            stream.push(device.next_packet(PacketFlags::NONE));
                        }
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
            })
        };
        Self {
            stop,
            thread: Some(thread),
        }
    }
}

#[cfg(windows)]
impl Drop for Feeder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn tone_backend() -> FakeDeviceBackend {
    let backend = FakeDeviceBackend::new();
    for (id, _) in TONES {
        backend.add_endpoint(id, id, AudioFlow::Render, default_format(RATE, 2));
    }
    backend
}

fn engine(backend: &FakeDeviceBackend, clock: &Arc<dyn MediaClock>) -> Arc<AudioEngine> {
    Arc::new(
        AudioEngine::start(
            &AudioEngineConfig {
                latency: Duration::from_millis(100),
                ..AudioEngineConfig::default()
            },
            Arc::new(backend.clone()),
            Arc::clone(clock),
            Arc::new(NoRealtimeThreads),
        )
        .unwrap(),
    )
}

/// Wait (up to 10 s) until `count` fake streams run.
#[cfg(windows)]
fn wait_for_streams(backend: &FakeDeviceBackend, count: usize) {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while backend.running_streams().len() < count {
        assert!(
            std::time::Instant::now() < deadline,
            "{} of {count} streams running",
            backend.running_streams().len()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The default document with three recorded tracks: Track 1 (stereo,
/// Desktop Audio through the Master bus), Track 2 (mono) from the
/// "voice" endpoint and Track 3 (5.1) from the "bed" endpoint, each
/// through a loopback input of its own.
fn three_layout_document() -> RoutingDocument {
    let mut document = default_document();
    for (index, (endpoint, _)) in TONES.iter().enumerate().skip(1) {
        let add = document.add_input_command(
            format!("Tone {}", index + 1),
            InputKind::Loopback(DeviceRef {
                endpoint_id: (*endpoint).into(),
                name_hint: None,
                stable_id: None,
            }),
        );
        add.apply(&mut document).unwrap();
        let input = document.inputs.last().unwrap().id;
        let track = document.tracks[index].id;
        let connect = document.connect_command(
            NodeRef::Input(input),
            NodeRef::Track(track),
            TapPoint::PostFader,
        );
        connect.apply(&mut document).unwrap();
    }
    for (index, layout) in [(1, ChannelLayout::Mono), (2, ChannelLayout::FivePointOne)] {
        let track = document.tracks[index].id;
        let command = document.set_track_layout_command(track, layout).unwrap();
        command.apply(&mut document).unwrap();
    }
    document.routes.recording.truncate(3);
    validate(&document).expect("the three-layout routing is valid");
    document
}

fn service(document: RoutingDocument) -> AudioRoutingService {
    AudioRoutingService::open(
        Arc::new(InMemoryAudioRoutingRepository::with(AudioRoutingState {
            document,
            ..AudioRoutingState::default()
        })),
        Arc::new(UnavailablePresetCodec),
    )
    .unwrap()
}

// ---------------------------------------------------------------------------
// Video: a moving pattern paced by the media clock
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct PacedSource {
    frames: i64,
    clock: Arc<dyn MediaClock>,
    opened: AtomicUsize,
}

impl PacedSource {
    fn new(frames: i64, clock: &Arc<dyn MediaClock>) -> Self {
        Self {
            frames,
            clock: Arc::clone(clock),
            opened: AtomicUsize::new(0),
        }
    }
}

#[derive(Debug)]
struct PacedSession {
    frames: i64,
    clock: Arc<dyn MediaClock>,
    descriptor: VideoCaptureSourceDescriptor,
    sender: Option<Sender<CapturedVideoFrame>>,
    producer: Option<JoinHandle<()>>,
}

fn pattern(index: i64, pts: Timestamp) -> VideoFrame {
    let (width, height) = (SIZE.0 as usize, SIZE.1 as usize);
    let shift = usize::try_from(index).unwrap() * 3;
    let mut data = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        for x in 0..width {
            let blue = if ((x + shift) / 20) % 2 == 0 { 220 } else { 30 };
            data.extend_from_slice(&[blue, u8::try_from(y % 256).unwrap(), 90, 255]);
        }
    }
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: SIZE.0,
        height: SIZE.1,
        stride: SIZE.0 * 4,
        data: Arc::from(data.into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts,
    }
}

impl VideoCaptureSession for PacedSession {
    fn start(&mut self) -> Result<(), CaptureError> {
        let sender = self.sender.take().ok_or(CaptureError::SourceClosed)?;
        let source = self.descriptor.id.clone();
        let frames = self.frames;
        let clock = Arc::clone(&self.clock);
        self.producer = Some(std::thread::spawn(move || {
            let start = clock.now().as_nanos().unwrap();
            for index in 0..frames {
                let offset = FrameRate::FPS_30
                    .pts(index)
                    .rescale(NANOSECOND_TIME_BASE)
                    .unwrap()
                    .ticks;
                let at = start + offset;
                loop {
                    let wait = at - clock.now().as_nanos().unwrap();
                    if wait <= 0 {
                        break;
                    }
                    std::thread::sleep(Duration::from_nanos(wait.unsigned_abs()));
                }
                let frame = pattern(index, Timestamp::from_nanos(at));
                let captured = CapturedVideoFrame {
                    capture_pts: frame.pts(),
                    frame,
                    source: source.clone(),
                    dropped_since_last: 0,
                };
                if sender.send(captured).is_err() {
                    break;
                }
            }
        }));
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        if let Some(producer) = self.producer.take() {
            let _ = producer.join();
        }
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.descriptor
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot::default()
    }
}

fn pattern_descriptor() -> VideoCaptureSourceDescriptor {
    VideoCaptureSourceDescriptor {
        id: CaptureSourceId::new("test.paced-pattern"),
        kind: VideoSourceKind::SyntheticTest,
        display_name: "Paced pattern".into(),
        native_resolution: Some(SIZE),
        max_frame_rate: Some(FrameRate::FPS_30),
        supports_hdr: false,
        has_audio: false,
    }
}

#[async_trait]
impl VideoCapturePort for PacedSource {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Ok(vec![pattern_descriptor()])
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
        self.opened.fetch_add(1, Ordering::SeqCst);
        let (frames_tx, frames_rx) = bounded(config.frame_queue_capacity);
        let (_events_tx, events_rx) = bounded::<CaptureEvent>(1);
        Ok(VideoCaptureOpenResult {
            session: Box::new(PacedSession {
                frames: self.frames,
                clock: Arc::clone(&self.clock),
                descriptor: source.clone(),
                sender: Some(frames_tx),
                producer: None,
            }),
            frames: frames_rx,
            events: events_rx,
        })
    }
}

fn canvas() -> CanvasFormat {
    CanvasFormat {
        width: SIZE.0,
        height: SIZE.1,
        pixel_format: PixelFormat::I420,
        color_space: ColorSpace::BT709_SDR,
    }
}

fn video_plan() -> RecordingPlan {
    RecordingPlan {
        id: RecordingSessionId::from_raw(61),
        title: "layouts".into(),
        source: pattern_descriptor(),
        capture: VideoCaptureConfig {
            frame_rate: FrameRate::FPS_30,
            frame_queue_capacity: 8,
            ..VideoCaptureConfig::default()
        },
        encoder_backend: BackendId::new(openrecord_encoding::RAV1E_BACKEND_ID),
        encoder: VideoEncoderConfig {
            codec: VideoCodec::Av1,
            input_pixel_format: PixelFormat::I420,
            width: SIZE.0,
            height: SIZE.1,
            frame_rate: FrameRate::FPS_30,
            color_space: ColorSpace::BT709_SDR,
            rate_control: RateControlMode::ConstantQuality { quality: 40 },
            gop: GopConfig {
                keyframe_interval_frames: 15,
                max_b_frames: 0,
                scene_cut_detection: false,
            },
            preset: QualityPreset::UltraFast,
            latency: LatencyMode::ZeroLatency,
        },
        repeat_after: None,
        sync_policy: SyncPolicy::Never,
        container: Container::Mkv,
        packet_queue_capacity: 64,
        drain_timeout: Duration::from_secs(300),
    }
}

/// The recording's audio: the recorded tracks of `routing`'s applied
/// document, encoded by `backend` through `encoders`.
fn audio(
    routing: &AudioRoutingService,
    engine: &Arc<AudioEngine>,
    encoders: Arc<dyn EncodingPort>,
    backend: &str,
) -> RecordingAudio {
    let valid = validate(&routing.document()).unwrap();
    let mut plan = AudioRecordingPlan::from_routing(&valid, BackendId::new(backend)).unwrap();
    // A debug build converts video slower than real time: hold enough
    // audio that every track is still cut at the video's last frame.
    plan.hold_blocks = 30_000;
    RecordingAudio {
        plan,
        engine: Arc::clone(engine) as Arc<dyn AudioEnginePort>,
        hub: Arc::new(AudioEncodeHub::new(encoders)),
    }
}

// ---------------------------------------------------------------------------
// A recording the encoders refuse: nothing opens
// ---------------------------------------------------------------------------

/// Counts what a refused recording would have opened.
#[derive(Debug, Default)]
struct Counting {
    encoders: AtomicUsize,
    writers: AtomicUsize,
}

#[async_trait]
impl EncodingPort for Counting {
    async fn describe_backends(&self) -> Result<Vec<BackendDescriptor>, ApplicationError> {
        Ok(Vec::new())
    }

    async fn open_video_encoder(
        &self,
        _backend: &BackendId,
        _config: VideoEncoderConfig,
    ) -> Result<Box<dyn VideoEncoder + Send>, EncoderError> {
        self.encoders.fetch_add(1, Ordering::SeqCst);
        Err(EncoderError::UnsupportedConfig("counted".into()))
    }

    async fn open_audio_encoder(
        &self,
        _backend: &BackendId,
        _config: AudioEncoderConfig,
    ) -> Result<Box<dyn AudioEncoder + Send>, EncoderError> {
        self.encoders.fetch_add(1, Ordering::SeqCst);
        Err(EncoderError::UnsupportedConfig("counted".into()))
    }
}

impl MuxingPort for Counting {
    fn supported_containers(&self) -> Vec<Container> {
        Container::ALL.to_vec()
    }

    fn open(
        &self,
        _container: Container,
        _tracks: Vec<TrackConfig>,
        _sink: MuxSink,
    ) -> Result<Box<dyn ContainerWriter>, MuxError> {
        self.writers.fetch_add(1, Ordering::SeqCst);
        Err(MuxError::Unsupported("counted".into()))
    }
}

/// A sink whose bytes the test can read after the recording is gone.
#[derive(Debug, Clone, Default)]
struct Shared(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Shared {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl openrecord_application::ports::muxing::SyncWrite for Shared {
    fn sync_data(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_track_the_encoder_refuses_stops_record_before_anything_opens() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let backend = tone_backend();
    let engine = engine(&backend, &clock);
    let routing = service(three_layout_document());
    routing
        .attach_engine(Arc::clone(&engine) as Arc<dyn AudioEnginePort>)
        .unwrap();
    let bed: AudioTrackId = routing.document().tracks[2].id;
    let name = routing.document().tracks[2].name.clone();

    assert_eq!(
        routing
            .set_track_layout(bed, ChannelLayout::SevenPointOne)
            .unwrap(),
        EditOutcome::Applied,
        "a 7.1 track is a valid routing the engine runs"
    );
    assert!(matches!(
        routing.recording_issues().as_slice(),
        [RoutingIssue::LayoutNotEncodable { track, layout: ChannelLayout::SevenPointOne, .. }]
            if *track == bed
    ));

    let counting = Arc::new(Counting::default());
    let video = PacedSource::new(30, &clock);
    let sink = Shared::default();
    let started = block_on(Recording::start_with_audio(
        video_plan(),
        Some(audio(
            &routing,
            &engine,
            Arc::clone(&counting) as Arc<dyn EncodingPort>,
            "windows.mf.aac",
        )),
        Arc::clone(&clock),
        &video,
        counting.as_ref(),
        Box::new(CpuConverter::new(canvas()).unwrap()),
        counting.as_ref(),
        RecordingOutput {
            sink: Box::new(sink.clone()),
            journal: None,
        },
    ));
    let Err(RecordingError::InvalidPlan(message)) = started else {
        panic!("a 7.1 AAC track did not stop the recording: {started:?}");
    };
    println!("refused: {message}");
    assert_eq!(
        message,
        format!("track {name} is 7.1, which AAC-LC cannot encode")
    );
    assert_eq!(video.opened.load(Ordering::SeqCst), 0, "capture opened");
    assert_eq!(
        counting.encoders.load(Ordering::SeqCst),
        0,
        "encoder opened"
    );
    assert_eq!(counting.writers.load(Ordering::SeqCst), 0, "muxer opened");
    assert!(engine.metrics().taps.is_empty(), "tap opened");
    assert!(sink.0.lock().unwrap().is_empty(), "bytes written");

    // Back to 5.1: the routing records again.
    routing.undo().unwrap();
    assert_eq!(routing.recording_issues(), Vec::<RoutingIssue>::new());
    engine.shutdown();
}

#[cfg(windows)]
mod windows {
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use openrecord_application::services::recording::RecordingReport;
    use openrecord_application::services::recording_audio::AudioGateExit;
    use openrecord_audio::testing::signal::goertzel_amplitude;
    use openrecord_audio_codecs::{AudioCodecRegistry, MF_AAC_BACKEND};
    use openrecord_encoding::Rav1eBackend;
    use openrecord_muxing::{scan_matroska, Muxer};
    use openrecord_recovery::create_recording_file;
    use serde_json::Value;

    use super::*;

    fn available() -> bool {
        if AudioCodecRegistry::mf_aac_descriptor().is_some() {
            return true;
        }
        assert!(
            std::env::var("OPENRECORD_REQUIRE_MF").as_deref() != Ok("1"),
            "OPENRECORD_REQUIRE_MF=1 but the Media Foundation AAC encoder is missing"
        );
        println!("SKIPPED: the Media Foundation AAC encoder is not available");
        false
    }

    fn tools_present() -> bool {
        let runs = |tool: &str| {
            Command::new(tool)
                .arg("-version")
                .output()
                .is_ok_and(|output| output.status.success())
        };
        if runs("ffprobe") && runs("ffmpeg") {
            return true;
        }
        assert!(
            std::env::var("OPENRECORD_REQUIRE_FFPROBE").as_deref() != Ok("1"),
            "ffprobe and ffmpeg are required but do not run"
        );
        println!("SKIPPED ffprobe checks: ffprobe or ffmpeg is not on PATH");
        false
    }

    /// Run `tool`; its standard output. Fails on an error or any report.
    fn run(tool: &str, args: &[&str]) -> Vec<u8> {
        let output = Command::new(tool).args(args).output().unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{tool} failed: {stderr}");
        assert!(stderr.trim().is_empty(), "{tool} reported: {stderr}");
        output.stdout
    }

    /// Record `frames` video frames into `file_name` with the recorded
    /// tracks of `routing`, Media Foundation AAC; `during` runs while it
    /// records.
    fn record(
        file_name: &str,
        frames: i64,
        routing: &AudioRoutingService,
        engine: &Arc<AudioEngine>,
        clock: &Arc<dyn MediaClock>,
        during: impl FnOnce(),
    ) -> (RecordingReport, PathBuf, Vec<u8>) {
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(file_name);
        let _ = std::fs::remove_file(&path);
        let file = create_recording_file(&path).unwrap();
        let recording = block_on(Recording::start_with_audio(
            video_plan(),
            Some(audio(
                routing,
                engine,
                Arc::new(AudioCodecRegistry::new()),
                MF_AAC_BACKEND,
            )),
            Arc::clone(clock),
            &PacedSource::new(frames, clock),
            &Rav1eBackend,
            Box::new(CpuConverter::new(canvas()).unwrap()),
            &Muxer::new(Duration::from_millis(500)),
            RecordingOutput {
                sink: Box::new(file),
                journal: None,
            },
        ))
        .expect("recording starts");
        during();
        let report = recording.stop().expect("recording stops");
        let data = std::fs::read(&path).unwrap();
        (report, path, data)
    }

    /// Every track spans the video to the sample and its encoder closed
    /// with its input; the tracks' channel counts in the file.
    fn check_report(report: &RecordingReport, data: &[u8], channels: &[u64]) {
        let audio = report.audio.as_ref().expect("an audio report");
        assert_eq!(audio.gate.exit, AudioGateExit::Ended);
        let samples = audio.gate.end.unwrap() - audio.gate.origin.unwrap();
        assert!(samples > 0);
        assert_eq!(audio.tracks.len(), channels.len());
        for track in &audio.tracks {
            let gate = track.gate;
            assert_eq!(
                i64::try_from(gate.samples_forwarded).unwrap(),
                samples,
                "{}: exactly the video's span",
                track.name
            );
            assert!(gate.reached_end, "{}", track.name);
            assert_eq!(gate.blocks_dropped_waiting, 0, "{}", track.name);
            assert_eq!(gate.blocks_forwarded_early, 0, "{}", track.name);
            assert!(track.packets > 0, "{}", track.name);
            let encode = track.encode.as_ref().expect("an encode report");
            assert!(
                matches!(
                    encode.exit,
                    openrecord_application::services::encode_loop::EncodeLoopExit::InputClosed
                ),
                "{}: {:?}",
                track.name,
                encode.exit
            );
        }
        let scan = scan_matroska(data).unwrap();
        let found: Vec<u64> = scan.tracks[1..]
            .iter()
            .map(|track| track.channels.unwrap())
            .collect();
        assert_eq!(found, channels, "channels of the file's audio tracks");
        assert!(scan.tracks[1..]
            .iter()
            .all(|track| track.codec_id == "A_AAC"));
        println!("{samples} samples per track; audio tracks of {found:?} channels");
    }

    /// ffprobe's channel counts of the audio streams, and a decode of
    /// every stream without an error.
    fn probe_channels(path: &Path) -> Vec<u64> {
        let report: Value = serde_json::from_slice(&run(
            "ffprobe",
            &[
                "-v",
                "error",
                "-of",
                "json",
                "-select_streams",
                "a",
                "-show_entries",
                "stream=codec_name,channels,channel_layout",
                path.to_str().unwrap(),
            ],
        ))
        .unwrap();
        run(
            "ffmpeg",
            &[
                "-hide_banner",
                "-nostdin",
                "-v",
                "error",
                "-xerror",
                "-i",
                path.to_str().unwrap(),
                "-map",
                "0:a",
                "-f",
                "null",
                "-",
            ],
        );
        report["streams"]
            .as_array()
            .unwrap()
            .iter()
            .map(|stream| {
                println!("ffprobe: {stream}");
                assert_eq!(stream["codec_name"], "aac");
                stream["channels"].as_u64().unwrap()
            })
            .collect()
    }

    /// Audio stream `stream` of `path` decoded by ffmpeg, one vector per
    /// channel.
    fn decode(path: &Path, stream: usize, channels: usize) -> Vec<Vec<f32>> {
        let map = format!("0:a:{stream}");
        let raw = run(
            "ffmpeg",
            &[
                "-hide_banner",
                "-nostdin",
                "-v",
                "error",
                "-i",
                path.to_str().unwrap(),
                "-map",
                &map,
                "-f",
                "f32le",
                "-c:a",
                "pcm_f32le",
                "pipe:1",
            ],
        );
        let samples: Vec<f32> = raw
            .as_chunks::<4>()
            .0
            .iter()
            .map(|bytes| f32::from_le_bytes(*bytes))
            .collect();
        (0..channels)
            .map(|c| samples.iter().skip(c).step_by(channels).copied().collect())
            .collect()
    }

    fn level(samples: &[f32], seconds: (f64, f64), frequency: f64) -> f64 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let at = |s: f64| ((s * f64::from(RATE)) as usize).min(samples.len());
        goertzel_amplitude(&samples[at(seconds.0)..at(seconds.1)], frequency, RATE)
    }

    #[test]
    fn a_recording_keeps_each_track_layout_and_the_next_one_takes_a_change() {
        if !available() {
            return;
        }
        let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
        let backend = tone_backend();
        let feeder = Feeder::start(backend.clone(), Arc::clone(&clock));
        let engine = engine(&backend, &clock);
        let routing = service(three_layout_document());
        routing
            .attach_engine(Arc::clone(&engine) as Arc<dyn AudioEnginePort>)
            .unwrap();
        wait_for_streams(&backend, TONES.len());
        std::thread::sleep(Duration::from_millis(200));
        let bed = routing.document().tracks[2].id;
        let bitrate = |routing: &AudioRoutingService| {
            routing
                .document()
                .routes
                .recording
                .iter()
                .find(|entry| entry.track == bed)
                .unwrap()
                .encoding
                .bitrate_kbps
        };
        assert_eq!(bitrate(&routing), 768);

        // 1.5 s of video; the 5.1 track turns stereo after 0.7 s.
        let (report, path, data) =
            record("layouts_changed.mkv", 45, &routing, &engine, &clock, || {
                std::thread::sleep(Duration::from_millis(700));
                assert_eq!(
                    routing
                        .set_track_layout(bed, ChannelLayout::Stereo)
                        .unwrap(),
                    EditOutcome::Applied
                );
                std::thread::sleep(Duration::from_millis(1000));
            });
        check_report(&report, &data, &[2, 1, 6]);
        assert_eq!(bitrate(&routing), 160, "the bitrate followed the layout");
        let tools = tools_present();
        if tools {
            assert_eq!(probe_channels(&path), [2, 1, 6]);
            let voice = decode(&path, 1, 1);
            assert!(level(&voice[0], (0.2, 1.2), 500.0) > 0.1, "Track 2's tone");
            // The 5.1 track: its tone on the front pair before and after
            // the change, the other four channels silent.
            let bed_channels = decode(&path, 2, 6);
            for window in [(0.1, 0.5), (1.0, 1.4)] {
                for (c, channel) in bed_channels.iter().enumerate() {
                    let tone = level(channel, window, 700.0);
                    println!("5.1 track, {window:?} s, channel {c}: 700 Hz at {tone:.4}");
                    if c < 2 {
                        assert!(tone > 0.1, "channel {c} lost the tone in {window:?}");
                    } else {
                        assert!(tone < 0.01, "channel {c} hears the tone in {window:?}");
                    }
                }
            }
        }
        let _ = std::fs::remove_file(&path);

        // The next recording takes the stereo track.
        let (report, path, data) =
            record("layouts_next.mkv", 30, &routing, &engine, &clock, || {
                std::thread::sleep(Duration::from_millis(1100));
            });
        check_report(&report, &data, &[2, 1, 2]);
        if tools {
            assert_eq!(probe_channels(&path), [2, 1, 2]);
            for channel in decode(&path, 2, 2) {
                assert!(level(&channel, (0.2, 0.8), 700.0) > 0.1);
            }
        }
        let _ = std::fs::remove_file(&path);
        engine.shutdown();
        drop(feeder);
    }
}
