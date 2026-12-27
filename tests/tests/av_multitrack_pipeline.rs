//! The audio engine, the routing, the audio encoders and the recording
//! together (ADR-0022): the recorded tracks of a routing document,
//! written next to the video and trimmed to its first and last frame.
//!
//! - `engine_tracks_are_recorded_next_to_the_video`, every platform: the
//!   fake device backend plays six synthetic render endpoints, a tone
//!   each with a click every 100 ms of device time. "Desktop Audio" reads
//!   the default one through the Master bus into Track 1; five more
//!   loopback inputs feed tracks 2 to 6. The audio goes through a test
//!   encoder that frames PCM like AAC (1024 samples a packet, 1024
//!   samples of priming) so the file can be read back exactly: every
//!   click must sit where its capture time puts it on the video's
//!   timeline, every track must hold its own tone only, and the journal
//!   and the recovery scan must agree with the file.
//! - `engine_tracks_in_media_foundation_aac` (Windows): the same through
//!   the Media Foundation AAC encoder, decoded back.
//! - `live_desktop_audio_and_tones_with_the_display` (Windows, ignored):
//!   the primary display through Windows.Graphics.Capture, Desktop Audio
//!   through WASAPI loopback of the default render endpoint, and five
//!   synthetic tone tracks. It opens no capture endpoint and changes no
//!   audio setting.
//!
//! Files go to the Cargo target temporary directory, which Git ignores.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use async_trait::async_trait;
use bytes::Bytes;
use crossbeam_channel::{bounded, Sender};
use futures::executor::block_on;
use openrecord_application::ports::audio::{
    AudioFlow, EndpointSelector, NoRealtimeThreads, PacketFlags,
};
use openrecord_application::ports::audio_engine::AudioEnginePort;
use openrecord_application::ports::capture::{
    CaptureError, CaptureEvent, CaptureSourceId, CapturedVideoFrame, PermissionKind,
    PermissionState, VideoCaptureConfig, VideoCaptureMetricsSnapshot, VideoCaptureOpenResult,
    VideoCapturePort, VideoCaptureSession, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use openrecord_application::ports::compositor::CanvasFormat;
use openrecord_application::ports::encoding::{
    AudioEncoder, AudioEncoderConfig, BackendDescriptor, BackendId, EncodedPacket, EncoderError,
    EncodingPort, GopConfig, LatencyMode, PacketFraming, QualityPreset, RateControlMode,
    VideoCodec, VideoEncoder, VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{Container, MuxSummary};
use openrecord_application::services::audio_encode_hub::AudioEncodeHub;
use openrecord_application::services::audio_plan::build_plan;
use openrecord_application::services::encode_loop::EncodeLoopExit;
use openrecord_application::services::mux_loop::{MuxLoopExit, SyncPolicy};
use openrecord_application::services::recording::{
    Recording, RecordingOutput, RecordingPlan, RecordingReport,
};
use openrecord_application::services::recording_audio::{
    AudioGateExit, AudioRecordingPlan, RecordingAudio,
};
use openrecord_application::ApplicationError;
use openrecord_audio::testing::fake_backend::{default_format, FakeDeviceBackend, FakeStream};
use openrecord_audio::testing::signal::{db, goertzel_amplitude};
use openrecord_audio::testing::sim_device::SimDevice;
use openrecord_audio::{AudioEngine, AudioEngineConfig};
use openrecord_compositor::CpuConverter;
use openrecord_domain::audio_routing::{
    default_document, validate, DeviceRef, InputKind, Language, NodeRef, RoutingDocument, TapPoint,
    ValidatedRouting,
};
use openrecord_domain::ids::RecordingSessionId;
use openrecord_domain::recording::RecordingState;
use openrecord_encoding::{Rav1eBackend, RAV1E_BACKEND_ID};
use openrecord_media_core::{
    AudioFrame, ColorSpace, FrameRate, MediaClock, PixelFormat, SampleFormat, SystemMediaClock,
    Timestamp, VideoFrame, NANOSECOND_TIME_BASE,
};
use openrecord_muxing::{scan_fragmented_mp4, Muxer};
use openrecord_recovery::{
    crc32, create_journal_file, create_recording_file, journal_path_for, read_journal,
    JournalHeader, JournalState,
};
use openrecord_tests::fmp4;

const RATE: u32 = 48_000;
/// Samples of one video frame at 30 fps.
const FRAME_SAMPLES: i64 = 1600;
/// Endpoints and their tones: the first is the default render endpoint
/// (Desktop Audio, Track 1), the others feed tracks 2 to 6.
const TONES: [(&str, f64); 6] = [
    ("speakers", 300.0),
    ("tone-2", 500.0),
    ("tone-3", 700.0),
    ("tone-4", 1100.0),
    ("tone-5", 1300.0),
    ("tone-6", 1700.0),
];
const TONE_LEVEL: f64 = 0.25;
/// A click every this many device frames (100 ms).
const CLICK_PERIOD: u64 = 4800;
/// ADR-0020's tolerance between where a click is and where its capture
/// time puts it: 1 ms at 48 kHz.
const CLICK_TOLERANCE: f64 = 48.0;
const CLICK_LEVEL: f64 = 0.5;
/// Priming the PCM test encoder declares, like an AAC encoder would.
const PCM_PRIMING: u32 = 1024;
const PCM_BACKEND: &str = "test.pcm-as-aac";

// ---------------------------------------------------------------------------
// Synthetic devices
// ---------------------------------------------------------------------------

/// Plays the device thread of every running fake stream: a tone with
/// clicks, delivered in 10 ms packets as the media clock reaches them.
#[derive(Debug)]
struct Feeder {
    stop: Arc<AtomicBool>,
    /// Milliseconds the thread sleeps before its next delivery.
    stall_ms: Arc<AtomicU64>,
    thread: Option<JoinHandle<()>>,
    /// Media-clock time of device frame 0, per endpoint.
    starts: Arc<Mutex<HashMap<String, i64>>>,
}

impl Feeder {
    fn start(backend: FakeDeviceBackend, clock: Arc<dyn MediaClock>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stall_ms = Arc::new(AtomicU64::new(0));
        let starts = Arc::new(Mutex::new(HashMap::new()));
        let thread = {
            let stop = Arc::clone(&stop);
            let stall_ms = Arc::clone(&stall_ms);
            let starts = Arc::clone(&starts);
            std::thread::spawn(move || {
                let mut devices: Vec<(FakeStream, SimDevice)> = Vec::new();
                while !stop.load(Ordering::Acquire) {
                    let stall = stall_ms.swap(0, Ordering::AcqRel);
                    std::thread::sleep(Duration::from_millis(stall));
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
                            SimDevice::new(RATE, format.channels, 480, now, freq, TONE_LEVEL)
                                .with_clicks(CLICK_PERIOD, CLICK_LEVEL);
                        starts.lock().unwrap().insert(id, now);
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
            stall_ms,
            thread: Some(thread),
            starts,
        }
    }

    /// Deliver nothing for `ms` milliseconds, then everything due since,
    /// as when a busy machine wakes the device thread late.
    fn stall(&self, ms: u64) {
        self.stall_ms.store(ms, Ordering::Release);
    }

    fn starts(&self) -> HashMap<String, i64> {
        self.starts.lock().unwrap().clone()
    }
}

impl Drop for Feeder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn tone_backend(desktop: bool) -> FakeDeviceBackend {
    let backend = FakeDeviceBackend::new();
    for (id, _) in TONES.iter().skip(usize::from(!desktop)) {
        backend.add_endpoint(id, id, AudioFlow::Render, default_format(RATE, 2));
    }
    backend
}

/// The default document (six recorded tracks, Desktop Audio → Master →
/// Track 1) plus one loopback input per tone endpoint, each into its
/// own track. Track 1 is English.
fn six_track_document() -> RoutingDocument {
    let mut document = default_document();
    document.tracks[0].language = Language::parse("eng").unwrap();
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
    document
}

// ---------------------------------------------------------------------------
// A PCM encoder framed like AAC
// ---------------------------------------------------------------------------

/// Packs the first channel as f32 in packets of 1024 samples after
/// [`PCM_PRIMING`] samples of silence, and declares the AAC-LC
/// configuration of the track, so the muxer writes an ordinary AAC
/// track whose payload the test can read back exactly.
#[derive(Debug)]
struct PcmEncoder {
    config: AudioEncoderConfig,
    pending: Vec<f32>,
    next: Option<i64>,
    ready: Vec<EncodedPacket>,
}

impl PcmEncoder {
    fn emit(&mut self) {
        let samples: Vec<u8> = self
            .pending
            .drain(..1024)
            .flat_map(f32::to_le_bytes)
            .collect();
        let at = self.next.unwrap();
        let pts = Timestamp::new(at, RATE);
        self.ready.push(EncodedPacket {
            video_codec: None,
            framing: PacketFraming::Raw,
            data: Bytes::from(samples),
            pts,
            dts: pts,
            is_keyframe: true,
        });
        self.next = Some(at + 1024);
    }
}

impl AudioEncoder for PcmEncoder {
    fn feed(&mut self, frame: &AudioFrame) -> Result<(), EncoderError> {
        if frame.format != SampleFormat::F32Interleaved || frame.sample_rate != RATE {
            return Err(EncoderError::InvalidFrame(format!("{frame:?}")));
        }
        if self.next.is_none() {
            let start = frame.pts.rescale(RATE).unwrap().ticks;
            self.next = Some(start - i64::from(PCM_PRIMING));
            self.pending
                .extend(std::iter::repeat_n(0.0, PCM_PRIMING as usize));
        }
        let channels = usize::from(frame.layout.channel_count());
        self.pending.extend(
            frame
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .step_by(channels)
                .map(|bytes| f32::from_le_bytes(*bytes)),
        );
        while self.pending.len() >= 1024 {
            self.emit();
        }
        Ok(())
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        out.append(&mut self.ready);
        Ok(())
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        if !self.pending.is_empty() {
            self.pending.resize(1024, 0.0);
            self.emit();
        }
        self.drain(out)
    }

    fn config(&self) -> &AudioEncoderConfig {
        &self.config
    }

    fn codec_config(&self) -> Option<Bytes> {
        // AAC-LC, 48 kHz, two channels.
        Some(Bytes::from_static(&[0x11, 0x90]))
    }

    fn delay_samples(&self) -> u32 {
        PCM_PRIMING
    }
}

#[derive(Debug)]
struct PcmPort;

#[async_trait]
impl EncodingPort for PcmPort {
    async fn describe_backends(&self) -> Result<Vec<BackendDescriptor>, ApplicationError> {
        Ok(Vec::new())
    }

    async fn open_video_encoder(
        &self,
        _backend: &BackendId,
        _config: VideoEncoderConfig,
    ) -> Result<Box<dyn VideoEncoder + Send>, EncoderError> {
        Err(EncoderError::UnsupportedConfig("audio only".into()))
    }

    async fn open_audio_encoder(
        &self,
        backend: &BackendId,
        config: AudioEncoderConfig,
    ) -> Result<Box<dyn AudioEncoder + Send>, EncoderError> {
        assert_eq!(backend.as_str(), PCM_BACKEND);
        assert_eq!(config.channels, 2);
        Ok(Box::new(PcmEncoder {
            config,
            pending: Vec::new(),
            next: None,
            ready: Vec::new(),
        }))
    }
}

// ---------------------------------------------------------------------------
// Video: a moving pattern paced by the media clock
// ---------------------------------------------------------------------------

const SIZE: (u32, u32) = (160, 90);

#[derive(Debug)]
struct PacedSource {
    frames: i64,
    clock: Arc<dyn MediaClock>,
}

#[derive(Debug)]
struct PacedSession {
    frames: i64,
    clock: Arc<dyn MediaClock>,
    descriptor: VideoCaptureSourceDescriptor,
    sender: Option<Sender<CapturedVideoFrame>>,
    producer: Option<JoinHandle<u64>>,
    delivered: u64,
}

fn pattern(index: i64, pts: Timestamp) -> VideoFrame {
    let (width, height) = (SIZE.0 as usize, SIZE.1 as usize);
    let shift = usize::try_from(index).unwrap() * 3;
    let mut data = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        for x in 0..width {
            let bar = ((x + shift) / 20) % 2 == 0;
            let blue = if bar { 220 } else { 30 };
            let green = u8::try_from(y % 256).unwrap();
            data.extend_from_slice(&[blue, green, 90, 255]);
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
            let mut sent = 0;
            for index in 0..frames {
                let offset = FrameRate::FPS_30
                    .pts(index)
                    .rescale(NANOSECOND_TIME_BASE)
                    .unwrap()
                    .ticks;
                let at = start + offset;
                // Deliver each frame when the clock reaches it, like a
                // camera would.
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
                sent += 1;
            }
            sent
        }));
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        if let Some(producer) = self.producer.take() {
            self.delivered = producer.join().unwrap_or(0);
        }
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.descriptor
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot {
            frames_delivered: self.delivered,
            ..VideoCaptureMetricsSnapshot::default()
        }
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
        let (frames_tx, frames_rx) = bounded(config.frame_queue_capacity);
        let (_events_tx, events_rx) = bounded::<CaptureEvent>(1);
        Ok(VideoCaptureOpenResult {
            session: Box::new(PacedSession {
                frames: self.frames,
                clock: Arc::clone(&self.clock),
                descriptor: source.clone(),
                sender: Some(frames_tx),
                producer: None,
                delivered: 0,
            }),
            frames: frames_rx,
            events: events_rx,
        })
    }
}

fn canvas(size: (u32, u32)) -> CanvasFormat {
    CanvasFormat {
        width: size.0,
        height: size.1,
        pixel_format: PixelFormat::I420,
        color_space: ColorSpace::BT709_SDR,
    }
}

fn video_plan(source: VideoCaptureSourceDescriptor, size: (u32, u32)) -> RecordingPlan {
    RecordingPlan {
        id: RecordingSessionId::from_raw(22),
        title: "multitrack".into(),
        source,
        capture: VideoCaptureConfig {
            frame_rate: FrameRate::FPS_30,
            frame_queue_capacity: 8,
            ..VideoCaptureConfig::default()
        },
        encoder_backend: BackendId::new(RAV1E_BACKEND_ID),
        encoder: VideoEncoderConfig {
            codec: VideoCodec::Av1,
            input_pixel_format: PixelFormat::I420,
            width: size.0,
            height: size.1,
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
        sync_policy: SyncPolicy::EveryCheckpoint,
        container: Container::FMp4,
        packet_queue_capacity: 64,
        drain_timeout: Duration::from_secs(300),
    }
}

// ---------------------------------------------------------------------------
// Running and checking a recording
// ---------------------------------------------------------------------------

struct Recorded {
    report: RecordingReport,
    path: PathBuf,
    data: Vec<u8>,
    movie: fmp4::Movie,
}

/// Start a journaled recording into `file_name` with the recorded tracks
/// of `routing` encoded by `backend` through `encoders`.
#[allow(clippy::too_many_arguments)]
fn record(
    file_name: &str,
    plan: RecordingPlan,
    size: (u32, u32),
    routing: &ValidatedRouting,
    engine: &Arc<AudioEngine>,
    encoders: Arc<dyn EncodingPort>,
    backend: &str,
    clock: &Arc<dyn MediaClock>,
    video: &dyn VideoCapturePort,
    run: impl FnOnce(&mut Recording),
) -> Recorded {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(file_name);
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(journal_path_for(&path));
    let file = create_recording_file(&path).unwrap();
    let journal = create_journal_file(
        &path,
        &JournalHeader {
            session: 22,
            media: file_name.into(),
            container: "fmp4".into(),
        },
    )
    .unwrap();
    let mut audio_plan =
        AudioRecordingPlan::from_routing(routing, BackendId::new(backend)).unwrap();
    // The paced test source blocks instead of dropping frames, and a debug
    // build converts video slower than real time (about 0.2 s a frame
    // here): hold up to five minutes of audio so every track is still cut
    // at the video's last frame on a slow runner.
    audio_plan.hold_blocks = 30_000;
    let audio = RecordingAudio {
        plan: audio_plan,
        engine: Arc::clone(engine) as Arc<dyn AudioEnginePort>,
        hub: Arc::new(AudioEncodeHub::new(encoders)),
    };
    let mut recording = block_on(Recording::start_with_audio(
        plan,
        Some(audio),
        Arc::clone(clock),
        video,
        &Rav1eBackend,
        Box::new(CpuConverter::new(canvas(size)).unwrap()),
        &Muxer::new(Duration::from_millis(500)),
        RecordingOutput {
            sink: Box::new(file),
            journal: Some(Box::new(journal)),
        },
    ))
    .expect("recording starts");
    assert_eq!(recording.state(), RecordingState::Recording);
    run(&mut recording);
    let stopping = std::time::Instant::now();
    let report = recording.stop().expect("recording stops");
    println!("{report:#?}");
    println!("stop drained the pipeline in {:?}", stopping.elapsed());
    let data = std::fs::read(&path).unwrap();
    let movie = fmp4::read(&data).expect("a readable file");
    println!("{}", fmp4::describe(&movie));
    Recorded {
        report,
        path,
        data,
        movie,
    }
}

/// Checks shared by every variant: a clean stop, every track cut to the
/// video's first and last frame to the sample, the container layout,
/// the journal and the recovery scan. Returns the number of video
/// frames.
fn check_recording(recorded: &Recorded) -> usize {
    let report = &recorded.report;
    assert_eq!(report.state, RecordingState::Stopped);
    assert!(matches!(report.encode.exit, EncodeLoopExit::InputClosed));
    let MuxLoopExit::Finished(summary) = report.mux.exit else {
        panic!("the mux loop did not finish: {:?}", report.mux.exit);
    };
    let audio = report.audio.as_ref().expect("an audio report");
    assert_eq!(audio.gate.exit, AudioGateExit::Ended);
    let (origin, end) = (audio.gate.origin.unwrap(), audio.gate.end.unwrap());
    let frames = usize::try_from(report.encode.frames_encoded).unwrap();
    // The canvas grid at 30 fps: whole frames of 1600 samples, from the
    // first frame to the end of the last (the canvas may skip slots).
    assert_eq!(origin % FRAME_SAMPLES, 0);
    let video = &recorded.movie.tracks[0];
    let video_span: u64 = video.samples.iter().map(|s| u64::from(s.duration)).sum();
    assert_eq!(
        u64::try_from(end - origin).unwrap() * u64::from(video.timescale),
        video_span * u64::from(RATE),
        "the audio spans the video exactly"
    );
    assert_eq!(audio.tracks.len(), 6);
    for (index, track) in audio.tracks.iter().enumerate() {
        assert_eq!(track.name, format!("Track {}", index + 1));
        let gate = track.gate;
        assert_eq!(
            i64::try_from(gate.samples_forwarded).unwrap(),
            end - origin,
            "track {}: exactly the video's span",
            index + 1
        );
        assert!(gate.reached_end);
        assert_eq!(gate.blocks_dropped_waiting, 0);
        assert_eq!(gate.blocks_forwarded_early, 0);
        assert!(!gate.encoder_closed);
        let encode = track.encode.as_ref().expect("an encode report");
        assert!(matches!(encode.exit, EncodeLoopExit::InputClosed));
        assert_eq!(encode.frames_skipped_busy, 0);
    }
    let packets: u64 = audio.tracks.iter().map(|track| track.packets).sum();
    assert_eq!(summary.samples, report.encode.packets_forwarded + packets);
    assert_eq!(report.mux.packets_written, summary.samples);

    // The container: the video, then six AAC tracks.
    let movie = &recorded.movie;
    assert_eq!(movie.tracks.len(), 7);
    assert_eq!(&video.handler, b"vide");
    assert_eq!(video.samples.len(), frames);
    assert_eq!(video.samples[0].decode_time, 0);
    for (index, track) in movie.tracks[1..].iter().enumerate() {
        assert_eq!(&track.handler, b"soun");
        assert_eq!(&track.entry, b"mp4a");
        assert_eq!(track.name, format!("Track {}", index + 1));
        assert_eq!(
            (track.sample_rate, track.channels, track.timescale),
            (RATE, 2, RATE)
        );
        assert_eq!(track.alternate_group, 1);
        assert_eq!(track.flags, if index == 0 { 0x7 } else { 0x6 });
        assert_eq!(track.language, if index == 0 { "eng" } else { "und" });
        assert_eq!(track.samples[0].decode_time, 0);
        assert!(track.samples.iter().all(|sample| sample.duration == 1024));
        assert_eq!(
            track.samples.len() as u64,
            audio.tracks[index].packets,
            "every packet of track {} is in the file",
            index + 1
        );
    }

    // The journal vouches for the whole file, which the recovery scan
    // reads to its end; cut anywhere, the readable prefix still holds
    // every track.
    // Synced and journaled on the durability thread (ADR-0051).
    assert!(report.mux.durability.asynchronous);
    let journal = read_journal(&std::fs::read(journal_path_for(&recorded.path)).unwrap()).unwrap();
    let finalized = journal.finalized.expect("a final journal record");
    assert!(finalized.durable);
    assert_eq!(finalized.committed, summary);
    check_journal_checksums(&journal, &recorded.data, &summary);
    let scan = scan_fragmented_mp4(&recorded.data).unwrap();
    assert_eq!(scan.readable_len, summary.bytes_written);
    assert_eq!(scan.samples, summary.samples);
    assert_eq!(scan.fragments, summary.fragments);
    let cut = &recorded.data[..recorded.data.len() * 2 / 3];
    let partial = scan_fragmented_mp4(cut).unwrap();
    assert!(partial.fragments > 0 && partial.fragments < summary.fragments);
    let prefix = fmp4::read(&cut[..usize::try_from(partial.readable_len).unwrap()]).unwrap();
    assert_eq!(prefix.tracks.len(), 7);
    assert!(prefix.tracks.iter().all(|track| !track.samples.is_empty()));
    println!(
        "{} video frames; audio from sample {origin} to {end} of the media clock; \
         {} fragments, {} bytes; a cut at {} bytes keeps {} fragments",
        frames,
        summary.fragments,
        summary.bytes_written,
        cut.len(),
        partial.fragments
    );
    frames
}

/// Version 2 of the journal (ADR-0073): one checksum per fragment, read
/// back from the file on the durability thread, each matching the bytes
/// it covers, contiguous up to the end of the file.
fn check_journal_checksums(journal: &JournalState, data: &[u8], summary: &MuxSummary) {
    assert_eq!(journal.version, 2);
    assert_eq!(journal.checksums.len() as u64, summary.fragments);
    let mut fragment_end = None;
    for (index, checksum) in journal.checksums.iter().enumerate() {
        assert_eq!(checksum.fragment, index as u64 + 1);
        assert!(fragment_end.is_none_or(|end| checksum.start == end));
        fragment_end = Some(checksum.end);
        let bytes =
            &data[usize::try_from(checksum.start).unwrap()..usize::try_from(checksum.end).unwrap()];
        assert_eq!(&bytes[4..8], b"moof");
        assert_eq!(crc32(bytes), checksum.crc32, "fragment {}", index + 1);
    }
    assert_eq!(fragment_end, Some(summary.bytes_written));
}

/// The first channel of a track as recorded: packets in order, priming
/// dropped, `len` samples.
fn pcm_track(track: &fmp4::Track, len: usize) -> Vec<f32> {
    let skip = usize::try_from(track.edit_media_time.unwrap_or(0)).unwrap();
    let samples: Vec<f32> = track
        .samples
        .iter()
        .flat_map(|sample| {
            sample
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .map(|bytes| f32::from_le_bytes(*bytes))
                .collect::<Vec<_>>()
        })
        .skip(skip)
        .collect();
    assert!(samples.len() >= len);
    samples[..len].to_vec()
}

/// Each track holds its own tone, the others at least 30 dB lower.
fn check_tones(tracks: &[Vec<f32>], skip_first: bool) {
    for (index, samples) in tracks.iter().enumerate() {
        if skip_first && index == 0 {
            continue;
        }
        let own = goertzel_amplitude(samples, TONES[index].1, RATE);
        let worst = TONES
            .iter()
            .enumerate()
            .filter(|(other, _)| *other != index)
            .map(|(_, (_, freq))| goertzel_amplitude(samples, *freq, RATE))
            .fold(0.0, f64::max);
        let isolation = db(own / worst.max(1e-12));
        println!(
            "track {}: {} Hz at {own:.3}, other tones {:.1} dB lower",
            index + 1,
            TONES[index].1,
            isolation
        );
        assert!(own > TONE_LEVEL * 0.8, "track {}: tone at {own}", index + 1);
        assert!(
            isolation >= 30.0,
            "track {}: isolation {isolation} dB",
            index + 1
        );
    }
}

/// Positions of the clicks in `samples`: peaks of the second difference.
fn clicks(samples: &[f32]) -> Vec<usize> {
    let curvature: Vec<f32> = samples
        .windows(3)
        .map(|w| (w[2] - 2.0 * w[1] + w[0]).abs())
        .collect();
    let mut found = Vec::new();
    let mut at = 0;
    while at < curvature.len() {
        if curvature[at] > 0.3 {
            let window = &curvature[at..(at + 24).min(curvature.len())];
            let (peak, _) = window
                .iter()
                .enumerate()
                .fold(
                    (0, 0.0_f32),
                    |best, (i, v)| if *v > best.1 { (i, *v) } else { best },
                );
            found.push(at + peak + 1);
            at += 48;
        } else {
            at += 1;
        }
    }
    found
}

/// An engine on `clock` with `latency` between capture and mix: the
/// synthetic tests use 100 ms so a busy machine (tests run in parallel)
/// that wakes the feeder late does not starve the mixer.
fn engine(
    backend: Arc<dyn openrecord_application::ports::audio::AudioDeviceBackend>,
    clock: &Arc<dyn MediaClock>,
    latency: Duration,
) -> Arc<AudioEngine> {
    Arc::new(
        AudioEngine::start(
            &AudioEngineConfig {
                latency,
                ..AudioEngineConfig::default()
            },
            backend,
            Arc::clone(clock),
            Arc::new(NoRealtimeThreads),
        )
        .unwrap(),
    )
}

/// Wait (up to 10 s) until `count` fake streams run.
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

/// Print the engine's per-source counters and say whether every source
/// ran without an overrun, an underrun, a gap, a resync or an idle
/// resume: a machine too busy to run the synthetic device threads on
/// time makes the engine fill or skip audio, which moves or removes
/// clicks. The synthetic devices never go quiet by themselves, so a
/// loopback source that was idle was served late.
fn engine_was_clean(engine: &AudioEngine) -> bool {
    let mut clean = true;
    for source in engine.metrics().sources {
        println!(
            "engine source {:?}: {:?}, {} packets, {} overrun frames, {} underrun blocks, \
             {} gap frames, {} resyncs, {} idle resumes",
            source.key,
            source.status,
            source.packets,
            source.overrun_frames,
            source.underrun_blocks,
            source.gap_frames,
            source.resyncs,
            source.idle_resumes
        );
        clean &= source.overrun_frames == 0
            && source.underrun_blocks == 0
            && source.gap_frames == 0
            && source.resyncs == 0
            && source.idle_resumes == 0;
    }
    clean
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn engine_tracks_are_recorded_next_to_the_video() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let backend = tone_backend(true);
    let feeder = Feeder::start(backend.clone(), Arc::clone(&clock));
    let engine = engine(
        Arc::new(backend.clone()),
        &clock,
        Duration::from_millis(100),
    );
    let routing = validate(&six_track_document()).unwrap();
    engine.apply(build_plan(&routing)).unwrap();
    wait_for_streams(&backend, 6);
    std::thread::sleep(Duration::from_millis(200));

    let recorded = record(
        "av_multitrack_pcm.mp4",
        video_plan(pattern_descriptor(), SIZE),
        SIZE,
        &routing,
        &engine,
        Arc::new(PcmPort),
        PCM_BACKEND,
        &clock,
        &PacedSource {
            frames: 45,
            clock: Arc::clone(&clock),
        },
        |_| std::thread::sleep(Duration::from_millis(1700)),
    );
    let clean = engine_was_clean(&engine);
    engine.shutdown();
    let starts = feeder.starts();
    drop(feeder);

    let frames = check_recording(&recorded);
    assert_eq!(frames, 45);
    let audio = recorded.report.audio.as_ref().unwrap();
    let origin = audio.gate.origin.unwrap();
    let len = usize::try_from(audio.gate.end.unwrap() - origin).unwrap();
    for track in recorded.movie.audio() {
        assert_eq!(track.edit_media_time, Some(i64::from(PCM_PRIMING)));
    }
    let tracks: Vec<Vec<f32>> = recorded
        .movie
        .audio()
        .map(|track| pcm_track(track, len))
        .collect();
    check_tones(&tracks, false);

    // Each click lands where its capture time puts it on the video's
    // timeline: sample i of a track is presented with media time
    // `origin + i`.
    if !clean {
        println!(
            "SKIPPED click positions: the synthetic devices were not served on time \
             (see the engine counters above)"
        );
        return;
    }
    check_clicks(&tracks, &starts, origin, len, None);
}

/// Sync offsets of each track's source, in milliseconds, in the order of
/// [`TONES`]: none of them a multiple of the 100 ms click period, so a
/// track recorded without its offset shows its clicks in the wrong place.
const SYNC_OFFSETS_MS: [u64; 6] = [0, 13, 27, 41, 59, 263];

/// Each input of the six-track routing gets its own sync offset in the
/// routing document (ADR-0155): in the file, every click of a track sits
/// that offset after its capture time on the video's timeline, to within
/// ADR-0020's 1 ms, and the tracks still span the video to the sample
/// and keep their tones.
#[test]
fn sync_offsets_move_each_recorded_track_by_its_own_offset() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let backend = tone_backend(true);
    let feeder = Feeder::start(backend.clone(), Arc::clone(&clock));
    let engine = engine(
        Arc::new(backend.clone()),
        &clock,
        Duration::from_millis(100),
    );
    let offset_of = |endpoint: &str| {
        let index = TONES.iter().position(|(id, _)| *id == endpoint).unwrap();
        SYNC_OFFSETS_MS[index]
    };
    // The offsets are set in the routing document, as the mixer would.
    let mut document = six_track_document();
    for input in &mut document.inputs {
        let endpoint = match &input.kind {
            InputKind::DefaultLoopback => TONES[0].0,
            InputKind::Loopback(device) => device.endpoint_id.as_str(),
            other => panic!("unexpected input {other:?}"),
        };
        input.sync_offset_ms = u32::try_from(offset_of(endpoint)).unwrap();
    }
    let routing = validate(&document).unwrap();
    let plan = build_plan(&routing);
    assert_eq!(plan.sources.len(), TONES.len());
    for source in &plan.sources {
        let endpoint = match &source.endpoint {
            EndpointSelector::Default(_) => TONES[0].0.to_owned(),
            EndpointSelector::Device(device) => device.id.as_str().to_owned(),
        };
        assert_eq!(
            source.sync_offset,
            Duration::from_millis(offset_of(&endpoint))
        );
    }
    engine.apply(plan).unwrap();
    wait_for_streams(&backend, 6);
    // Longer than the longest offset, so every track starts with audio.
    std::thread::sleep(Duration::from_millis(400));

    let recorded = record(
        "av_multitrack_sync_offsets.mp4",
        video_plan(pattern_descriptor(), SIZE),
        SIZE,
        &routing,
        &engine,
        Arc::new(PcmPort),
        PCM_BACKEND,
        &clock,
        &PacedSource {
            frames: 45,
            clock: Arc::clone(&clock),
        },
        |_| std::thread::sleep(Duration::from_millis(1700)),
    );
    let clean = engine_was_clean(&engine);
    engine.shutdown();
    // A source delayed by D shows its device as if it had started D
    // later.
    let starts: HashMap<String, i64> = feeder
        .starts()
        .into_iter()
        .map(|(endpoint, start)| {
            let offset = i64::try_from(offset_of(&endpoint)).unwrap() * 1_000_000;
            (endpoint, start + offset)
        })
        .collect();
    drop(feeder);

    let frames = check_recording(&recorded);
    assert_eq!(frames, 45);
    let audio = recorded.report.audio.as_ref().unwrap();
    let origin = audio.gate.origin.unwrap();
    let len = usize::try_from(audio.gate.end.unwrap() - origin).unwrap();
    let tracks: Vec<Vec<f32>> = recorded
        .movie
        .audio()
        .map(|track| pcm_track(track, len))
        .collect();
    check_tones(&tracks, false);
    if !clean {
        println!(
            "SKIPPED click positions: the synthetic devices were not served on time \
             (see the engine counters above)"
        );
        return;
    }
    println!("sync offsets per track (ms): {SYNC_OFFSETS_MS:?}");
    check_clicks(&tracks, &starts, origin, len, None);
}

/// A device thread woken later than the engine's latency leaves a hole in
/// the mix. The engine counts it as an idle loopback, not as an underrun,
/// and the click checks must see it.
#[test]
fn a_late_device_thread_is_not_a_clean_run() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let backend = tone_backend(true);
    let feeder = Feeder::start(backend.clone(), Arc::clone(&clock));
    let engine = engine(
        Arc::new(backend.clone()),
        &clock,
        Duration::from_millis(100),
    );
    let routing = validate(&six_track_document()).unwrap();
    engine.apply(build_plan(&routing)).unwrap();
    wait_for_streams(&backend, 6);
    std::thread::sleep(Duration::from_millis(400));

    feeder.stall(250);
    // The hole is counted once a source reads its device again.
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while engine.metrics().sources.iter().all(|s| s.idle_resumes == 0) {
        assert!(std::time::Instant::now() < deadline, "no source resumed");
        std::thread::sleep(Duration::from_millis(10));
    }
    let clean = engine_was_clean(&engine);
    engine.shutdown();
    assert!(!clean, "a hole in every source went unnoticed");
}

/// A pause in the middle of a recording cuts the same span out of the
/// video and of every audio track: the file plays on without a gap,
/// each track still spans the video to the sample, and every click
/// after the pause sits where its capture time minus the pause puts it.
#[test]
fn a_pause_cuts_the_same_span_out_of_the_video_and_every_track() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let backend = tone_backend(true);
    let feeder = Feeder::start(backend.clone(), Arc::clone(&clock));
    let engine = engine(
        Arc::new(backend.clone()),
        &clock,
        Duration::from_millis(100),
    );
    let routing = validate(&six_track_document()).unwrap();
    engine.apply(build_plan(&routing)).unwrap();
    wait_for_streams(&backend, 6);
    std::thread::sleep(Duration::from_millis(200));

    // The media times around each press, read by the test.
    let presses: Arc<Mutex<Vec<i64>>> = Arc::default();
    let at = {
        let (clock, presses) = (Arc::clone(&clock), Arc::clone(&presses));
        move || {
            let now = clock.now().rescale(RATE).unwrap().ticks;
            presses.lock().unwrap().push(now);
        }
    };
    let recorded = record(
        "av_multitrack_paused.mp4",
        video_plan(pattern_descriptor(), SIZE),
        SIZE,
        &routing,
        &engine,
        Arc::new(PcmPort),
        PCM_BACKEND,
        &clock,
        &PacedSource {
            frames: 45,
            clock: Arc::clone(&clock),
        },
        |recording| {
            std::thread::sleep(Duration::from_millis(500));
            at();
            recording.pause().expect("the recording pauses");
            at();
            assert_eq!(recording.state(), RecordingState::Paused);
            assert!(recording.pause().is_err(), "paused already");
            // 13 frames or so: most tones do not fit it in whole periods,
            // so the splice shows if the cut were off.
            std::thread::sleep(Duration::from_millis(430));
            at();
            recording.resume().expect("the recording resumes");
            at();
            assert_eq!(recording.state(), RecordingState::Recording);
            std::thread::sleep(Duration::from_millis(800));
        },
    );
    let clean = engine_was_clean(&engine);
    engine.shutdown();
    let starts = feeder.starts();
    drop(feeder);

    let report = &recorded.report;
    let [span] = report.pauses.as_slice() else {
        panic!("one pause: {:?}", report.pauses);
    };
    let to_samples = |at: Timestamp| at.rescale(RATE).unwrap().ticks;
    let (cut_start, cut_end) = (to_samples(span.start), to_samples(span.end.unwrap()));
    let cut_frames = (cut_end - cut_start) / FRAME_SAMPLES;
    assert_eq!((cut_end - cut_start) % FRAME_SAMPLES, 0, "whole frames");
    // The span runs from the first slot after Pause to the first after
    // Resume: within one frame of the presses (a busy runner sleeps
    // longer than asked, so the presses are read, not assumed).
    let presses = presses.lock().unwrap().clone();
    let [pause_from, pause_to, resume_from, resume_to] = presses[..] else {
        panic!("four readings: {presses:?}");
    };
    assert!(
        cut_start >= pause_from && cut_start <= pause_to + FRAME_SAMPLES,
        "the cut starts at {cut_start}, Pause pressed in {pause_from}..{pause_to}"
    );
    assert!(
        cut_end >= resume_from && cut_end <= resume_to + FRAME_SAMPLES,
        "the cut ends at {cut_end}, Resume pressed in {resume_from}..{resume_to}"
    );
    println!("{cut_frames} frames cut");
    let frames = check_recording(&recorded);
    assert_eq!(
        u64::try_from(frames).unwrap() + report.encode.frames_paused,
        45,
        "every frame is in the file or in the pause"
    );
    assert_eq!(
        report.encode.frames_paused,
        u64::try_from(cut_frames).unwrap()
    );

    check_paused_tracks(&recorded, &starts, clean, (cut_start, cut_end));
}

