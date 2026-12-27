//! Program preview stage timings on the real path (ADR-0028, ADR-0030).
//!
//! The preview service runs as the app runs it: a scene with one display
//! source fitted to the 1920×1080 canvas, the preview paced at 30 frames a
//! second, and the renderer wrapped in `TimedPreviewRenderer` on the
//! capture's clock. For each preview size it reports:
//!
//! - capture: the WGC frame callback, which reads every frame back to the
//!   CPU (ADR-0008), from the session's own statistics;
//! - capture → render start: the frame's age when the preview draws it
//!   (callback, queue, and the preview's 30 fps pacing);
//! - render: the renderer's wall time;
//! - capture → pixels: the frame's age when the renderer returns;
//! - capture → published: its age when `ProgramPreview::latest` first
//!   returns the frame, polled in a busy loop.
//!
//! Two sources: `live`, the primary display through Windows.Graphics.Capture
//! (a still desktop delivers a frame only when something changes), and
//! `synthetic`, a 3440×1440 capture whose content changes 60 times a
//! second (no read back: that cost is the live run's capture line).
//! Two renderers: `cpu` (`CpuPreviewRenderer`) and `gpu`
//! (`D3d11PreviewRenderer` on the default adapter, uploading the CPU frames
//! the service accepts).
//!
//! `gpu_capture_into_the_gpu_preview` bypasses the service, which takes
//! CPU frames only: the primary display captured as textures of the
//! renderer's device (no read back) and drawn by `D3d11PreviewRenderer`
//! as soon as each frame arrives.
//!
//! ```text
//! cargo test --release -p openrecord-tests --test preview_live -- --ignored --nocapture --test-threads=1
//! ```
//!
//! `OPENRECORD_PREVIEW_SOURCES` (`live,synthetic`), `OPENRECORD_PREVIEW_RENDERERS`
//! (every renderer this build has) and `OPENRECORD_PREVIEW_SECONDS` (10 per
//! size) narrow a run. Nothing captured is written anywhere; the output
//! names no display.

#![cfg(windows)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use futures::executor::block_on;
use openrecord_application::ports::capture::{
    CaptureError, CaptureSourceId, CapturedVideoFrame, PermissionKind, PermissionState,
    VideoCaptureConfig, VideoCaptureMetricsSnapshot, VideoCaptureOpenResult, VideoCapturePort,
    VideoCaptureSession, VideoCaptureSourceDescriptor, VideoFrameReceiverExt, VideoSourceKind,
};
use openrecord_application::ports::compositor::{Layer, Rect, Scene};
use openrecord_application::ports::program::{
    PreviewRenderer, PreviewStatus, ProgramPreview, StillImageLoader,
};
use openrecord_application::services::program_preview::{
    PreviewConfig, PreviewPorts, ProgramPreviewService,
};
use openrecord_application::services::scene::SceneService;
use openrecord_application::ApplicationError;
use openrecord_capture::windows::{WgcStats, WindowsCapturePort};
use openrecord_compositor::{
    CpuPreviewRenderer, D3d11PreviewRenderer, RenderTiming, Summary, TimedPreviewRenderer,
};
use openrecord_domain::canvas::Size;
use openrecord_domain::scene::{Alignment, Bounds, BoundsFit, Transform, Vec2};
use openrecord_domain::source::{CaptureTarget, SourceKind};
use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device};
use openrecord_media_core::{
    ColorSpace, FrameRate, MediaClock, PixelFormat, SystemMediaClock, VideoFrame,
};

/// Preview sizes measured, the well sizes the stage may ask for.
const SIZES: [(u32, u32); 4] = [(640, 360), (1280, 720), (1920, 1080), (2560, 1440)];
/// Size of the synthetic display.
const SYNTHETIC: (u32, u32) = (3440, 1440);
/// Distinct synthetic frames, delivered in turn.
const SYNTHETIC_FRAMES: usize = 4;
const SYNTHETIC_KEY: &str = "synthetic:display";

