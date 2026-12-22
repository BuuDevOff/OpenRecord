//! The named scenarios, what one trial of each runs, and the runs left to
//! the owner on an idle GPU.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use futures::executor::block_on;
use openrecord_application::ports::capture::{
    CaptureError, CaptureSourceId, CapturedVideoFrame, PermissionKind, PermissionState,
    VideoCaptureConfig, VideoCaptureMetricsSnapshot, VideoCaptureOpenResult, VideoCapturePort,
    VideoCaptureSession, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use openrecord_application::ports::compositor::CanvasFormat;
use openrecord_application::ports::compositor::FrameConverter;
use openrecord_application::ports::encoding::{
    BackendId, GopConfig, LatencyMode, QualityPreset, RateControlMode, VideoCodec,
    VideoEncoderConfig,
};
use openrecord_application::ports::muxing::Container;
use openrecord_application::ports::program::{
    PreviewRenderer, PreviewStatus, ProgramPreview, StillImageLoader,
};
use openrecord_application::services::mux_loop::{MuxLoopExit, SyncPolicy};
use openrecord_application::services::program_preview::{
    PreviewConfig, PreviewPorts, ProgramPreviewService,
};
use openrecord_application::services::recording::{
    Recording, RecordingOutput, RecordingPlan, RecordingReport, DEFAULT_REPEAT_AFTER,
};
use openrecord_application::services::scene::SceneService;
use openrecord_application::ApplicationError;
use openrecord_compositor::{CpuConverter, CpuPreviewRenderer, TimedPreviewRenderer};
use openrecord_domain::ids::RecordingSessionId;
use openrecord_domain::scene::{Alignment, Bounds, BoundsFit, Transform, Vec2};
use openrecord_domain::source::{CaptureTarget, SourceKind};
use openrecord_encoding::{Rav1eBackend, RAV1E_BACKEND_ID};
use openrecord_media_core::{
    ColorSpace, FrameRate, ManualMediaClock, MediaClock, PixelFormat, SystemMediaClock, VideoFrame,
};
use openrecord_muxing::Muxer;
use openrecord_telemetry::{LatencySummary, MediaMetrics};
use openrecord_tests::bench::summarize;
use openrecord_tests::quality::{write_y4m_frame, write_y4m_header, Y4mHeader};
use serde_json::{json, Value};

use crate::sampler::Sampler;
use crate::Protocol;

/// What a scenario runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Idle,
    PreviewCpu,
    RecordRav1e,
}

/// A named scenario of `run`.
#[derive(Debug)]
pub struct Scenario {
    pub name: &'static str,
    pub description: &'static str,
    pub kind: Kind,
}

/// Every scenario this harness runs; all on the CPU.
pub static SCENARIOS: [Scenario; 3] = [
    Scenario {
        name: "idle",
        description: "The harness process with no pipeline: the resource sampler alone. \
                      The floor the other scenarios are read against, not the app's idle \
                      (that needs its window).",
        kind: Kind::Idle,
    },
    Scenario {
        name: "preview-cpu",
        description: "The program preview service on the CPU renderer: one scene, a \
                      synthetic 1920x1080 display changing 60 times a second fitted to the \
                      1920x1080 canvas, previewed at 640x360 and 30 frames a second, as the \
                      Production stage asks. No window: the stage's own drawing is not \
                      included.",
        kind: Kind::PreviewCpu,
    },
    Scenario {
        name: "record-rav1e-720p30",
        description: "A recording through the CPU path: a synthetic 1280x720 source at 30 \
                      frames a second (8 frames of moving bars, stamped on arrival), the \
                      canvas and CPU converter to I420, rav1e AV1 (speed 10, VBR 2500 kb/s, \
                      low latency, 2 s GOP) and the fragmented MP4 muxer, written to a \
                      temporary folder that is deleted after the trial.",
        kind: Kind::RecordRav1e,
    },
];

/// A GPU or NVENC run the owner makes on an idle GPU; never run here.
struct OwnerRun {
    name: &'static str,
    what: &'static str,
    command: &'static str,
}