/// The tones and the clicks of a recording paused once over `cut`.
fn check_paused_tracks(
    recorded: &Recorded,
    starts: &HashMap<String, i64>,
    clean: bool,
    (cut_start, cut_end): (i64, i64),
) {
    let report = &recorded.report;
    let audio = report.audio.as_ref().unwrap();
    let origin = audio.gate.origin.unwrap();
    let len = usize::try_from(audio.gate.end.unwrap() - origin).unwrap();
    let tracks: Vec<Vec<f32>> = recorded
        .movie
        .audio()
        .map(|track| pcm_track(track, len))
        .collect();
    // Each side of the splice holds its tone. Read across it, a tone
    // whose period does not divide the pause cancels itself in part.
    let splice = usize::try_from(cut_start - origin).unwrap();
    let before: Vec<Vec<f32>> = tracks
        .iter()
        .map(|track| track[..splice].to_vec())
        .collect();
    let after: Vec<Vec<f32>> = tracks
        .iter()
        .map(|track| track[splice..].to_vec())
        .collect();
    check_tones(&before, false);
    check_tones(&after, false);
    if !clean {
        println!(
            "SKIPPED click positions: the synthetic devices were not served on time \
             (see the engine counters above)"
        );
        return;
    }
    check_clicks(&tracks, starts, origin, len, Some((cut_start, cut_end)));
}