fn seconds() -> Duration {
    let seconds = std::env::var("OPENRECORD_PREVIEW_SECONDS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(10);
    Duration::from_secs(seconds)
}

/// Whether the comma-separated list in `variable` (all when unset) names
/// `item`.
fn selected(variable: &str, item: &str) -> bool {
    std::env::var(variable).map_or(true, |list| {
        list.split(',').any(|entry| entry.trim() == item)
    })
}

/// No image sources in these scenes.
struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _path: &std::path::Path) -> Result<VideoFrame, String> {
        Err("No images here.".into())
    }
}

/// Windows capture that keeps the statistics of every session it opens.
struct StatsCapture {
    port: WindowsCapturePort,
    stats: Mutex<Vec<Arc<WgcStats>>>,
}

#[async_trait]
impl VideoCapturePort for StatsCapture {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        self.port.enumerate().await
    }

    async fn permission_state(
        &self,
        kind: PermissionKind,
    ) -> Result<PermissionState, ApplicationError> {
        self.port.permission_state(kind).await
    }

    async fn open(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        let (opened, stats) = self.port.open_with_stats(source, &config)?;
        self.stats.lock().unwrap().push(stats);
        Ok(opened)
    }
}

/// A 3440×1440 display whose content changes with every frame, delivered
/// 60 times a second with the drop-newest policy of real captures.
struct SyntheticCapture {
    clock: Arc<dyn MediaClock>,
    frames: Vec<Arc<[u8]>>,
}

impl SyntheticCapture {
    fn new(clock: Arc<dyn MediaClock>) -> Self {
        let (width, height) = SYNTHETIC;
        let frames = (0..SYNTHETIC_FRAMES)
            .map(|index| {
                let shift = u32::try_from(index).unwrap() * 37;
                let mut data = Vec::with_capacity(width as usize * height as usize * 4);
                for y in 0..height {
                    for x in 0..width {
                        let byte = |value: u32| u8::try_from(value % 256).unwrap();
                        data.extend_from_slice(&[
                            byte(x + shift),
                            byte(y + 2 * shift),
                            byte(x ^ y),
                            255,
                        ]);
                    }
                }
                Arc::from(data.into_boxed_slice())
            })
            .collect();
        Self { clock, frames }
    }

    fn descriptor() -> VideoCaptureSourceDescriptor {
        VideoCaptureSourceDescriptor {
            id: CaptureSourceId::new(SYNTHETIC_KEY),
            kind: VideoSourceKind::Display,
            display_name: "Synthetic".into(),
            native_resolution: Some(SYNTHETIC),
            max_frame_rate: Some(FrameRate::FPS_60),
            supports_hdr: false,
            has_audio: false,
        }
    }
}

#[derive(Debug)]
struct SyntheticSession {
    descriptor: VideoCaptureSourceDescriptor,
    stop: Arc<AtomicBool>,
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
        VideoCaptureMetricsSnapshot::default()
    }
}

#[async_trait]
impl VideoCapturePort for SyntheticCapture {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Ok(vec![Self::descriptor()])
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
        let thread = {
            let stop = Arc::clone(&stop);
            let clock = Arc::clone(&self.clock);
            let buffers = self.frames.clone();
            std::thread::spawn(move || {
                let interval = Duration::from_secs(1) / 60;
                let mut next = Instant::now();
                let mut index = 0_usize;
                while !stop.load(Ordering::SeqCst) {
                    let (width, height) = SYNTHETIC;
                    let frame = VideoFrame::Cpu {
                        format: PixelFormat::Bgra8,
                        width,
                        height,
                        stride: width * 4,
                        data: Arc::clone(&buffers[index % buffers.len()]),
                        color_space: ColorSpace::SRGB,
                        pts: clock.now(),
                    };
                    let pts = frame.pts();
                    // Drop the newest when the queue is full, as captures do.
                    let _ = frames_tx.try_send(CapturedVideoFrame {
                        frame,
                        source: CaptureSourceId::new(SYNTHETIC_KEY),
                        capture_pts: pts,
                        dropped_since_last: 0,
                    });
                    index += 1;
                    next += interval;
                    std::thread::sleep(next.saturating_duration_since(Instant::now()));
                }
            })
        };
        Ok(VideoCaptureOpenResult {
            session: Box::new(SyntheticSession {
                descriptor: source.clone(),
                stop,
                thread: Some(thread),
            }),
            frames,
            events,
        })
    }
}