const OWNER_RUNS: [OwnerRun; 5] = [
    OwnerRun {
        name: "preview-d3d11",
        what: "The program preview on the Direct3D 11 renderer, synthetic and live display, \
               at 640x360 to 2560x1440.",
        command: "OPENRECORD_PREVIEW_RENDERERS=gpu cargo test --release -p openrecord-tests \
                  --test preview_live -- --ignored --nocapture --test-threads=1",
    },
    OwnerRun {
        name: "record-nvenc-h264-1080p60",
        what: "1080p60 screen recording through the GPU compositor and NVENC H.264, with \
               process and system CPU, GPU engines and the OBS columns.",
        command: "OPENRECORD_BENCH_RUNS=3 OPENRECORD_BENCH_SECONDS=60 cargo test --release \
                  -p openrecord-tests --test gpu_recording_live gpu_nvenc_h264_1080p60 -- \
                  --ignored --nocapture --test-threads=1",
    },
    OwnerRun {
        name: "record-nvenc-motion-1440p60",
        what: "Full-motion synthetic source through NVENC H.264 at 1440p60.",
        command: "OPENRECORD_BENCH_SIZE=2560x1440 cargo test --release -p openrecord-tests \
                  --test gpu_recording_live gpu_nvenc_h264_motion -- --ignored --nocapture \
                  --test-threads=1",
    },
    OwnerRun {
        name: "record-nvenc-motion-2160p60",
        what: "Full-motion synthetic source through NVENC H.264 at 2160p60.",
        command: "OPENRECORD_BENCH_SIZE=3840x2160 cargo test --release -p openrecord-tests \
                  --test gpu_recording_live gpu_nvenc_h264_motion -- --ignored --nocapture \
                  --test-threads=1",
    },
    OwnerRun {
        name: "encode-hot-path",
        what: "NVENC convert, feed and drain p50/p95/p99 at 1080p, 1440p and 2160p.",
        command: "cargo test --release -p openrecord-tests --test encode_hot_path_bench -- \
                  --ignored --nocapture --test-threads=1",
    },
];

pub fn find(name: &str) -> Option<&'static Scenario> {
    SCENARIOS.iter().find(|scenario| scenario.name == name)
}

pub fn print_list() {
    println!("Scenarios this harness runs (CPU only):");
    for scenario in &SCENARIOS {
        println!("  {:<22} {}", scenario.name, scenario.description);
    }
    println!();
    println!("GPU and NVENC runs for the owner, on an idle GPU (not run by this harness):");
    for run in &OWNER_RUNS {
        println!("  {:<22} {}", run.name, run.what);
        println!("  {:<22} {}", "", run.command);
    }
}

/// A scenario started in this process.
trait Running {
    /// Stop it and return its media figures.
    fn finish(self: Box<Self>, measured: Duration) -> Result<Value, String>;
}

/// One trial: sample from now, start the scenario, wait out the warm-up
/// and the measured time, stop sampling, then stop the scenario (its
/// stop is not measured).
pub fn run_trial(scenario: &Scenario, protocol: &Protocol) -> Result<Value, String> {
    let warmup = Duration::from_secs(protocol.warmup);
    let measured = Duration::from_secs(protocol.seconds);
    let sampler = Sampler::start(protocol.interval, warmup);
    let started = Instant::now();
    let measure_from = started + warmup;
    let running: Box<dyn Running> = match scenario.kind {
        Kind::Idle => Box::new(Idle),
        Kind::PreviewCpu => Box::new(PreviewRun::start(measure_from, measure_from + measured)),
        Kind::RecordRav1e => Box::new(RecordRun::start()?),
    };
    // Half an interval past the end, so the sample at the end is taken.
    let end = measure_from + measured + protocol.interval / 2;
    std::thread::sleep(end.saturating_duration_since(Instant::now()));
    let resources = sampler.finish();
    let media = running.finish(measured)?;
    Ok(json!({ "samples": resources, "media": media }))
}

struct Idle;

impl Running for Idle {
    fn finish(self: Box<Self>, _measured: Duration) -> Result<Value, String> {
        Ok(json!({}))
    }
}

fn latency_json(summary: &LatencySummary) -> Value {
    let ms = |value: Option<Duration>| value.map(|duration| duration.as_secs_f64() * 1e3);
    json!({
        "count": summary.count,
        "mean_ms": ms(summary.mean),
        "p50_ms": ms(summary.p50),
        "p95_ms": ms(summary.p95),
        "p99_ms": ms(summary.p99),
        "max_ms": ms(summary.max),
    })
}

/// A synthetic capture: `frames` delivered in turn at `rate`, stamped
/// with `clock` on arrival and dropped when the queue is full, as
/// screen captures do. With `count`, exactly that many frames are sent,
/// stamped at the frame rate from zero and waiting for room, then the
/// stream closes: for offline encodes.
struct Spec {
    size: (u32, u32),
    rate: FrameRate,
    frames: Vec<Arc<[u8]>>,
    clock: Arc<dyn MediaClock>,
    count: Option<u32>,
    kind: VideoSourceKind,
}

