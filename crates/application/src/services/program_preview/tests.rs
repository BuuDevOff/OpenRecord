use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use crossbeam_channel::Sender;
use futures::FutureExt;
use openrecord_domain::canvas::Size;
use openrecord_domain::source::{CaptureTarget, SourceKind, SourceKindTag};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, Timestamp, VideoFrame};

use super::*;
use crate::errors::ApplicationError;
use crate::ports::capture::{
    CaptureError, CaptureEvent, CaptureSourceId, CapturedVideoFrame, PermissionKind,
    PermissionState, VideoCaptureConfig, VideoCaptureMetricsSnapshot, VideoCaptureOpenResult,
    VideoCaptureSession, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use crate::ports::compositor::{CompositorError, Scene};
use crate::ports::program::{KeptRows, ShownSurface};

mod devices;
mod effects;
mod load;
mod media;
mod only;
mod over;
mod program;
mod rate;
mod text;
mod timings;

const DISPLAY_KEY: &str = "display:one";

/// Records what it was asked to draw.
#[derive(Default)]
struct Renderer {
    scenes: Mutex<Vec<(Scene, usize, u32, u32)>>,
}

impl Renderer {
    fn count(&self) -> usize {
        self.scenes.lock().unwrap().len()
    }

    fn last(&self) -> Option<(Scene, usize, u32, u32)> {
        self.scenes.lock().unwrap().last().cloned()
    }
}

impl PreviewRenderer for Renderer {
    fn render(
        &self,
        scene: &Scene,
        sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, CompositorError> {
        self.scenes
            .lock()
            .unwrap()
            .push((scene.clone(), sources.len(), width, height));
        Ok(vec![0; (width * height * 4) as usize])
    }
}

fn frame(width: u32, height: u32) -> VideoFrame {
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width,
        height,
        stride: width * 4,
        data: Arc::from(vec![0x40; (width * height * 4) as usize].into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    }
}

/// Decodes `ok.png` as a 4 × 2 image and refuses anything else.
#[derive(Default)]
struct Images {
    loads: AtomicUsize,
}

impl StillImageLoader for Images {
    fn load(&self, path: &Path) -> Result<VideoFrame, String> {
        self.loads.fetch_add(1, Ordering::SeqCst);
        if path == Path::new("ok.png") {
            Ok(frame(4, 2))
        } else {
            Err("This file is not an image.".into())
        }
    }
}

#[derive(Debug)]
struct Session {
    descriptor: VideoCaptureSourceDescriptor,
    stopped: Arc<AtomicBool>,
}

impl VideoCaptureSession for Session {
    fn start(&mut self) -> Result<(), CaptureError> {
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        self.stopped.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.descriptor
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot::default()
    }
}

/// What one open kept: its config, its frame sender, its stop flag, its
/// event sender.
type OpenedCapture = (
    VideoCaptureConfig,
    Sender<CapturedVideoFrame>,
    Arc<AtomicBool>,
    Sender<CaptureEvent>,
);

/// One display and one window; opening keeps the frame sender.
#[derive(Default)]
struct Capture {
    opened: Mutex<Vec<OpenedCapture>>,
}

impl Capture {
    fn descriptor(id: &str, kind: VideoSourceKind) -> VideoCaptureSourceDescriptor {
        VideoCaptureSourceDescriptor {
            id: CaptureSourceId::new(id),
            kind,
            display_name: format!("{id} name"),
            native_resolution: None,
            max_frame_rate: None,
            supports_hdr: false,
            has_audio: false,
        }
    }

    fn opened(&self) -> usize {
        self.opened.lock().unwrap().len()
    }

    fn push(&self, width: u32, height: u32) {
        let opened = self.opened.lock().unwrap();
        let (_, sender, ..) = opened.last().expect("a capture was opened");
        sender
            .send(CapturedVideoFrame {
                frame: frame(width, height),
                source: CaptureSourceId::new(DISPLAY_KEY),
                capture_pts: Timestamp::from_nanos(0),
                dropped_since_last: 0,
            })
            .unwrap();
    }

    fn stopped(&self) -> bool {
        let opened = self.opened.lock().unwrap();
        opened
            .last()
            .is_some_and(|(_, _, stopped, _)| stopped.load(Ordering::SeqCst))
    }

    /// Tell the last capture opened that its source went away.
    fn close_source(&self) {
        let opened = self.opened.lock().unwrap();
        let (.., events) = opened.last().expect("a capture was opened");
        events.send(CaptureEvent::SourceClosed).unwrap();
    }
}

#[async_trait]
impl VideoCapturePort for Capture {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Ok(vec![
            Self::descriptor(DISPLAY_KEY, VideoSourceKind::Display),
            Self::descriptor("window:one", VideoSourceKind::Window),
        ])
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
        let (frames_tx, frames) = crossbeam_channel::bounded(4);
        let (events_tx, events) = crossbeam_channel::bounded(4);
        let stopped = Arc::new(AtomicBool::new(false));
        self.opened
            .lock()
            .unwrap()
            .push((config, frames_tx, Arc::clone(&stopped), events_tx));
        Ok(VideoCaptureOpenResult {
            session: Box::new(Session {
                descriptor: source.clone(),
                stopped,
            }),
            frames,
            events,
        })
    }
}

struct Fixture {
    scenes: Arc<SceneService>,
    scene: openrecord_domain::ids::SceneId,
    renderer: Arc<Renderer>,
    images: Arc<Images>,
    capture: Arc<Capture>,
    preview: ProgramPreviewService,
}

fn fixture() -> Fixture {
    fixture_at(FrameRate { num: 200, den: 1 })
}

/// A preview of an empty active scene at `frame_rate`.
fn fixture_at(frame_rate: FrameRate) -> Fixture {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    let renderer = Arc::new(Renderer::default());
    let images = Arc::new(Images::default());
    let capture = Arc::new(Capture::default());
    let preview = ProgramPreviewService::new(
        Arc::clone(&scenes),
        PreviewPorts {
            capture: Some(Arc::clone(&capture) as Arc<dyn VideoCapturePort>),
            capture_unavailable: "No capture here.".into(),
            images: Arc::clone(&images) as Arc<dyn StillImageLoader>,
            renderer: Arc::clone(&renderer) as Arc<dyn PreviewRenderer>,
        },
        PreviewConfig {
            frame_rate,
            ..PreviewConfig::DEFAULT
        },
    );
    Fixture {
        scenes,
        scene,
        renderer,
        images,
        capture,
        preview,
    }
}

/// Wait up to 30 seconds for `done`.
fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn not_drawn(preview: &ProgramPreviewService) -> Vec<String> {
    match preview.status() {
        PreviewStatus::Running { not_drawn, .. } => {
            not_drawn.into_iter().map(|entry| entry.reason).collect()
        }
        other => panic!("not running: {other:?}"),
    }
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

#[test]
fn the_sizes_sources_were_drawn_at_are_published_until_stop() {
    let f = fixture();
    assert_eq!(*f.preview.source_sizes(), HashMap::new());
    let (source, _) = f
        .scenes
        .add_source(f.scene, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    let size = SourceKindTag::Color
        .default_kind()
        .intrinsic_size()
        .unwrap();
    f.preview.start(192, 108);
    wait_for("a frame", || f.preview.latest().is_some());
    assert_eq!(f.preview.source_sizes().get(&source), Some(&size));
    f.preview.stop();
    assert_eq!(*f.preview.source_sizes(), HashMap::new());
}

#[test]
fn a_picture_is_drawn_once_at_the_size_of_the_canvas() {
    let f = fixture();
    assert!(f.preview.picture().is_none(), "nothing is drawn yet");
    f.preview.start(330, 185);
    wait_for("a frame", || f.preview.latest().is_some());

    let picture = f.preview.picture().expect("a picture");
    assert_eq!((picture.width, picture.height), (1920, 1080));
    // The view goes back to its own size by itself, and stays there.
    wait_for("a frame of the view", || {
        f.preview
            .latest()
            .is_some_and(|frame| (frame.width, frame.height) == (330, 185))
    });
    let full = f
        .renderer
        .scenes
        .lock()
        .unwrap()
        .iter()
        .filter(|(_, _, width, _)| *width == 1920)
        .count();
    assert_eq!(full, 1);
    f.preview.stop();
    assert!(f.preview.picture().is_none());
}

#[test]
fn a_frame_tells_the_scenes_it_was_drawn_from() {
    let f = fixture();
    assert!(f.preview.drawn().is_none());
    let (source, item) = f
        .scenes
        .add_source(f.scene, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    let revision = f.scenes.revision();
    f.preview.start(192, 108);
    wait_for("a frame", || f.preview.drawn().is_some());
    let drawn = f.preview.drawn().unwrap();
    assert_eq!(drawn.scene, Some(f.scene));
    assert!(drawn.collection.item(f.scene, item).is_some());
    assert!(drawn.revision >= revision);
    assert!(drawn.sizes.contains_key(&source));
    assert_eq!(drawn.sizes, f.preview.source_sizes());
    assert_eq!(Some(&drawn.frame), f.preview.latest().as_ref());

    // An edit is shown by a later frame, drawn from the edited scenes.
    f.scenes.remove_items(f.scene, &[item]).unwrap();
    let removed = f.scenes.revision();
    wait_for("a frame of the edit", || {
        f.preview
            .drawn()
            .is_some_and(|drawn| drawn.revision >= removed)
    });
    let drawn = f.preview.drawn().unwrap();
    assert!(drawn.collection.item(f.scene, item).is_none());
    f.preview.stop();
    assert!(f.preview.drawn().is_none());
}

#[test]
fn an_edit_is_drawn_at_once_not_at_the_next_tick() {
    // One tick a minute, longer than any wait of this test: only the edit
    // can wake the thread.
    let f = fixture_at(FrameRate { num: 1, den: 60 });
    let (source, _) = f
        .scenes
        .add_source(f.scene, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    f.preview.start(192, 108);
    wait_for("a frame", || f.preview.latest().is_some());
    let first = f.preview.latest().unwrap().sequence;
    f.scenes
        .set_source_kind(
            source,
            SourceKind::Color {
                rgba: 0xFF_00_00_FF,
                size: Size::new(960, 540),
            },
            None,
        )
        .unwrap();
    wait_for("a frame of the edit", || {
        f.preview
            .latest()
            .is_some_and(|frame| frame.sequence > first)
    });
    f.preview.stop();
}

#[test]
fn every_preview_ticks_at_the_same_moments() {
    let interval = Duration::from_micros(33_333);
    let now = Instant::now();
    let tick = next_tick(now, interval);
    assert!(tick > now && tick <= now + interval);
    // Another preview, which asks a little before that tick, is given the
    // same one; at the tick, the next.
    let before = tick.checked_sub(Duration::from_micros(1)).unwrap();
    assert_eq!(next_tick(before, interval), tick);
    assert_eq!(next_tick(tick, interval), tick + interval);
}

#[test]
fn subscribers_wake_once_per_frame_published() {
    let f = fixture();
    let mut frames = f.preview.subscribe();
    assert_eq!(frames.next().now_or_never(), None);
    f.scenes
        .add_source(f.scene, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    f.preview.start(192, 108);
    wait_for("a wake", || frames.next().now_or_never() == Some(true));
    assert!(f.preview.latest().is_some());
    // A still scene publishes nothing more.
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(frames.next().now_or_never(), None);
    f.preview.stop();
    // A subscription ends with the preview; the default one never wakes.
    let Fixture { preview, .. } = f;
    drop(preview);
    assert_eq!(frames.next().now_or_never(), Some(false));
    assert_eq!(FrameSubscription::never().next().now_or_never(), None);
}

/// Frames that stay on a surface, the one numbered `surface`.
#[derive(Default)]
struct OnASurface {
    surface: std::sync::atomic::AtomicU64,
    drawn: AtomicUsize,
}

struct Kept(u64);

impl KeptRows for Kept {
    fn rows(&self) -> &[u8] {
        &[]
    }

    fn as_any(&self) -> &(dyn std::any::Any + Send + Sync) {
        self
    }

    fn surface(&self) -> Option<ShownSurface> {
        Some(ShownSurface {
            id: self.0,
            content: Arc::new(|| Box::new(())),
        })
    }
}

impl PreviewRenderer for OnASurface {
    fn render(
        &self,
        _: &Scene,
        _: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, CompositorError> {
        self.drawn.fetch_add(1, Ordering::SeqCst);
        Ok(vec![0; (width * height * 4) as usize])
    }

    fn render_kept(
        &self,
        _: &Scene,
        _: &[VideoFrame],
        _: u32,
        _: u32,
    ) -> Result<Rendered, CompositorError> {
        let surface = self.surface.load(Ordering::SeqCst);
        self.drawn.fetch_add(1, Ordering::SeqCst);
        Ok(Rendered::Kept(PreviewRows::kept(Arc::new(Kept(surface)))))
    }
}

#[test]
fn a_picture_shown_from_a_surface_wakes_its_view_only_when_it_tells_something() {
    let f = fixture();
    let renderer = Arc::new(OnASurface::default());
    let preview = ProgramPreviewService::new(
        Arc::clone(&f.scenes),
        PreviewPorts {
            capture: Some(Arc::clone(&f.capture) as Arc<dyn VideoCapturePort>),
            capture_unavailable: "No capture here.".into(),
            images: Arc::new(Images::default()),
            renderer: Arc::clone(&renderer) as Arc<dyn PreviewRenderer>,
        },
        PreviewConfig {
            frame_rate: FrameRate { num: 200, den: 1 },
            ..PreviewConfig::DEFAULT
        },
    );
    let display = SourceKind::Display {
        target: Some(CaptureTarget {
            key: DISPLAY_KEY.into(),
            label: "Display one".into(),
        }),
        cursor: false,
    };
    f.scenes.add_source(f.scene, display, None).unwrap();
    let mut frames = preview.subscribe();
    preview.shown_from_surface(true);
    preview.start(192, 108);
    wait_for("the capture", || f.capture.opened() == 1);

    // One more picture of the display, drawn.
    let push = || {
        let before = renderer.drawn.load(Ordering::SeqCst);
        f.capture.push(1920, 1080);
        wait_for("its frame", || {
            renderer.drawn.load(Ordering::SeqCst) > before
        });
        std::thread::sleep(Duration::from_millis(20));
    };
    push();
    push();
    assert_eq!(frames.next().now_or_never(), Some(true), "the first frames");
    while frames.next().now_or_never().is_some() {}
    let sequence = || preview.latest().unwrap().sequence;
    let before = sequence();
    for _ in 0..5 {
        push();
    }
    assert!(sequence() >= before + 5, "each is published all the same");
    assert_eq!(frames.next().now_or_never(), None, "and wakes nobody");

    // Another surface, and an edit of the scene, do.
    renderer.surface.store(7, Ordering::SeqCst);
    push();
    assert_eq!(frames.next().now_or_never(), Some(true));
    f.scenes
        .add_source(f.scene, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    wait_for("the edit", || frames.next().now_or_never() == Some(true));

    // Rows are for the view to draw: each wakes it.
    preview.shown_from_surface(false);
    for _ in 0..2 {
        push();
        assert_eq!(frames.next().now_or_never(), Some(true));
    }
}

#[test]
fn a_colour_fills_the_preview_and_a_still_scene_is_drawn_once() {
    let f = fixture();
    let (source, _) = f
        .scenes
        .add_source(f.scene, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    f.preview.start(192, 108);
    wait_for("a frame", || f.preview.latest().is_some());
    let latest = f.preview.latest().unwrap();
    assert_eq!((latest.width, latest.height), (192, 108));
    assert_eq!(latest.bgra.len(), 192 * 108 * 4);
    let (scene, sources, width, height) = f.renderer.last().unwrap();
    assert_eq!((sources, width, height), (1, 192, 108));
    let rect = scene.layers[0].rect;
    assert!(close(rect.x, 0.0) && close(rect.y, 0.0));
    assert!(
        close(rect.width, 192.0) && close(rect.height, 108.0),
        "{rect:?}"
    );

    // Nothing changes: nothing is drawn again.
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(f.renderer.count(), 1);
    // An edit draws again.
    f.scenes
        .set_source_kind(
            source,
            SourceKind::Color {
                rgba: 0xFF_00_00_FF,
                size: Size::new(960, 540),
            },
            None,
        )
        .unwrap();
    wait_for("a second frame", || f.renderer.count() >= 2);
    let (scene, ..) = f.renderer.last().unwrap();
    assert!(close(scene.layers[0].rect.width, 96.0));
    f.preview.stop();
}

#[test]
fn a_timeline_of_the_mobile_canvas_keeps_the_pc_preview_still() {
    use openrecord_domain::scene::{Keyframe, Timeline, Vec2};
    use openrecord_domain::studio::{CanvasTarget, StudioCanvas};
    let f = fixture();
    let color = SourceKindTag::Color.default_kind();
    f.scenes.add_source(f.scene, color.clone(), None).unwrap();
    // The Mobile canvas has an item of its own, on its way for ten minutes.
    let mobile = CanvasTarget::One(StudioCanvas::Mobile);
    let (_, placed) = f
        .scenes
        .add_source_to(f.scene, mobile, color, None)
        .unwrap();
    let item = placed.mobile.unwrap();
    let line = Timeline {
        length_ms: 600_000,
        keys: vec![Keyframe {
            offset: Vec2::new(200.0, 0.0),
            ..Keyframe::at_rest(0)
        }],
        ..Timeline::new()
    };
    f.scenes
        .set_item_timeline_on(f.scene, StudioCanvas::Mobile, item, Some(line))
        .unwrap();
    f.scenes.play_item(f.scene, item, true).unwrap();
    // This preview is of the PC canvas, which shows none of it.
    f.preview.start(192, 108);
    wait_for("a frame", || f.renderer.count() >= 1);
    std::thread::sleep(Duration::from_millis(100));
    let drawn = f.renderer.count();
    println!("frames of the PC preview in 0.1 s at 200 a second: {drawn}");
    assert_eq!(drawn, 1);
    f.preview.stop();
}

#[test]
fn sources_without_a_target_and_kinds_not_drawn_yet_say_why() {
    let f = fixture();
    for tag in [
        SourceKindTag::Display,
        SourceKindTag::Image,
        SourceKindTag::Text,
        SourceKindTag::Window,
    ] {
        f.scenes
            .add_source(f.scene, tag.default_kind(), None)
            .unwrap();
    }
    f.preview.start(192, 108);
    wait_for(
        "the reasons",
        || matches!(f.preview.status(), PreviewStatus::Running { ref not_drawn, .. } if not_drawn.len() == 4),
    );
    assert_eq!(
        not_drawn(&f.preview),
        [
            "Choose a display.",
            "Choose an image file.",
            "Text is not drawn yet.",
            "Choose a window.",
        ]
    );
    assert_eq!(f.capture.opened(), 0);
    f.preview.stop();
}

#[test]
fn a_reason_told_as_the_preview_starts_is_kept() {
    let f = fixture();
    f.scenes
        .add_source(f.scene, SourceKindTag::Text.default_kind(), None)
        .unwrap();
    // The thread may tell it before `start` returns: often enough to see
    // it here.
    for _ in 0..50 {
        f.preview.start(192, 108);
        wait_for("the reason", || {
            not_drawn(&f.preview) == ["Text is not drawn yet."]
        });
        f.preview.stop();
    }
}

#[test]
fn an_image_is_decoded_once_and_drawn_at_its_size() {
    let f = fixture();
    f.scenes
        .add_source(
            f.scene,
            SourceKind::Image {
                file: Some("ok.png".into()),
            },
            None,
        )
        .unwrap();
    let (broken, _) = f
        .scenes
        .add_source(
            f.scene,
            SourceKind::Image {
                file: Some("broken.png".into()),
            },
            None,
        )
        .unwrap();
    f.preview.start(1920, 1080);
    wait_for("the image", || {
        f.renderer
            .last()
            .is_some_and(|(scene, ..)| scene.layers.len() == 1)
    });
    let (scene, ..) = f.renderer.last().unwrap();
    let rect = scene.layers[0].rect;
    assert!(
        close(rect.width, 4.0) && close(rect.height, 2.0),
        "{rect:?}"
    );
    wait_for("the failure", || {
        matches!(f.preview.status(), PreviewStatus::Running { ref not_drawn, .. }
            if not_drawn.iter().any(|entry| entry.source == broken))
    });
    assert_eq!(not_drawn(&f.preview), ["This file is not an image."]);
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(f.images.loads.load(Ordering::SeqCst), 2);
    f.preview.stop();
}

#[test]
fn a_display_is_captured_while_shown_and_closed_when_hidden() {
    let f = fixture();
    let (_, item) = f
        .scenes
        .add_source(
            f.scene,
            SourceKind::Display {
                target: Some(CaptureTarget {
                    key: DISPLAY_KEY.into(),
                    label: "Display one".into(),
                }),
                cursor: false,
            },
            None,
        )
        .unwrap();
    f.preview.start(192, 108);
    wait_for("the capture", || f.capture.opened() == 1);
    {
        let opened = f.capture.opened.lock().unwrap();
        assert!(
            !opened[0].0.capture_cursor,
            "the cursor setting is passed on"
        );
        assert_eq!(opened[0].0.frame_rate, FrameRate { num: 200, den: 1 });
    }
    f.capture.push(1920, 1080);
    wait_for("the display layer", || {
        f.renderer
            .last()
            .is_some_and(|(scene, ..)| scene.layers.len() == 1)
    });
    let (scene, ..) = f.renderer.last().unwrap();
    assert!(close(scene.layers[0].rect.width, 192.0));

    f.scenes.set_item_visible(f.scene, item, false).unwrap();
    wait_for("the capture to close", || f.capture.stopped());
    f.preview.stop();
    assert_eq!(f.capture.opened(), 1);
}

/// A preview at rest leaves its ticks out, and still sees what comes.
#[test]
fn a_preview_at_rest_draws_the_next_frame_and_sees_its_window_close() {
    let f = fixture();
    let target = CaptureTarget {
        key: "window:one".into(),
        label: "Window one".into(),
    };
    f.scenes
        .add_source(
            f.scene,
            SourceKind::Window {
                target: Some(target),
                cursor: false,
            },
            None,
        )
        .unwrap();
    f.preview.start(192, 108);
    wait_for("the capture", || f.capture.opened() == 1);
    f.capture.push(1920, 1080);
    wait_for("the window layer", || {
        f.renderer
            .last()
            .is_some_and(|(scene, ..)| scene.layers.len() == 1)
    });
    for _ in 0..3 {
        // Far longer than the ticks after which it rests, at 200 a second.
        std::thread::sleep(Duration::from_millis(300));
        let before = f.renderer.count();
        f.capture.push(1920, 1080);
        wait_for("the next frame", || f.renderer.count() == before + 1);
    }
    std::thread::sleep(Duration::from_millis(300));
    f.capture.close_source();
    wait_for("the window to be said closed", || {
        !not_drawn(&f.preview).is_empty()
    });
    f.preview.stop();
}

#[test]
fn stopping_closes_the_captures_and_forgets_the_frame() {
    let f = fixture();
    f.scenes
        .add_source(
            f.scene,
            SourceKind::Display {
                target: Some(CaptureTarget {
                    key: DISPLAY_KEY.into(),
                    label: "Display one".into(),
                }),
                cursor: true,
            },
            None,
        )
        .unwrap();
    f.preview.start(192, 108);
    wait_for("the capture", || f.capture.opened() == 1);
    wait_for("a frame", || f.preview.latest().is_some());
    f.preview.stop();
    assert!(f.capture.stopped());
    assert_eq!(f.preview.status(), PreviewStatus::Stopped);
    assert!(f.preview.latest().is_none());
    // Stopping twice is harmless, and the preview starts again.
    f.preview.stop();
    f.preview.start(192, 108);
    wait_for("a second capture", || f.capture.opened() == 2);
    f.preview.stop();
}

#[test]
fn a_missing_display_says_so() {
    let f = fixture();
    f.scenes
        .add_source(
            f.scene,
            SourceKind::Display {
                target: Some(CaptureTarget {
                    key: "display:gone".into(),
                    label: "Gone".into(),
                }),
                cursor: true,
            },
            None,
        )
        .unwrap();
    f.preview.start(192, 108);
    wait_for(
        "the reason",
        || matches!(f.preview.status(), PreviewStatus::Running { ref not_drawn, .. } if !not_drawn.is_empty()),
    );
    assert_eq!(not_drawn(&f.preview), ["This display is not connected."]);
    f.preview.stop();
}

#[test]
fn a_window_is_captured_until_it_closes() {
    let f = fixture();
    let window = |key: &str| SourceKind::Window {
        target: Some(CaptureTarget {
            key: key.into(),
            label: "A window title".into(),
        }),
        cursor: true,
    };
    f.scenes
        .add_source(f.scene, window("window:one"), None)
        .unwrap();
    f.preview.start(192, 108);
    wait_for("the capture", || f.capture.opened() == 1);
    assert!(f.capture.opened.lock().unwrap()[0].0.capture_cursor);
    f.capture.push(640, 360);
    wait_for("the window layer", || {
        f.renderer
            .last()
            .is_some_and(|(scene, ..)| scene.layers.len() == 1)
    });

    f.capture.close_source();
    wait_for(
        "the closing",
        || matches!(f.preview.status(), PreviewStatus::Running { ref not_drawn, .. } if !not_drawn.is_empty()),
    );
    assert_eq!(not_drawn(&f.preview), ["The window was closed."]);
    assert!(f.capture.stopped());
    f.preview.stop();

    // A window that is not open is not mistaken for a display, nor a
    // display key for a window.
    let g = fixture();
    g.scenes
        .add_source(g.scene, window("window:gone"), None)
        .unwrap();
    g.scenes
        .add_source(g.scene, window(DISPLAY_KEY), None)
        .unwrap();
    g.preview.start(192, 108);
    wait_for(
        "the reasons",
        || matches!(g.preview.status(), PreviewStatus::Running { ref not_drawn, .. } if not_drawn.len() == 2),
    );
    assert_eq!(
        not_drawn(&g.preview),
        ["This window is not open.", "This window is not open."]
    );
    assert_eq!(g.capture.opened(), 0);
    g.preview.stop();
}

#[test]
fn displays_and_windows_are_listed_apart() {
    let f = fixture();
    let displays = f.preview.displays().unwrap();
    assert_eq!(
        displays,
        [CaptureTarget {
            key: DISPLAY_KEY.into(),
            label: format!("{DISPLAY_KEY} name"),
        }]
    );
    let without = ProgramPreviewService::new(
        Arc::clone(&f.scenes),
        PreviewPorts {
            capture: None,
            capture_unavailable: "No capture here.".into(),
            images: Arc::clone(&f.images) as Arc<dyn StillImageLoader>,
            renderer: Arc::clone(&f.renderer) as Arc<dyn PreviewRenderer>,
        },
        PreviewConfig::DEFAULT,
    );
    let windows = f.preview.windows().unwrap();
    assert_eq!(
        windows,
        [CaptureTarget {
            key: "window:one".into(),
            label: "window:one name".into(),
        }]
    );
    assert_eq!(without.displays(), Err("No capture here.".to_owned()));
    assert_eq!(without.windows(), Err("No capture here.".to_owned()));
}

#[test]
fn a_requested_size_fits_the_largest_preview() {
    let max = Size::new(1920, 1080);
    assert_eq!(fit(Size::new(640, 360), max), Size::new(640, 360));
    assert_eq!(fit(Size::new(3840, 2160), max), Size::new(1920, 1080));
    assert_eq!(fit(Size::new(3840, 1080), max), Size::new(1920, 540));
    assert_eq!(fit(Size::new(0, 0), max), Size::new(2, 2));
    assert!((scale_of(Size::new(960, 540), max) - 0.5).abs() < 1e-12);
    assert_eq!(
        frame_interval(FrameRate { num: 0, den: 1 }),
        Duration::from_secs(1) / 30
    );
}
