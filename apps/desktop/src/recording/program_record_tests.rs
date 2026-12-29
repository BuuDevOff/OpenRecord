//! Record on the program pipeline through the launcher the app uses
//! ([`ProgramRecorder`]), headless: the program is a moving pattern paced
//! by the media clock and encoded by rav1e at 160×90, never the display,
//! the GPU or NVENC. Files go to a folder under the system's temporary
//! directory, removed when a test ends.
//!
//! - Each recording container (ADR-0123) is written on the program and
//!   read back; a container that does not take the program's codec is
//!   refused by name before any file or pipeline opens, and so is one
//!   that does not take the codec of the program's sound.
//! - A recording whose file can no longer be written, or whose pipeline
//!   ends under it, stops on its own and says why (TASK.md 7.7).
//! - The replay buffer rides on the program and is saved (TASK.md 8.3).
//! - A write that finds the volume full goes through the space watch's
//!   valve, and the watch stops the recording with its file finished
//!   (ADR-0084).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use crossbeam_channel::{bounded, Sender, TrySendError};
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::capture::{
    CaptureError, CaptureEvent, CaptureSourceId, CapturedVideoFrame, PermissionKind,
    PermissionState, VideoCaptureConfig, VideoCaptureMetricsSnapshot, VideoCaptureOpenResult,
    VideoCapturePort, VideoCaptureSession, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use openrecord_application::ports::compositor::CanvasFormat;
use openrecord_application::ports::encoding::EncodedPacket;
use openrecord_application::ports::encoding::{
    AudioCodec, BackendId, GopConfig, LatencyMode, QualityPreset, RateControlMode, VideoCodec,
    VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{
    Checkpoint, Container, ContainerWriter, DataSync, MuxError, MuxSink, MuxSummary, MuxingPort,
    SyncWrite, TrackConfig, TrackIndex,
};
use openrecord_application::ports::recorder::{
    LaunchError, LaunchedRecording, RecordedTracks, Recorder, RecorderStatus, RecordingContainer,
    RecordingLauncher,
};
use openrecord_application::ports::streaming::NalFraming;
use openrecord_application::ports::volume_space::VolumeSpace;
use openrecord_application::services::program_output::{
    ProgramLauncher, ProgramOutputs, ProgramPipeline, ProgramPlan, ProgramRate, RecordingEnd,
};
use openrecord_application::services::recorder::RecorderService;
use openrecord_application::stand_ins::InMemoryVolumeSpace;
use openrecord_application::ApplicationError;
use openrecord_compositor::CpuConverter;
use openrecord_encoding::{Rav1eBackend, RAV1E_BACKEND_ID};
use openrecord_media_core::{
    ColorSpace, FrameRate, MediaClock, PixelFormat, SystemMediaClock, Timestamp, VideoFrame,
    NANOSECOND_TIME_BASE,
};
use openrecord_muxing::Muxer;
use openrecord_recovery::{journal_container, journal_path_for, read_journal};
use openrecord_tests::{fmp4, mkv};

use super::folder_service;
use super::plan::{VideoPath, WRONG_EXTENSION};
use super::program_record::encoder_place::ProgramEncode;
use super::program_record::{ProgramRecorder, ProgramSide};
use super::replay::{replay_buffer, ReplaySaver};
use crate::sound::NoSound;

const SIZE: (u32, u32) = (160, 90);

mod automatic_codec;
mod canvases;
pub(super) mod encoder_place;
mod ffprobe;
mod split_space;
mod titles;
mod track_codecs;

// ---------------------------------------------------------------------------
// The picture: a moving pattern paced by the media clock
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

fn descriptor() -> VideoCaptureSourceDescriptor {
    VideoCaptureSourceDescriptor {
        id: CaptureSourceId::new("test.program-pattern"),
        kind: VideoSourceKind::SyntheticTest,
        display_name: "Paced pattern".into(),
        native_resolution: Some(SIZE),
        max_frame_rate: Some(FrameRate::FPS_30),
        supports_hdr: false,
        has_audio: false,
    }
}

/// Delivers a frame each time the clock reaches its slot at 30 fps, and
/// ends after `frames` frames when set, as a capture whose source went
/// away. Like a display capture, it drops a frame the pipeline has no
/// room for. One still `opening` delivers nothing until it is stopped.
#[derive(Debug)]
struct PacedSource {
    clock: Arc<dyn MediaClock>,
    frames: Option<i64>,
    opening: bool,
}

#[derive(Debug)]
struct PacedSession {
    clock: Arc<dyn MediaClock>,
    frames: Option<i64>,
    opening: bool,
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
        let last = self.frames.unwrap_or(i64::MAX);
        let opening = self.opening;
        self.producer = Some(std::thread::spawn(move || {
            while opening && !stop.load(Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(5));
            }
            let start = clock.now().as_nanos().unwrap();
            let (mut sent, mut dropped) = (0, 0);
            for index in 0..last {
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
            // The sender goes with the thread: the source has ended.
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
        let (frames_tx, frames_rx) = bounded(config.frame_queue_capacity);
        let (_events_tx, events_rx) = bounded::<CaptureEvent>(1);
        Ok(VideoCaptureOpenResult {
            session: Box::new(PacedSession {
                clock: Arc::clone(&self.clock),
                frames: self.frames,
                opening: self.opening,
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

// ---------------------------------------------------------------------------
// The program and the launchers around it
// ---------------------------------------------------------------------------

/// The program of these tests: the paced pattern in rav1e AV1. As a
/// [`ProgramSide`] it says whether Record runs on it and which codec it
/// encodes, which a test may set apart from the pipeline's own.
struct TestProgram {
    clock: Arc<dyn MediaClock>,
    records: bool,
    codec: VideoCodec,
    /// The sound's codecs it says a recording writes.
    audio: Vec<AudioCodec>,
    /// The app's program, which says them instead when there is one.
    app: Option<super::system::SystemProgram>,
    /// Frames before the capture ends; `None`: it never does.
    frames: Option<i64>,
    /// Whether its source is still opening: no frame comes.
    opening: bool,
    /// Why its pipeline has no sound, and what it says of its encoder.
    no_sound: Option<NoSound>,
    encoder_note: Option<String>,
    launches: AtomicUsize,
}

impl TestProgram {
    fn new(clock: &Arc<dyn MediaClock>) -> Self {
        Self {
            clock: Arc::clone(clock),
            records: true,
            codec: VideoCodec::Av1,
            audio: Vec::new(),
            app: None,
            frames: None,
            opening: false,
            no_sound: None,
            encoder_note: None,
            launches: AtomicUsize::new(0),
        }
    }
}

impl ProgramLauncher for TestProgram {
    fn setup(&self) -> Result<String, String> {
        Ok("Paced pattern, 160×90 at 30 fps, AV1 (software).".into())
    }

    fn launch(&self, _rate: ProgramRate) -> Result<ProgramPipeline, String> {
        self.launches.fetch_add(1, Ordering::SeqCst);
        let canvas = CanvasFormat {
            width: SIZE.0,
            height: SIZE.1,
            pixel_format: PixelFormat::I420,
            color_space: ColorSpace::BT709_SDR,
        };
        let plan = ProgramPlan {
            source: descriptor(),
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
            nal_framing: NalFraming::AnnexB,
            packet_queue_capacity: 64,
            drain_timeout: Duration::from_secs(300),
        };
        let converter = CpuConverter::new(canvas).map_err(|error| error.to_string())?;
        let capture = PacedSource {
            clock: Arc::clone(&self.clock),
            frames: self.frames,
            opening: self.opening,
        };
        futures::executor::block_on(ProgramPipeline::start(
            plan,
            Arc::clone(&self.clock),
            &capture,
            &Rav1eBackend,
            Box::new(converter),
        ))
        .map_err(|error| error.to_string())
    }
}

impl ProgramSide for TestProgram {
    fn records(&self) -> bool {
        self.records
    }

    fn setup(&self) -> Result<String, String> {
        ProgramLauncher::setup(self)
    }

    fn video_codec(&self) -> VideoCodec {
        self.codec
    }

    /// The app's software encode in this test's codec, switching its rate
    /// when Record runs on the program.
    fn encode(&self) -> ProgramEncode {
        let mut encode = ProgramEncode::of_path(VideoPath::SoftwareAv1);
        encode.stream.codec = self.codec;
        encode.switches_rate = self.records;
        encode
    }

    fn audio_codecs(&self, tracks: &RecordedTracks) -> Vec<AudioCodec> {
        match (&self.app, tracks) {
            (Some(app), _) => ProgramSide::audio_codecs(app, tracks),
            (None, RecordedTracks::Only(kept)) if kept.is_empty() => Vec::new(),
            (None, _) => self.audio.clone(),
        }
    }

    fn no_sound(&self) -> Option<NoSound> {
        self.no_sound
    }

    fn canvas_note(&self) -> Option<String> {
        None
    }

    fn encoder_note(&self) -> Option<String> {
        self.encoder_note.clone()
    }
}

/// The launcher of a pipeline of its own, which says what it was asked.
#[derive(Default)]
struct Own {
    asked: Mutex<Vec<RecordingContainer>>,
}

/// What [`Own`] answers.
const OWN: &str = "Recorded on a pipeline of its own.";

impl RecordingLauncher for Own {
    fn setup(&self) -> Result<String, String> {
        Ok(OWN.into())
    }

    fn launch(&self, path: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        self.launch_in(path, RecordingContainer::FragmentedMp4)
    }

    fn launch_in(
        &self,
        _path: &Path,
        container: RecordingContainer,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        self.asked.lock().unwrap().push(container);
        Err(LaunchError::Failed(OWN.into()))
    }
}

/// A folder under the system's temporary directory, removed when
/// dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "openrecord-program-record-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn files(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.0)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Rig {
    program: Arc<TestProgram>,
    outputs: Arc<ProgramOutputs>,
    own: Arc<Own>,
    recorder: ProgramRecorder,
}

fn rig(program: TestProgram) -> Rig {
    rig_with(program, Arc::new(Muxer::default()))
}

/// [`rig`] whose recordings are written through `muxing`.
fn rig_with(program: TestProgram, muxing: Arc<dyn MuxingPort>) -> Rig {
    let program = Arc::new(program);
    let outputs = Arc::new(ProgramOutputs::new(Arc::clone(&program) as _, muxing));
    let own = Arc::new(Own::default());
    let recorder = ProgramRecorder::new(
        Arc::clone(&program),
        Arc::clone(&outputs),
        Arc::clone(&own) as _,
    );
    Rig {
        program,
        outputs,
        own,
        recorder,
    }
}

/// The video frames of `data`, a file in `container`, read back with the
/// readers of the tests crate; checks the file's own type too.
fn frames_read_back(data: &[u8], container: RecordingContainer) -> u64 {
    match container {
        // Classic MP4 and MOV are fragmented until the finish of the
        // composition root (ADR-0264), which these launchers do not run.
        RecordingContainer::FragmentedMp4
        | RecordingContainer::ClassicMp4
        | RecordingContainer::Mov => {
            let movie = fmp4::read(data).expect("a readable fragmented MP4");
            assert_eq!(movie.tracks.len(), 1, "the picture only");
            assert_eq!(&movie.tracks[0].handler, b"vide");
            movie.tracks[0].samples.len() as u64
        }
        RecordingContainer::Matroska | RecordingContainer::WebM => {
            let file = mkv::read(data).expect("a readable Matroska file");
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
            let blocks = file.blocks(video.number);
            assert!(blocks[0].keyframe, "the first block is not a keyframe");
            assert_eq!(blocks[0].time, 0);
            blocks.len() as u64
        }
    }
}

/// The muxer of the app, whose files stop taking packets after `fail_at`
/// of them, as on a full disk.
#[derive(Debug)]
struct FillingMuxer {
    fail_at: usize,
}

/// A writer of [`FillingMuxer`].
#[derive(Debug)]
struct FillingWriter {
    inner: Box<dyn ContainerWriter>,
    written: usize,
    fail_at: usize,
}

impl ContainerWriter for FillingWriter {
    fn write_packet(&mut self, track: TrackIndex, packet: &EncodedPacket) -> Result<(), MuxError> {
        if self.written >= self.fail_at {
            return Err(MuxError::Io(std::io::Error::new(
                std::io::ErrorKind::StorageFull,
                "no space left on the device",
            )));
        }
        self.written += 1;
        self.inner.write_packet(track, packet)
    }

    fn finish(&mut self) -> Result<MuxSummary, MuxError> {
        self.inner.finish()
    }

    fn checkpoint(&self) -> Checkpoint {
        self.inner.checkpoint()
    }

    fn sync(&mut self) -> Result<(), MuxError> {
        self.inner.sync()
    }

    fn sync_handle(&self) -> Result<Option<Box<dyn DataSync>>, MuxError> {
        self.inner.sync_handle()
    }
}

impl MuxingPort for FillingMuxer {
    fn supported_containers(&self) -> Vec<Container> {
        Muxer::default().supported_containers()
    }

    fn open(
        &self,
        container: Container,
        tracks: Vec<TrackConfig>,
        sink: MuxSink,
    ) -> Result<Box<dyn ContainerWriter>, MuxError> {
        Ok(Box::new(FillingWriter {
            inner: Muxer::default().open(container, tracks, sink)?,
            written: 0,
            fail_at: self.fail_at,
        }))
    }
}

/// The recordings folder of the replay test, in its container.
struct Folder(PathBuf, RecordingContainer);
impl openrecord_application::ports::recorder::RecordingFolder for Folder {
    fn directory(&self) -> Result<PathBuf, String> {
        Ok(self.0.clone())
    }
    fn local_time(&self) -> openrecord_application::ports::recorder::LocalTime {
        openrecord_application::ports::recorder::LocalTime {
            year: 2026,
            month: 12,
            day: 22,
            hour: 9,
            minute: 0,
            second: 0,
        }
    }
    fn recording_container(&self) -> RecordingContainer {
        self.1
    }
}

/// Wait until the recording at `path` holds bytes. The muxers write
/// nothing before the first picture, which a busy machine may encode long
/// after the recording's clock started.
fn wait_for_a_picture(path: &Path) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while std::fs::metadata(path).map_or(0, |file| file.len()) == 0 {
        assert!(Instant::now() < deadline, "nothing was recorded");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Wait up to `limit` for `done`.
fn wait_until(limit: Duration, mut done: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + limit;
    while Instant::now() < deadline {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    done()
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn each_recording_container_is_written_on_the_program_and_reads_back() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let rig = rig(TestProgram::new(&clock));
    for container in RecordingContainer::ALL {
        let scratch = Scratch::new(&format!("container-{container:?}"));
        let path = scratch.0.join(format!("clip.{}", container.extension()));
        let run = rig
            .recorder
            .launch_in(&path, container)
            .expect("the recording starts on the program");
        wait_for_a_picture(&path);
        std::thread::sleep(Duration::from_millis(1_200));
        assert_eq!(run.ended(), None, "{container}: it runs");
        assert!(run.recorded() > Duration::ZERO);
        let file = run.stop().expect("the recording stops");
        assert!(file.complete, "{container}: {file:?}");
        assert!(file.frames > 0, "{container}: no frame");
        let data = std::fs::read(&path).unwrap();
        assert_eq!(data.len() as u64, file.bytes, "{container}");
        assert_eq!(frames_read_back(&data, container), file.frames);
        // The name, the bytes and the journal agree on the container.
        let journal = read_journal(&std::fs::read(journal_path_for(&path)).unwrap()).unwrap();
        assert_eq!(
            journal.header.container,
            journal_container(container.journaled())
        );
        assert!(journal.finalized.expect("a final record").durable);
        println!("{container}: {} frames, {} bytes", file.frames, file.bytes);
    }
    assert_eq!(
        rig.program.launches.load(Ordering::SeqCst),
        RecordingContainer::ALL.len()
    );
    assert!(rig.own.asked.lock().unwrap().is_empty());
}

#[test]
fn a_container_that_does_not_take_the_program_codec_is_refused_by_name() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let rig = rig(TestProgram {
        codec: VideoCodec::H264,
        ..TestProgram::new(&clock)
    });
    let scratch = Scratch::new("webm-h264");
    let refused = rig
        .recorder
        .launch_in(&scratch.0.join("clip.webm"), RecordingContainer::WebM)
        .map(|_| ())
        .unwrap_err();
    assert_eq!(
        refused,
        LaunchError::Failed("WebM cannot hold H.264 video.".into())
    );
    assert_eq!(scratch.files(), Vec::<String>::new());
    assert_eq!(rig.program.launches.load(Ordering::SeqCst), 0);
    assert!(!rig.outputs.is_recording());
}

#[test]
fn a_container_that_does_not_take_the_program_sound_is_refused_by_name() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    // AV1 goes in WebM, AAC does not: the sound is named, never dropped.
    let rig = rig(TestProgram {
        audio: vec![AudioCodec::Aac],
        ..TestProgram::new(&clock)
    });
    let scratch = Scratch::new("webm-aac");
    let refused = rig
        .recorder
        .launch_in(&scratch.0.join("clip.webm"), RecordingContainer::WebM)
        .map(|_| ())
        .unwrap_err();
    assert_eq!(
        refused,
        LaunchError::Failed("WebM cannot hold AAC sound.".into())
    );
    assert_eq!(scratch.files(), Vec::<String>::new());
    assert_eq!(rig.program.launches.load(Ordering::SeqCst), 0);
    assert!(!rig.outputs.is_recording());
}

/// The Recording page's choice (ADR-0191) on the program: no track
/// chosen leaves the program's AAC sound out of the file, so WebM takes
/// the recording; the Mobile canvas is refused before anything opens;
/// and without a program that records, the launcher of its own gets the
/// choice.
#[test]
fn a_choice_of_no_track_records_the_program_picture_alone() {
    use openrecord_application::ports::recorder::{
        RecordedCanvas, RecordingChoice, ONLY_PC_CANVAS,
    };
    use openrecord_domain::canvas::CanvasMode;
    use openrecord_domain::ids::CanvasId;

    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let rig = rig(TestProgram {
        audio: vec![AudioCodec::Aac],
        ..TestProgram::new(&clock)
    });
    let scratch = Scratch::new("choice-no-track");
    let mobile = RecordingChoice {
        canvas: Some(RecordedCanvas {
            id: CanvasId::from_raw(2),
            name: "Mobile".to_owned(),
            mode: CanvasMode::Mobile,
        }),
        tracks: RecordedTracks::All,
    };
    let refused = rig
        .recorder
        .launch_selected(
            &scratch.0.join("mobile.webm"),
            RecordingContainer::WebM,
            None,
            &mobile,
        )
        .map(|_| ())
        .unwrap_err();
    assert_eq!(refused, LaunchError::Failed(ONLY_PC_CANVAS.into()));
    assert_eq!(scratch.files(), Vec::<String>::new());
    assert_eq!(rig.program.launches.load(Ordering::SeqCst), 0);

    let none = RecordingChoice {
        canvas: None,
        tracks: RecordedTracks::only([]),
    };
    let path = scratch.0.join("clip.webm");
    let run = rig
        .recorder
        .launch_selected(&path, RecordingContainer::WebM, None, &none)
        .expect("the program's picture alone goes in WebM");
    wait_for_a_picture(&path);
    let file = run.stop().expect("the recording stops");
    assert!(file.complete, "{file:?}");
    let data = std::fs::read(&path).unwrap();
    assert_eq!(
        frames_read_back(&data, RecordingContainer::WebM),
        file.frames
    );

    let own = self::rig(TestProgram {
        records: false,
        ..TestProgram::new(&clock)
    });
    let refused = own
        .recorder
        .launch_selected(
            Path::new("clip.mkv"),
            RecordingContainer::Matroska,
            None,
            &RecordingChoice::default(),
        )
        .map(|_| ())
        .unwrap_err();
    assert_eq!(refused, LaunchError::Failed(OWN.into()));
    assert_eq!(
        *own.own.asked.lock().unwrap(),
        [RecordingContainer::Matroska]
    );
}

#[test]
fn a_name_of_another_file_type_is_refused_before_anything_opens() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let rig = rig(TestProgram::new(&clock));
    let scratch = Scratch::new("extension");
    let failed =
        |result: Result<Box<dyn LaunchedRecording>, LaunchError>| result.map(|_| ()).unwrap_err();
    let wrong = LaunchError::Failed(WRONG_EXTENSION.into());
    assert_eq!(
        failed(
            rig.recorder
                .launch_in(&scratch.0.join("clip.mp4"), RecordingContainer::Matroska)
        ),
        wrong
    );
    // `launch` means fragmented MP4: never under another name.
    assert_eq!(
        failed(rig.recorder.launch(&scratch.0.join("clip.mkv"))),
        wrong
    );
    assert_eq!(scratch.files(), Vec::<String>::new());
    assert_eq!(rig.program.launches.load(Ordering::SeqCst), 0);
}

#[test]
fn without_a_program_that_records_the_own_launcher_gets_the_container() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let rig = rig(TestProgram {
        records: false,
        ..TestProgram::new(&clock)
    });
    assert_eq!(rig.recorder.setup(), Ok(OWN.to_owned()));
    for container in RecordingContainer::ALL {
        let path = PathBuf::from(format!("clip.{}", container.extension()));
        let refused = rig
            .recorder
            .launch_in(&path, container)
            .map(|_| ())
            .unwrap_err();
        assert_eq!(refused, LaunchError::Failed(OWN.into()));
    }
    assert_eq!(
        *rig.own.asked.lock().unwrap(),
        RecordingContainer::ALL.to_vec()
    );
    assert_eq!(rig.program.launches.load(Ordering::SeqCst), 0);
}

/// A source may still be opening when the user stops.
#[test]
fn a_recording_stopped_before_its_first_picture_leaves_no_file() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let rig = rig(TestProgram {
        opening: true,
        ..TestProgram::new(&clock)
    });
    for container in RecordingContainer::ALL {
        let scratch = Scratch::new(&format!("empty-{container:?}"));
        let path = scratch.0.join(format!("clip.{}", container.extension()));
        let run = rig
            .recorder
            .launch_in(&path, container)
            .expect("the recording starts on the program");
        assert!(path.is_file(), "{container}");
        let file = run.stop().expect("the recording stops");
        assert_eq!((file.bytes, file.frames), (0, 0), "{container}");
        assert!(!file.complete, "{container}: {file:?}");
        assert_eq!(scratch.files(), Vec::<String>::new(), "{container}");
    }
}

#[test]
fn a_recording_whose_program_ends_stops_on_its_own_and_says_why() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let rig = rig(TestProgram {
        frames: Some(20),
        ..TestProgram::new(&clock)
    });
    let scratch = Scratch::new("ended");
    let folder = folder_service(
        Arc::new(InMemoryPreferencesStore::default()),
        Some(scratch.0.join("Open Record")),
        None,
    );
    let recorder = RecorderService::new(Arc::new(rig.recorder), folder);
    let path = recorder.start().expect("the recording starts");
    // The status sees the end and stops the recording, without a Stop.
    let stopped = wait_until(Duration::from_secs(30), || {
        matches!(recorder.status(), RecorderStatus::Ready { .. })
    });
    let status = recorder.status();
    assert!(stopped, "still {status:?}");
    let RecorderStatus::Ready { last, problem, .. } = status else {
        unreachable!()
    };
    assert_eq!(problem.as_deref(), Some(RecordingEnd::Pipeline.sentence()));
    let last = last.expect("the last recording");
    assert_eq!(last.path, path);
    assert!(path.is_file(), "the file was kept");
    assert!(!rig.outputs.is_recording());
}

#[test]
fn a_recording_whose_file_cannot_be_written_stops_on_its_own_and_says_why() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let rig = rig_with(
        TestProgram::new(&clock),
        Arc::new(FillingMuxer { fail_at: 10 }),
    );
    let scratch = Scratch::new("full");
    let folder = folder_service(
        Arc::new(InMemoryPreferencesStore::default()),
        Some(scratch.0.join("Open Record")),
        None,
    );
    let recorder = RecorderService::new(Arc::new(rig.recorder), folder);
    let path = recorder.start().expect("the recording starts");
    let stopped = wait_until(Duration::from_secs(30), || {
        matches!(recorder.status(), RecorderStatus::Ready { .. })
    });
    let status = recorder.status();
    assert!(stopped, "still {status:?}");
    let RecorderStatus::Ready { last, problem, .. } = status else {
        unreachable!()
    };
    assert_eq!(problem.as_deref(), Some(RecordingEnd::Write.sentence()));
    let last = last.expect("the last recording");
    assert_eq!(last.path, path);
    assert!(!last.complete, "{last:?}");
    assert!(path.is_file(), "the file was kept");
    assert!(!rig.outputs.is_recording());
}

#[test]
fn the_replay_rides_on_a_recording_and_is_saved_after_it() {
    for container in [
        RecordingContainer::FragmentedMp4,
        RecordingContainer::Matroska,
    ] {
        let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
        let rig = rig(TestProgram::new(&clock));
        rig.outputs.set_replay(Some(replay_buffer()));
        let scratch = Scratch::new(&format!("replay-{}", container.extension()));
        let path = scratch.0.join(format!("clip.{}", container.extension()));
        let run = rig
            .recorder
            .launch_in(&path, container)
            .expect("the recording starts");
        wait_for_a_picture(&path);
        std::thread::sleep(Duration::from_millis(1_500));
        let file = run.stop().expect("the recording stops");
        assert!(file.complete);

        let saver = ReplaySaver::new(
            Arc::clone(&rig.outputs),
            Arc::new(Folder(scratch.0.clone(), container)),
            Arc::new(InMemoryVolumeSpace::new(Ok(VolumeSpace {
                available: 1 << 40,
                total: 1 << 41,
            }))),
            Arc::new(Muxer::default()),
        );
        // The buffer keeps what it holds once the outputs stopped.
        let written = saver.save().expect("the replay is saved");
        assert_eq!(
            written.path.file_name().unwrap().to_string_lossy(),
            format!("Replay 2026-12-22 09-00-00.{}", container.extension())
        );
        let data = std::fs::read(&written.path).unwrap();
        assert_eq!(written.bytes, data.len() as u64);
        let frames = frames_read_back(&data, container);
        assert!(
            frames > 0 && frames <= file.frames,
            "{container}: {frames} of {}",
            file.frames
        );
        println!(
            "replay in {container}: {frames} frames of {}, {} bytes, {:?}",
            file.frames, written.bytes, written.duration
        );
    }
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
    inner: MuxSink,
    dir: PathBuf,
    full: Arc<AtomicBool>,
    refused: Arc<AtomicU64>,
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

impl SyncWrite for FillingVolume {
    fn sync_data(&mut self) -> std::io::Result<()> {
        self.inner.sync_data()
    }

    fn sync_handle(&self) -> std::io::Result<Option<Box<dyn DataSync>>> {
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

/// The app's space watch over a recording on the program, both given the
/// same valve: the disk fills up between two reads of the free space, a
/// write of the recording finds it full while the reserve is held, the
/// reserve is given back and the write goes into its room, and the watch
/// stops the recording at once. Its file is finished and reads back
/// whole. Without the recorder's valve the write fails instead and the
/// file is left unfinished.
#[test]
fn a_full_volume_on_the_program_gives_the_reserve_back_and_the_watch_stops_it() {
    use openrecord_application::services::recorder_space::{SpaceValve, STOPPED_FULL};
    use openrecord_application::services::recording::RecordingOutput;

    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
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
    let rig = rig(TestProgram::new(&clock));
    let launcher = rig.recorder.with_volume(volume).with_valve(valve.clone());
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
    assert!(meters.is_some(), "the watch gives the output meters");

    let media = recorder
        .start()
        .expect("the recording starts on the program");
    assert_eq!(rig.program.launches.load(Ordering::SeqCst), 1);
    assert_eq!(reserves_in(&dir).len(), 1, "the reserve is held");
    wait_for_a_picture(&media);
    assert_eq!(refused.load(Ordering::SeqCst), 0);
    full.store(true, Ordering::SeqCst);
    let stopped = wait_until(Duration::from_secs(30), || {
        matches!(
            recorder.status(),
            RecorderStatus::Ready { problem: Some(ref problem), .. } if problem == STOPPED_FULL
        )
    });
    assert!(
        stopped,
        "the watch did not stop it: {:?}",
        recorder.status()
    );
    assert!(refused.load(Ordering::SeqCst) >= 1, "no write was refused");
    assert!(valve.opened(), "the reserve was not given back");
    assert!(!rig.outputs.is_recording());
    let file = recorder.stop().expect("the user's stop gets the file");
    assert_eq!(file.path, media);
    assert!(file.complete, "{file:?}");
    assert!(file.frames > 0);
    assert_eq!(reserves_in(&dir), Vec::<String>::new());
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

// ---------------------------------------------------------------------------
// Split into parts (ADR-0176)
// ---------------------------------------------------------------------------

#[test]
fn a_recording_on_the_program_splits_into_parts_named_after_the_first() {
    use openrecord_application::ports::recorder::SplitRequest;
    use openrecord_application::services::recording::SplitLimits;

    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let rig = rig(TestProgram::new(&clock));
    assert!(rig.recorder.splits(), "the program splits");
    for container in [
        RecordingContainer::FragmentedMp4,
        RecordingContainer::Matroska,
    ] {
        let extension = container.extension();
        let scratch = Scratch::new(&format!("split-{extension}"));
        let told = Arc::new(Mutex::new(Vec::<String>::new()));
        let heard = Arc::clone(&told);
        let split = SplitRequest {
            limits: SplitLimits {
                max_bytes: None,
                max_duration: Some(Duration::from_millis(400)),
            },
            before_part: Some(Arc::new(move |part: &Path| {
                let name = part.file_name().unwrap().to_string_lossy().into_owned();
                heard.lock().unwrap().push(name);
            })),
        };
        let first = scratch.0.join(format!("clip.{extension}"));
        let run = rig
            .recorder
            .launch_split(&first, container, split)
            .expect("the split recording starts on the program");
        let split = wait_until(Duration::from_secs(60), || told.lock().unwrap().len() >= 2);
        assert_eq!(run.ended(), None, "{container}: it runs");
        assert!(split, "{container}: never split twice");
        let file = run.stop().expect("the recording stops");
        assert!(file.complete, "{container}: {file:?}");
        assert_eq!(file.path, first);

        let second = format!("clip part 002.{extension}");
        let told = told.lock().unwrap().clone();
        assert_eq!(told.first(), Some(&second), "{container}: {told:?}");
        let files = scratch.files();
        let parts: Vec<&String> = files
            .iter()
            .filter(|name| name.ends_with(&format!(".{extension}")))
            .collect();
        assert!(parts.len() >= 2, "{container}: {files:?}");
        assert!(files.contains(&second), "{container}: {files:?}");
        // Every part is a whole file with a final journal record, opening
        // on a keyframe.
        let mut frames = 0;
        for name in &parts {
            let path = scratch.0.join(name);
            let data = std::fs::read(&path).unwrap();
            let read = frames_read_back(&data, container);
            assert!(read > 0, "{container}: {name} holds no frame");
            frames += read;
            let journal = read_journal(&std::fs::read(journal_path_for(&path)).unwrap()).unwrap();
            assert!(
                journal.finalized.expect("a final record").durable,
                "{container}: {name}"
            );
        }
        assert_eq!(frames, file.frames, "{container}: frames over every part");
        println!(
            "{container}: {} parts, {frames} frames, told of {told:?}",
            parts.len()
        );
    }
}

#[test]
fn without_a_program_that_records_the_own_launcher_gets_the_split() {
    use openrecord_application::ports::recorder::SplitRequest;
    use openrecord_application::services::recording::SplitLimits;

    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let rig = rig(TestProgram {
        records: false,
        ..TestProgram::new(&clock)
    });
    // Own does not split, so neither does the launcher.
    assert!(!rig.recorder.splits());
    let split = SplitRequest::new(SplitLimits {
        max_bytes: Some(1 << 20),
        max_duration: None,
    });
    let refused = rig
        .recorder
        .launch_split(Path::new("clip.mkv"), RecordingContainer::Matroska, split)
        .map(|_| ())
        .unwrap_err();
    assert_eq!(refused, LaunchError::Failed(OWN.into()));
    assert_eq!(
        *rig.own.asked.lock().unwrap(),
        [RecordingContainer::Matroska]
    );
    assert_eq!(rig.program.launches.load(Ordering::SeqCst), 0);
}

/// Record says what its timestamp guard kept out of the file next to the
/// frames the capture dropped (TASK.md 7.6, ADR-0100).
#[test]
fn a_stopped_recording_counts_what_its_timestamp_guard_left_out() {
    use openrecord_application::services::mux_loop::timestamp_guard::TimestampReport;
    use openrecord_application::services::mux_loop::{DurabilityStats, MuxLoopExit, MuxLoopReport};
    use openrecord_application::services::program_output::ProgramRecordingReport;
    use openrecord_domain::recording::RecordingState;

    let report = ProgramRecordingReport {
        state: RecordingState::Stopped,
        recorded: Duration::from_secs(3),
        mux: MuxLoopReport {
            packets_written: 85,
            durability: DurabilityStats::default(),
            exit: MuxLoopExit::Cancelled(None),
        },
        joined_after: 0,
        sent: 90,
        audio_sent: 0,
        audio_before_start: 0,
        audio_lost_at_start: 0,
        audio_cut_short: 0,
        capture_dropped: 2,
        pauses: Vec::new(),
        timestamps: TimestampReport {
            decode_not_increasing: 1,
            awaiting_keyframe: 4,
            gaps: 7,
            ..TimestampReport::default()
        },
        pipeline: None,
        split: None,
    };
    let file = super::program_record::recorded_file("clip.mp4".into(), &report, Some(1));
    assert_eq!(file.frames, 85);
    assert_eq!(file.dropped, 7, "two at the capture, five by the guard");
}
