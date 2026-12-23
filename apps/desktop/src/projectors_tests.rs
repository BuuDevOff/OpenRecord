//! The projectors of the shipped app (ADR-0334): what `main` wires is
//! asked for the pictures of a projector, as the projector menu asks for
//! them, and draws the Program of each canvas, the Preview or one scene.
//! Drawn on the CPU over a capture that counts its calls; no window, no
//! display, no device and no GPU is used.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use openrecord_application::ports::capture::{
    CaptureError, PermissionKind, PermissionState, VideoCaptureConfig, VideoCaptureOpenResult,
    VideoCapturePort, VideoCaptureSourceDescriptor,
};
use openrecord_application::ports::compositor::{CompositorError, StingerMoment, StingerOverlay};
use openrecord_application::ports::program::{PreviewStatus, ProgramPreview};
use openrecord_application::ports::projector::ProjectorWindow;
use openrecord_application::services::program_preview::PreviewPorts;
use openrecord_application::services::source_status::SourceReconnects;
use openrecord_application::services::studio::stingers::{
    LoadedStinger, StingerLoader, StudioStingers,
};
use openrecord_application::ApplicationError;
use openrecord_capture::ImageFileLoader;
use openrecord_compositor::CpuPreviewRenderer;
use openrecord_domain::canvas::{CanvasMode, Size};
use openrecord_domain::ids::{CanvasId, SceneId};
use openrecord_domain::projector::{ProjectorId, ProjectorSource, Screen, ScreenBounds, ScreenKey};
use openrecord_domain::source::SourceKind;
use openrecord_domain::studio::{CanvasTarget, StudioCanvas, Transition};
use openrecord_media_core::{
    ColorSpace, FrameRate, MediaClock, PixelFormat, SystemMediaClock, Timestamp, VideoFrame,
};
use openrecord_ui::UiServices;

use super::drawn_with;
use crate::preview_media::PreviewMedia;

const PC: CanvasId = CanvasId::from_raw(1);
const MOBILE: CanvasId = CanvasId::from_raw(2);

const RED: [u8; 3] = [255, 0, 0];
const GREEN: [u8; 3] = [0, 255, 0];
const BLUE: [u8; 3] = [0, 0, 255];
const WHITE: [u8; 3] = [255, 255, 255];

/// Counts every call; no scene here shows a capture.
#[derive(Default)]
struct CountedCapture(AtomicUsize);

#[async_trait]
impl VideoCapturePort for CountedCapture {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(Vec::new())
    }

    async fn permission_state(
        &self,
        _kind: PermissionKind,
    ) -> Result<PermissionState, ApplicationError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(PermissionState::Granted)
    }

    async fn open(
        &self,
        _source: &VideoCaptureSourceDescriptor,
        _config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Err(CaptureError::InitializationFailed(
            "no capture in this test".to_owned(),
        ))
    }
}

/// A stinger that covers the canvas in white, whatever the folder.
struct WhiteStinger;

impl StingerOverlay for WhiteStinger {
    fn moment(&self, _: Timestamp, now: Timestamp) -> Result<StingerMoment, CompositorError> {
        Ok(StingerMoment {
            overlay: Some(VideoFrame::Cpu {
                format: PixelFormat::Bgra8,
                width: 1,
                height: 1,
                stride: 4,
                data: Arc::from([255_u8; 4]),
                color_space: ColorSpace::SRGB,
                pts: now,
            }),
            incoming: true,
        })
    }
}

impl StingerLoader for WhiteStinger {
    fn load(&self, _: &Path, _: FrameRate, _: Duration) -> Result<LoadedStinger, String> {
        Ok(LoadedStinger {
            overlay: Arc::new(Self),
            frames: 20,
        })
    }
}

/// The services of the app with their studio and projectors, drawn on the
/// CPU, and three scenes: a red, a green and a blue one, the red active.
fn app(capture: &Arc<CountedCapture>) -> (UiServices, [SceneId; 3]) {
    let services = UiServices::in_memory();
    let scenes = Arc::clone(&services.scenes.service);
    let made = [RED, GREEN, BLUE].map(|[r, g, b]| {
        let scene = scenes.add_scene(None).unwrap();
        let rgba = u32::from_be_bytes([r, g, b, 255]);
        scenes
            .add_source(
                scene,
                SourceKind::Color {
                    rgba,
                    size: Size::new(1920, 1080),
                },
                None,
            )
            .unwrap();
        scene
    });
    scenes.set_active(made[0]).unwrap();
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let media = PreviewMedia::new(&clock, Arc::new(SourceReconnects::new()));
    let capture = Arc::clone(capture);
    let ports = move |renderer| PreviewPorts {
        capture: Some(Arc::clone(&capture) as _),
        capture_unavailable: "No capture in this test.".to_owned(),
        images: Arc::new(ImageFileLoader::new()),
        renderer,
    };
    let view = ports(Arc::new(CpuPreviewRenderer::new()));
    let mut services = crate::with_studio(services, view, Arc::clone(&clock), &media);
    let studio = Arc::clone(services.studio.service.as_ref().unwrap());
    services.studio.stingers = Some(Arc::new(StudioStingers::new(
        studio,
        Arc::new(WhiteStinger),
    )));
    let renderer = Box::new(|| Arc::new(CpuPreviewRenderer::new()) as _);
    let services = drawn_with(services, clock, Box::new(ports), renderer, media);
    (services, made)
}