/// A recording stopped while paused ends at the pause: every track
/// still spans the video to the sample and the file is whole.
#[test]
fn a_recording_stopped_while_paused_ends_at_the_pause() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let backend = tone_backend(true);
    let feeder = Feeder::start(backend.clone(), Arc::clone(&clock));
    let engine = engine(
        Arc::new(backend.clone()),
        &clock,
        Duration::from_millis(100),
    );
    let routing = validate(&six_track_document()).unwrap();
    engine.apply(build_plan(&routing)).unwrap();
    wait_for_streams(&backend, 6);
    std::thread::sleep(Duration::from_millis(200));

    let recorded = record(
        "av_multitrack_stopped_paused.mp4",
        video_plan(pattern_descriptor(), SIZE),
        SIZE,
        &routing,
        &engine,
        Arc::new(PcmPort),
        PCM_BACKEND,
        &clock,
        &PacedSource {
            frames: 45,
            clock: Arc::clone(&clock),
        },
        |recording| {
            // Long enough for a few fragments before the pause.
            std::thread::sleep(Duration::from_millis(1_100));
            recording.pause().expect("the recording pauses");
            std::thread::sleep(Duration::from_millis(300));
        },
    );
    engine.shutdown();
    drop(feeder);

    let report = &recorded.report;
    let [span] = report.pauses.as_slice() else {
        panic!("one pause: {:?}", report.pauses);
    };
    assert_eq!(span.end, None, "stopped while paused");
    let frames = check_recording(&recorded);
    assert_eq!(
        u64::try_from(frames).unwrap() + report.encode.frames_paused,
        report.capture.frames_delivered,
        "every frame delivered is in the file or in the pause"
    );
    assert!(report.encode.frames_paused > 0);
    // The video ends where the pause began.
    let audio = report.audio.as_ref().unwrap();
    assert_eq!(
        audio.gate.end.unwrap(),
        span.start.rescale(RATE).unwrap().ticks
    );
}

