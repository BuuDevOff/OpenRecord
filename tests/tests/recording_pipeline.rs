//! The recording use case end to end (ADR-0011, ADR-0012): a synthetic BGRA
//! source on its own thread, the canvas (pacing and CPU conversion), rav1e
//! and the fragmented MP4 muxer, through `Recording::start` /
//! `Recording::stop`, into a file that ffprobe decodes on the Linux CI
//! runner.

mod common;

use std::io::Write;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use crossbeam_channel::{bounded, Sender};
use futures::executor::block_on;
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
use openrecord_application::ports::muxing::{Container, MuxSummary, SyncWrite};
use openrecord_application::services::canvas_loop::CanvasLoopExit;
use openrecord_application::services::encode_loop::EncodeLoopExit;
use openrecord_application::services::mux_loop::{MuxLoopExit, SyncPolicy};
use openrecord_application::services::recording::{
    Recording, RecordingOutput, RecordingPlan, RecordingReport, DEFAULT_REPEAT_AFTER,
};
use openrecord_application::ApplicationError;
use openrecord_compositor::CpuConverter;
use openrecord_domain::ids::RecordingSessionId;
use openrecord_domain::recording::RecordingState;
use openrecord_encoding::{Rav1eBackend, RAV1E_BACKEND_ID};
use openrecord_media_core::{
    ColorSpace, FrameRate, ManualMediaClock, MediaClock, PixelFormat, SystemMediaClock, Timestamp,
    VideoFrame, NANOSECOND_TIME_BASE,
};
use openrecord_muxing::{scan_fragmented_mp4, Muxer};
use openrecord_recovery::{
    create_journal_file, create_recording_file, journal_path_for, read_journal, JournalHeader,
};

const SOURCE: (u32, u32) = (320, 180);
const CANVAS: (u32, u32) = (160, 90);

/// A synthetic source: on start, a producer thread sends `frames` BGRA
/// frames of a moving pattern at 30 fps timestamps, then closes the
/// stream, or keeps it open and silent until stopped when `hold_open`.
#[derive(Debug, Default)]
struct PatternSource {
    frames: i64,
    /// Stamp frames from this clock's time at start; frame-rate
    /// timestamps from zero otherwise.
    clock: Option<Arc<dyn MediaClock>>,
    hold_open: bool,
}

#[derive(Debug)]
struct PatternSession {
    frames: i64,
    clock: Option<Arc<dyn MediaClock>>,
    hold_open: bool,
    descriptor: VideoCaptureSourceDescriptor,
    sender: Option<Sender<CapturedVideoFrame>>,
    release: Option<Sender<()>>,
    producer: Option<JoinHandle<u64>>,
    delivered: u64,
}

fn pattern(index: i64) -> VideoFrame {
    let (width, height) = (SOURCE.0 as usize, SOURCE.1 as usize);
    let shift = usize::try_from(index).unwrap() * 5;
    let mut data = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        for x in 0..width {
            let bar = ((x + shift) / 40) % 2 == 0;
            let red = u8::try_from((x + shift) % 256).unwrap();
            let green = u8::try_from(y % 256).unwrap();
            let blue = if bar { 200 } else { 40 };
            data.extend_from_slice(&[blue, green, red, 255]);
        }
    }
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: SOURCE.0,
        height: SOURCE.1,
        stride: SOURCE.0 * 4,
        data: Arc::from(data.into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: FrameRate::FPS_30.pts(index),
    }
}

impl VideoCaptureSession for PatternSession {
    fn start(&mut self) -> Result<(), CaptureError> {
        let sender = self.sender.take().ok_or(CaptureError::SourceClosed)?;
        let source = self.descriptor.id.clone();
        let frames = self.frames;
        let start = self
            .clock
            .as_ref()
            .map_or(0, |clock| clock.now().as_nanos().unwrap());
        let (release_tx, release_rx) = bounded::<()>(0);
        let hold_open = self.hold_open;
        self.release = Some(release_tx);
        self.producer = Some(std::thread::spawn(move || {
            let mut sent = 0;
            for index in 0..frames {
                let mut frame = pattern(index);
                if start != 0 {
                    let offset = FrameRate::FPS_30.pts(index).rescale(NANOSECOND_TIME_BASE);
                    frame = frame.with_pts(Timestamp::from_nanos(start + offset.unwrap().ticks));
                }
                let captured = CapturedVideoFrame {
                    capture_pts: frame.pts(),
                    frame,
                    source: source.clone(),
                    dropped_since_last: 0,
                };
                // A test source may block: every frame must reach the file.
                if sender.send(captured).is_err() {
                    break;
                }
                sent += 1;
            }
            if hold_open {
                // Silent but open, like a screen that stopped changing.
                let _ = release_rx.recv();
            }
            sent
        }));
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        self.release.take();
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

fn descriptor() -> VideoCaptureSourceDescriptor {
    VideoCaptureSourceDescriptor {
        id: CaptureSourceId::new("test.pattern"),
        kind: VideoSourceKind::SyntheticTest,
        display_name: "Moving pattern".into(),
        native_resolution: Some(SOURCE),
        max_frame_rate: Some(FrameRate::FPS_30),
        supports_hdr: false,
        has_audio: false,
    }
}

#[async_trait]
impl VideoCapturePort for PatternSource {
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
            session: Box::new(PatternSession {
                frames: self.frames,
                clock: self.clock.clone(),
                hold_open: self.hold_open,
                descriptor: source.clone(),
                sender: Some(frames_tx),
                release: None,
                producer: None,
                delivered: 0,
            }),
            frames: frames_rx,
            events: events_rx,
        })
    }
}