/// A [`Spec`] shared with the producer thread of each session.
struct SyntheticCapture(Arc<Spec>);

impl std::ops::Deref for SyntheticCapture {
    type Target = Spec;

    fn deref(&self) -> &Spec {
        &self.0
    }
}

const SOURCE_KEY: &str = "bench:synthetic";

impl Spec {
    fn descriptor(&self) -> VideoCaptureSourceDescriptor {
        VideoCaptureSourceDescriptor {
            id: CaptureSourceId::new(SOURCE_KEY),
            kind: self.kind,
            display_name: "Synthetic".into(),
            native_resolution: Some(self.size),
            max_frame_rate: Some(self.rate),
            supports_hdr: false,
            has_audio: false,
        }
    }

    fn frame(&self, index: usize, pts: openrecord_media_core::Timestamp) -> VideoFrame {
        let (width, height) = self.size;
        VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width,
            height,
            stride: width * 4,
            data: Arc::clone(&self.frames[index % self.frames.len()]),
            color_space: ColorSpace::SRGB,
            pts,
        }
    }
}

/// Vertical bars scrolling `index × 12` pixels over a gradient.
fn bars(width: u32, height: u32, index: u32) -> Arc<[u8]> {
    let shift = index * 12;
    let mut data = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        for x in 0..width {
            let byte = |value: u32| u8::try_from(value % 256).unwrap_or(0);
            let bar = ((x + shift) / 64).is_multiple_of(2);
            data.extend_from_slice(&[if bar { 200 } else { 40 }, byte(y), byte(x + shift), 255]);
        }
    }
    Arc::from(data.into_boxed_slice())
}

#[derive(Debug)]
struct SyntheticSession {
    descriptor: VideoCaptureSourceDescriptor,
    stop: Arc<AtomicBool>,
    dropped: Arc<AtomicU64>,
    delivered: Arc<AtomicU64>,
    thread: Option<JoinHandle<()>>,
}

impl VideoCaptureSession for SyntheticSession {
    fn start(&mut self) -> Result<(), CaptureError> {
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.descriptor
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot {
            frames_delivered: self.delivered.load(Ordering::SeqCst),
            frames_dropped: self.dropped.load(Ordering::SeqCst),
            ..VideoCaptureMetricsSnapshot::default()
        }
    }
}

#[async_trait]
impl VideoCapturePort for SyntheticCapture {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Ok(vec![self.descriptor()])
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
        let (frames_tx, frames) = crossbeam_channel::bounded(config.frame_queue_capacity);
        let (_events_tx, events) = crossbeam_channel::bounded(config.event_queue_capacity);
        let stop = Arc::new(AtomicBool::new(false));
        let dropped = Arc::new(AtomicU64::new(0));
        let delivered = Arc::new(AtomicU64::new(0));
        let thread = {
            let (stop, dropped, delivered) = (
                Arc::clone(&stop),
                Arc::clone(&dropped),
                Arc::clone(&delivered),
            );
            let capture = Arc::clone(&self.0);
            std::thread::spawn(move || {
                if let Some(count) = capture.count {
                    // Every frame reaches the encoder: a stop waits for
                    // them, as a file being encoded does.
                    for index in 0..count {
                        let frame =
                            capture.frame(index as usize, capture.rate.pts(i64::from(index)));
                        let captured = CapturedVideoFrame {
                            capture_pts: frame.pts(),
                            frame,
                            source: CaptureSourceId::new(SOURCE_KEY),
                            dropped_since_last: 0,
                        };
                        if frames_tx.send(captured).is_err() {
                            break;
                        }
                        delivered.fetch_add(1, Ordering::SeqCst);
                    }
                    return;
                }
                let interval = capture
                    .rate
                    .frame_duration()
                    .unwrap_or(Duration::from_millis(16));
                let mut next = Instant::now();
                let mut index = 0_u32;
                while !stop.load(Ordering::SeqCst) {
                    let frame = capture.frame(index as usize, capture.clock.now());
                    let captured = CapturedVideoFrame {
                        capture_pts: frame.pts(),
                        frame,
                        source: CaptureSourceId::new(SOURCE_KEY),
                        dropped_since_last: 0,
                    };
                    if frames_tx.try_send(captured).is_ok() {
                        delivered.fetch_add(1, Ordering::SeqCst);
                    } else {
                        dropped.fetch_add(1, Ordering::SeqCst);
                    }
                    index = index.wrapping_add(1);
                    next += interval;
                    std::thread::sleep(next.saturating_duration_since(Instant::now()));
                }
            })
        };
        Ok(VideoCaptureOpenResult {
            session: Box::new(SyntheticSession {
                descriptor: source.clone(),
                stop,
                dropped,
                delivered,
                thread: Some(thread),
            }),
            frames,
            events,
        })
    }
}