/// Each click of `tracks` lands where its capture time puts it on the
/// video's timeline: sample i of a track is presented with media time
/// `origin + i`.
///
/// `cut`: the media samples `[start, end)` a pause cut out. Clicks inside
/// are gone, clicks after it sit that much earlier, and the splice, where
/// the tone jumps, may read as one more click.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn check_clicks(
    tracks: &[Vec<f32>],
    starts: &HashMap<String, i64>,
    origin: i64,
    len: usize,
    cut: Option<(i64, i64)>,
) {
    let (cut_from, cut_to) = cut.map_or((f64::INFINITY, f64::INFINITY), |(from, to)| {
        (from as f64, to as f64)
    });
    let cut_len = if cut.is_some() {
        cut_to - cut_from
    } else {
        0.0
    };
    // Where media sample `at` lands in a track: `None` in the pause.
    let place = |at: f64| -> Option<f64> {
        let at = if at < cut_from {
            at
        } else if at >= cut_to {
            at - cut_len
        } else {
            return None;
        };
        Some(at - origin as f64)
    };
    let splice = cut.map(|_| cut_from - origin as f64);
    let near_splice = |at: f64| splice.is_some_and(|splice| (at - splice).abs() <= CLICK_TOLERANCE);
    let mut worst = 0.0_f64;
    for (index, samples) in tracks.iter().enumerate() {
        let start_ns = starts[TONES[index].0];
        let device_zero = start_ns as f64 * f64::from(RATE) / 1e9;
        let end = len as f64;
        // A click within the tolerance of either end may or may not be
        // found, depending on where the track starts against the click
        // grid: it is allowed, not required. So is one at the splice.
        // The clicks up to the end of the track, the pause added back.
        let last = ((origin as f64 + end + cut_len + CLICK_TOLERANCE - device_zero)
            / CLICK_PERIOD as f64)
            .ceil()
            .max(0.0) as u64;
        let expected: Vec<f64> = (1..=last)
            .map(|k| device_zero + (k * CLICK_PERIOD) as f64)
            .filter_map(place)
            .filter(|at| *at >= -CLICK_TOLERANCE && *at < end + CLICK_TOLERANCE)
            .collect();
        let found: Vec<usize> = clicks(samples)
            .into_iter()
            .filter(|found| !near_splice(*found as f64))
            .collect();
        // Every click found is an expected one...
        #[allow(clippy::cast_precision_loss)]
        let errors: Vec<f64> = found
            .iter()
            .map(|found| {
                let found = *found as f64;
                expected
                    .iter()
                    .map(|at| found - at)
                    .min_by(|a, b| a.abs().total_cmp(&b.abs()))
                    .unwrap_or(f64::INFINITY)
            })
            .collect();
        // ... and every expected click away from the ends is found once.
        for at in expected.iter().filter(|at| {
            **at >= CLICK_TOLERANCE && **at < end - CLICK_TOLERANCE && !near_splice(**at)
        }) {
            #[allow(clippy::cast_precision_loss)]
            let near = found
                .iter()
                .filter(|found| (**found as f64 - at).abs() <= CLICK_TOLERANCE)
                .count();
            assert_eq!(
                near,
                1,
                "track {}: clicks {found:?}, expected one near {at} of {expected:?}",
                index + 1
            );
        }
        println!(
            "track {}: {} clicks, offsets from their capture time {:?} samples",
            index + 1,
            found.len(),
            errors
                .iter()
                .map(|e| (e * 10.0).round() / 10.0)
                .collect::<Vec<_>>()
        );
        worst = errors.iter().fold(worst, |worst, e| worst.max(e.abs()));
    }
    // ADR-0020's tolerance: 1 ms (48 samples) between where the audio is
    // and where its timestamp says it is. Eleven runs here stayed within
    // 1.6 samples.
    println!("largest click offset: {worst:.1} samples");
    assert!(
        worst <= CLICK_TOLERANCE,
        "a click is {worst} samples from its capture time"
    );
}

