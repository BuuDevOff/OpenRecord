//! The canvases Record, Go Live and the virtual camera compose draw the
//! chat of the views and the alerts they test (ADR-0331), wired as the
//! app wires them ([`SceneLinks::of`]). The program's canvas is composed
//! here on the CPU reference and the camera's on the WARP software
//! rasterizer: no hardware GPU, capture, encoder or camera is used, and
//! no chat is joined.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures::executor::block_on;
use openrecord_application::ports::capture::{VideoCaptureConfig, VideoCapturePort};
use openrecord_application::ports::compositor::{CanvasFormat, SceneComposer};
use openrecord_application::ports::virtual_camera::CameraFeedFormat;
use openrecord_application::services::program_canvas::{CanvasConfig, CanvasPorts, ProgramCanvas};
use openrecord_application::services::scene::SceneService;
use openrecord_capture::ImageFileLoader;
use openrecord_compositor::CpuSceneCompositor;
use openrecord_domain::alert::AlertKindTag;
use openrecord_domain::canvas::Size;
use openrecord_domain::chat::{ChatAuthor, ChatMessage, Segment, UnixMillis};
use openrecord_domain::ids::SourceId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::source::{AlertWidget, ChatWidget, SourceKind};
use openrecord_gpu::d3d11::AdapterPreference;
use openrecord_media_core::{
    ColorSpace, FrameRate, MediaClock, PixelFormat, SystemMediaClock, VideoFrame,
};
use openrecord_ui::UiServices;

use super::super::SceneLinks;
use super::{camera, with_scene_inputs, DisplayBackend, SceneSource};

const SIZE: Size = Size::new(320, 180);

/// Which widget the scene of a test shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shown {
    /// A chat widget.
    Chat,
    /// An alert widget.
    Alert,
}

impl Shown {
    const BOTH: [Self; 2] = [Self::Chat, Self::Alert];
}

/// The platform the messages and test alerts of the tests name.
const PLATFORM: &str = "twitch";

/// Now, as chat messages and alerts are stamped.
fn now() -> UnixMillis {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("after 1970");
    UnixMillis::from_millis(i64::try_from(since.as_millis()).unwrap())
}

/// The services of the app with an active scene showing one widget of
/// `size`, white text of `font_px` on black, and its source.
fn showing(shown: Shown, size: Size, font_px: u32) -> (UiServices, SourceId) {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Widget")).unwrap();
    scenes.set_active(scene).unwrap();
    let kind = match shown {
        Shown::Chat => SourceKind::ChatWidget(ChatWidget {
            size,
            font_px,
            // A badge or a coloured name would light the picture too.
            badges: false,
            author_colors: false,
            ..ChatWidget::default()
        }),
        Shown::Alert => SourceKind::AlertWidget(AlertWidget {
            size,
            font_px,
            accent_rgba: 0,
            ..AlertWidget::default()
        }),
    };
    let (source, _) = scenes.add_source(scene, kind, None).unwrap();
    let mut services = UiServices::in_memory();
    services.scenes.service = scenes;
    (services, source)
}

/// What the user sees arrive: a message in the chat of `services`, or a
/// test alert queued from the alert widget's menu.
fn arrive(services: &UiServices, shown: Shown, source: SourceId) {
    let platform = PlatformId::new(PLATFORM);
    match shown {
        Shown::Chat => {
            services.chat.receive(ChatMessage::new(
                platform,
                now(),
                ChatAuthor::new("nova"),
                [Segment::Text("Hello from the chat".to_owned())],
            ));
        }
        Shown::Alert => services
            .alerts
            .test(source, AlertKindTag::Raid, platform, now())
            .expect("a widget being drawn takes a test alert"),
    }
}

/// The scenes of `services` as the app hands them to the program and to
/// the camera.
fn source(services: &UiServices) -> SceneSource {
    let links = SceneLinks::of(services);
    SceneSource {
        scenes: Arc::clone(&services.scenes.service),
        images: Arc::new(ImageFileLoader::new()),
        reconnects: links.reconnects,
        widgets: links.widgets,
    }
}

/// A CPU canvas of `scene` given what the app gives its canvases.
fn canvas(scene: &SceneSource) -> ProgramCanvas {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let ports = CanvasPorts {
        capture: None,
        capture_unavailable: "No capture in this test.".into(),
        images: Arc::clone(&scene.images),
        composer: Arc::new(|format| {
            CpuSceneCompositor::new(format)
                .map(|composer| Box::new(composer) as Box<dyn SceneComposer>)
                .map_err(|error| error.to_string())
        }),
    };
    let config = CanvasConfig {
        canvas: CanvasFormat {
            width: SIZE.width,
            height: SIZE.height,
            pixel_format: PixelFormat::Nv12,
            color_space: ColorSpace::BT709_SDR,
        },
        background: [0, 0, 0],
    };
    let canvas = ProgramCanvas::new(Arc::clone(&scene.scenes), ports, config, Arc::clone(&clock));
    with_scene_inputs(canvas, scene, DisplayBackend::of_system(), &clock, None)
}