/// No image sources in these scenes.
struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _path: &Path) -> Result<VideoFrame, String> {
        Err("No images here.".into())
    }
}

/// Preview size of `preview-cpu`.
const PREVIEW: (u32, u32) = (640, 360);
/// Synthetic display of `preview-cpu`.
const DISPLAY: (u32, u32) = (1920, 1080);

struct PreviewRun {
    preview: ProgramPreviewService,
    renders: Arc<Mutex<Vec<Duration>>>,
    metrics: Arc<MediaMetrics>,
}

impl PreviewRun {
    /// Start the preview; renders between `measure_from` and `measure_to`
    /// are counted.
    fn start(measure_from: Instant, measure_to: Instant) -> Self {
        let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
        let capture = SyntheticCapture(Arc::new(Spec {
            size: DISPLAY,
            rate: FrameRate::FPS_60,
            frames: (0..4)
                .map(|index| bars(DISPLAY.0, DISPLAY.1, index))
                .collect(),
            clock: Arc::clone(&clock),
            count: None,
            kind: VideoSourceKind::Display,
        }));
        let renders: Arc<Mutex<Vec<Duration>>> = Arc::default();
        let metrics = Arc::new(MediaMetrics::new());
        let timed = {
            let (renders, metrics) = (Arc::clone(&renders), Arc::clone(&metrics));
            TimedPreviewRenderer::new(Arc::new(CpuPreviewRenderer::new()), Arc::clone(&clock))
                .with_observer(move |timing| {
                    let now = Instant::now();
                    if now >= measure_from && now < measure_to {
                        metrics.record_render_latency(timing.render);
                        renders
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .push(timing.render);
                    }
                })
        };
        let renderer: Arc<dyn PreviewRenderer> = Arc::new(timed);
        let preview = ProgramPreviewService::new(
            display_scene(),
            PreviewPorts {
                capture: Some(Arc::new(capture)),
                capture_unavailable: String::new(),
                images: Arc::new(NoImages),
                renderer,
            },
            PreviewConfig::DEFAULT,
        );
        preview.start(PREVIEW.0, PREVIEW.1);
        Self {
            preview,
            renders,
            metrics,
        }
    }
}

impl Running for PreviewRun {
    fn finish(self: Box<Self>, measured: Duration) -> Result<Value, String> {
        let status = self.preview.status();
        let published = self.preview.latest().map_or(0, |frame| frame.sequence);
        self.preview.stop();
        if let PreviewStatus::Running { not_drawn, problem } = &status {
            if !not_drawn.is_empty() || problem.is_some() {
                return Err(format!("the preview did not draw: {status:?}"));
            }
        }
        let renders = self
            .renders
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .map(|render| render.as_secs_f64() * 1e3)
            .collect::<Vec<_>>();
        #[allow(clippy::cast_precision_loss)]
        let per_second = renders.len() as f64 / measured.as_secs_f64();
        let exact = summarize(&renders);
        Ok(json!({
            "window": "measured",
            "preview_size": [PREVIEW.0, PREVIEW.1],
            "renders": renders.len(),
            "renders_per_second": per_second,
            "frames_published_total": published,
            "render_ms": exact.map(|summary| json!({
                "p50": summary.p50, "p95": summary.p95, "p99": summary.p99,
                "mean": summary.mean, "max": summary.max,
            })),
            "render_latency_metric": latency_json(&self.metrics.snapshot().render_latency),
        }))
    }
}