#[cfg(windows)]
mod windows {
    use super::*;
    use openrecord_application::ports::audio::{
        AudioDeviceBackend, AudioDeviceError, AudioDeviceEvent, AudioDeviceSubscription,
        AudioEndpointId, AudioEndpointInfo, PendingAudioStream,
    };
    use openrecord_application::ports::capture::VideoCapturePort;
    use openrecord_audio_codecs::{AudioCodecRegistry, MfAacDecoder, MF_AAC_BACKEND};
    use openrecord_audio_devices::wasapi::{MmcssThreads, WasapiBackend};
    use openrecord_capture::windows::WindowsCapturePort;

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

    /// The first channel of every audio track, decoded, `len` samples
    /// from the presentation start.
    fn decode(movie: &fmp4::Movie, len: usize) -> Vec<Vec<f32>> {
        movie
            .audio()
            .map(|track| {
                let mut decoder =
                    MfAacDecoder::new(track.sample_rate, 2, &track.codec_config).unwrap();
                let mut out = Vec::new();
                for sample in &track.samples {
                    decoder.decode(&sample.data, &mut out).unwrap();
                }
                decoder.finish(&mut out).unwrap();
                let skip = usize::try_from(track.edit_media_time.unwrap_or(0)).unwrap();
                let left: Vec<f32> = out.iter().step_by(2).skip(skip).copied().collect();
                assert!(left.len() >= len);
                left[..len].to_vec()
            })
            .collect()
    }