/// The pictures the app gives the window of a projector of `source`.
fn feed(services: &UiServices, source: ProjectorSource) -> Arc<dyn ProgramPreview> {
    let (canvas, mode) = if source.canvas() == MOBILE {
        (Size::new(1080, 1920), CanvasMode::Mobile)
    } else {
        (Size::new(1920, 1080), CanvasMode::Pc)
    };
    services
        .projector_feeds
        .as_ref()
        .expect("the app has no projector")
        .feed(&ProjectorWindow {
            id: ProjectorId::from_raw(1),
            source,
            screen: Screen {
                key: ScreenKey::new("test"),
                bounds: ScreenBounds {
                    x: 0,
                    y: 0,
                    width: 1920,
                    height: 1080,
                },
                primary: true,
            },
            canvas,
            mode,
        })
}

/// The first colour of the newest frame that is not the black under it.
fn colour(preview: &dyn ProgramPreview) -> Option<[u8; 3]> {
    let frame = preview.latest()?;
    frame
        .bgra
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| [pixel[2], pixel[1], pixel[0]])
        .find(|rgb| *rgb != [0, 0, 0])
}

/// Wait, generously for a loaded machine, until `preview` shows `rgb`.
fn wait_for(preview: &dyn ProgramPreview, rgb: [u8; 3]) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while colour(preview) != Some(rgb) {
        assert!(Instant::now() < deadline, "never showed {rgb:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_app_has_projectors_and_starts_none() {
    let services = crate::with_program_preview(UiServices::in_memory());
    assert!(services.projector_feeds.is_some(), "no menu offers one");
    assert!(UiServices::in_memory().projector_feeds.is_none());
    let capture = Arc::new(CountedCapture::default());
    let (services, _) = app(&capture);
    // Made as the window opens, and stopped until the window starts it.
    let preview = feed(&services, ProjectorSource::Canvas(PC));
    assert_eq!(preview.status(), PreviewStatus::Stopped);
    assert_eq!(capture.0.load(Ordering::SeqCst), 0);
}

#[test]
fn a_projector_draws_the_program_the_preview_or_its_scene() {
    let capture = Arc::new(CountedCapture::default());
    let (services, [red, green, blue]) = app(&capture);
    let studio = Arc::clone(services.studio.service.as_ref().unwrap());
    studio.set_canvas_transition(CanvasTarget::Both, Transition::CUT);
    // Studio mode, the green scene prepared: what the studio row does.
    studio.enter();
    services.scenes.service.set_active(green).unwrap();
    studio.pick_scene(CanvasTarget::Both, green).unwrap();
    assert_eq!(studio.program(StudioCanvas::Pc), Some(red));

    let program = feed(&services, ProjectorSource::Canvas(PC));
    let mobile = feed(&services, ProjectorSource::Canvas(MOBILE));
    let preview = feed(&services, ProjectorSource::Preview(PC));
    let scene = feed(
        &services,
        ProjectorSource::Scene {
            scene: blue,
            canvas: PC,
        },
    );
    program.start(192, 108);
    mobile.start(108, 192);
    preview.start(192, 108);
    scene.start(192, 108);
    wait_for(&*program, RED);
    wait_for(&*mobile, RED);
    wait_for(&*preview, GREEN);
    wait_for(&*scene, BLUE);
    let frame = mobile.latest().unwrap();
    assert_eq!((frame.width, frame.height), (108, 192));

    // The Transition sends the green scene on air on the PC canvas only.
    studio
        .transition(CanvasTarget::One(StudioCanvas::Pc))
        .unwrap();
    wait_for(&*program, GREEN);
    wait_for(&*mobile, RED);
    wait_for(&*scene, BLUE);
    for feed in [program, mobile, preview, scene] {
        feed.stop();
        assert!(feed.latest().is_none());
    }
    assert_eq!(capture.0.load(Ordering::SeqCst), 0);
}

/// What the window does when the display goes off and comes back.
#[test]
fn a_projector_stopped_while_nobody_sees_it_draws_again() {
    let capture = Arc::new(CountedCapture::default());
    let (services, [red, green, _]) = app(&capture);
    let program = feed(&services, ProjectorSource::Canvas(PC));
    program.start(192, 108);
    wait_for(&*program, RED);
    program.stop();
    assert_eq!(program.status(), PreviewStatus::Stopped);
    // The scene changed meanwhile: the first picture is of the new one.
    let studio = services.studio.service.as_ref().unwrap();
    assert_eq!(studio.program(StudioCanvas::Pc), Some(red));
    studio.pick_scene(CanvasTarget::Both, green).unwrap();
    program.start(192, 108);
    wait_for(&*program, GREEN);
    program.stop();
}

#[test]
fn a_projector_plays_the_stinger_of_its_canvas() {
    let capture = Arc::new(CountedCapture::default());
    let (services, [_, green, _]) = app(&capture);
    let studio = Arc::clone(services.studio.service.as_ref().unwrap());
    studio.enter();
    studio.pick_scene(CanvasTarget::Both, green).unwrap();
    // One projector is open as the stinger is chosen, the other opens
    // after.
    let program = feed(&services, ProjectorSource::Canvas(PC));
    program.start(192, 108);
    wait_for(&*program, RED);
    // Twenty seconds long, so that a loaded machine sees it play.
    let stingers = services.studio.stingers.as_ref().unwrap();
    stingers
        .choose(
            CanvasTarget::Both,
            Path::new("stinger"),
            FrameRate { num: 1, den: 1 },
        )
        .unwrap();
    let mobile = feed(&services, ProjectorSource::Canvas(MOBILE));
    mobile.start(108, 192);
    wait_for(&*mobile, RED);
    studio.transition(CanvasTarget::Both).unwrap();
    wait_for(&*program, WHITE);
    wait_for(&*mobile, WHITE);
}
