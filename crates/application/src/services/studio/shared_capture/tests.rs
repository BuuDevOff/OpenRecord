//! The shared capture port over a port that counts its opens, starts and
//! stops; then the Preview and the Program views drawn by two real
//! program previews over it, which open each source once.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use openrecord_domain::canvas::Size;
use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::source::{CaptureTarget, SourceKind};
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};
use openrecord_media_core::{
    ColorSpace, MediaClock, PixelFormat, SystemMediaClock, Timestamp, VideoFrame,
};

use super::*;
use crate::ports::capture::{CaptureSourceId, VideoSourceKind};
use crate::ports::compositor::{CanvasFormat, CompositorError, Scene, SceneComposer};
use crate::ports::program::{PreviewRenderer, ProgramPreview, StillImageLoader};
use crate::services::program_canvas::{CanvasConfig, CanvasPorts, FollowedProgram, ProgramCanvas};
use crate::services::program_preview::{PreviewConfig, PreviewPorts, ProgramPreviewService};
use crate::services::scene::SceneService;
use crate::services::studio::StudioService;

const DISPLAY: &str = "display:one";
const WINDOW: &str = "window:one";
const WAIT: Duration = Duration::from_secs(30);

fn frame(width: u32) -> CapturedVideoFrame {
    CapturedVideoFrame {
        frame: VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width,
            height: 2,
            stride: width * 4,
            data: Arc::from(vec![0x40; (width * 2 * 4) as usize].into_boxed_slice()),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::from_nanos(0),
        },
        source: CaptureSourceId::new(DISPLAY),
        capture_pts: Timestamp::from_nanos(0),
        dropped_since_last: 0,
    }
}

fn width(frame: &CapturedVideoFrame) -> u32 {
    frame.frame.size().0
}

fn descriptor(id: &str) -> VideoCaptureSourceDescriptor {
    let kind = if id == WINDOW {
        VideoSourceKind::Window
    } else {
        VideoSourceKind::Display
    };
    VideoCaptureSourceDescriptor {
        id: CaptureSourceId::new(id),
        kind,
        display_name: String::new(),
        native_resolution: None,
        max_frame_rate: None,
        supports_hdr: false,
        has_audio: false,
    }
}

/// The senders of one session of [`Counting`].
struct Opened {
    frames: Sender<CapturedVideoFrame>,
    events: Sender<CaptureEvent>,
}

/// A display and a window. It counts opens, starts and stops; a session
/// sends one 4 x 2 frame as it starts, as a still display does, and its
/// frames end when it stops.
#[derive(Default)]
struct Counting {
    opens: AtomicUsize,
    starts: AtomicUsize,
    stops: AtomicUsize,
    /// The sources opened, in order.
    keys: Mutex<Vec<String>>,
    /// How long an open takes.
    open_time: Mutex<Duration>,
    opened: Mutex<Vec<Opened>>,
}

impl Counting {
    /// Opens, starts and stops so far.
    fn counts(&self) -> [usize; 3] {
        [
            self.opens.load(Ordering::SeqCst),
            self.starts.load(Ordering::SeqCst),
            self.stops.load(Ordering::SeqCst),
        ]
    }

    /// Send `frame` from the last session opened.
    fn push(&self, frame: CapturedVideoFrame) {
        let opened = self.opened.lock().unwrap();
        opened.last().unwrap().frames.send(frame).unwrap();
    }

    /// Tell the last session opened that its source went away.
    fn close_source(&self) {
        let opened = self.opened.lock().unwrap();
        opened
            .last()
            .unwrap()
            .events
            .send(CaptureEvent::SourceClosed)
            .unwrap();
    }
}

#[derive(Debug)]
struct CountingSession {
    descriptor: VideoCaptureSourceDescriptor,
    port: Weak<Counting>,
    frames: Option<Sender<CapturedVideoFrame>>,
}