fn canvas() -> CanvasFormat {
    CanvasFormat {
        width: CANVAS.0,
        height: CANVAS.1,
        pixel_format: PixelFormat::I420,
        color_space: ColorSpace::BT709_SDR,
    }
}

fn plan() -> RecordingPlan {
    RecordingPlan {
        id: RecordingSessionId::from_raw(1),
        title: "pipeline test".into(),
        source: descriptor(),
        capture: VideoCaptureConfig {
            frame_rate: FrameRate::FPS_30,
            frame_queue_capacity: 4,
            ..VideoCaptureConfig::default()
        },
        encoder_backend: BackendId::new(RAV1E_BACKEND_ID),
        encoder: VideoEncoderConfig {
            codec: VideoCodec::Av1,
            input_pixel_format: PixelFormat::I420,
            width: CANVAS.0,
            height: CANVAS.1,
            frame_rate: FrameRate::FPS_30,
            color_space: ColorSpace::BT709_SDR,
            rate_control: RateControlMode::ConstantQuality { quality: 32 },
            gop: GopConfig {
                keyframe_interval_frames: 30,
                max_b_frames: 0,
                scene_cut_detection: false,
            },
            preset: QualityPreset::UltraFast,
            latency: LatencyMode::LowLatency,
        },
        repeat_after: None,
        sync_policy: SyncPolicy::Never,
        container: Container::FMp4,
        packet_queue_capacity: 16,
        drain_timeout: Duration::from_secs(60),
    }
}

/// A sink the test can read while the recording runs.
#[derive(Debug, Clone, Default)]
struct SharedSink(Arc<Mutex<Vec<u8>>>);

