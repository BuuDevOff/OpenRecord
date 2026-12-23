//! Recordings with sound through the app's own wiring (ADR-0074): the
//! recorder service, the launcher, the application's audio engine with
//! the routing read from an `audio-routing.json`, and the exit sequence
//! of `main`. Only the picture and the devices are synthetic:
//!
//! - the picture is a moving pattern paced by the media clock, encoded
//!   by rav1e at 160×90 (the display capture needs a desktop session);
//! - the devices are fake render endpoints playing tones and a fake
//!   microphone (the default capture endpoint), so a test would see a
//!   capture stream if the app opened one. No real device is opened.
//!
//! The audio is encoded by Media Foundation AAC and decoded back by it;
//! without that encoder the sound test reports a skip (set
//! `OPENRECORD_REQUIRE_MF=1` to make it fail instead). Files go to a
//! folder under the system's temporary directory, removed when a test
//! ends.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use crossbeam_channel::{bounded, Sender, TrySendError};
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::audio::{AudioFlow, NoRealtimeThreads, PacketFlags, StreamMode};
use openrecord_application::ports::audio_routing::AudioRoutingRepository;
use openrecord_application::ports::capture::{
    CaptureError, CaptureEvent, CaptureSourceId, CapturedVideoFrame, PermissionKind,
    PermissionState, VideoCaptureConfig, VideoCaptureMetricsSnapshot, VideoCaptureOpenResult,
    VideoCapturePort, VideoCaptureSession, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use openrecord_application::ports::compositor::CanvasFormat;
use openrecord_application::ports::encoding::{
    BackendId, GopConfig, LatencyMode, QualityPreset, RateControlMode, VideoCodec,
    VideoEncoderConfig,
};
use openrecord_application::ports::muxing::Container;
use openrecord_application::ports::recorder::{
    LaunchError, RecordedFile, Recorder, RecorderError, RecorderStatus, RecordingContainer,
    RecordingLauncher, ONLY_FRAGMENTED_MP4,
};
use openrecord_application::services::mux_loop::SyncPolicy;
use openrecord_application::services::recorder::RecorderService;
use openrecord_application::services::recording::RecordingPlan;
use openrecord_application::services::recording_audio::{AudioGateExit, AudioRecordingReport};
use openrecord_application::ApplicationError;
use openrecord_audio::testing::fake_backend::{default_format, FakeDeviceBackend, FakeStream};
use openrecord_audio::testing::signal::goertzel_amplitude;
use openrecord_audio::testing::sim_device::SimDevice;
use openrecord_audio::AudioEngineConfig;
use openrecord_audio_codecs::{AudioCodecRegistry, MfAacDecoder};
use openrecord_compositor::CpuConverter;
use openrecord_domain::audio_routing::{
    default_document, AudioRoutingState, DeviceRef, InputKind, NodeRef, TapPoint,
};
use openrecord_domain::ids::RecordingSessionId;
use openrecord_encoding::{Rav1eBackend, RAV1E_BACKEND_ID};
use openrecord_media_core::{
    ColorSpace, FrameRate, MediaClock, PixelFormat, SystemMediaClock, Timestamp, VideoFrame,
    NANOSECOND_TIME_BASE,
};
use openrecord_recovery::{journal_container, journal_path_for, read_journal};
use openrecord_storage::{JsonAudioRoutingRepository, AUDIO_ROUTING_FILE};
use openrecord_tests::{fmp4, mkv};

use super::folder_service;
use super::launch::{create_output, AvLauncher, Created, VideoParts, VideoSide, AUDIO_WAIT};
use crate::sound::{AppAudio, AudioEncoders, EngineParts, NoSound};

const RATE: u32 = 48_000;
const SIZE: (u32, u32) = (160, 90);
/// The default render endpoint (Desktop Audio, Track 1) and a second
/// render endpoint the saved routing records on Track 2, with their
/// tones.
const SPEAKERS: (&str, f64) = ("speakers", 440.0);
const SECOND: (&str, f64) = ("game", 1_000.0);
/// The default capture endpoint, with a tone of its own: the app must
/// never open it with these routings.
const MICROPHONE: (&str, f64) = ("microphone", 1_700.0);
const TONE_LEVEL: f64 = 0.25;
const RECORD_FOR: Duration = Duration::from_secs(3);

/// Classic MP4 and MOV recordings finished in place (ADR-0264).
mod finish;
/// Tracks recorded in Opus (ADR-0310).
mod opus;

/// A WHIP channel turned on during a recording goes live with its sound.
mod late_whip;
/// Go Live on the app's own pipelines to a server on loopback, with sound.
mod live;

// ---------------------------------------------------------------------------
// Synthetic devices
// ---------------------------------------------------------------------------

fn devices() -> FakeDeviceBackend {
    let backend = FakeDeviceBackend::new();
    // The first endpoint of each flow is its default.
    for (id, _) in [SPEAKERS, SECOND] {
        backend.add_endpoint(id, id, AudioFlow::Render, default_format(RATE, 2));
    }
    backend.add_endpoint(
        MICROPHONE.0,
        MICROPHONE.0,
        AudioFlow::Capture,
        default_format(RATE, 1),
    );
    backend
}

/// Plays the device thread of every running fake stream: its endpoint's
/// tone in 10 ms packets as the media clock reaches them.
struct Feeder {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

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
                        let id = stream.endpoint().as_str();
                        let Some((_, freq)) = [SPEAKERS, SECOND, MICROPHONE]
                            .into_iter()
                            .find(|(e, _)| *e == id)
                        else {
                            continue;
                        };
                        let channels = stream.format().channels;
                        let device = SimDevice::new(RATE, channels, 480, now, freq, TONE_LEVEL);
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

impl Drop for Feeder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Wait (up to 10 s) until `count` fake streams run.
fn wait_for_streams(backend: &FakeDeviceBackend, count: usize) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while backend.running_streams().len() < count {
        assert!(
            Instant::now() < deadline,
            "{} of {count} streams running",
            backend.running_streams().len()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The endpoints the app opened, each with its mode.
fn opened(backend: &FakeDeviceBackend) -> BTreeSet<(String, bool)> {
    backend
        .streams()
        .iter()
        .map(|stream| {
            (
                stream.endpoint().as_str().to_owned(),
                stream.mode() == StreamMode::Loopback,
            )
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Video: a moving pattern paced by the media clock
// ---------------------------------------------------------------------------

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

/// Delivers a frame each time the clock reaches its slot at 30 fps,
/// until stopped. Like a display capture, it drops a frame the pipeline
/// has no room for: a debug build may encode slower than real time, and
/// the recording still spans the time it ran.
#[derive(Debug)]
struct PacedSource {
    clock: Arc<dyn MediaClock>,
}

#[derive(Debug)]
struct PacedSession {
    clock: Arc<dyn MediaClock>,
    descriptor: VideoCaptureSourceDescriptor,
    sender: Option<Sender<CapturedVideoFrame>>,
    stop: Arc<AtomicBool>,
    producer: Option<JoinHandle<(u64, u64)>>,
    delivered: u64,
    dropped: u64,
}

impl VideoCaptureSession for PacedSession {
    fn start(&mut self) -> Result<(), CaptureError> {
        let sender = self.sender.take().ok_or(CaptureError::SourceClosed)?;
        let source = self.descriptor.id.clone();
        let clock = Arc::clone(&self.clock);
        let stop = Arc::clone(&self.stop);
        self.producer = Some(std::thread::spawn(move || {
            let start = clock.now().as_nanos().unwrap();
            let (mut sent, mut dropped) = (0, 0);
            for index in 0.. {
                let at = start
                    + FrameRate::FPS_30
                        .pts(index)
                        .rescale(NANOSECOND_TIME_BASE)
                        .unwrap()
                        .ticks;
                loop {
                    if stop.load(Ordering::Acquire) {
                        return (sent, dropped);
                    }
                    let wait = at - clock.now().as_nanos().unwrap();
                    if wait <= 0 {
                        break;
                    }
                    std::thread::sleep(
                        Duration::from_nanos(wait.unsigned_abs()).min(Duration::from_millis(5)),
                    );
                }
                let frame = pattern(index, Timestamp::from_nanos(at));
                let captured = CapturedVideoFrame {
                    capture_pts: frame.pts(),
                    frame,
                    source: source.clone(),
                    dropped_since_last: 0,
                };
                match sender.try_send(captured) {
                    Ok(()) => sent += 1,
                    Err(TrySendError::Full(_)) => dropped += 1,
                    Err(TrySendError::Disconnected(_)) => break,
                }
            }
            (sent, dropped)
        }));
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        self.stop.store(true, Ordering::Release);
        if let Some(producer) = self.producer.take() {
            (self.delivered, self.dropped) = producer.join().unwrap_or((0, 0));
        }
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.descriptor
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot {
            frames_delivered: self.delivered,
            frames_dropped: self.dropped,
            ..VideoCaptureMetricsSnapshot::default()
        }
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
                clock: Arc::clone(&self.clock),
                descriptor: source.clone(),
                sender: Some(frames_tx),
                stop: Arc::new(AtomicBool::new(false)),
                producer: None,
                delivered: 0,
                dropped: 0,
            }),
            frames: frames_rx,
            events: events_rx,
        })
    }
}

/// The picture of these tests: the paced pattern, rav1e AV1 at 160×90.
struct PatternVideo;

impl VideoSide for PatternVideo {
    fn setup(&self) -> Result<String, String> {
        Ok("Paced pattern, 160×90 at 30 fps, AV1 (software).".into())
    }

    fn name(&self) -> &'static str {
        "test-pattern"
    }

    fn open(&self, clock: &Arc<dyn MediaClock>, session: u64) -> Result<VideoParts, LaunchError> {
        let canvas = CanvasFormat {
            width: SIZE.0,
            height: SIZE.1,
            pixel_format: PixelFormat::I420,
            color_space: ColorSpace::BT709_SDR,
        };
        let plan = RecordingPlan {
            id: RecordingSessionId::from_raw(session),
            title: "recording".into(),
            source: pattern_descriptor(),
            capture: VideoCaptureConfig {
                frame_rate: FrameRate::FPS_30,
                frame_queue_capacity: 8,
                ..VideoCaptureConfig::default()
            },
            encoder_backend: BackendId::new(RAV1E_BACKEND_ID),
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
            sync_policy: SyncPolicy::EveryCheckpoint,
            container: Container::FMp4,
            packet_queue_capacity: 64,
            drain_timeout: Duration::from_secs(300),
        };
        Ok(VideoParts {
            plan,
            capture: Box::new(PacedSource {
                clock: Arc::clone(clock),
            }),
            encoding: Box::new(Rav1eBackend),
            converter: Box::new(CpuConverter::new(canvas).map_err(|error| {
                LaunchError::Failed(format!("the test canvas failed: {error}"))
            })?),
            canvas: None,
        })
    }
}

// ---------------------------------------------------------------------------
// The app around them
// ---------------------------------------------------------------------------

/// A folder under the system's temporary directory, removed when
/// dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("openrecord-sound-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The routing a user saved: the default one (Desktop Audio through the
/// Master bus into Track 1, six recorded tracks) plus the second render
/// endpoint into Track 2, written to `audio-routing.json` in `dir` and
/// opened the way `main` opens it.
fn saved_routing(
    dir: &Path,
) -> Arc<openrecord_application::services::audio_routing::AudioRoutingService> {
    let mut document = default_document();
    let add = document.add_input_command(
        "Game",
        InputKind::Loopback(DeviceRef {
            endpoint_id: SECOND.0.into(),
            name_hint: None,
            stable_id: None,
        }),
    );
    add.apply(&mut document).unwrap();
    let game = document.inputs.last().unwrap().id;
    let connect = document.connect_command(
        NodeRef::Input(game),
        NodeRef::Track(document.tracks[1].id),
        TapPoint::PostFader,
    );
    connect.apply(&mut document).unwrap();
    let path = dir.join(AUDIO_ROUTING_FILE);
    {
        let opened = JsonAudioRoutingRepository::open(&path).unwrap();
        opened
            .repository
            .save(&AudioRoutingState {
                document,
                presets: Vec::new(),
                effect_presets: Vec::new(),
            })
            .unwrap();
    }
    crate::open_audio_routing(&path, &mut openrecord_ui::UiServices::in_memory())
        .expect("the saved routing opens")
}

/// The engine the app starts, on the fake devices. 100 ms between
/// capture and mix: tests run in parallel, and a busy machine that wakes
/// the feeder late must not starve the mixer.
fn engine_parts(backend: &FakeDeviceBackend, clock: &Arc<dyn MediaClock>) -> EngineParts {
    EngineParts {
        config: AudioEngineConfig {
            latency: Duration::from_millis(100),
            ..AudioEngineConfig::default()
        },
        devices: Arc::new(backend.clone()),
        realtime: Arc::new(NoRealtimeThreads),
        clock: Arc::clone(clock),
    }
}

fn recorder(launcher: AvLauncher<PatternVideo>, dir: &Path) -> RecorderService {
    RecorderService::new(
        Arc::new(launcher),
        folder_service(
            Arc::new(InMemoryPreferencesStore::default()),
            Some(dir.join("Open Record")),
            None,
        ),
    )
}

/// Record for `duration`; returns the file and the note shown while it
/// ran.
fn record(recorder: &RecorderService, duration: Duration) -> (RecordedFile, Option<String>) {
    let path = recorder.start().expect("the recording starts");
    std::thread::sleep(duration);
    let RecorderStatus::Recording { note, .. } = recorder.status() else {
        panic!("not recording: {:?}", recorder.status());
    };
    let file = recorder.stop().expect("the recording stops");
    assert_eq!(file.path, path);
    (file, note)
}

/// The files in the recordings folder, by name.
fn files_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir.join("Open Record"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn mf_available() -> bool {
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

/// The first channel of `track` decoded by Media Foundation, its
/// priming dropped, `len` samples.
fn decode(track: &fmp4::Track, len: usize) -> Vec<f32> {
    let mut decoder = MfAacDecoder::new(track.sample_rate, 2, &track.codec_config).unwrap();
    let mut out = Vec::new();
    for sample in &track.samples {
        decoder.decode(&sample.data, &mut out).unwrap();
    }
    decoder.finish(&mut out).unwrap();
    let skip = usize::try_from(track.edit_media_time.unwrap_or(0)).unwrap();
    let left: Vec<f32> = out.iter().step_by(2).skip(skip).copied().collect();
    assert!(left.len() >= len, "{} of {len} samples decoded", left.len());
    left[..len].to_vec()
}

/// Each track of `movie`: AAC-LC, starting at 0 with the picture (its
/// priming, if any, skipped by its edit list), every packet of `report`
/// in the file, decodable by Media Foundation over the video's `span`;
/// Track 1 holds Desktop Audio, Track 2 the second endpoint, the others
/// nothing, and none the microphone.
fn check_routed_tracks(movie: &fmp4::Movie, report: &AudioRecordingReport, span: i64) {
    let len = usize::try_from(span).unwrap();
    for (index, track) in movie.tracks[1..].iter().enumerate() {
        assert_eq!(&track.handler, b"soun");
        assert_eq!(&track.entry, b"mp4a");
        assert_eq!(track.codec_config, [0x11, 0x90], "AAC-LC 48 kHz stereo");
        assert_eq!(track.name, format!("Track {}", index + 1));
        assert_eq!(track.samples[0].decode_time, 0);
        // The encoder's measured delay, skipped by an edit list when it
        // is not 0; never an empty edit, which would start the track late.
        let priming = track.edit_media_time.unwrap_or(0);
        assert!(priming >= 0);
        assert!(
            !track.edits.iter().any(|(_, media)| *media < 0),
            "no empty edit"
        );
        assert_eq!(track.samples.len() as u64, report.tracks[index].packets);
        let samples = decode(track, len);
        let at = |freq| goertzel_amplitude(&samples, freq, RATE);
        let peak = samples.iter().fold(0.0_f32, |peak, s| peak.max(s.abs()));
        let (speakers, second, microphone) = (at(SPEAKERS.1), at(SECOND.1), at(MICROPHONE.1));
        println!(
            "track {}: {} AAC packets, priming {priming}; {} Hz at {speakers:.3}, \
             {} Hz at {second:.3}, {} Hz at {microphone:.4}, peak {peak:.3}",
            index + 1,
            track.samples.len(),
            SPEAKERS.1,
            SECOND.1,
            MICROPHONE.1,
        );
        assert!(microphone < 0.01, "track {}: the microphone", index + 1);
        match index {
            0 => {
                assert!(speakers > TONE_LEVEL * 0.8, "Desktop Audio on Track 1");
                assert!(second < 0.01);
            }
            1 => {
                assert!(second > TONE_LEVEL * 0.8, "the second endpoint on Track 2");
                assert!(speakers < 0.01);
            }
            _ => assert!(peak < 1e-3, "track {} is silent", index + 1),
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn a_recording_holds_the_picture_and_every_routed_track_in_aac() {
    if !mf_available() {
        return;
    }
    let scratch = Scratch::new("routed");
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let backend = devices();
    let feeder = Feeder::start(backend.clone(), Arc::clone(&clock));
    let audio = Arc::new(
        AppAudio::start(
            engine_parts(&backend, &clock),
            Some(saved_routing(&scratch.0)),
            AudioEncoders::platform(),
        )
        // A debug build may encode the picture slower than real time
        // under load: hold up to five minutes of audio so every track is
        // still cut at the video's last frame.
        .with_hold_blocks(30_000),
    );
    let (reports_tx, reports) = mpsc::channel::<AudioRecordingReport>();
    let recorder = recorder(
        AvLauncher::new(PatternVideo, Some(Arc::clone(&audio)), Arc::clone(&clock))
            .with_audio_reports(reports_tx),
        &scratch.0,
    );
    wait_for_streams(&backend, 2);
    std::thread::sleep(Duration::from_millis(200));

    let (file, note) = record(&recorder, RECORD_FOR);
    assert_eq!(note, None, "a recording with sound has nothing to say");
    // What `main` does once the window closed: nothing records any
    // more, and the engine stops with every device stream.
    assert_eq!(
        crate::stop_media_on_exit(&recorder, &audio, Duration::from_secs(10)),
        (false, true)
    );
    assert!(backend.running_streams().is_empty());
    assert!(backend.streams().iter().all(FakeStream::is_stopped));
    drop(feeder);
    // Loopback of the two render endpoints of the routing; never the
    // microphone, never a capture stream.
    assert_eq!(
        opened(&backend),
        BTreeSet::from([(SECOND.0.to_owned(), true), (SPEAKERS.0.to_owned(), true),])
    );

    assert!(file.complete, "{file:?}");
    let report = reports.recv_timeout(Duration::from_secs(5)).unwrap();
    let data = std::fs::read(&file.path).unwrap();
    let movie = fmp4::read(&data).expect("a readable file");
    println!("{}", fmp4::describe(&movie));

    // The picture first, then the six recorded tracks of the routing.
    assert_eq!(movie.tracks.len(), 7);
    let video = &movie.tracks[0];
    assert_eq!(&video.handler, b"vide");
    assert_eq!(video.samples.len() as u64, file.frames);
    assert_eq!(video.samples[0].decode_time, 0);
    assert!(file.frames > 0);
    // The picture spans most of the time recorded, whatever a debug build
    // could encode of it (frames it had no room for were dropped at
    // capture). The file starts at the first frame encoded: a debug rav1e
    // took about half a second for it on a loaded CI runner (2.47 and
    // 2.50 s of 3 s) and over a second on a full machine, so the bound
    // leaves two seconds for that.
    let video_seconds = video
        .samples
        .iter()
        .map(|s| f64::from(s.duration))
        .sum::<f64>()
        / f64::from(video.timescale);
    assert!(video_seconds > 1.0, "{video_seconds} s of video");

    // Every track is cut to the video's first and last frame, to the
    // sample.
    assert_eq!(report.gate.exit, AudioGateExit::Ended);
    let (origin, end) = (report.gate.origin.unwrap(), report.gate.end.unwrap());
    let span = end - origin;
    let video_span: u64 = video.samples.iter().map(|s| u64::from(s.duration)).sum();
    assert_eq!(
        u64::try_from(span).unwrap() * u64::from(video.timescale),
        video_span * u64::from(RATE),
        "the audio spans the video exactly"
    );
    assert_eq!(report.tracks.len(), 6);
    for (index, track) in report.tracks.iter().enumerate() {
        assert_eq!(track.name, format!("Track {}", index + 1));
        assert_eq!(i64::try_from(track.gate.samples_forwarded).unwrap(), span);
        assert!(track.gate.reached_end, "track {}", index + 1);
        assert_eq!(track.gate.blocks_dropped_waiting, 0);
        assert_eq!(track.gate.blocks_forwarded_early, 0);
    }

    check_routed_tracks(&movie, &report, span);

    // The journal vouches for the whole file.
    let journal = read_journal(&std::fs::read(journal_path_for(&file.path)).unwrap()).unwrap();
    let finalized = journal.finalized.expect("a final journal record");
    assert!(finalized.durable);
    assert_eq!(finalized.committed.bytes_written, file.bytes);
    println!(
        "{} frames, {span} samples per track ({:.3} s) from media time {origin}; {} bytes",
        file.frames,
        f64::from(u32::try_from(span).unwrap()) / f64::from(RATE),
        file.bytes
    );
}

/// The Recording page's choice of tracks (ADR-0191): the launcher's own
/// pipeline writes the chosen tracks of the routing and leaves the others
/// out, records the picture alone when none is chosen, with nothing to
/// say about it, and refuses the Mobile canvas by name.
#[test]
fn a_choice_of_tracks_records_the_chosen_tracks_only() {
    use openrecord_application::ports::recorder::{
        RecordedCanvas, RecordedTracks, RecordingChoice, ONLY_PC_CANVAS,
    };
    use openrecord_domain::canvas::CanvasMode;
    use openrecord_domain::ids::CanvasId;

    if !mf_available() {
        return;
    }
    let scratch = Scratch::new("chosen-tracks");
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let backend = devices();
    let feeder = Feeder::start(backend.clone(), Arc::clone(&clock));
    let routing = saved_routing(&scratch.0);
    let second = routing.document().tracks[1].id;
    let audio = Arc::new(
        AppAudio::start(
            engine_parts(&backend, &clock),
            Some(routing),
            AudioEncoders::platform(),
        )
        .with_hold_blocks(30_000),
    );
    let launcher = AvLauncher::new(PatternVideo, Some(Arc::clone(&audio)), Arc::clone(&clock));
    wait_for_streams(&backend, 2);
    std::thread::sleep(Duration::from_millis(200));
    let record_choice = |name: &str, tracks: RecordedTracks| {
        let path = scratch.0.join(name);
        let choice = RecordingChoice {
            canvas: None,
            tracks,
        };
        let run = launcher
            .launch_selected(&path, RecordingContainer::FragmentedMp4, None, &choice)
            .unwrap_or_else(|error| panic!("{name} starts: {error:?}"));
        std::thread::sleep(Duration::from_millis(800));
        assert_eq!(run.note(), None, "{name}: nothing to say");
        let file = run.stop().expect("the recording stops");
        assert!(file.complete, "{file:?}");
        fmp4::read(&std::fs::read(&file.path).unwrap()).expect("a readable file")
    };

    let chosen = record_choice("Track 2 only.mp4", RecordedTracks::only([second]));
    let names: Vec<&str> = chosen.tracks[1..]
        .iter()
        .map(|track| track.name.as_str())
        .collect();
    assert_eq!(names, ["Track 2"], "the chosen track alone");
    assert_eq!(&chosen.tracks[0].handler, b"vide");

    let silent = record_choice("No track.mp4", RecordedTracks::only([]));
    assert_eq!(silent.tracks.len(), 1, "the picture alone");

    let mobile = RecordingChoice {
        canvas: Some(RecordedCanvas {
            id: CanvasId::from_raw(2),
            name: "Mobile".to_owned(),
            mode: CanvasMode::Mobile,
        }),
        tracks: RecordedTracks::All,
    };
    let path = scratch.0.join("Mobile.mp4");
    match launcher.launch_selected(&path, RecordingContainer::FragmentedMp4, None, &mobile) {
        Err(LaunchError::Failed(reason)) => assert_eq!(reason, ONLY_PC_CANVAS),
        Err(other) => panic!("refused otherwise: {other:?}"),
        Ok(_) => panic!("a Mobile canvas was recorded"),
    }
    assert!(!path.exists());
    audio.stop();
    drop(feeder);
}

#[test]
fn without_an_engine_the_recording_has_the_picture_and_says_why() {
    let scratch = Scratch::new("no-engine");
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let audio = Arc::new(AppAudio::unavailable(
        NoSound::EngineFailed,
        AudioEncoders::platform(),
    ));
    let recorder = recorder(
        AvLauncher::new(PatternVideo, Some(Arc::clone(&audio)), clock),
        &scratch.0,
    );
    let (file, note) = record(&recorder, Duration::from_secs(1));
    assert_eq!(note.as_deref(), Some(NoSound::EngineFailed.sentence()));
    assert!(file.complete, "{file:?}");
    let movie = fmp4::read(&std::fs::read(&file.path).unwrap()).unwrap();
    assert_eq!(movie.tracks.len(), 1, "the picture only");
    assert_eq!(movie.tracks[0].samples.len() as u64, file.frames);
    assert_eq!(
        crate::stop_media_on_exit(&recorder, &audio, Duration::from_secs(10)),
        (false, false)
    );
}

#[test]
fn tracks_that_fail_to_start_leave_a_recording_of_the_picture() {
    let scratch = Scratch::new("tracks-fail");
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let backend = devices();
    let feeder = Feeder::start(backend.clone(), Arc::clone(&clock));
    // An encoder backend nothing provides: every track fails to open.
    let audio = Arc::new(AppAudio::start(
        engine_parts(&backend, &clock),
        None,
        AudioEncoders {
            port: Arc::new(AudioCodecRegistry::new()),
            aac: Some(BackendId::new("test.no-such-encoder")),
        },
    ));
    let recorder = recorder(
        AvLauncher::new(PatternVideo, Some(Arc::clone(&audio)), Arc::clone(&clock)),
        &scratch.0,
    );
    wait_for_streams(&backend, 1);
    let (file, note) = record(&recorder, Duration::from_secs(1));
    assert_eq!(note.as_deref(), Some(NoSound::TracksFailed.sentence()));
    assert!(file.complete, "{file:?}");
    let movie = fmp4::read(&std::fs::read(&file.path).unwrap()).unwrap();
    assert_eq!(movie.tracks.len(), 1, "the picture only");
    // The first attempt left nothing behind: one recording, one journal.
    let name = file
        .path
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        files_in(&scratch.0),
        [name.clone(), format!("{name}.orjournal")]
    );
    assert_eq!(
        crate::stop_media_on_exit(&recorder, &audio, Duration::from_secs(10)),
        (false, true)
    );
    drop(feeder);
    assert_eq!(
        opened(&backend),
        BTreeSet::from([(SPEAKERS.0.to_owned(), true)])
    );
}

#[test]
fn a_recording_still_running_at_exit_ends_with_its_tracks_before_the_engine_stops() {
    if !mf_available() {
        return;
    }
    let scratch = Scratch::new("exit");
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let backend = devices();
    let feeder = Feeder::start(backend.clone(), Arc::clone(&clock));
    let audio = Arc::new(
        AppAudio::start(
            engine_parts(&backend, &clock),
            Some(saved_routing(&scratch.0)),
            AudioEncoders::platform(),
        )
        .with_hold_blocks(30_000),
    );
    let (reports_tx, reports) = mpsc::channel::<AudioRecordingReport>();
    let recorder = recorder(
        AvLauncher::new(PatternVideo, Some(Arc::clone(&audio)), Arc::clone(&clock))
            .with_audio_reports(reports_tx),
        &scratch.0,
    );
    wait_for_streams(&backend, 2);
    let path = recorder.start().expect("the recording starts");
    std::thread::sleep(Duration::from_secs(1));

    // The window closed with the recording running: `main` stops it,
    // then the engine.
    assert_eq!(
        crate::stop_media_on_exit(&recorder, &audio, Duration::from_secs(10)),
        (true, true)
    );
    assert!(backend.running_streams().is_empty());
    drop(feeder);

    // The recording ended while the engine still ran: every track
    // reached the picture's last frame, to the sample.
    let report = reports.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(report.gate.exit, AudioGateExit::Ended);
    let span = report.gate.end.unwrap() - report.gate.origin.unwrap();
    assert_eq!(report.tracks.len(), 6);
    for (index, track) in report.tracks.iter().enumerate() {
        assert!(track.gate.reached_end, "track {}", index + 1);
        assert_eq!(i64::try_from(track.gate.samples_forwarded).unwrap(), span);
    }
    let movie = fmp4::read(&std::fs::read(&path).unwrap()).expect("a readable file");
    assert_eq!(movie.tracks.len(), 7, "the picture and six tracks");
    let video = &movie.tracks[0];
    let video_span: u64 = video.samples.iter().map(|s| u64::from(s.duration)).sum();
    assert_eq!(
        u64::try_from(span).unwrap() * u64::from(video.timescale),
        video_span * u64::from(RATE),
        "the audio spans the video exactly"
    );
    let journal = read_journal(&std::fs::read(journal_path_for(&path)).unwrap()).unwrap();
    assert!(journal.finalized.expect("a final journal record").durable);
    println!(
        "stopped at exit: {} frames, {span} samples per track",
        video.samples.len()
    );
}

#[test]
fn an_engine_still_starting_delays_a_free_name_only_and_is_named() {
    let scratch = Scratch::new("starting");
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let audio = Arc::new(AppAudio::still_starting(AudioEncoders::platform()));
    let launcher = AvLauncher::new(PatternVideo, Some(Arc::clone(&audio)), clock);

    // A taken name, or a journal left under it, is reported at once: the
    // recorder tries the next of its 99 names without waiting each time
    // for the engine.
    let taken = scratch.0.join("taken.mp4");
    std::fs::write(&taken, b"").unwrap();
    let orphan = scratch.0.join("orphan.mp4");
    std::fs::write(journal_path_for(&orphan), b"").unwrap();
    for path in [&taken, &orphan] {
        let asked = Instant::now();
        assert!(matches!(
            launcher.launch(path),
            Err(LaunchError::FileExists)
        ));
        assert!(
            asked.elapsed() < Duration::from_secs(1),
            "{:?}",
            asked.elapsed()
        );
    }

    // A free name waits for the engine, then records the picture and
    // says why it has no sound.
    let free = scratch.0.join("free.mp4");
    let asked = Instant::now();
    let run = launcher.launch(&free).expect("the picture is recorded");
    let waited = asked.elapsed();
    assert!(waited >= AUDIO_WAIT, "{waited:?}");
    assert_eq!(run.note().as_deref(), Some(NoSound::Starting.sentence()));
    std::thread::sleep(Duration::from_millis(500));
    let file = run.stop().unwrap();
    assert!(file.complete, "{file:?}");
    let movie = fmp4::read(&std::fs::read(&free).unwrap()).unwrap();
    assert_eq!(movie.tracks.len(), 1, "the picture only");
    assert!(!audio.stop(), "no engine ever ran");
    println!("waited {waited:?} for the engine");
}

/// Wait until `program` presented `count` pictures.
fn wait_for_pictures(
    program: &openrecord_application::services::program_output::ProgramPipeline,
    count: u64,
) {
    let deadline = Instant::now() + Duration::from_secs(120);
    while program.pacing_metrics().frames_presented < count {
        assert!(Instant::now() < deadline, "{:?}", program.pacing_metrics());
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn go_live_encodes_the_master_mix_alone_beside_a_recording_with_its_tracks() {
    use futures::executor::block_on;
    use openrecord_application::ports::audio_engine::TapId;
    use openrecord_application::ports::streaming::NalFraming;
    use openrecord_application::services::program_output::{ProgramPipeline, ProgramPlan};

    if !mf_available() {
        return;
    }
    let scratch = Scratch::new("program");
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let backend = devices();
    let feeder = Feeder::start(backend.clone(), Arc::clone(&clock));
    let routing = saved_routing(&scratch.0);
    let master = routing.document().master().unwrap().id;
    let audio = Arc::new(
        AppAudio::start(
            engine_parts(&backend, &clock),
            Some(routing),
            AudioEncoders::platform(),
        )
        .with_hold_blocks(30_000),
    );
    let (reports_tx, reports) = mpsc::channel::<AudioRecordingReport>();
    let recorder = recorder(
        AvLauncher::new(PatternVideo, Some(Arc::clone(&audio)), Arc::clone(&clock))
            .with_audio_reports(reports_tx),
        &scratch.0,
    );
    wait_for_streams(&backend, 2);
    std::thread::sleep(Duration::from_millis(200));

    // What Go Live opens: the routing's streaming mix, the Master bus,
    // and no recorded track.
    let program_audio = audio
        .program_audio(AUDIO_WAIT)
        .expect("the program's sound");
    assert_eq!(program_audio.recorded, 0);
    assert_eq!(program_audio.streamed, Some(0));
    assert_eq!(program_audio.audio.plan.tracks.len(), 1);
    assert_eq!(program_audio.audio.plan.tracks[0].tap, TapId::Bus(master));

    // Record and Go Live at once, on the same engine: six taps for the
    // recording, one for the program.
    recorder.start().expect("the recording starts");
    let parts = PatternVideo.open(&clock, 99).unwrap();
    let plan = ProgramPlan {
        source: parts.plan.source.clone(),
        capture: parts.plan.capture.clone(),
        encoder_backend: parts.plan.encoder_backend.clone(),
        encoder: parts.plan.encoder.clone(),
        repeat_after: None,
        nal_framing: NalFraming::AnnexB,
        packet_queue_capacity: 64,
        drain_timeout: Duration::from_secs(300),
    };
    let pipeline = block_on(ProgramPipeline::start_with_audio(
        plan,
        Some(program_audio),
        Arc::clone(&clock),
        parts.capture.as_ref(),
        parts.encoding.as_ref(),
        parts.converter,
    ))
    .expect("the program starts with its sound");
    // Three seconds of pictures, however late a busy machine starts them.
    wait_for_pictures(&pipeline, 90);
    let report = pipeline.stop();
    let file = recorder.stop().expect("the recording stops");
    assert_eq!(
        crate::stop_media_on_exit(&recorder, &audio, Duration::from_secs(10)),
        (false, true)
    );
    drop(feeder);

    // The program's track: the Master mix, from the picture's first
    // frame (a media time on the engine's clock, not zero) to its last.
    assert!(report.healthy(), "{report:?}");
    let sound = report.audio.expect("the program's audio report");
    assert_eq!(sound.gate.exit, AudioGateExit::Ended);
    let (origin, end) = (sound.gate.origin.unwrap(), sound.gate.end.unwrap());
    assert!(
        origin > 0,
        "the picture and the sound share the engine's clock"
    );
    assert_eq!(sound.tracks.len(), 1);
    let track = &sound.tracks[0];
    assert!(track.gate.reached_end);
    assert_eq!(
        i64::try_from(track.gate.samples_forwarded).unwrap(),
        end - origin
    );
    assert!(
        end - origin > i64::from(RATE) * 2,
        "{} samples",
        end - origin
    );
    assert!(track.packets > 0);
    assert_eq!(report.fanout.audio_packets, track.packets);
    println!(
        "program: {} AAC packets of the Master mix, {} samples from media time {origin}",
        track.packets,
        end - origin
    );

    // The recording kept its six tracks beside it.
    assert!(file.complete, "{file:?}");
    let file_sound = reports.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(file_sound.tracks.len(), 6);
    for track in &file_sound.tracks {
        assert!(track.gate.reached_end, "{}", track.name);
        assert!(track.packets > 0, "{}", track.name);
    }
}

/// The program pipeline Record and Go Live share with NVENC (ADR-0090),
/// here with the pattern picture: its sound is the routing's recorded
/// tracks and the streamed mix.
struct SharedProgram {
    audio: Arc<AppAudio>,
    clock: Arc<dyn MediaClock>,
}

impl openrecord_application::services::program_output::ProgramLauncher for SharedProgram {
    fn setup(&self) -> Result<String, String> {
        Ok("pattern".into())
    }

    fn launch(
        &self,
        _rate: openrecord_application::services::program_output::ProgramRate,
    ) -> Result<openrecord_application::services::program_output::ProgramPipeline, String> {
        use openrecord_application::ports::streaming::NalFraming;
        use openrecord_application::services::program_output::{ProgramPipeline, ProgramPlan};
        let sound = self
            .audio
            .shared_audio(AUDIO_WAIT)
            .map_err(|reason| reason.name().to_owned())?;
        let parts = PatternVideo
            .open(&self.clock, 7)
            .map_err(|error| error.to_string())?;
        let plan = ProgramPlan {
            source: parts.plan.source.clone(),
            capture: parts.plan.capture.clone(),
            encoder_backend: parts.plan.encoder_backend.clone(),
            encoder: parts.plan.encoder.clone(),
            repeat_after: None,
            nal_framing: NalFraming::AnnexB,
            packet_queue_capacity: 64,
            drain_timeout: Duration::from_secs(300),
        };
        futures::executor::block_on(ProgramPipeline::start_with_audio(
            plan,
            Some(sound),
            Arc::clone(&self.clock),
            parts.capture.as_ref(),
            parts.encoding.as_ref(),
            parts.converter,
        ))
        .map_err(|error| error.to_string())
    }
}

#[test]
fn a_recording_on_the_shared_program_holds_every_routed_track() {
    use openrecord_application::services::program_output::{ProgramOutputs, RecordingTarget};
    use openrecord_application::services::recording::RecordingOutput;
    if !mf_available() {
        return;
    }
    let scratch = Scratch::new("shared");
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let backend = devices();
    let feeder = Feeder::start(backend.clone(), Arc::clone(&clock));
    let routing = saved_routing(&scratch.0);
    let audio = Arc::new(
        AppAudio::start(
            engine_parts(&backend, &clock),
            Some(routing),
            AudioEncoders::platform(),
        )
        .with_hold_blocks(30_000),
    );
    wait_for_streams(&backend, 2);
    std::thread::sleep(Duration::from_millis(200));

    // The six recorded tracks first, then the Master mix Go Live streams.
    let shared = audio.shared_audio(AUDIO_WAIT).expect("the shared sound");
    assert_eq!(shared.recorded, 6);
    assert_eq!(shared.streamed, Some(6));
    assert_eq!(shared.audio.plan.tracks.len(), 7);
    drop(shared);

    let outputs = ProgramOutputs::new(
        Arc::new(SharedProgram {
            audio: Arc::clone(&audio),
            clock: Arc::clone(&clock),
        }),
        Arc::new(openrecord_muxing::Muxer::default()),
    );
    let path = scratch.0.join("shared.mp4");
    outputs
        .start_recording(RecordingTarget {
            container: Container::FMp4,
            sync_policy: SyncPolicy::Never,
            output: RecordingOutput {
                sink: Box::new(std::fs::File::create(&path).unwrap()),
                journal: None,
            },
        })
        .expect("the recording starts on the program");
    std::thread::sleep(RECORD_FOR);
    let report = outputs.stop_recording().expect("the recording stops");
    assert!(audio.stop(), "the engine stops");
    drop(feeder);

    assert_eq!(
        report.state,
        openrecord_domain::recording::RecordingState::Stopped
    );
    let pipeline = report.pipeline.expect("the pipeline stopped with it");
    let sound = pipeline.audio.expect("the program's audio report");
    assert_eq!(sound.tracks.len(), 7, "six recorded and the streamed mix");
    // The file: the picture and the six recorded tracks, not the mix.
    let movie = fmp4::read(&std::fs::read(&path).unwrap()).expect("a readable file");
    println!("{}", fmp4::describe(&movie));
    assert_eq!(movie.tracks.len(), 7);
    assert_eq!(&movie.tracks[0].handler, b"vide");
    for track in &movie.tracks[1..] {
        assert_eq!(&track.handler, b"soun");
        assert!(!track.samples.is_empty(), "an empty track");
    }
    assert!(report.audio_sent > 0);
}

// ---------------------------------------------------------------------------
// Recording containers (ADR-0123)
// ---------------------------------------------------------------------------

/// A recorder whose folder writes recordings in `container`.
fn recorder_in(
    launcher: AvLauncher<PatternVideo>,
    dir: &Path,
    container: RecordingContainer,
) -> RecorderService {
    let folder = folder_service(
        Arc::new(InMemoryPreferencesStore::default()),
        Some(dir.join("Open Record")),
        None,
    );
    folder.choose_recording_container(container);
    RecorderService::new(Arc::new(launcher), folder)
}

/// The video frames of the recording at `path` in `container`, read back
/// with the readers of the tests crate; also checks the file's own type.
fn frames_read_back(data: &[u8], container: RecordingContainer) -> u64 {
    match container {
        // Classic MP4 and MOV are fragmented until the finish of the
        // composition root (ADR-0264), which these launchers do not run.
        RecordingContainer::FragmentedMp4
        | RecordingContainer::ClassicMp4
        | RecordingContainer::Mov => {
            let movie = fmp4::read(data).expect("a readable fragmented MP4");
            println!("{}", fmp4::describe(&movie));
            assert_eq!(movie.tracks.len(), 1, "the picture only");
            assert_eq!(&movie.tracks[0].handler, b"vide");
            movie.tracks[0].samples.len() as u64
        }
        RecordingContainer::Matroska | RecordingContainer::WebM => {
            let file = mkv::read(data).expect("a readable Matroska file");
            println!("{}", mkv::describe(&file));
            let doc_type = if container == RecordingContainer::WebM {
                "webm"
            } else {
                "matroska"
            };
            assert_eq!(file.doc_type, doc_type);
            assert!(!file.truncated);
            assert_eq!(file.tracks.len(), 1, "the picture only");
            let video = &file.tracks[0];
            assert_eq!((video.kind, video.codec_id.as_str()), (1, "V_AV1"));
            assert_eq!(video.pixels, Some((u64::from(SIZE.0), u64::from(SIZE.1))));
            assert!(!file.cues.is_empty(), "no cue point");
            let blocks = file.blocks(video.number);
            assert!(blocks[0].keyframe, "the first block is not a keyframe");
            assert_eq!(blocks[0].time, 0);
            blocks.len() as u64
        }
    }
}

#[test]
fn each_recording_container_records_the_picture_and_reads_back() {
    for container in RecordingContainer::ALL {
        let scratch = Scratch::new(&format!("container-{container:?}"));
        let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
        let recorder = recorder_in(
            AvLauncher::new(PatternVideo, None, clock),
            &scratch.0,
            container,
        );
        let (file, note) = record(&recorder, Duration::from_secs(1));
        assert_eq!(note, None);
        assert!(file.complete, "{container}: {file:?}");
        assert!(file.frames > 0, "{container}: no frame");
        // The name, the bytes and the journal agree on the container.
        assert_eq!(
            file.path.extension().and_then(|e| e.to_str()),
            Some(container.extension())
        );
        let data = std::fs::read(&file.path).unwrap();
        assert_eq!(data.len() as u64, file.bytes);
        assert_eq!(frames_read_back(&data, container), file.frames);
        let journal = read_journal(&std::fs::read(journal_path_for(&file.path)).unwrap()).unwrap();
        assert_eq!(
            journal.header.container,
            journal_container(container.journaled())
        );
        let finalized = journal.finalized.expect("a final journal record");
        assert!(finalized.durable);
        assert_eq!(finalized.committed.bytes_written, file.bytes);
        let name = file
            .path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert_eq!(
            files_in(&scratch.0),
            [name.clone(), format!("{name}.orjournal")]
        );
        println!(
            "{container}: {} frames, {} bytes, journal {:?}",
            file.frames, file.bytes, journal.header.container
        );
    }
}

#[test]
fn matroska_holds_the_picture_and_every_routed_track_in_aac() {
    if !mf_available() {
        return;
    }
    let scratch = Scratch::new("mkv-routed");
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let backend = devices();
    let feeder = Feeder::start(backend.clone(), Arc::clone(&clock));
    let audio = Arc::new(
        AppAudio::start(
            engine_parts(&backend, &clock),
            Some(saved_routing(&scratch.0)),
            AudioEncoders::platform(),
        )
        .with_hold_blocks(30_000),
    );
    let (reports_tx, reports) = mpsc::channel::<AudioRecordingReport>();
    let recorder = recorder_in(
        AvLauncher::new(PatternVideo, Some(Arc::clone(&audio)), Arc::clone(&clock))
            .with_audio_reports(reports_tx),
        &scratch.0,
        RecordingContainer::Matroska,
    );
    wait_for_streams(&backend, 2);
    std::thread::sleep(Duration::from_millis(200));

    let (file, note) = record(&recorder, Duration::from_secs(2));
    assert_eq!(note, None, "a recording with sound has nothing to say");
    assert_eq!(
        crate::stop_media_on_exit(&recorder, &audio, Duration::from_secs(10)),
        (false, true)
    );
    drop(feeder);
    assert!(file.complete, "{file:?}");
    assert_eq!(file.path.extension().and_then(|e| e.to_str()), Some("mkv"));
    let report = reports.recv_timeout(Duration::from_secs(5)).unwrap();

    let data = std::fs::read(&file.path).unwrap();
    let mkv = mkv::read(&data).expect("a readable Matroska file");
    println!("{}", mkv::describe(&mkv));
    assert_eq!(mkv.doc_type, "matroska");
    assert!(!mkv.truncated);
    // The picture first, then the six recorded tracks of the routing.
    assert_eq!(mkv.tracks.len(), 7);
    let video = &mkv.tracks[0];
    assert_eq!((video.kind, video.codec_id.as_str()), (1, "V_AV1"));
    assert_eq!(mkv.blocks(video.number).len() as u64, file.frames);
    assert_eq!(report.tracks.len(), 6);
    for (track, recorded) in mkv.tracks[1..].iter().zip(&report.tracks) {
        assert_eq!((track.kind, track.codec_id.as_str()), (2, "A_AAC"));
        assert_eq!(track.sampling_frequency, Some(f64::from(RATE)));
        let blocks = mkv.blocks(track.number);
        assert_eq!(blocks.len() as u64, recorded.packets, "{}", recorded.name);
        assert!(!blocks.is_empty(), "{}: no block", recorded.name);
    }
    let journal = read_journal(&std::fs::read(journal_path_for(&file.path)).unwrap()).unwrap();
    assert_eq!(journal.header.container, "mkv");
    assert_eq!(
        journal
            .finalized
            .expect("a final journal record")
            .committed
            .bytes_written,
        file.bytes
    );
}

#[test]
fn webm_refuses_aac_sound_by_name_before_any_file_is_created() {
    let scratch = Scratch::new("webm-aac");
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let backend = devices();
    let feeder = Feeder::start(backend.clone(), Arc::clone(&clock));
    // The tracks are planned in AAC whatever opens their encoder: the
    // container is checked before any encoder opens.
    let audio = Arc::new(AppAudio::start(
        engine_parts(&backend, &clock),
        None,
        AudioEncoders {
            port: Arc::new(AudioCodecRegistry::new()),
            aac: Some(BackendId::new("test.no-such-encoder")),
        },
    ));
    let recorder = recorder_in(
        AvLauncher::new(PatternVideo, Some(Arc::clone(&audio)), Arc::clone(&clock)),
        &scratch.0,
        RecordingContainer::WebM,
    );
    wait_for_streams(&backend, 1);
    let refused = recorder.start().unwrap_err();
    println!("WebM with AAC: {refused}");
    assert_eq!(
        refused,
        RecorderError::Failed("WebM cannot hold AAC sound.".into())
    );
    // Never a recording without its sound: nothing was created.
    assert_eq!(files_in(&scratch.0), Vec::<String>::new());
    let RecorderStatus::Ready { problem, .. } = recorder.status() else {
        panic!("not ready: {:?}", recorder.status());
    };
    assert_eq!(
        problem.as_deref(),
        Some("Could not start recording: WebM cannot hold AAC sound.")
    );
    assert_eq!(
        crate::stop_media_on_exit(&recorder, &audio, Duration::from_secs(10)),
        (false, true)
    );
    drop(feeder);
}

#[test]
fn a_fragmented_mp4_only_launch_never_writes_under_another_extension() {
    let scratch = Scratch::new("fmp4-only");
    let dir = scratch.0.join("Open Record");
    std::fs::create_dir_all(&dir).unwrap();
    for name in ["clip.mkv", "clip.webm", "clip.mov"] {
        let mut created = Created::default();
        let refused = create_output(&dir.join(name), 1, &mut created).err();
        assert_eq!(
            refused,
            Some(LaunchError::Failed(ONLY_FRAGMENTED_MP4.into())),
            "{name}"
        );
    }
    assert_eq!(files_in(&scratch.0), Vec::<String>::new());
    // The launcher refuses a name whose extension is not its container's.
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let launcher = AvLauncher::new(PatternVideo, None, clock);
    for (name, container) in [
        ("clip.mp4", RecordingContainer::Matroska),
        ("clip.mkv", RecordingContainer::WebM),
        ("clip.webm", RecordingContainer::FragmentedMp4),
    ] {
        let refused = launcher.launch_in(&dir.join(name), container).err();
        assert_eq!(
            refused.map(|error| error.to_string()).as_deref(),
            Some(super::plan::WRONG_EXTENSION),
            "{name} as {container}"
        );
    }
    assert_eq!(files_in(&scratch.0), Vec::<String>::new());
    let mut created = Created::default();
    assert!(create_output(&dir.join("clip.MP4"), 1, &mut created).is_ok());
    drop(created);
    // What a failed launch created is removed again.
    assert_eq!(files_in(&scratch.0), Vec::<String>::new());
}

/// A recorded track the AAC encoder refuses (7.1, ADR-0138) takes the
/// sound of Record, alone or on the program it shares with Go Live, but
/// not of a program that only streams the Master mix.
#[test]
fn a_recorded_track_the_encoder_refuses_leaves_go_live_alone_its_sound() {
    use openrecord_application::ports::audio_engine::TapId;
    use openrecord_application::services::audio_routing::EditOutcome;
    use openrecord_domain::audio_routing::RoutingIssue;
    use openrecord_media_core::ChannelLayout;

    let scratch = Scratch::new("seven-one");
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let backend = devices();
    let routing = saved_routing(&scratch.0);
    let document = routing.document();
    let (track, master) = (document.tracks[1].id, document.master().unwrap().id);
    assert_eq!(
        routing
            .set_track_layout(track, ChannelLayout::SevenPointOne)
            .unwrap(),
        EditOutcome::Applied
    );
    assert!(matches!(
        routing.recording_issues().as_slice(),
        [RoutingIssue::LayoutNotEncodable { .. }]
    ));
    // The plans are checked before any encoder opens: no encoder is
    // needed to see the refusal.
    let audio = AppAudio::start(
        engine_parts(&backend, &clock),
        Some(routing),
        AudioEncoders {
            port: Arc::new(AudioCodecRegistry::new()),
            aac: Some(BackendId::new("test.no-such-encoder")),
        },
    );
    assert_eq!(
        audio.recording_audio(AUDIO_WAIT).err(),
        Some(NoSound::Routing)
    );
    assert_eq!(audio.shared_audio(AUDIO_WAIT).err(), Some(NoSound::Routing));
    let program = audio
        .program_audio(AUDIO_WAIT)
        .expect("Go Live alone keeps the Master mix");
    let tracks = &program.audio.plan.tracks;
    assert_eq!(tracks.len(), 1);
    assert_eq!(tracks[0].tap, TapId::Bus(master));
    assert_eq!(tracks[0].encoder.channels, 2);
    assert!(audio.stop(), "the engine ran");
}

// ---------------------------------------------------------------------------
// A full volume under the space watch (ADR-0084)
// ---------------------------------------------------------------------------

/// The reserve files the space watch holds in `dir`.
fn reserves_in(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(".openrecord-reserve-"))
        .collect()
}

/// A recording's file on a volume that `full` fills up: while it is set,
/// a write fails as on a full volume, writing nothing, as long as a
/// reserve file holds room in the folder.
struct FillingVolume {
    inner: openrecord_application::ports::muxing::MuxSink,
    dir: PathBuf,
    full: Arc<AtomicBool>,
    refused: Arc<std::sync::atomic::AtomicU64>,
}

impl FillingVolume {
    fn check(&self) -> std::io::Result<()> {
        if self.full.load(Ordering::SeqCst) && !reserves_in(&self.dir).is_empty() {
            self.refused.fetch_add(1, Ordering::SeqCst);
            return Err(std::io::ErrorKind::StorageFull.into());
        }
        Ok(())
    }
}

impl std::io::Write for FillingVolume {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.check()?;
        self.inner.write(bytes)
    }

    fn write_vectored(&mut self, bytes: &[std::io::IoSlice<'_>]) -> std::io::Result<usize> {
        self.check()?;
        self.inner.write_vectored(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

impl openrecord_application::ports::muxing::SyncWrite for FillingVolume {
    fn sync_data(&mut self) -> std::io::Result<()> {
        self.inner.sync_data()
    }

    fn sync_handle(
        &self,
    ) -> std::io::Result<Option<Box<dyn openrecord_application::ports::muxing::DataSync>>> {
        self.inner.sync_handle()
    }

    // Overwrites take no new room: never refused.
    fn can_rewrite(&self) -> bool {
        self.inner.can_rewrite()
    }

    fn rewrite_behind(&mut self, distance: u64, bytes: &[u8]) -> std::io::Result<()> {
        self.inner.rewrite_behind(distance, bytes)
    }
}

/// The app's space watch over this launcher, both given the same valve
/// as the composition root gives them: the disk fills up between two
/// reads of the free space, a write of the recording finds it full while
/// the reserve is held, the reserve is given back and the write goes into
/// its room, and the watch stops the recording at once. Its file is
/// finished and reads back whole.
#[test]
fn a_full_volume_gives_the_reserve_back_and_the_watch_stops_the_recording() {
    use openrecord_application::services::recorder_space::{SpaceValve, STOPPED_FULL};
    use openrecord_application::services::recording::RecordingOutput;
    use std::sync::atomic::AtomicU64;

    let scratch = Scratch::new("full-volume");
    let dir = scratch.0.join("Open Record");
    let full = Arc::new(AtomicBool::new(false));
    let refused = Arc::new(AtomicU64::new(0));
    let valve = SpaceValve::new();
    let volume: super::launch::TestVolume = {
        let (dir, full, refused) = (dir.clone(), Arc::clone(&full), Arc::clone(&refused));
        Box::new(move |output: RecordingOutput| RecordingOutput {
            sink: Box::new(FillingVolume {
                inner: output.sink,
                dir: dir.clone(),
                full: Arc::clone(&full),
                refused: Arc::clone(&refused),
            }),
            journal: output.journal,
        })
    };
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let launcher = AvLauncher::new(PatternVideo, None, clock)
        .with_volume(volume)
        .with_valve(valve.clone());
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let folder = folder_service(Arc::clone(&preferences) as _, Some(dir.clone()), None);
    let service = RecorderService::new(Arc::new(launcher), Arc::clone(&folder) as _);
    let (recorder, meters) = super::watch_space(
        Arc::new(service),
        folder as _,
        preferences,
        valve.clone(),
        None,
    );

    let media = recorder.start().expect("the recording starts");
    assert_eq!(reserves_in(&dir).len(), 1, "the reserve is held");
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(refused.load(Ordering::SeqCst), 0);
    // The transport bar reads the watch's free space while it records
    // (ADR-0162).
    let meters = meters.expect("the watch gives the output meters");
    let space = meters
        .sample()
        .free_space
        .expect("the free space is known while the recording is watched");
    assert!(space.total >= space.available, "{space:?}");
    full.store(true, Ordering::SeqCst);
    let deadline = Instant::now() + Duration::from_secs(30);
    while !matches!(
        recorder.status(),
        RecorderStatus::Ready { problem: Some(ref problem), .. } if problem == STOPPED_FULL
    ) {
        assert!(
            Instant::now() < deadline,
            "the watch did not stop it: {:?}",
            recorder.status()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(refused.load(Ordering::SeqCst) >= 1, "no write was refused");
    assert!(valve.opened(), "the reserve was not given back");
    let file = recorder.stop().expect("the user's stop gets the file");
    assert_eq!(file.path, media);
    assert!(file.complete, "{file:?}");
    assert!(file.frames > 0);
    assert_eq!(reserves_in(&dir), Vec::<String>::new());
    assert_eq!(meters.sample().free_space, None, "the watch ended");
    let data = std::fs::read(&file.path).unwrap();
    assert_eq!(data.len() as u64, file.bytes);
    assert_eq!(
        frames_read_back(&data, RecordingContainer::FragmentedMp4),
        file.frames
    );
    let journal = read_journal(&std::fs::read(journal_path_for(&file.path)).unwrap()).unwrap();
    let finalized = journal.finalized.expect("a final journal record");
    assert_eq!(finalized.committed.bytes_written, file.bytes);
}

/// The launcher's own pipeline splits a recording at a keyframe
/// (ADR-0176): the later files are named after the first with a part
/// number, a taken name moves on to the next one, the hook is told of
/// each name before it is tried, and every part has its journal and
/// reads back on its own, no frame lost or written twice.
#[test]
fn a_split_recording_writes_parts_named_after_the_first_with_their_journals() {
    use openrecord_application::ports::recorder::{BeforePart, SplitRequest};
    use openrecord_application::services::recording::SplitLimits;
    use std::sync::Mutex;

    let scratch = Scratch::new("split");
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let launcher = AvLauncher::new(PatternVideo, None, clock);
    assert!(launcher.splits());
    // A file of the user's already has the second part's name.
    let taken = scratch.0.join("Take part 002.mp4");
    std::fs::write(&taken, b"the user's").unwrap();
    let told = Arc::new(Mutex::new(Vec::<String>::new()));
    let before: BeforePart = {
        let told = Arc::clone(&told);
        Arc::new(move |part: &Path| {
            let name = part.file_name().unwrap().to_string_lossy().into_owned();
            told.lock().unwrap().push(name);
        })
    };
    let first = scratch.0.join("Take.mp4");
    let split = SplitRequest {
        limits: SplitLimits {
            max_bytes: None,
            max_duration: Some(Duration::from_millis(400)),
        },
        before_part: Some(before),
    };
    let run = launcher
        .launch_split(&first, RecordingContainer::FragmentedMp4, split)
        .unwrap_or_else(|error| panic!("the recording starts: {error:?}"));
    std::thread::sleep(Duration::from_millis(1800));
    let file = run.stop().expect("the recording stops");
    assert!(file.complete, "{file:?}");
    assert_eq!(file.path, first);
    assert_eq!(std::fs::read(&taken).unwrap(), b"the user's");
    let told = told.lock().unwrap().clone();
    assert_eq!(
        told[..2],
        ["Take part 002.mp4", "Take part 002 (2).mp4"],
        "{told:?}"
    );
    let mut names = vec!["Take.mp4".to_owned()];
    names.extend(told.iter().skip(1).cloned());
    assert!(names.len() >= 3, "too few parts: {names:?}");
    let mut frames = 0;
    for name in &names {
        let path = scratch.0.join(name);
        assert!(journal_path_for(&path).exists(), "no journal for {name}");
        let read = frames_read_back(
            &std::fs::read(&path).unwrap(),
            RecordingContainer::FragmentedMp4,
        );
        assert!(read > 0, "{name} holds no frame");
        frames += read;
    }
    assert_eq!(frames, file.frames);
}