/// A scene showing the display `key`, fitted to the canvas.
fn display_scene(key: &str) -> Arc<SceneService> {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    let (_, item) = scenes
        .add_source(
            scene,
            SourceKind::Display {
                target: Some(CaptureTarget {
                    key: key.to_owned(),
                    label: "Display".into(),
                }),
                cursor: false,
            },
            None,
        )
        .unwrap();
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
        .unwrap();
    scenes
}

/// The renderers this build has, by name.
fn renderers() -> Vec<(&'static str, Arc<dyn PreviewRenderer>)> {
    let mut all: Vec<(&'static str, Arc<dyn PreviewRenderer>)> =
        vec![("cpu", Arc::new(CpuPreviewRenderer::new()))];
    match D3d11Device::create(AdapterPreference::Default)
        .map_err(|error| error.to_string())
        .and_then(|device| D3d11PreviewRenderer::new(device).map_err(|error| error.to_string()))
    {
        Ok(renderer) => all.push(("gpu", Arc::new(renderer))),
        Err(error) => println!("no Direct3D 11 renderer ({error}): gpu runs skipped"),
    }
    all.into_iter()
        .filter(|(name, _)| selected("OPENRECORD_PREVIEW_RENDERERS", name))
        .collect()
}

/// What one size measured.
struct Measured {
    renders: Vec<Duration>,
    at_start: Vec<Duration>,
    at_end: Vec<Duration>,
    published: Vec<Duration>,
    frames_published: u64,
}

/// Run the preview of `scenes` at `size` for `duration` and collect the
/// stage timings.
fn run_size(
    scenes: &Arc<SceneService>,
    capture: Arc<dyn VideoCapturePort>,
    renderer: &Arc<dyn PreviewRenderer>,
    clock: &Arc<dyn MediaClock>,
    (width, height): (u32, u32),
    duration: Duration,
) -> Measured {
    let timings: Arc<Mutex<Vec<RenderTiming>>> = Arc::default();
    let sink = Arc::clone(&timings);
    let timed = TimedPreviewRenderer::new(Arc::clone(renderer), Arc::clone(clock))
        .with_observer(move |timing| sink.lock().unwrap().push(*timing));
    let preview = ProgramPreviewService::new(
        Arc::clone(scenes),
        PreviewPorts {
            capture: Some(capture),
            capture_unavailable: String::new(),
            images: Arc::new(NoImages),
            renderer: Arc::new(timed),
        },
        PreviewConfig {
            max_size: Size::new(2560, 1440),
            // The rate its earlier results were measured at.
            frame_rate: FrameRate::FPS_30,
            ..PreviewConfig::DEFAULT
        },
    );
    preview.start(width, height);
    // Publication times by sequence, on the media clock.
    let mut seen: HashMap<u64, i64> = HashMap::new();
    let mut last = 0;
    let started = Instant::now();
    while started.elapsed() < duration {
        if let Some(frame) = preview.latest() {
            if frame.sequence != last {
                last = frame.sequence;
                seen.insert(frame.sequence, clock.now().as_nanos().unwrap());
                assert_eq!((frame.width, frame.height), (width, height));
            }
        }
        std::thread::yield_now();
    }
    if let PreviewStatus::Running { not_drawn, problem } = preview.status() {
        assert!(not_drawn.is_empty(), "not drawn: {not_drawn:?}");
        assert!(problem.is_none(), "problem: {problem:?}");
    }
    preview.stop();
    let timings = timings.lock().unwrap();
    let mut measured = Measured {
        renders: timings.iter().map(|timing| timing.render).collect(),
        at_start: Vec::new(),
        at_end: Vec::new(),
        published: Vec::new(),
        frames_published: last,
    };
    for timing in timings.iter() {
        let Some(capture) = timing.capture else {
            continue;
        };
        measured.at_start.push(capture.at_start);
        measured.at_end.push(capture.at_end);
        if let Some(published) = seen.get(&timing.rendered) {
            let age = published.saturating_sub(capture.pts_nanos);
            measured
                .published
                .push(Duration::from_nanos(u64::try_from(age).unwrap_or(0)));
        }
    }
    measured
}

/// Mean, smallest and largest frame stamp minus arrival, in ms.
#[allow(clippy::cast_precision_loss)]
fn lead_line(leads: &[i64]) -> String {
    let ms = |nanos: i64| nanos as f64 / 1e6;
    let count = i64::try_from(leads.len()).unwrap_or(i64::MAX).max(1);
    format!(
        "frame stamp - arrival: {} samples, mean {:.2} ms, min {:.2} ms, max {:.2} ms",
        leads.len(),
        ms(leads.iter().sum::<i64>() / count),
        ms(leads.iter().copied().min().unwrap_or(0)),
        ms(leads.iter().copied().max().unwrap_or(0))
    )
}

fn line(name: &str, summary: Summary) -> String {
    format!(
        "{name}: {} samples, mean {:.2} ms, p95 {:.2} ms, max {:.2} ms",
        summary.count,
        ms(summary.mean_us),
        ms(summary.p95_us),
        ms(summary.max_us)
    )
}

#[allow(clippy::cast_precision_loss)]
fn ms(micros: u64) -> f64 {
    micros as f64 / 1000.0
}

fn report(label: &str, measured: &Measured, duration: Duration) {
    #[allow(clippy::cast_precision_loss)]
    let rate = measured.frames_published as f64 / duration.as_secs_f64();
    println!(
        "{label}: {} frames published ({rate:.1} a second)",
        measured.frames_published
    );
    println!("  {}", line("render", Summary::of(&measured.renders)));
    println!(
        "  {}",
        line("capture -> render start", Summary::of(&measured.at_start))
    );
    println!(
        "  {}",
        line("capture -> pixels", Summary::of(&measured.at_end))
    );
    println!(
        "  {}",
        line("capture -> published", Summary::of(&measured.published))
    );
}

#[test]
#[ignore = "live measurement; run in release with --ignored --nocapture --test-threads=1"]
fn preview_stage_timings() {
    let duration = seconds();
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let renderers = renderers();
    if selected("OPENRECORD_PREVIEW_SOURCES", "synthetic") {
        let capture: Arc<dyn VideoCapturePort> =
            Arc::new(SyntheticCapture::new(Arc::clone(&clock)));
        let scenes = display_scene(SYNTHETIC_KEY);
        for (name, renderer) in &renderers {
            for size in SIZES {
                let measured = run_size(
                    &scenes,
                    Arc::clone(&capture),
                    renderer,
                    &clock,
                    size,
                    duration,
                );
                report(
                    &format!(
                        "synthetic 3440x1440, {name} renderer, {}x{}",
                        size.0, size.1
                    ),
                    &measured,
                    duration,
                );
            }
        }
    }
    if selected("OPENRECORD_PREVIEW_SOURCES", "live") {
        let capture = Arc::new(StatsCapture {
            port: WindowsCapturePort::new(Arc::clone(&clock)),
            stats: Mutex::new(Vec::new()),
        });
        let display = block_on(capture.enumerate())
            .expect("displays")
            .into_iter()
            .next()
            .expect("a display");
        let (native_width, native_height) = display.native_resolution.unwrap_or_default();
        let scenes = display_scene(display.id.as_str());
        let frames = AtomicU64::new(0);
        for (name, renderer) in &renderers {
            for size in SIZES {
                let measured = run_size(
                    &scenes,
                    Arc::clone(&capture) as Arc<dyn VideoCapturePort>,
                    renderer,
                    &clock,
                    size,
                    duration,
                );
                report(
                    &format!(
                        "live primary display {native_width}x{native_height}, {name} renderer, {}x{}",
                        size.0, size.1
                    ),
                    &measured,
                    duration,
                );
                let stats = capture.stats.lock().unwrap().pop();
                if let Some(stats) = stats {
                    frames.fetch_add(stats.frames_read(), Ordering::Relaxed);
                    match stats.callback_times() {
                        Some(callback) => println!("  capture callback (read back): {callback}"),
                        None => println!("  capture callback (read back): no frame"),
                    }
                }
            }
        }
        println!(
            "live: {} frames read back in all",
            frames.load(Ordering::Relaxed)
        );
    }
}

/// `source` fitted into a `width` × `height` preview, centred.
#[allow(clippy::cast_precision_loss)]
fn fitted((source_width, source_height): (u32, u32), (width, height): (u32, u32)) -> Scene {
    let scale = (width as f32 / source_width as f32).min(height as f32 / source_height as f32);
    let (drawn_width, drawn_height) = (source_width as f32 * scale, source_height as f32 * scale);
    Scene {
        background: [0, 0, 0],
        layers: vec![Layer::new(
            0,
            Rect::new(
                (width as f32 - drawn_width) / 2.0,
                (height as f32 - drawn_height) / 2.0,
                drawn_width,
                drawn_height,
            ),
        )],
    }
}

#[test]
#[ignore = "live measurement; run in release with --ignored --nocapture --test-threads=1"]
fn gpu_capture_into_the_gpu_preview() {
    let duration = seconds();
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let device = D3d11Device::create(AdapterPreference::Default).expect("a hardware device");
    let port = WindowsCapturePort::with_gpu(Arc::clone(&clock), Arc::clone(&device));
    let display = block_on(port.enumerate())
        .expect("displays")
        .into_iter()
        .next()
        .expect("a display");
    let native = display.native_resolution.unwrap_or_default();
    let renderer = D3d11PreviewRenderer::new(Arc::clone(&device)).expect("renderer");
    for size in SIZES {
        let (mut opened, stats) = port
            .open_with_stats(
                &display,
                &VideoCaptureConfig {
                    frame_rate: FrameRate::FPS_60,
                    capture_cursor: false,
                    frame_queue_capacity: 2,
                    ..VideoCaptureConfig::default()
                },
            )
            .expect("capture");
        opened.session.start().expect("start");
        let scene = fitted(native, size);
        let mut renders = Vec::new();
        // Frame stamp minus arrival, in nanoseconds: WGC stamps a frame
        // with the time it is presented, which can be after it arrives.
        let mut stamp_leads: Vec<i64> = Vec::new();
        let started = Instant::now();
        while started.elapsed() < duration {
            let Ok(first) = opened.frames.recv_timeout(Duration::from_millis(100)) else {
                continue;
            };
            let captured = opened.frames.drain_to_latest().unwrap_or(first);
            let arrived = Instant::now();
            assert!(matches!(captured.frame, VideoFrame::Gpu { .. }));
            stamp_leads
                .push(captured.frame.pts().as_nanos().unwrap() - clock.now().as_nanos().unwrap());
            let bgra = renderer
                .render(&scene, &[captured.frame], size.0, size.1)
                .expect("render");
            let published: Arc<[u8]> = Arc::from(bgra.into_boxed_slice());
            renders.push(arrived.elapsed());
            assert_eq!(published.len(), size.0 as usize * size.1 as usize * 4);
        }
        opened.session.stop().expect("stop");
        println!(
            "GPU capture {}x{} -> GPU preview {}x{}: {} frames drawn ({:.1} a second)",
            native.0,
            native.1,
            size.0,
            size.1,
            renders.len(),
            f64::from(u32::try_from(renders.len()).unwrap_or(u32::MAX)) / duration.as_secs_f64()
        );
        println!(
            "  {}",
            line(
                "arrival -> published (render + publish copy)",
                Summary::of(&renders)
            )
        );
        println!("  {}", lead_line(&stamp_leads));
        match stats.gpu_copy_times() {
            Some(copy) => println!("  capture copy on the GPU: {copy}"),
            None => println!("  capture copy on the GPU: not timed"),
        }
        println!("  frames read back to the CPU: {}", stats.frames_read());
    }
}

#[test]
fn the_synthetic_scene_fits_the_display_to_the_canvas() {
    let scenes = display_scene(SYNTHETIC_KEY);
    let collection = scenes.snapshot();
    let active = scenes.active().unwrap();
    let list = openrecord_domain::scene::render_list(
        &collection,
        active,
        PreviewConfig::DEFAULT.canvas,
        &|_| Some(Size::new(SYNTHETIC.0, SYNTHETIC.1)),
    )
    .unwrap();
    assert_eq!(list.layers.len(), 1);
}