impl Write for SharedSink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl SyncWrite for SharedSink {
    fn sync_data(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Record `frames` pattern frames over two seconds of media clock.
fn record(frames: i64, file_name: &str) -> (RecordingReport, std::path::PathBuf) {
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(file_name);
    let file = std::fs::File::create(&path).expect("create output");
    let clock = Arc::new(ManualMediaClock::new());
    let recording = block_on(Recording::start(
        plan(),
        clock.clone(),
        &PatternSource {
            frames,
            ..PatternSource::default()
        },
        &Rav1eBackend,
        Box::new(CpuConverter::new(canvas()).unwrap()),
        &Muxer::default(),
        RecordingOutput {
            sink: Box::new(file),
            journal: None,
        },
    ))
    .expect("recording starts");
    assert_eq!(recording.state(), RecordingState::Recording);
    clock.advance(Duration::from_secs(2));
    let report = recording.stop().expect("recording stops");
    println!("{report:#?}");
    (report, path)
}

#[test]
fn a_recording_runs_capture_conversion_encoding_and_muxing_into_a_file() {
    let (report, path) = record(60, "recording_pipeline.mp4");
    assert_eq!(report.state, RecordingState::Stopped);
    assert_eq!(report.recorded, Duration::from_secs(2));
    assert_eq!(report.capture.frames_delivered, 60);
    assert!(matches!(report.canvas.exit, CanvasLoopExit::InputClosed));
    assert_eq!(report.canvas.pacing.frames_presented, 60);
    assert_eq!(report.canvas.pacing.repeats, 0);
    assert!(matches!(report.encode.exit, EncodeLoopExit::InputClosed));
    assert_eq!(report.encode.frames_encoded, 60);
    assert_eq!(report.encode.packets_forwarded, 60);
    assert_eq!(report.mux.packets_written, 60);
    let MuxLoopExit::Finished(summary) = report.mux.exit else {
        panic!("mux loop did not finish: {:?}", report.mux.exit);
    };
    assert_eq!(summary.samples, 60);
    assert_eq!(summary.duration, Duration::from_secs(2));
    assert_eq!(
        std::fs::metadata(&path).unwrap().len(),
        summary.bytes_written
    );

    if let Some(probe) = common::probe_video(&path) {
        common::assert_decoded(&probe, CANVAS, 60, 2.0);
        common::assert_bt709_limited(&probe);
    }
}

#[test]
fn a_recording_without_frames_stops_cleanly_and_writes_nothing() {
    let (report, path) = record(0, "recording_pipeline_empty.mp4");
    assert_eq!(report.state, RecordingState::Stopped);
    assert!(matches!(report.encode.exit, EncodeLoopExit::InputClosed));
    assert_eq!(report.mux.packets_written, 0);
    assert!(matches!(
        report.mux.exit,
        MuxLoopExit::Finished(summary) if summary == MuxSummary::default()
    ));
    assert_eq!(std::fs::metadata(&path).unwrap().len(), 0);
}

#[test]
fn an_idle_source_still_reaches_the_file_in_complete_fragments() {
    // 30 frames stamped over one second, then silence with the stream
    // open: without repeats, rav1e would keep the last frames and the
    // muxer the last fragment until the recording stops.
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let sink = SharedSink::default();
    let written = Arc::clone(&sink.0);
    let mut plan = plan();
    plan.repeat_after = Some(DEFAULT_REPEAT_AFTER);
    plan.encoder.latency = LatencyMode::ZeroLatency;
    plan.encoder.gop.keyframe_interval_frames = 15;
    let recording = block_on(Recording::start(
        plan,
        Arc::clone(&clock),
        &PatternSource {
            frames: 30,
            clock: Some(Arc::clone(&clock)),
            hold_open: true,
        },
        &Rav1eBackend,
        Box::new(CpuConverter::new(canvas()).unwrap()),
        &Muxer::new(Duration::from_millis(500)),
        RecordingOutput {
            sink: Box::new(sink),
            journal: None,
        },
    ))
    .expect("recording starts");

    let started = Instant::now();
    let deadline = started + Duration::from_secs(120);
    let scan = loop {
        let scan = scan_fragmented_mp4(&written.lock().unwrap()).ok();
        if let Some(scan) = scan.filter(|scan| scan.samples >= 30) {
            break scan;
        }
        assert!(
            Instant::now() < deadline,
            "the 30 frames never reached complete fragments: {scan:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    let waited = started.elapsed();
    assert_eq!(recording.state(), RecordingState::Recording);
    println!(
        "all 30 frames in complete fragments after {waited:?} while still recording: {scan:?}"
    );

    let report = recording.stop().expect("recording stops");
    println!("{report:#?}");
    assert_eq!(report.state, RecordingState::Stopped);
    let pacing = report.canvas.pacing;
    assert_eq!(pacing.frames_in, 30);
    // On a computer that encodes a frame in seconds, a newer frame of the
    // same slot may take the place of one that still waits: none is lost
    // without being counted.
    assert_eq!(
        pacing.frames_presented + pacing.frames_superseded + pacing.frames_late,
        30
    );
    assert!(pacing.frames_presented >= 15, "{pacing:?}");
    assert!(pacing.repeats > 0);
}

#[test]
fn a_recording_file_is_synced_and_journaled_on_the_durability_thread() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("recording_file");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let media = dir.join("synced.mp4");
    let file = create_recording_file(&media).expect("create recording");
    let journal = create_journal_file(
        &media,
        &JournalHeader {
            session: 1,
            media: "synced.mp4".into(),
            container: "fmp4".into(),
        },
    )
    .expect("create journal");
    let clock = Arc::new(ManualMediaClock::new());
    let mut plan = plan();
    plan.sync_policy = SyncPolicy::EveryCheckpoint;
    let recording = block_on(Recording::start(
        plan,
        clock.clone(),
        &PatternSource {
            frames: 60,
            ..PatternSource::default()
        },
        &Rav1eBackend,
        Box::new(CpuConverter::new(canvas()).unwrap()),
        &Muxer::new(Duration::from_millis(500)),
        RecordingOutput {
            sink: Box::new(file),
            journal: Some(Box::new(journal)),
        },
    ))
    .expect("recording starts");
    clock.advance(Duration::from_secs(2));
    let report = recording.stop().expect("recording stops");
    let MuxLoopExit::Finished(summary) = report.mux.exit else {
        panic!("mux loop did not finish: {:?}", report.mux.exit);
    };
    let durability = report.mux.durability;
    println!("{durability:?}");
    assert!(
        durability.asynchronous,
        "the recording file has a sync handle"
    );
    assert!(durability.syncs >= 1 && durability.syncs <= durability.checkpoints);
    assert_eq!(
        durability.journal_records,
        durability.checkpoints - durability.checkpoints_coalesced + 1
    );

    let journal = read_journal(&std::fs::read(journal_path_for(&media)).unwrap()).unwrap();
    let finalized = journal.finalized.expect("a final record");
    assert!(finalized.durable);
    assert_eq!(finalized.committed, summary);
    assert_eq!(journal.trailing_bytes, 0);
    let data = std::fs::read(&media).unwrap();
    assert_eq!(data.len() as u64, summary.bytes_written);
    let scan = scan_fragmented_mp4(&data).unwrap();
    assert_eq!(
        (scan.samples, scan.readable_len),
        (60, summary.bytes_written)
    );
    drop(data);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Set in the child process of the crash test: where to record.
const CRASH_CHILD: &str = "OPENRECORD_CRASH_CHILD";
const CRASH_TEST: &str = "a_recording_killed_mid_way_keeps_its_journaled_fragments";

/// Record an idle-ish source with every fragment synced and journaled on
/// the durability thread, then abort the process once two seconds of
/// frames are journaled.
fn record_then_abort(dir: &std::path::Path) -> ! {
    let media = dir.join("crash.mp4");
    let file = create_recording_file(&media).expect("create recording");
    let journal = create_journal_file(
        &media,
        &JournalHeader {
            session: 1,
            media: "crash.mp4".into(),
            container: "fmp4".into(),
        },
    )
    .expect("create journal");
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let mut plan = plan();
    plan.repeat_after = Some(DEFAULT_REPEAT_AFTER);
    plan.sync_policy = SyncPolicy::EveryCheckpoint;
    plan.encoder.latency = LatencyMode::ZeroLatency;
    plan.encoder.gop.keyframe_interval_frames = 15;
    let recording = block_on(Recording::start(
        plan,
        Arc::clone(&clock),
        &PatternSource {
            frames: 30,
            clock: Some(Arc::clone(&clock)),
            hold_open: true,
        },
        &Rav1eBackend,
        Box::new(CpuConverter::new(canvas()).unwrap()),
        &Muxer::new(Duration::from_millis(500)),
        RecordingOutput {
            sink: Box::new(file),
            journal: Some(Box::new(journal)),
        },
    ))
    .expect("recording starts");
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        let journaled = std::fs::read(journal_path_for(&media))
            .ok()
            .and_then(|data| read_journal(&data).ok())
            .and_then(|state| state.last_durable_checkpoint)
            .map_or(0, |checkpoint| checkpoint.committed.samples);
        if journaled >= 45 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "only {journaled} samples journaled"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    // No stop, no destructors: the recording thread is mid-way.
    let _ = &recording;
    std::process::abort();
}

#[test]
fn a_recording_killed_mid_way_keeps_its_journaled_fragments() {
    if let Some(dir) = std::env::var_os(CRASH_CHILD) {
        record_then_abort(std::path::Path::new(&dir));
    }
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("crash_recovery");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", CRASH_TEST, "--nocapture", "--test-threads=1"])
        .env(CRASH_CHILD, &dir)
        .status()
        .expect("run the child");
    assert!(
        !status.success(),
        "the child must die mid-recording: {status}"
    );

    let media = dir.join("crash.mp4");
    let journal = read_journal(&std::fs::read(journal_path_for(&media)).unwrap()).unwrap();
    assert!(
        journal.finalized.is_none(),
        "the recording was never stopped"
    );
    let checkpoint = journal
        .last_durable_checkpoint
        .expect("durable checkpoints");
    assert!(checkpoint.committed.samples >= 45);

    // The file holds at least what the journal vouches for, in whole
    // fragments; the readable prefix goes to a separate file and the
    // original is left untouched.
    let data = std::fs::read(&media).unwrap();
    let scan = scan_fragmented_mp4(&data).unwrap();
    assert!(scan.readable_len >= checkpoint.committed.bytes_written);
    assert!(scan.samples >= checkpoint.committed.samples);
    let recovered = dir.join("crash-recovered.mp4");
    std::fs::write(
        &recovered,
        &data[..usize::try_from(scan.readable_len).unwrap()],
    )
    .unwrap();
    println!(
        "child exit {status}; journal: {} durable samples in {} bytes; file: {} bytes, \
         readable {} bytes, {} fragments, {} samples, {:?}",
        checkpoint.committed.samples,
        checkpoint.committed.bytes_written,
        data.len(),
        scan.readable_len,
        scan.fragments,
        scan.samples,
        scan.duration
    );
    if let Some(report) = common::probe_video(&recovered) {
        let duration = scan.duration.unwrap().as_secs_f64();
        common::assert_decoded(
            &report,
            CANVAS,
            u32::try_from(scan.samples).unwrap(),
            duration,
        );
    }
}