    #[test]
    fn engine_tracks_in_media_foundation_aac() {
        if !available() {
            return;
        }
        let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
        let backend = tone_backend(true);
        let feeder = Feeder::start(backend.clone(), Arc::clone(&clock));
        let engine = engine(
            Arc::new(backend.clone()),
            &clock,
            Duration::from_millis(100),
        );
        let routing = validate(&six_track_document()).unwrap();
        engine.apply(build_plan(&routing)).unwrap();
        wait_for_streams(&backend, 6);
        std::thread::sleep(Duration::from_millis(200));

        let recorded = record(
            "av_multitrack_mf_aac.mp4",
            video_plan(pattern_descriptor(), SIZE),
            SIZE,
            &routing,
            &engine,
            Arc::new(AudioCodecRegistry::new()),
            MF_AAC_BACKEND,
            &clock,
            &PacedSource {
                frames: 45,
                clock: Arc::clone(&clock),
            },
            |_| std::thread::sleep(Duration::from_millis(1700)),
        );
        engine.shutdown();
        drop(feeder);

        check_recording(&recorded);
        let audio = recorded.report.audio.as_ref().unwrap();
        let len = usize::try_from(audio.gate.end.unwrap() - audio.gate.origin.unwrap()).unwrap();
        for track in recorded.movie.audio() {
            assert_eq!(track.codec_config, [0x11, 0x90], "AAC-LC 48 kHz stereo");
        }
        check_tones(&decode(&recorded.movie, len), false);
    }

