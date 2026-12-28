//! The program canvases the app records, streams and feeds the camera
//! with capture a display's region through the display backend
//! (ADR-0196) and open again a source asked for through the scene's
//! Reconnect hub (ADR-0197), once [`with_scene_inputs`] wired them.
//! Composed on the CPU reference at a small size; no display is captured
//! (the one named is not connected, or the capture is a fake), and no
//! GPU or encoder is used.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use futures::executor::block_on;
use openrecord_application::ports::capture::{
    CaptureError, CaptureSourceId, PermissionKind, PermissionState, VideoCaptureConfig,
    VideoCaptureMetricsSnapshot, VideoCaptureOpenResult, VideoCapturePort, VideoCaptureSession,
    VideoCaptureSourceDescriptor, VideoSourceKind,
};
use openrecord_application::ports::compositor::{CanvasFormat, SceneComposer};
use openrecord_application::services::program_canvas::{
    CanvasConfig, CanvasPorts, CanvasShown, ProgramCanvas,
};
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::source_status::SourceReconnects;
use openrecord_application::ApplicationError;
use openrecord_capture::ImageFileLoader;
use openrecord_compositor::CpuSceneCompositor;
use openrecord_domain::ids::SourceId;
use openrecord_domain::source::{CaptureTarget, SourceKind, SourceRegion};
use openrecord_media_core::{ColorSpace, FrameRate, MediaClock, PixelFormat, SystemMediaClock};

use super::{with_scene_inputs, DisplayBackend, SceneSource};

const CONFIG: CanvasConfig = CanvasConfig {
    canvas: CanvasFormat {
        width: 320,
        height: 180,
        pixel_format: PixelFormat::I420,
        color_space: ColorSpace::BT709_SDR,
    },
    background: [0, 0, 0],
};

/// The display key the fake capture lists.
const FAKE_DISPLAY: &str = "fake-display";

/// A session that delivers nothing.
#[derive(Debug)]
struct Idle(VideoCaptureSourceDescriptor);

impl VideoCaptureSession for Idle {
    fn start(&mut self) -> Result<(), CaptureError> {
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.0
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot::default()
    }
}

/// Lists one display and counts its opens; each session delivers
/// nothing.
#[derive(Default)]
struct Counted {
    opened: AtomicUsize,
}

#[async_trait]
impl VideoCapturePort for Counted {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Ok(vec![VideoCaptureSourceDescriptor {
            id: CaptureSourceId::new(FAKE_DISPLAY),
            kind: VideoSourceKind::Display,
            display_name: "Display".into(),
            native_resolution: None,
            max_frame_rate: None,
            supports_hdr: false,
            has_audio: false,
        }])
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
        _config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        self.opened.fetch_add(1, Ordering::SeqCst);
        let (_, frames) = crossbeam_channel::bounded(1);
        let (_, events) = crossbeam_channel::bounded(1);
        Ok(VideoCaptureOpenResult {
            session: Box::new(Idle(source.clone())),
            frames,
            events,
        })
    }
}

/// An active scene showing the display `key`, with `region`.
fn display_scene(key: &str, region: Option<SourceRegion>) -> (Arc<SceneService>, SourceId) {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Canvas test")).unwrap();
    scenes.set_active(scene).unwrap();
    let (source, _) = scenes
        .add_source(
            scene,
            SourceKind::Display {
                target: Some(CaptureTarget {
                    key: key.into(),
                    label: "Display".into(),
                }),
                cursor: true,
            },
            None,
        )
        .unwrap();
    scenes.set_source_region(source, region, None).unwrap();
    (scenes, source)
}