/// A scene showing the synthetic display fitted to the canvas.
fn display_scene() -> Arc<SceneService> {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Main")).expect("a scene");
    scenes.set_active(scene).expect("the scene is active");
    let (_, item) = scenes
        .add_source(
            scene,
            SourceKind::Display {
                target: Some(CaptureTarget {
                    key: SOURCE_KEY.to_owned(),
                    label: "Display".into(),
                }),
                cursor: false,
            },
            None,
        )
        .expect("a display item");
    let canvas = PreviewConfig::DEFAULT.canvas;
    #[allow(clippy::cast_precision_loss)]
    let size = Vec2::new(canvas.width as f32, canvas.height as f32);
    scenes
        .set_item_transform(
            scene,
            item,
            Transform {
                bounds: Some(Bounds {
                    size,
                    fit: BoundsFit::Contain,
                    align: Alignment::Center,
                }),
                ..Transform::IDENTITY
            },
            None,
        )
        .expect("the item fits the canvas");
    scenes
}

/// Canvas and source size of the rav1e recording.
const RECORD: (u32, u32) = (1280, 720);
const RECORD_KBPS: u32 = 2500;
/// Distinct source frames of the rav1e recording.
const RECORD_FRAMES: u32 = 8;

fn record_canvas() -> CanvasFormat {
    CanvasFormat {
        width: RECORD.0,
        height: RECORD.1,
        pixel_format: PixelFormat::I420,
        color_space: ColorSpace::BT709_SDR,
    }
}

fn record_source(clock: Arc<dyn MediaClock>, count: Option<u32>) -> SyntheticCapture {
    SyntheticCapture(Arc::new(Spec {
        size: RECORD,
        rate: FrameRate::FPS_30,
        frames: (0..RECORD_FRAMES)
            .map(|index| bars(RECORD.0, RECORD.1, index))
            .collect(),
        clock,
        count,
        kind: VideoSourceKind::SyntheticTest,
    }))
}

fn record_plan(
    source: VideoCaptureSourceDescriptor,
    repeat_after: Option<Duration>,
) -> RecordingPlan {
    RecordingPlan {
        id: RecordingSessionId::from_raw(1),
        title: "bench".into(),
        source,
        capture: VideoCaptureConfig {
            frame_rate: FrameRate::FPS_30,
            frame_queue_capacity: 4,
            ..VideoCaptureConfig::default()
        },
        encoder_backend: BackendId::new(RAV1E_BACKEND_ID),
        encoder: VideoEncoderConfig {
            codec: VideoCodec::Av1,
            input_pixel_format: PixelFormat::I420,
            width: RECORD.0,
            height: RECORD.1,
            frame_rate: FrameRate::FPS_30,
            color_space: ColorSpace::BT709_SDR,
            rate_control: RateControlMode::VariableBitrate {
                average_kbps: RECORD_KBPS,
                max_kbps: RECORD_KBPS,
            },
            gop: GopConfig {
                keyframe_interval_frames: 60,
                max_b_frames: 0,
                scene_cut_detection: false,
            },
            preset: QualityPreset::UltraFast,
            latency: LatencyMode::LowLatency,
        },
        repeat_after,
        sync_policy: SyncPolicy::Never,
        container: Container::FMp4,
        packet_queue_capacity: 16,
        drain_timeout: Duration::from_secs(60),
    }
}

/// A temporary folder of this process, removed on drop.
struct TempFolder(std::path::PathBuf);