    /// Desktop Audio from WASAPI, the tone endpoints from the fake
    /// backend. Capture endpoints are refused.
    #[derive(Debug)]
    struct DesktopPlusTones {
        desktop: WasapiBackend,
        tones: FakeDeviceBackend,
    }

    fn is_tone(id: &AudioEndpointId) -> bool {
        TONES.iter().any(|(name, _)| *name == id.as_str())
    }

    impl AudioDeviceBackend for DesktopPlusTones {
        fn backend_id(&self) -> &'static str {
            "test.desktop-plus-tones"
        }

        fn enumerate(&self) -> Result<Vec<AudioEndpointInfo>, AudioDeviceError> {
            let mut endpoints = self.desktop.enumerate()?;
            endpoints.extend(self.tones.enumerate()?.into_iter().map(|mut endpoint| {
                endpoint.is_default_console = false;
                endpoint.is_default_communications = false;
                endpoint
            }));
            Ok(endpoints)
        }

        fn open_loopback(
            &self,
            render: &AudioEndpointId,
        ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
            if is_tone(render) {
                self.tones.open_loopback(render)
            } else {
                self.desktop.open_loopback(render)
            }
        }

        fn open_capture(
            &self,
            _capture: &AudioEndpointId,
        ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
            Err(AudioDeviceError::Unsupported(
                "this test never opens a capture endpoint".into(),
            ))
        }