/// A CPU canvas of `scene` capturing through `capture`, wired as the app
/// wires its canvases when `wired`.
fn canvas(
    scene: &SceneSource,
    capture: Arc<dyn VideoCapturePort>,
    clock: &Arc<dyn MediaClock>,
    wired: bool,
) -> ProgramCanvas {
    let ports = CanvasPorts {
        capture: Some(capture),
        capture_unavailable: "No capture in this test.".into(),
        images: Arc::clone(&scene.images),
        composer: Arc::new(|format| {
            CpuSceneCompositor::new(format)
                .map(|composer| Box::new(composer) as Box<dyn SceneComposer>)
                .map_err(|error| error.to_string())
        }),
    };
    let canvas = ProgramCanvas::new(Arc::clone(&scene.scenes), ports, CONFIG, Arc::clone(clock));
    if wired {
        with_scene_inputs(
            canvas,
            scene,
            DisplayBackend::of_system().region_port(clock, None),
        )
    } else {
        canvas
    }
}

/// Run `canvas` until `done` holds of what it shows, for up to ten
/// seconds, then stop it.
fn run_until(canvas: &ProgramCanvas, mut done: impl FnMut(&CanvasShown) -> bool) -> CanvasShown {
    let config = VideoCaptureConfig {
        frame_rate: FrameRate::FPS_30,
        frame_queue_capacity: 64,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).expect("it opens");
    opened.session.start().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let shown = loop {
        let _ = opened.frames.recv_timeout(Duration::from_millis(50));
        let shown = canvas.shown();
        if done(&shown) || Instant::now() > deadline {
            break shown;
        }
    };
    opened.session.stop().unwrap();
    shown
}

fn reasons(shown: &CanvasShown) -> Vec<&str> {
    shown
        .not_drawn
        .iter()
        .map(|entry| entry.reason.as_str())
        .collect()
}

/// What is said of a display and of a window that are not there. A computer
/// without a desktop session, as CI's Linux is, has none to list.
pub(super) fn absent() -> (&'static str, &'static str) {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let port = DisplayBackend::of_system().port(&clock, None);
    if cfg!(target_os = "linux") && block_on(port.enumerate()).is_err() {
        let why = "The screen cannot be captured: Open Record does not run in a desktop session.";
        return (why, why);
    }
    ("This display is not connected.", "This window is not open.")
}

#[test]
fn the_canvases_capture_a_display_region_through_the_display_backend() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let (scenes, _) = display_scene(
        "display:not-connected",
        Some(SourceRegion::new(0, 0, 640, 360)),
    );
    let scene = SceneSource {
        scenes,
        images: Arc::new(ImageFileLoader::new()),
        reconnects: None,
        widgets: None,
    };
    // Lists the displays only: the one named is not connected.
    let capture: Arc<dyn VideoCapturePort> =
        Arc::from(DisplayBackend::of_system().port(&clock, None));

    let wired = canvas(&scene, Arc::clone(&capture), &clock, true);
    let shown = run_until(&wired, |shown| !shown.not_drawn.is_empty());
    assert_eq!(reasons(&shown), [absent().0]);

    // Without the wiring the canvas refuses the region instead.
    let bare = canvas(&scene, capture, &clock, false);
    let shown = run_until(&bare, |shown| !shown.not_drawn.is_empty());
    assert_eq!(
        reasons(&shown),
        ["This build cannot capture part of a display."]
    );
}

#[test]
fn the_canvases_open_a_source_again_when_reconnect_is_asked() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let (scenes, source) = display_scene(FAKE_DISPLAY, None);
    let hub = Arc::new(SourceReconnects::new());
    let scene = SceneSource {
        scenes,
        images: Arc::new(ImageFileLoader::new()),
        reconnects: Some(Arc::clone(&hub)),
        widgets: None,
    };
    let capture = Arc::new(Counted::default());
    let wired = canvas(&scene, Arc::clone(&capture) as _, &clock, true);
    let mut asked = false;
    run_until(&wired, |_| {
        let opened = capture.opened.load(Ordering::SeqCst);
        if opened == 1 && !asked {
            hub.request(source);
            asked = true;
        }
        opened == 2
    });
    assert_eq!(capture.opened.load(Ordering::SeqCst), 2, "not reopened");
}
