//! The program preview scenarios: the preview service drawing a synthetic
//! display on the CPU renderer, on the Direct3D 11 renderer over WARP
//! (Windows' software rasterizer), or, only when asked for, on that
//! renderer over the hardware GPU (ADR-0326).

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use openrecord_application::ports::capture::VideoSourceKind;
use openrecord_application::ports::program::{
    PreviewRenderer, PreviewStatus, ProgramPreview, StillImageLoader,
};
use openrecord_application::services::program_preview::{
    PreviewConfig, PreviewPorts, ProgramPreviewService,
};
use openrecord_application::services::scene::SceneService;
use openrecord_compositor::{CpuPreviewRenderer, TimedPreviewRenderer};
use openrecord_domain::scene::{Alignment, Bounds, BoundsFit, Transform, Vec2};
use openrecord_domain::source::{CaptureTarget, SourceKind};
use openrecord_media_core::{FrameRate, MediaClock, SystemMediaClock, VideoFrame};
use openrecord_telemetry::MediaMetrics;
use openrecord_tests::bench::FrameTimes;
use serde_json::{json, Value};

use crate::scenarios::{frame_times_json, latency_json, Running};
use crate::synthetic::{bars_frames, Spec, SyntheticCapture, SOURCE_KEY};

/// Which renderer draws the preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Renderer {
    Cpu,
    /// The Direct3D 11 renderer on a WARP device.
    Warp,
    /// The Direct3D 11 renderer on the default hardware adapter, as the
    /// app's preview draws. Only on an idle GPU, when asked for.
    Hardware,
}

/// Preview size of the preview scenarios.
const PREVIEW: (u32, u32) = (640, 360);
/// Synthetic display of the preview scenarios.
const DISPLAY: (u32, u32) = (1920, 1080);

/// No image sources in these scenes.
struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _path: &Path) -> Result<VideoFrame, String> {
        Err("No images here.".into())
    }
}

pub struct PreviewRun {
    preview: ProgramPreviewService,
    renderer: Renderer,
    adapter: Option<String>,
    times: Arc<Mutex<FrameTimes>>,
    metrics: Arc<MediaMetrics>,
}

#[cfg(windows)]
fn d3d11_renderer(hardware: bool) -> Result<(Arc<dyn PreviewRenderer>, String), String> {
    use openrecord_compositor::D3d11PreviewRenderer;
    use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device};
    let device = D3d11Device::create(if hardware {
        AdapterPreference::Default
    } else {
        AdapterPreference::Warp
    })
    .map_err(|error| format!("no Direct3D 11 device: {error}"))?;
    // The adapter's own name ("Microsoft Basic Render Driver" for WARP),
    // which names no user or machine.
    let adapter = device.adapter().description.clone();
    let renderer = D3d11PreviewRenderer::new(device)
        .map_err(|error| format!("the Direct3D 11 renderer did not start: {error}"))?;
    Ok((Arc::new(renderer), adapter))
}

#[cfg(not(windows))]
fn d3d11_renderer(_hardware: bool) -> Result<(Arc<dyn PreviewRenderer>, String), String> {
    Err("the Direct3D 11 scenarios need Windows".into())
}

impl PreviewRun {
    /// Start the preview; renders between `measure_from` and `measure_to`
    /// are counted.
    pub fn start(
        renderer: Renderer,
        measure_from: Instant,
        measure_to: Instant,
    ) -> Result<Self, String> {
        let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
        let capture = SyntheticCapture::new(Spec {
            size: DISPLAY,
            rate: FrameRate::FPS_60,
            frames: bars_frames(DISPLAY.0, DISPLAY.1, 4),
            clock: Arc::clone(&clock),
            count: None,
            kind: VideoSourceKind::Display,
        });
        let (inner, adapter): (Arc<dyn PreviewRenderer>, Option<String>) = match renderer {
            Renderer::Cpu => (Arc::new(CpuPreviewRenderer::new()), None),
            Renderer::Warp | Renderer::Hardware => {
                let (inner, adapter) = d3d11_renderer(renderer == Renderer::Hardware)?;
                (inner, Some(adapter))
            }
        };
        let times = Arc::new(Mutex::new(FrameTimes::new(measure_from, measure_to)));
        let metrics = Arc::new(MediaMetrics::new());
        let observed = {
            let (times, metrics) = (Arc::clone(&times), Arc::clone(&metrics));
            TimedPreviewRenderer::new(inner, Arc::clone(&clock)).with_observer(move |timing| {
                let now = Instant::now();
                let started = now.checked_sub(timing.render).unwrap_or(now);
                if started >= measure_from && started < measure_to {
                    metrics.record_render_latency(timing.render);
                }
                times
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .record(started, timing.render);
            })
        };
        let preview = ProgramPreviewService::new(
            display_scene(),
            PreviewPorts {
                capture: Some(Arc::new(capture)),
                capture_unavailable: String::new(),
                images: Arc::new(NoImages),
                renderer: Arc::new(observed),
            },
            // The rate its earlier results were measured at.
            PreviewConfig {
                frame_rate: FrameRate::FPS_30,
                ..PreviewConfig::DEFAULT
            },
        );
        preview.start(PREVIEW.0, PREVIEW.1);
        Ok(Self {
            preview,
            renderer,
            adapter,
            times,
            metrics,
        })
    }
}

impl Running for PreviewRun {
    fn finish(self: Box<Self>, _measured: Duration) -> Result<Value, String> {
        let status = self.preview.status();
        let published = self.preview.latest().map_or(0, |frame| frame.sequence);
        self.preview.stop();
        if let PreviewStatus::Running { not_drawn, problem } = &status {
            if !not_drawn.is_empty() || problem.is_some() {
                return Err(format!("the preview did not draw: {status:?}"));
            }
        }
        let times = self
            .times
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let took = times.took();
        Ok(json!({
            "window": "measured",
            "renderer": match self.renderer {
                Renderer::Cpu => "cpu",
                Renderer::Warp => "d3d11-warp",
                Renderer::Hardware => "d3d11",
            },
            "adapter": self.adapter,
            "preview_size": [PREVIEW.0, PREVIEW.1],
            "renders": times.frames(),
            "renders_per_second": times.per_second(),
            "frames_published_total": published,
            // Kept under its first name so earlier results still compare.
            "render_ms": took.map(|summary| json!({
                "p50": summary.p50, "p95": summary.p95, "p99": summary.p99,
                "mean": summary.mean, "max": summary.max,
            })),
            "frame_time": frame_times_json(&times),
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