/// The brightest luma of a CPU NV12 frame.
fn brightest(frame: &VideoFrame) -> u8 {
    let (width, height) = frame.size();
    let VideoFrame::Cpu { stride, data, .. } = frame else {
        panic!("a frame on the CPU");
    };
    data.chunks(*stride as usize)
        .take(height as usize)
        .flat_map(|row| row[..width as usize].iter().copied())
        .max()
        .unwrap_or(0)
}

/// Run `canvas` until what arrives for the widget is drawn: black with
/// the widget empty, then white text once something `arrives`.
fn draws(canvas: &dyn VideoCapturePort, what: &str, arrives: impl FnOnce()) {
    let descriptor = block_on(canvas.enumerate()).unwrap().remove(0);
    let config = VideoCaptureConfig {
        frame_rate: FrameRate::FPS_30,
        frame_queue_capacity: 64,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(canvas.open(&descriptor, config)).expect("it opens");
    opened.session.start().unwrap();
    // Generous: WARP is slow on a loaded machine.
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut arrives = Some(arrives);
    loop {
        if let Ok(captured) = opened.frames.recv_timeout(Duration::from_millis(100)) {
            let luma = brightest(&captured.frame);
            if let Some(arrives) = arrives.take() {
                assert!(luma < 60, "{what}: drawn before it arrived, luma {luma}");
                arrives();
            } else if luma >= 200 {
                break;
            }
        }
        assert!(Instant::now() < deadline, "{what} is not drawn");
    }
    opened.session.stop().unwrap();
}

#[test]
fn the_programs_canvas_draws_the_chat_and_the_test_alerts_of_the_views() {
    for shown in Shown::BOTH {
        let (services, widget) = showing(shown, SIZE, 24);
        // The menu names the widgets of the scenes before it tests one.
        list_alert_widgets(&services);
        let canvas = canvas(&source(&services));
        draws(&canvas, &format!("the program's {shown:?} widget"), || {
            arrive(&services, shown, widget);
        });
        let not_drawn = canvas.shown().not_drawn;
        assert!(not_drawn.is_empty(), "{shown:?}: {}", not_drawn.len());
    }
}

#[test]
fn the_virtual_camera_draws_the_chat_and_the_test_alerts_of_the_views() {
    let format = CameraFeedFormat {
        width: SIZE.width,
        height: SIZE.height,
        frame_rate: FrameRate::FPS_30,
    };
    for shown in Shown::BOTH {
        let (services, widget) = showing(shown, SIZE, 24);
        list_alert_widgets(&services);
        let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
        let make = camera::camera_canvas(AdapterPreference::Warp, source(&services), clock, None);
        let canvas = make(format).expect("a canvas for the camera");
        draws(&*canvas, &format!("the camera's {shown:?} widget"), || {
            arrive(&services, shown, widget);
        });
    }
}

#[test]
fn a_canvas_without_the_views_says_the_widgets_are_not_drawn() {
    for shown in Shown::BOTH {
        let (services, _) = showing(shown, SIZE, 24);
        let canvas = canvas(&SceneSource {
            widgets: None,
            ..source(&services)
        });
        let config = VideoCaptureConfig::default();
        let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).expect("it opens");
        opened.session.start().unwrap();
        let deadline = Instant::now() + Duration::from_secs(60);
        while canvas.shown().not_drawn.is_empty() {
            assert!(Instant::now() < deadline, "no reason for {shown:?}");
            let _ = opened.frames.recv_timeout(Duration::from_millis(50));
        }
        opened.session.stop().unwrap();
        let reason = canvas.shown().not_drawn.remove(0).reason;
        assert!(
            reason.ends_with("widget is not drawn on the canvas yet."),
            "{shown:?}: {reason}"
        );
    }
}

/// Tell the alert service of `services` the alert widgets of the scenes,
/// as the alert widget's menu does before a test alert.
fn list_alert_widgets(services: &UiServices) {
    let scenes = services.scenes.service.snapshot();
    services.alerts.set_widgets(
        scenes
            .sources()
            .iter()
            .filter_map(|source| match &source.kind {
                SourceKind::AlertWidget(widget) => Some((source.id, widget.clone())),
                _ => None,
            }),
    );
}