impl TempFolder {
    fn new() -> Result<Self, String> {
        let path = std::env::temp_dir().join(format!("openrecord-bench-{}", std::process::id()));
        std::fs::create_dir_all(&path).map_err(|error| format!("temporary folder: {error}"))?;
        Ok(Self(path))
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct RecordRun {
    recording: Recording,
    _folder: TempFolder,
}

impl RecordRun {
    fn start() -> Result<Self, String> {
        let folder = TempFolder::new()?;
        let file = std::fs::File::create(folder.0.join("recording.mp4"))
            .map_err(|error| format!("cannot create the recording: {error}"))?;
        let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
        let source = record_source(Arc::clone(&clock), None);
        let plan = record_plan(source.descriptor(), Some(DEFAULT_REPEAT_AFTER));
        let converter = CpuConverter::new(record_canvas()).map_err(|error| error.to_string())?;
        let recording = block_on(Recording::start(
            plan,
            clock,
            &source,
            &Rav1eBackend,
            Box::new(converter),
            &Muxer::default(),
            RecordingOutput {
                sink: Box::new(file),
                journal: None,
            },
        ))
        .map_err(|error| format!("the recording did not start: {error}"))?;
        Ok(Self {
            recording,
            _folder: folder,
        })
    }
}

fn recording_json(report: &RecordingReport) -> Value {
    let metrics = MediaMetrics::new();
    metrics.observe_recording(report);
    let snapshot = metrics.snapshot();
    let (bytes, samples) = match &report.mux.exit {
        MuxLoopExit::Finished(summary) => (Some(summary.bytes_written), Some(summary.samples)),
        _ => (None, None),
    };
    let seconds = report.recorded.as_secs_f64();
    #[allow(clippy::cast_precision_loss)]
    let kbps = bytes
        .filter(|_| seconds > 0.0)
        .map(|bytes| bytes as f64 * 8.0 / seconds / 1e3);
    let pacing = &report.canvas.pacing;
    json!({
        "window": "the whole recording, warm-up and drain on stop included",
        "recorded_seconds": seconds,
        "capture_frames_delivered": report.capture.frames_delivered,
        "capture_frames_dropped": report.capture.frames_dropped,
        "canvas_frames_presented": pacing.frames_presented,
        "canvas_repeats": pacing.repeats,
        "canvas_slots_skipped": pacing.slots_skipped,
        "frames_encoded": snapshot.frames_encoded,
        "frames_over_budget": snapshot.frames_over_budget,
        "frames_lost": snapshot.frames_lost,
        "encode_latency": latency_json(&snapshot.encode_latency),
        "samples_written": samples,
        "bytes_written": bytes,
        "average_kbps": kbps,
    })
}

impl Running for RecordRun {
    fn finish(self: Box<Self>, _measured: Duration) -> Result<Value, String> {
        let report = self
            .recording
            .stop()
            .map_err(|error| format!("the recording did not stop: {error}"))?;
        Ok(recording_json(&report))
    }
}

/// Encode `frames` frames of the recording scenario's source offline, one
/// to one (a manual clock, every frame waited for), into `out`:
/// `recording.mp4` and `reference.y4m`, the frames the encoder was given.
pub fn encode_quality_source(out: &Path, frames: u32) -> Result<Value, String> {
    let clock = Arc::new(ManualMediaClock::new());
    let source = record_source(clock.clone(), Some(frames));
    let mut converter = CpuConverter::new(record_canvas()).map_err(|error| error.to_string())?;
    let header = Y4mHeader {
        width: RECORD.0 as usize,
        height: RECORD.1 as usize,
        frame_rate: (30, 1),
    };
    let mut reference = std::io::BufWriter::new(
        std::fs::File::create(out.join("reference.y4m")).map_err(|error| error.to_string())?,
    );
    write_y4m_header(&mut reference, &header).map_err(|error| error.to_string())?;
    for index in 0..frames {
        let frame = source.frame(index as usize, FrameRate::FPS_30.pts(i64::from(index)));
        let VideoFrame::Cpu { data, .. } = converter
            .convert(&frame)
            .map_err(|error| error.to_string())?
        else {
            return Err("the CPU converter returned a GPU frame".into());
        };
        write_y4m_frame(&mut reference, &data[..header.frame_bytes()])
            .map_err(|error| error.to_string())?;
    }
    std::io::Write::flush(&mut reference).map_err(|error| error.to_string())?;

    let file =
        std::fs::File::create(out.join("recording.mp4")).map_err(|error| error.to_string())?;
    let recording = block_on(Recording::start(
        record_plan(source.descriptor(), None),
        clock.clone(),
        &source,
        &Rav1eBackend,
        Box::new(CpuConverter::new(record_canvas()).map_err(|error| error.to_string())?),
        &Muxer::default(),
        RecordingOutput {
            sink: Box::new(file),
            journal: None,
        },
    ))
    .map_err(|error| format!("the recording did not start: {error}"))?;
    let frame = FrameRate::FPS_30
        .frame_duration()
        .ok_or("the frame rate has no frame duration")?;
    clock.advance(frame * frames);
    let report = recording
        .stop()
        .map_err(|error| format!("the recording did not stop: {error}"))?;
    let figures = recording_json(&report);
    if figures["frames_encoded"] != json!(frames) {
        return Err(format!(
            "{frames} frames given, the encoder took {}",
            figures["frames_encoded"]
        ));
    }
    Ok(json!({
        "frames": frames,
        "size": [RECORD.0, RECORD.1],
        "encoder": format!("rav1e speed 10, VBR {RECORD_KBPS} kb/s, low latency, 2 s GOP"),
        "recording": figures,
        "files": ["reference.y4m", "recording.mp4"],
        "decode_with": "ffmpeg -i recording.mp4 -f yuv4mpegpipe -pix_fmt yuv420p decoded.y4m",
    }))
}