impl VideoCaptureSession for CountingSession {
    fn start(&mut self) -> Result<(), CaptureError> {
        if let Some(port) = self.port.upgrade() {
            port.starts.fetch_add(1, Ordering::SeqCst);
        }
        if let Some(frames) = &self.frames {
            let _ = frames.try_send(frame(4));
        }
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        if self.frames.take().is_some() {
            if let Some(port) = self.port.upgrade() {
                port.stops.fetch_add(1, Ordering::SeqCst);
            }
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

/// [`Counting`] behind an `Arc`, so its sessions can count their stops.
#[derive(Clone, Default)]
struct Port(Arc<Counting>);

#[async_trait]
impl VideoCapturePort for Port {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Ok(vec![descriptor(DISPLAY), descriptor(WINDOW)])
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
        let time = *self.0.open_time.lock().unwrap();
        std::thread::sleep(time);
        self.0.opens.fetch_add(1, Ordering::SeqCst);
        let key = source.id.as_str().to_owned();
        self.0.keys.lock().unwrap().push(key);
        let (frames_tx, frames) = bounded(config.frame_queue_capacity);
        let (events_tx, events) = bounded(config.event_queue_capacity);
        self.0.opened.lock().unwrap().push(Opened {
            frames: frames_tx.clone(),
            events: events_tx,
        });
        Ok(VideoCaptureOpenResult {
            session: Box::new(CountingSession {
                descriptor: source.clone(),
                port: Arc::downgrade(&self.0),
                frames: Some(frames_tx),
            }),
            frames,
            events,
        })
    }
}

#[async_trait]
impl RegionCapturePort for Port {
    async fn display_layout(&self) -> Result<Vec<DisplayLayout>, ApplicationError> {
        Ok(Vec::new())
    }

    async fn open_region(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: VideoCaptureConfig,
        _region: CaptureRegion,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        self.open(source, config).await
    }
}

fn shared() -> (Port, SharedCapturePort) {
    let port = Port::default();
    let shared = SharedCapturePort::new(Arc::new(port.clone()));
    (port, shared)
}

fn config() -> VideoCaptureConfig {
    VideoCaptureConfig {
        frame_rate: FrameRate::FPS_30,
        capture_cursor: false,
        frame_queue_capacity: 2,
        event_queue_capacity: 8,
    }
}

fn open(
    shared: &SharedCapturePort,
    id: &str,
    config: VideoCaptureConfig,
) -> VideoCaptureOpenResult {
    futures::executor::block_on(shared.open(&descriptor(id), config)).unwrap()
}

fn next(receiver: &Receiver<CapturedVideoFrame>) -> CapturedVideoFrame {
    receiver.recv_timeout(WAIT).expect("a frame")
}

/// Wait up to 30 seconds for `done`.
fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn two_readers_of_one_source_share_one_session_until_the_last_stops() {
    let (port, shared) = shared();
    let mut first = open(&shared, DISPLAY, config());
    let mut second = open(&shared, DISPLAY, config());
    assert_eq!(port.0.counts(), [1, 0, 0]);

    first.session.start().unwrap();
    second.session.start().unwrap();
    assert_eq!(port.0.counts(), [1, 1, 0]);
    // The frame sent as the session started reaches both.
    assert_eq!(width(&next(&first.frames)), 4);
    assert_eq!(width(&next(&second.frames)), 4);
    port.0.push(frame(6));
    assert_eq!(width(&next(&first.frames)), 6);
    assert_eq!(width(&next(&second.frames)), 6);

    // The first reader leaves: its frames end, the session goes on.
    first.session.stop().unwrap();
    first.session.stop().unwrap();
    assert!(first.frames.recv_timeout(WAIT).is_err());
    assert_eq!(port.0.counts(), [1, 1, 0]);
    port.0.push(frame(8));
    assert_eq!(width(&next(&second.frames)), 8);
    assert_eq!(second.session.metrics().frames_delivered, 3);

    // The last one leaves: the session stops once.
    second.session.stop().unwrap();
    assert_eq!(port.0.counts(), [1, 1, 1]);
    assert!(second.frames.recv_timeout(WAIT).is_err());

    // A later open opens the source again.
    let mut third = open(&shared, DISPLAY, config());
    third.session.start().unwrap();
    assert_eq!(port.0.counts(), [2, 2, 1]);
    drop(third.session);
    assert_eq!(port.0.counts(), [2, 2, 2]);
}

#[test]
fn a_reader_that_starts_late_gets_the_newest_frame_at_once() {
    let (port, shared) = shared();
    let mut first = open(&shared, DISPLAY, config());
    first.session.start().unwrap();
    assert_eq!(width(&next(&first.frames)), 4);
    port.0.push(frame(10));
    assert_eq!(width(&next(&first.frames)), 10);

    // The display is still: no frame comes after this one.
    let mut late = open(&shared, DISPLAY, config());
    assert!(late.frames.try_recv().is_err(), "not before it starts");
    late.session.start().unwrap();
    assert_eq!(width(&next(&late.frames)), 10);
    assert_eq!(port.0.counts(), [1, 1, 0]);
}

#[test]
fn other_sources_cursors_and_rates_get_sessions_of_their_own() {
    let (port, shared) = shared();
    let _display = open(&shared, DISPLAY, config());
    let _window = open(&shared, WINDOW, config());
    let _cursor = open(
        &shared,
        DISPLAY,
        VideoCaptureConfig {
            capture_cursor: true,
            ..config()
        },
    );
    let _faster = open(
        &shared,
        DISPLAY,
        VideoCaptureConfig {
            frame_rate: FrameRate::FPS_60,
            ..config()
        },
    );
    assert_eq!(port.0.counts()[0], 4);
    let _again = open(&shared, DISPLAY, config());
    assert_eq!(port.0.counts()[0], 4);
}

#[test]
fn a_region_read_twice_is_captured_once_and_another_region_apart() {
    let port = Port::default();
    let shared = SharedRegionPort::new(Arc::new(port.clone()));
    let display = descriptor(DISPLAY);
    let open = |region| {
        let opening = shared.open_region(&display, config(), region);
        futures::executor::block_on(opening).unwrap()
    };
    let left = CaptureRegion::new(0, 0, 2, 2);
    let mut readers = [open(left), open(left)];
    for reader in &mut readers {
        reader.session.start().unwrap();
        assert_eq!(width(&next(&reader.frames)), 4);
    }
    assert_eq!(port.0.counts(), [1, 1, 0]);
    let _right = open(CaptureRegion::new(2, 0, 2, 2));
    assert_eq!(port.0.counts()[0], 2);
    let [first, second] = &mut readers;
    first.session.stop().unwrap();
    assert_eq!(port.0.counts()[2], 0, "still read");
    second.session.stop().unwrap();
    assert_eq!(port.0.counts()[2], 1);
}

#[test]
fn a_closed_source_reaches_every_reader_and_is_opened_again_next_time() {
    let (port, shared) = shared();
    let mut first = open(&shared, DISPLAY, config());
    let mut second = open(&shared, DISPLAY, config());
    first.session.start().unwrap();
    second.session.start().unwrap();
    port.0.close_source();
    for reader in [&first, &second] {
        assert_eq!(
            reader.events.recv_timeout(WAIT),
            Ok(CaptureEvent::SourceClosed)
        );
    }
    let mut again = open(&shared, DISPLAY, config());
    again.session.start().unwrap();
    assert_eq!(port.0.counts()[..2], [2, 2]);

    // The closed session still stops when its readers leave.
    drop(first.session);
    drop(second.session);
    assert_eq!(port.0.counts(), [2, 2, 1]);
}

#[test]
fn opens_made_together_open_the_source_once() {
    let (port, shared) = shared();
    *port.0.open_time.lock().unwrap() = Duration::from_millis(50);
    let shared = Arc::new(shared);
    let threads: Vec<_> = (0..2)
        .map(|_| {
            let shared = Arc::clone(&shared);
            std::thread::spawn(move || open(&shared, DISPLAY, config()))
        })
        .collect();
    let opened: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
    assert_eq!(opened.len(), 2);
    assert_eq!(port.0.counts(), [1, 0, 0]);
}

/// Draws nothing; answers a black frame.
struct Renderer;

impl PreviewRenderer for Renderer {
    fn render(
        &self,
        _scene: &Scene,
        _sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, CompositorError> {
        Ok(vec![0; (width * height * 4) as usize])
    }
}

/// Never asked: the scenes hold no image.
struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _path: &Path) -> Result<VideoFrame, String> {
        Err("No image here.".into())
    }
}

fn preview(
    scenes: &Arc<SceneService>,
    capture: &Arc<impl VideoCapturePort + 'static>,
) -> ProgramPreviewService {
    ProgramPreviewService::new(
        Arc::clone(scenes),
        PreviewPorts {
            capture: Some(Arc::clone(capture) as Arc<dyn VideoCapturePort>),
            capture_unavailable: String::new(),
            images: Arc::new(NoImages),
            renderer: Arc::new(Renderer),
        },
        PreviewConfig {
            frame_rate: FrameRate { num: 200, den: 1 },
            ..PreviewConfig::DEFAULT
        },
    )
}

fn capture_source(scenes: &SceneService, scene: SceneId, key: &str) {
    let target = Some(CaptureTarget {
        key: key.into(),
        label: String::new(),
    });
    let kind = if key == WINDOW {
        SourceKind::Window {
            target,
            cursor: false,
        }
    } else {
        SourceKind::Display {
            target,
            cursor: false,
        }
    };
    scenes.add_source(scene, kind, None).unwrap();
}

/// Whether `preview` drew a frame with a picture of every source of its
/// scene.
fn drew_sources(preview: &ProgramPreviewService, count: usize) -> bool {
    preview.drawn().is_some_and(|drawn| {
        drawn.sizes.len() == count && drawn.sizes.values().all(|size| *size == Size::new(4, 2))
    })
}

#[test]
fn the_preview_and_the_program_views_open_each_capture_once() {
    let scenes = Arc::new(SceneService::in_memory());
    let live = scenes.add_scene(Some("Live")).unwrap();
    capture_source(&scenes, live, DISPLAY);
    scenes.set_active(live).unwrap();
    let studio = Arc::new(StudioService::new(Arc::clone(&scenes)));
    studio.enter();
    let (port, shared) = shared();
    let shared = Arc::new(shared);
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let preview_view = preview(&scenes, &shared);
    let program_view =
        preview(&scenes, &shared).with_program(Arc::clone(&studio), StudioCanvas::Pc, clock);

    // The Preview and the Program show the same scene: one capture.
    preview_view.start(160, 90);
    program_view.start(160, 90);
    wait_for("both views", || {
        drew_sources(&preview_view, 1) && drew_sources(&program_view, 1)
    });
    assert_eq!(port.0.counts(), [1, 1, 0]);

    // The next scene, prepared in the Preview, adds a window and keeps
    // the display: the window opens once, the display is not opened again.
    let next = scenes.add_scene(Some("Next")).unwrap();
    capture_source(&scenes, next, DISPLAY);
    capture_source(&scenes, next, WINDOW);
    scenes.set_active(next).unwrap();
    studio.pick_scene(CanvasTarget::Both, next).unwrap();
    wait_for("the Preview", || drew_sources(&preview_view, 2));
    assert_eq!(port.0.counts(), [2, 2, 0]);

    // Sent to the Program: both views show it, and nothing opens.
    studio.transition(CanvasTarget::Both).unwrap();
    wait_for("the Program", || drew_sources(&program_view, 2));
    assert_eq!(port.0.counts(), [2, 2, 0]);

    // Leaving the Preview view keeps both sessions for the Program;
    // leaving the Program too stops each once.
    preview_view.stop();
    assert_eq!(port.0.counts(), [2, 2, 0]);
    program_view.stop();
    assert_eq!(port.0.counts(), [2, 2, 2]);
}

/// Composes blank frames.
#[derive(Debug)]
struct Blank(CanvasFormat);

impl SceneComposer for Blank {
    fn canvas(&self) -> CanvasFormat {
        self.0
    }