        fn subscribe(
            &self,
            events: Sender<AudioDeviceEvent>,
        ) -> Result<Box<dyn AudioDeviceSubscription>, AudioDeviceError> {
            self.desktop.subscribe(events)
        }
    }

    /// Deletes a recording and its journal when dropped, also when a
    /// check panics: a live run captures the screen and whatever the
    /// render endpoint plays, and none of it is kept.
    struct Discard(PathBuf);

    impl Drop for Discard {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(journal_path_for(&self.0));
            let _ = std::fs::remove_file(&self.0);
        }
    }

    #[test]
    #[ignore = "records the primary display and the default render endpoint; run with --ignored"]
    fn live_desktop_audio_and_tones_with_the_display() {
        if !available() {
            return;
        }
        let _discard =
            Discard(Path::new(env!("CARGO_TARGET_TMPDIR")).join("av_multitrack_live.mp4"));
        assert!(WindowsCapturePort::is_supported(), "WGC not supported");
        let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
        let tones = tone_backend(false);
        let feeder = Feeder::start(tones.clone(), Arc::clone(&clock));
        let backend = Arc::new(DesktopPlusTones {
            desktop: WasapiBackend::new(Arc::clone(&clock), Arc::new(MmcssThreads)),
            tones: tones.clone(),
        });
        let engine = engine(backend, &clock, AudioEngineConfig::default().latency);
        let routing = validate(&six_track_document()).unwrap();
        engine.apply(build_plan(&routing)).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        let sources = engine.metrics().sources;
        for source in &sources {
            println!("engine source {:?}: {:?}", source.key, source.status);
        }

        let port = WindowsCapturePort::new(Arc::clone(&clock));
        let display = block_on(port.enumerate())
            .expect("enumerate displays")
            .first()
            .expect("no display")
            .clone();
        let size = (640, 360);
        let mut plan = video_plan(display, size);
        plan.repeat_after = Some(openrecord_application::services::recording::DEFAULT_REPEAT_AFTER);
        plan.encoder.latency = LatencyMode::LowLatency;
        let recorded = record(
            "av_multitrack_live.mp4",
            plan,
            size,
            &routing,
            &engine,
            Arc::new(AudioCodecRegistry::new()),
            MF_AAC_BACKEND,
            &clock,
            &port,
            |_| std::thread::sleep(Duration::from_secs(5)),
        );
        let metrics = engine.metrics();
        engine.shutdown();
        drop(feeder);
        for source in &metrics.sources {
            println!(
                "engine source {:?}: {:?}, {} packets, {} gap frames, {} underrun blocks",
                source.key,
                source.status,
                source.packets,
                source.gap_frames,
                source.underrun_blocks
            );
        }

        let frames = check_recording(&recorded);
        assert!(frames > 0);
        let audio = recorded.report.audio.as_ref().unwrap();
        let len = usize::try_from(audio.gate.end.unwrap() - audio.gate.origin.unwrap()).unwrap();
        let decoded = decode(&recorded.movie, len);
        // Track 1 holds whatever the default render endpoint played,
        // possibly silence: only its level is reported.
        let peak = decoded[0].iter().fold(0.0_f32, |peak, s| peak.max(s.abs()));
        println!("Desktop Audio (Track 1): peak {peak:.4}");
        check_tones(&decoded, true);
        println!(
            "deleting {} at the end of the test",
            recorded.path.display()
        );
    }
}