    fn compose(
        &mut self,
        _scene: &Scene,
        _sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        let CanvasFormat { width, height, .. } = self.0;
        Ok(VideoFrame::Cpu {
            format: self.0.pixel_format,
            width,
            height,
            stride: width,
            data: Arc::from(vec![0; (width * height * 3 / 2) as usize].into_boxed_slice()),
            color_space: self.0.color_space,
            pts,
        })
    }
}

/// The items `canvas` shows of `scene`, in draw order.
fn items_on(scenes: &SceneService, scene: SceneId, canvas: StudioCanvas) -> Vec<SceneItemId> {
    let collection = scenes.snapshot();
    let items = collection.scene(scene).unwrap().items_on(canvas);
    items.iter().map(|item| item.id).collect()
}

/// Each canvas opens what its own items show (ADR-0419), and a source both
/// show is captured once.
#[test]
fn a_source_is_captured_for_the_canvases_that_show_it() {
    let (pc, mobile) = (StudioCanvas::Pc, StudioCanvas::Mobile);
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Live")).unwrap();
    scenes.set_active(scene).unwrap();
    capture_source(&scenes, scene, DISPLAY);
    capture_source(&scenes, scene, WINDOW);
    // The Mobile canvas gets items of its own: the display alone.
    let window = items_on(&scenes, scene, mobile)[1];
    scenes.remove_items_on(scene, mobile, &[window]).unwrap();
    assert_eq!(items_on(&scenes, scene, pc).len(), 2);
    assert_eq!(items_on(&scenes, scene, mobile).len(), 1);
    let studio = Arc::new(StudioService::new(Arc::clone(&scenes)));
    let (port, shared) = shared();
    let shared = Arc::new(shared);

    // The window is only on the PC canvas: the Mobile one never opens it.
    let tall = preview(&scenes, &shared)
        .with_canvas(mobile.stage())
        .with_prepared(Arc::clone(&studio), mobile);
    tall.start(90, 160);
    wait_for("the Mobile canvas", || drew_sources(&tall, 1));
    assert_eq!(port.0.counts(), [1, 1, 0]);
    let wide = preview(&scenes, &shared);
    wide.start(160, 90);
    wait_for("the PC canvas", || drew_sources(&wide, 2));
    assert_eq!(port.0.counts(), [2, 2, 0], "the display once for both");

    // Hidden on the PC canvas, the display stays open for the Mobile one.
    let display = items_on(&scenes, scene, pc)[0];
    scenes
        .set_item_visible_on(scene, pc, display, false)
        .unwrap();
    wait_for("the display hidden on PC", || drew_sources(&wide, 1));
    assert_eq!(port.0.counts(), [2, 2, 0]);
    // Hidden there too, nothing shows it.
    let display = items_on(&scenes, scene, mobile)[0];
    scenes
        .set_item_visible_on(scene, mobile, display, false)
        .unwrap();
    wait_for("the display closed", || port.0.counts() == [2, 2, 1]);
    wide.stop();
    tall.stop();
    assert_eq!(port.0.counts(), [2, 2, 2]);
}

/// A view opens one capture for all the instances of a source by itself, with
/// no port that shares sessions under it.
#[test]
fn a_view_opens_a_source_once_whatever_its_instances() {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Live")).unwrap();
    scenes.set_active(scene).unwrap();
    capture_source(&scenes, scene, DISPLAY);
    let source = scenes.snapshot().sources()[0].id;
    scenes.place_source(scene, source).unwrap();
    let port = Port::default();
    let view = preview(&scenes, &Arc::new(port.clone()));
    view.start(160, 90);
    wait_for("two instances", || drew_sources(&view, 1));
    // One more while it runs, then one less.
    let third = scenes.place_source(scene, source).unwrap();
    // Drawn from a scene that has `count` instances.
    let drawn = |count| {
        view.drawn()
            .is_some_and(|drawn| drawn.collection.source_instances().get(&source) == Some(&count))
    };
    wait_for("three instances", || drawn(3));
    scenes.remove_items(scene, &[third]).unwrap();
    wait_for("two again", || drawn(2));
    assert_eq!(port.0.counts(), [1, 1, 0]);
    view.stop();
    assert_eq!(port.0.counts(), [1, 1, 1]);
}

/// Two instances of a source in a view, and more on the other canvas, read
/// one capture, which closes with the last of them (ADR-0458).
#[test]
fn the_instances_of_a_source_read_one_capture_on_both_canvases() {
    let (pc, mobile) = (StudioCanvas::Pc, StudioCanvas::Mobile);
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Live")).unwrap();
    scenes.set_active(scene).unwrap();
    capture_source(&scenes, scene, DISPLAY);
    let source = scenes.snapshot().sources()[0].id;
    scenes.place_source(scene, source).unwrap();
    let (port, shared) = shared();
    let shared = Arc::new(shared);
    let wide = preview(&scenes, &shared);
    wide.start(160, 90);
    wait_for("both instances", || drew_sources(&wide, 1));
    assert_eq!(port.0.counts(), [1, 1, 0], "one for two instances");

    // Two more on the Mobile canvas, which has a list of its own then.
    scenes
        .place_source_to(scene, CanvasTarget::Both, source)
        .unwrap();
    assert_eq!(items_on(&scenes, scene, pc).len(), 3);
    assert_eq!(items_on(&scenes, scene, mobile).len(), 3);
    let studio = Arc::new(StudioService::new(Arc::clone(&scenes)));
    let tall = preview(&scenes, &shared)
        .with_canvas(mobile.stage())
        .with_prepared(studio, mobile);
    tall.start(90, 160);
    wait_for("the Mobile canvas", || drew_sources(&tall, 1));
    assert_eq!(port.0.counts(), [1, 1, 0], "one for both canvases");

    // All but one gone, it goes on; without the last, it stops.
    let gone = items_on(&scenes, scene, mobile);
    scenes.remove_items_on(scene, mobile, &gone).unwrap();
    let items = items_on(&scenes, scene, pc);
    scenes.remove_items_on(scene, pc, &items[1..]).unwrap();
    wait_for("the Mobile canvas empty", || drew_sources(&tall, 0));
    assert!(drew_sources(&wide, 1));
    assert_eq!(port.0.counts(), [1, 1, 0]);
    scenes.remove_items_on(scene, pc, &items[..1]).unwrap();
    assert!(scenes.snapshot().source(source).is_none());
    wait_for("the display closed", || port.0.counts() == [1, 1, 1]);
    wide.stop();
    tall.stop();
}

/// A recording or a stream of the Mobile canvas opens only what that canvas
/// shows, through the port the program shares.
#[test]
fn a_mobile_pipeline_opens_only_what_the_mobile_canvas_shows() {
    let mobile = StudioCanvas::Mobile;
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Live")).unwrap();
    scenes.set_active(scene).unwrap();
    capture_source(&scenes, scene, DISPLAY);
    let display = items_on(&scenes, scene, mobile);
    scenes.remove_items_on(scene, mobile, &display).unwrap();
    let target = CaptureTarget {
        key: WINDOW.into(),
        label: String::new(),
    };
    let window = SourceKind::Window {
        target: Some(target),
        cursor: false,
    };
    scenes
        .add_source_to(scene, mobile.into(), window, None)
        .unwrap();
    let studio = Arc::new(StudioService::new(Arc::clone(&scenes)));
    let (port, shared) = shared();
    let shared: Arc<dyn VideoCapturePort> = Arc::new(shared);
    let canvas = |canvas: StudioCanvas| {
        let size = canvas.stage();
        ProgramCanvas::new(
            Arc::clone(&scenes),
            CanvasPorts {
                capture: Some(Arc::clone(&shared)),
                capture_unavailable: String::new(),
                images: Arc::new(NoImages),
                composer: Arc::new(|canvas| Ok(Box::new(Blank(canvas)) as Box<dyn SceneComposer>)),
            },
            CanvasConfig {
                canvas: CanvasFormat {
                    width: size.width / 10,
                    height: size.height / 10,
                    pixel_format: PixelFormat::I420,
                    color_space: ColorSpace::BT709_SDR,
                },
                background: [0, 0, 0],
            },
            Arc::new(SystemMediaClock::new()),
        )
        .laid_out_as_on_the_stage()
        .with_program(FollowedProgram::new(Arc::clone(&studio), canvas))
    };
    let start = |canvas: &ProgramCanvas| {
        let descriptor = canvas.descriptor();
        let opening = canvas.open(&descriptor, config());
        let mut opened = futures::executor::block_on(opening).unwrap();
        opened.session.start().unwrap();
        opened.frames.recv_timeout(WAIT).expect("a frame");
        opened
    };
    let opened = || {
        let opened = port.0.keys.lock().unwrap();
        opened.clone()
    };
    let tall = canvas(mobile);
    let mut recording = start(&tall);
    wait_for("the window", || tall.shown().layers == 1);
    assert_eq!(opened(), [WINDOW]);
    // The program beside it opens the display, and not the window again.
    let wide = canvas(StudioCanvas::Pc);
    let mut program = start(&wide);
    wait_for("the display", || wide.shown().layers == 1);
    assert_eq!(opened(), [WINDOW, DISPLAY]);
    recording.session.stop().unwrap();
    program.session.stop().unwrap();
    wait_for("both closed", || port.0.counts()[2] == 2);
}
