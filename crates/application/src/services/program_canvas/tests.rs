use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use async_trait::async_trait;
use crossbeam_channel::bounded;
use futures::executor::block_on;
use openrecord_domain::ids::SceneId;
use openrecord_domain::source::{CaptureTarget, SourceKind, SourceKindTag};
use openrecord_media_core::{ColorSpace, FrameStorage, PixelFormat, SystemMediaClock, Timestamp};

use super::*;
use crate::ports::compositor::CanvasFormat;

/// A small canvas in the fake pipeline's format.
const CANVAS: CanvasFormat = crate::services::program_output::fakes::CANVAS;

/// What the fake composer was asked: layers and sources of each compose.
type Composed = Arc<Mutex<Vec<(usize, usize, Timestamp)>>>;

/// Records what it composes and returns a grey frame of the canvas.
#[derive(Debug)]
struct FakeComposer {
    composed: Composed,
}

impl SceneComposer for FakeComposer {
    fn canvas(&self) -> CanvasFormat {
        CANVAS
    }

    fn compose(
        &mut self,
        scene: &Scene,
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        self.composed
            .lock()
            .unwrap()
            .push((scene.layers.len(), sources.len(), pts));
        let size = (CANVAS.width * CANVAS.height * 3 / 2) as usize;
        Ok(VideoFrame::Cpu {
            format: CANVAS.pixel_format,
            width: CANVAS.width,
            height: CANVAS.height,
            stride: CANVAS.width,
            data: Arc::from(vec![128_u8; size].into_boxed_slice()),
            color_space: CANVAS.color_space,
            pts,
        })
    }
}

/// Refuses every image.
struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _path: &Path) -> Result<VideoFrame, String> {
        Err("No images here.".into())
    }
}

struct Fixture {
    scenes: Arc<SceneService>,
    scene: SceneId,
    composed: Composed,
    canvas: Arc<ProgramCanvas>,
}

/// A canvas over an empty active scene, without capture.
fn fixture() -> Fixture {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    let composed = Composed::default();
    let made = Arc::clone(&composed);
    let canvas = Arc::new(ProgramCanvas::new(
        Arc::clone(&scenes),
        CanvasPorts {
            capture: None,
            capture_unavailable: "No capture here.".into(),
            images: Arc::new(NoImages),
            composer: Arc::new(move |canvas| {
                assert_eq!(canvas, CANVAS);
                Ok(Box::new(FakeComposer {
                    composed: Arc::clone(&made),
                }) as Box<dyn SceneComposer>)
            }),
        },
        CanvasConfig {
            canvas: CANVAS,
            background: [0, 0, 0],
        },
        Arc::new(SystemMediaClock::new()),
    ));
    Fixture {
        scenes,
        scene,
        composed,
        canvas,
    }
}

fn config(frame_rate: FrameRate, queue: usize) -> VideoCaptureConfig {
    VideoCaptureConfig {
        frame_rate,
        frame_queue_capacity: queue,
        ..VideoCaptureConfig::default()
    }
}

fn open(f: &Fixture, frame_rate: FrameRate, queue: usize) -> VideoCaptureOpenResult {
    block_on(
        f.canvas
            .open(&f.canvas.descriptor(), config(frame_rate, queue)),
    )
    .expect("it opens")
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn an_empty_scene_still_gives_a_frame_every_slot() {
    let f = fixture();
    let mut opened = open(&f, FrameRate { num: 100, den: 1 }, 256);
    let started = Instant::now();
    opened.session.start().unwrap();
    let mut frames: Vec<CapturedVideoFrame> = Vec::new();
    wait_for("ten frames", || {
        frames.extend(opened.frames.try_iter());
        frames.len() >= 10
    });
    opened.session.stop().unwrap();
    let elapsed = started.elapsed();
    frames.extend(opened.frames.try_iter());
    // 100 a second: a loaded machine skips slots rather than catching up,
    // so never more than one frame per 10 ms slot, plus the first.
    let most = usize::try_from(elapsed.as_millis() / 10).unwrap() + 2;
    assert!(
        frames.len() <= most,
        "{} frames in {elapsed:?}",
        frames.len()
    );
    for pair in frames.windows(2) {
        assert!(pair[0].capture_pts.as_nanos().unwrap() < pair[1].capture_pts.as_nanos().unwrap());
    }
    for frame in &frames {
        assert_eq!(frame.frame.size(), (CANVAS.width, CANVAS.height));
        assert_eq!(frame.frame.pts(), frame.capture_pts);
        assert_eq!(frame.source.as_str(), CANVAS_SOURCE_ID);
    }
    let metrics = opened.session.metrics();
    assert_eq!(metrics.frames_delivered, frames.len() as u64);
    assert_eq!(metrics.frames_dropped, 0);
    assert!(f
        .composed
        .lock()
        .unwrap()
        .iter()
        .all(|&(layers, sources, _)| layers == 0 && sources == 0));
    assert_eq!(f.canvas.shown(), CanvasShown::default());
}

#[test]
fn the_active_scene_is_composed_with_its_sources() {
    let f = fixture();
    f.scenes
        .add_source(f.scene, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    let mut opened = open(&f, FrameRate { num: 200, den: 1 }, 512);
    opened.session.start().unwrap();
    wait_for("the colour composed", || {
        f.composed
            .lock()
            .unwrap()
            .iter()
            .any(|&(layers, sources, _)| layers == 1 && sources == 1)
    });
    assert_eq!(f.canvas.shown().layers, 1);
    // A source added while it runs is composed too.
    f.scenes
        .add_source(f.scene, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    wait_for("both colours composed", || {
        f.composed
            .lock()
            .unwrap()
            .iter()
            .any(|&(layers, sources, _)| layers == 2 && sources == 2)
    });
    opened.session.stop().unwrap();
}

#[test]
fn a_source_that_cannot_be_drawn_is_said_and_the_canvas_keeps_its_pace() {
    let f = fixture();
    let window = SourceKind::Window {
        target: Some(CaptureTarget {
            key: "window:one".into(),
            label: "A window".into(),
        }),
        cursor: true,
    };
    let (source, _) = f.scenes.add_source(f.scene, window, None).unwrap();
    let mut opened = open(&f, FrameRate { num: 200, den: 1 }, 512);
    opened.session.start().unwrap();
    wait_for("the reason", || !f.canvas.shown().not_drawn.is_empty());
    let shown = f.canvas.shown();
    assert_eq!(shown.layers, 0);
    assert_eq!(shown.not_drawn.len(), 1);
    assert_eq!(shown.not_drawn[0].source, source);
    assert_eq!(shown.not_drawn[0].reason, "No capture here.");
    wait_for("frames meanwhile", || opened.frames.len() >= 5);
    opened.session.stop().unwrap();
}

/// Draws every text as a 3 × 2 white frame.
struct BlockText;

impl TextRasterizer for BlockText {
    fn rasterize(&self, _layout: &crate::ports::text::TextLayout) -> Result<VideoFrame, String> {
        Ok(VideoFrame::Cpu {
            format: PixelFormat::Rgba8,
            width: 3,
            height: 2,
            stride: 12,
            data: Arc::from(vec![0xFF_u8; 24].into_boxed_slice()),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::from_nanos(0),
        })
    }
}

#[test]
fn a_text_source_is_composed_once_the_canvas_has_a_rasterizer() {
    let f = fixture();
    let (source, _) = f
        .scenes
        .add_source(f.scene, SourceKindTag::Text.default_kind(), None)
        .unwrap();
    // Without a rasterizer the text is said not to be drawn.
    let mut opened = open(&f, FrameRate { num: 200, den: 1 }, 512);
    opened.session.start().unwrap();
    wait_for("the reason", || !f.canvas.shown().not_drawn.is_empty());
    let shown = f.canvas.shown();
    assert_eq!(shown.not_drawn[0].source, source);
    assert_eq!(shown.not_drawn[0].reason, "Text is not drawn yet.");
    opened.session.stop().unwrap();

    let canvas = (*f.canvas).clone().with_text(Arc::new(BlockText));
    let mut opened = block_on(canvas.open(
        &canvas.descriptor(),
        config(FrameRate { num: 200, den: 1 }, 512),
    ))
    .expect("it opens");
    opened.session.start().unwrap();
    wait_for("the text composed", || {
        f.composed
            .lock()
            .unwrap()
            .iter()
            .any(|&(layers, sources, _)| layers == 1 && sources == 1)
    });
    wait_for("the text shown", || canvas.shown().layers == 1);
    assert_eq!(canvas.shown().not_drawn, Vec::new());
    opened.session.stop().unwrap();
}

/// [`BlockText`], counting the texts it draws.
#[derive(Default)]
struct CountedText(std::sync::atomic::AtomicUsize);

impl TextRasterizer for CountedText {
    fn rasterize(&self, layout: &crate::ports::text::TextLayout) -> Result<VideoFrame, String> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        BlockText.rasterize(layout)
    }
}

#[test]
fn a_source_smaller_than_its_crop_stays_open() {
    use openrecord_domain::scene::{Crop, Transform};

    let f = fixture();
    let (_, item) = f
        .scenes
        .add_source(f.scene, SourceKindTag::Text.default_kind(), None)
        .unwrap();
    // The text is 3 pixels wide: the crop leaves nothing of it.
    let cropped = Transform {
        crop: Crop {
            left: 10,
            ..Crop::NONE
        },
        ..Transform::IDENTITY
    };
    f.scenes
        .set_item_transform(f.scene, item, cropped, None)
        .unwrap();
    let text = Arc::new(CountedText::default());
    let canvas = (*f.canvas).clone().with_text(Arc::clone(&text) as _);
    let mut opened = block_on(canvas.open(
        &canvas.descriptor(),
        config(FrameRate { num: 200, den: 1 }, 512),
    ))
    .expect("it opens");
    opened.session.start().unwrap();
    // The canvas composes while the text is ready and not drawn.
    wait_for("frames without the text", || opened.frames.len() >= 60);
    opened.session.stop().unwrap();
    assert_eq!(canvas.shown().layers, 0);
    assert_eq!(text.0.load(std::sync::atomic::Ordering::SeqCst), 1);
}

/// What the pacer does in ten seconds, on a clock the test moves, of rounds
/// that take `round` and whose waits end on the next tick of a timer of
/// `timer`: new pictures shown, pictures dropped, repeats.
fn placed_with_a_coarse_timer(fps: u32, round: Duration, timer: Duration) -> (u64, u64, u64) {
    use crate::services::canvas_loop::{CanvasPacer, PacingConfig, PacingMode};

    let rate = FrameRate { num: fps, den: 1 };
    let interval = frame_interval(rate);
    let mut pacer = CanvasPacer::new(PacingConfig {
        rate,
        repeat_after: Some(Duration::from_millis(50)),
        mode: PacingMode::OnArrival,
    });
    let mut out = Vec::new();
    let start = Instant::now();
    let (mut slot, mut now) = (start, start);
    while now < start + Duration::from_secs(10) {
        let at = i64::try_from((now - start).as_nanos()).unwrap();
        slot = slot_begun(slot, now, interval);
        let pts = stamp(Timestamp::from_nanos(at), now - slot);
        let mut frame = display_frame(0);
        frame.frame = frame.frame.with_pts(pts);
        pacer.on_frame(frame, &mut out);
        now += round;
        slot = next_slot(slot, now, interval);
        if now < slot {
            let ticks = (slot - start).as_nanos().div_ceil(timer.as_nanos());
            now = start + timer * u32::try_from(ticks).unwrap();
        }
    }
    let stats = pacer.stats();
    (
        stats.frames_presented,
        stats.frames_superseded + stats.frames_late,
        stats.repeats,
    )
}

/// Windows ends a wait on its timer, every 15.6 ms unless a program asks
/// for better: the rounds begin late and by turns close together, and each
/// still gives the picture of its own slot.
#[test]
fn rounds_that_begin_late_keep_a_picture_for_every_slot() {
    let timer = Duration::from_micros(15_625);
    for (fps, round) in [(30, 250), (60, 250), (60, 12_000), (120, 250)] {
        let (new, dropped, repeats) =
            placed_with_a_coarse_timer(fps, Duration::from_micros(round), timer);
        println!("{fps} fps, {round} us: {new} new, {dropped} dropped, {repeats} repeats");
        assert!(new >= u64::from(fps) * 10 - 4, "{fps} fps: {new} new");
        assert_eq!((dropped, repeats), (0, 0), "{fps} fps, {round} us");
    }
}

/// How the pacer places what the canvas composes for `watched` at `fps`: the
/// pictures a second, and those of them the pacer replaced or repeated.
fn placed_at(fps: u32, watched: Duration) -> (u64, u64, u64) {
    use crate::services::canvas_loop::{CanvasPacer, PacingConfig, PacingMode};

    let f = fixture();
    let rate = FrameRate { num: fps, den: 1 };
    let mut opened = open(&f, rate, 4096);
    let mut pacer = CanvasPacer::new(PacingConfig {
        rate,
        repeat_after: Some(Duration::from_millis(50)),
        mode: PacingMode::OnArrival,
    });
    opened.session.start().unwrap();
    std::thread::sleep(watched);
    opened.session.stop().unwrap();
    let mut out = Vec::new();
    for frame in opened.frames.try_iter() {
        pacer.on_frame(frame, &mut out);
    }
    let stats = pacer.stats();
    (
        stats.frames_in * 1_000 / u64::try_from(watched.as_millis()).unwrap(),
        stats.frames_superseded + stats.frames_late,
        stats.repeats,
    )
}

/// Measured, not checked: a loaded machine misses slots.
#[test]
#[ignore = "prints how steady the canvas is on this computer"]
fn how_steady_the_canvas_is() {
    // How late the system ends a wait on a channel here, and a sleep.
    let (_open, never) = crossbeam_channel::bounded::<()>(1);
    let on_a_channel = |left| assert!(never.recv_timeout(left).is_err());
    for (name, wait) in [
        ("channel", &on_a_channel as &dyn Fn(Duration)),
        ("sleep", &std::thread::sleep),
    ] {
        let wanted = Duration::from_millis(5);
        let mut late: Vec<Duration> = (0..200)
            .map(|_| {
                let began = Instant::now();
                wait(wanted);
                began.elapsed().saturating_sub(wanted)
            })
            .collect();
        late.sort_unstable();
        println!(
            "5 ms on a {name}: {:?} late, {:?} at p95",
            late[100], late[190]
        );
    }
    for fps in [30, 60, 120, 180, 240] {
        let (a_second, replaced, repeated) = placed_at(fps, Duration::from_secs(4));
        println!("{fps} fps: {a_second} a second, {replaced} replaced, {repeated} repeated in 4 s");
    }
}

/// The new pictures the pacer presents in the first second of a 60 fps
/// canvas showing a 30 fps camera, on a clock the test moves: a frame
/// takes `filtered` when the camera has a new picture, 2 ms otherwise.
fn pictures_a_second_with_a_camera_filtered_in(filtered: Duration) -> u64 {
    use crate::services::canvas_loop::{CanvasPacer, PacingConfig, PacingMode};

    let interval = frame_interval(FrameRate::FPS_60);
    let camera = frame_interval(FrameRate::FPS_30);
    let mut pacer = CanvasPacer::new(PacingConfig {
        rate: FrameRate::FPS_60,
        repeat_after: Some(interval),
        mode: PacingMode::OnArrival,
    });
    let mut presented = Vec::new();
    let start = Instant::now();
    let (mut slot, mut now, mut seen) = (start, start, None);
    while now < start + Duration::from_secs(1) {
        let at = now - start;
        let mut frame = display_frame(0);
        frame.frame = frame
            .frame
            .with_pts(Timestamp::from_nanos(i64::try_from(at.as_nanos()).unwrap()));
        pacer.on_frame(frame, &mut presented);
        let picture = at.as_nanos() / camera.as_nanos();
        now += if seen.replace(picture) == Some(picture) {
            Duration::from_millis(2)
        } else {
            filtered
        };
        slot = next_slot(slot, now, interval);
        now = now.max(slot);
    }
    pacer.stats().frames_presented
}

#[test]
fn a_camera_filtered_in_a_little_over_a_slot_costs_no_slot() {
    // A chroma key of a 1080p picture (docs/benchmarks/filters.md).
    let pictures = pictures_a_second_with_a_camera_filtered_in(Duration::from_micros(17_460));
    assert!((59..=61).contains(&pictures), "{pictures} in a second");
}

#[test]
fn slots_missed_whole_are_skipped_and_the_grid_is_kept() {
    let slot = Instant::now();
    let ms = Duration::from_millis;
    let after = |took| next_slot(slot, slot + ms(took), ms(10)) - slot;
    // On time, then late by less than a slot: the next slot.
    assert_eq!(after(4), ms(10));
    assert_eq!(after(10), ms(10));
    assert_eq!(after(19), ms(10));
    // Late by more: the last slot begun, none of those before it.
    assert_eq!(after(20), ms(20));
    assert_eq!(after(57), ms(50));
}

#[test]
fn a_round_that_begins_late_is_stamped_with_its_slot() {
    let slot = Instant::now();
    let ms = Duration::from_millis;
    let begun = |late, interval| slot_begun(slot, slot + ms(late), ms(interval)) - slot;
    assert_eq!(begun(0, 10), ms(0));
    assert_eq!(begun(49, 10), ms(0));
    // Repeated by then, as after the computer slept: the last slot begun.
    assert_eq!(begun(57, 10), ms(50));
    assert_eq!(begun(57, 100), ms(0));
    let now = Timestamp::from_nanos(20_000_000);
    assert_eq!(stamp(now, ms(15)).as_nanos().unwrap(), 5_000_000);
}

#[test]
fn a_full_queue_drops_frames_and_says_so_on_the_next() {
    let f = fixture();
    let mut opened = open(&f, FrameRate { num: 200, den: 1 }, 1);
    opened.session.start().unwrap();
    wait_for("drops", || opened.session.metrics().frames_dropped >= 3);
    let _first = opened.frames.recv().unwrap();
    let next = opened
        .frames
        .recv_timeout(Duration::from_secs(30))
        .expect("a frame after room was made");
    assert!(next.dropped_since_last >= 1, "{}", next.dropped_since_last);
    opened.session.stop().unwrap();
}

#[test]
fn the_session_starts_once_and_stop_closes_it() {
    let f = fixture();
    let mut opened = open(&f, FrameRate { num: 100, den: 1 }, 8);
    opened.session.start().unwrap();
    assert!(opened.session.start().is_err());
    opened.session.stop().unwrap();
    let composed = f.composed.lock().unwrap().len();
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(
        f.composed.lock().unwrap().len(),
        composed,
        "nothing after stop"
    );
    opened.session.stop().unwrap();
}

#[test]
fn only_the_canvas_opens_and_a_composer_that_cannot_be_made_says_why() {
    let f = fixture();
    let mut other = f.canvas.descriptor();
    other.id = CaptureSourceId::new("display:one");
    assert!(matches!(
        block_on(f.canvas.open(&other, config(FrameRate::FPS_30, 2))),
        Err(CaptureError::UnsupportedConfig(_))
    ));
    let canvas = ProgramCanvas::new(
        Arc::clone(&f.scenes),
        CanvasPorts {
            capture: None,
            capture_unavailable: String::new(),
            images: Arc::new(NoImages),
            composer: Arc::new(|_| Err("No GPU.".into())),
        },
        CanvasConfig {
            canvas: CANVAS,
            background: [0, 0, 0],
        },
        Arc::new(SystemMediaClock::new()),
    );
    match block_on(canvas.open(&canvas.descriptor(), config(FrameRate::FPS_30, 2))) {
        Err(CaptureError::InitializationFailed(reason)) => assert_eq!(reason, "No GPU."),
        other => panic!("{other:?}"),
    }
    let sources = block_on(f.canvas.enumerate()).unwrap();
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].id.as_str(), CANVAS_SOURCE_ID);
    assert_eq!(sources[0].kind, VideoSourceKind::Canvas);
}

#[test]
fn the_pass_through_hands_on_frames_of_the_canvas_only() {
    let f = fixture();
    let mut frames = f.canvas.pass_through(FrameStorage::Cpu);
    assert_eq!(frames.canvas(), CANVAS);
    assert_eq!(frames.output_storage(), FrameStorage::Cpu);
    let mut composer = FakeComposer {
        composed: Composed::default(),
    };
    let frame = composer
        .compose(&Scene::default(), &[], Timestamp::from_nanos(5))
        .unwrap();
    assert_eq!(frames.convert(&frame).unwrap().pts(), frame.pts());
    let wrong = VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: CANVAS.width,
        height: CANVAS.height,
        stride: CANVAS.width * 4,
        data: Arc::from(vec![0_u8; (CANVAS.width * CANVAS.height * 4) as usize]),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(5),
    };
    assert!(frames.convert(&wrong).is_err());
}

/// One display whose capture delivers its first frame `delay` after it
/// opens, or never.
struct LateDisplay {
    delay: Option<Duration>,
    /// Keeps the frame senders alive, so the captures do not end.
    senders: Mutex<Vec<crossbeam_channel::Sender<CapturedVideoFrame>>>,
}

#[derive(Debug)]
struct IdleSession(VideoCaptureSourceDescriptor);

impl VideoCaptureSession for IdleSession {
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

fn display_descriptor() -> VideoCaptureSourceDescriptor {
    VideoCaptureSourceDescriptor {
        id: CaptureSourceId::new("display:one"),
        kind: VideoSourceKind::Display,
        display_name: "One".into(),
        native_resolution: Some((64, 36)),
        max_frame_rate: None,
        supports_hdr: false,
        has_audio: false,
    }
}

#[async_trait]
impl VideoCapturePort for LateDisplay {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Ok(vec![display_descriptor()])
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
        let (frames_tx, frames) = bounded(config.frame_queue_capacity);
        let (_events_tx, events) = bounded(1);
        if let Some(delay) = self.delay {
            let sender = frames_tx.clone();
            std::thread::spawn(move || {
                std::thread::sleep(delay);
                let frame = VideoFrame::Cpu {
                    format: PixelFormat::Bgra8,
                    width: 64,
                    height: 36,
                    stride: 64 * 4,
                    data: Arc::from(vec![0x40_u8; 64 * 36 * 4]),
                    color_space: ColorSpace::SRGB,
                    pts: Timestamp::from_nanos(1),
                };
                let _ = sender.send(CapturedVideoFrame {
                    frame,
                    source: CaptureSourceId::new("display:one"),
                    capture_pts: Timestamp::from_nanos(1),
                    dropped_since_last: 0,
                });
            });
        }
        self.senders.lock().unwrap().push(frames_tx);
        Ok(VideoCaptureOpenResult {
            session: Box::new(IdleSession(source.clone())),
            frames,
            events,
        })
    }
}

/// A canvas over an active scene showing the display of `capture`.
fn display_fixture(capture: LateDisplay) -> Fixture {
    let f = fixture();
    let canvas = ProgramCanvas {
        ports: CanvasPorts {
            capture: Some(Arc::new(capture)),
            ..f.canvas.ports.clone()
        },
        ..ProgramCanvas::clone(&f.canvas)
    };
    f.scenes
        .add_source(
            f.scene,
            SourceKind::Display {
                target: Some(CaptureTarget {
                    key: "display:one".into(),
                    label: "One".into(),
                }),
                cursor: true,
            },
            None,
        )
        .unwrap();
    Fixture {
        canvas: Arc::new(canvas),
        ..f
    }
}

#[test]
fn the_first_frame_waits_for_a_source_still_opening() {
    let f = display_fixture(LateDisplay {
        delay: Some(Duration::from_millis(300)),
        senders: Mutex::default(),
    });
    let mut opened = open(&f, FrameRate { num: 100, den: 1 }, 64);
    let started = Instant::now();
    opened.session.start().unwrap();
    let first = opened
        .frames
        .recv_timeout(Duration::from_secs(30))
        .expect("a first frame");
    let waited = started.elapsed();
    opened.session.stop().unwrap();
    // The first frame composed is the first delivered, and it shows the
    // display.
    let composed = f.composed.lock().unwrap().clone();
    assert_eq!(composed[0].0, 1, "{composed:?}");
    assert_eq!(composed[0].2, first.capture_pts);
    assert!(waited >= Duration::from_millis(250), "{waited:?}");
    assert_eq!(f.canvas.shown().waiting, 0);
}

/// An audio file is heard, never drawn: a scene with one starts at once
/// and nothing is said to be missing from the picture.
#[test]
fn an_audio_file_neither_holds_the_first_frame_nor_is_said_not_drawn() {
    let f = fixture();
    for kind in [SourceKindTag::Color, SourceKindTag::AudioFile] {
        f.scenes
            .add_source(f.scene, kind.default_kind(), None)
            .unwrap();
    }
    let mut opened = open(&f, FrameRate { num: 100, den: 1 }, 64);
    opened.session.start().unwrap();
    opened
        .frames
        .recv_timeout(Duration::from_secs(30))
        .expect("a first frame");
    let shown = f.canvas.shown();
    opened.session.stop().unwrap();
    // A canvas that waited for the file would say so once it gave up.
    assert_eq!((shown.layers, shown.waiting), (1, 0), "{shown:?}");
    assert!(shown.not_drawn.is_empty(), "{shown:?}");
}

/// The media clock, keeping every time it gave: the canvas reads it a few
/// times in each round, so they tell when its rounds ran.
#[derive(Debug)]
struct KeepingClock {
    clock: SystemMediaClock,
    given: Mutex<Vec<Timestamp>>,
}

impl MediaClock for KeepingClock {
    fn now(&self) -> Timestamp {
        let now = self.clock.now();
        self.given.lock().unwrap().push(now);
        now
    }
}

#[test]
fn a_source_that_never_delivers_holds_the_first_frame_no_longer_than_the_bound() {
    let f = display_fixture(LateDisplay {
        delay: None,
        senders: Mutex::default(),
    });
    let clock = Arc::new(KeepingClock {
        clock: SystemMediaClock::new(),
        given: Mutex::default(),
    });
    let f = Fixture {
        canvas: Arc::new(ProgramCanvas {
            clock: Arc::clone(&clock) as Arc<dyn MediaClock>,
            ..ProgramCanvas::clone(&f.canvas)
        }),
        ..f
    };
    let mut opened = open(&f, FrameRate { num: 100, den: 1 }, 64);
    let started = Instant::now();
    opened.session.start().unwrap();
    let first = opened
        .frames
        .recv_timeout(Duration::from_secs(30))
        .expect("a frame once the wait is over");
    let waited = started.elapsed();
    opened.session.stop().unwrap();
    assert!(waited >= FIRST_FRAME_WAIT, "{waited:?}");
    // How long after the bound the frame arrives is the machine's load.
    // That the canvas did not hold it is seen in its rounds: only the one
    // that composed the first frame may start after the bound, and it
    // reads the clock twice by then. Holding on reads it several times
    // every 5 ms.
    let nanos = |at: Timestamp| u128::try_from(at.as_nanos().unwrap()).unwrap();
    let given = clock.given.lock().unwrap().clone();
    let bound = nanos(given[0]) + FIRST_FRAME_WAIT.as_nanos();
    let late = given
        .iter()
        .filter(|&&at| nanos(at) >= bound && nanos(at) <= nanos(first.capture_pts))
        .count();
    assert!(late <= 4, "{late} readings of the clock after the bound");
    // Once the first frame is sent, the source is said not drawn, so the
    // note under Record says the recording is black.
    let shown = f.canvas.shown();
    assert_eq!((shown.layers, shown.waiting), (0, 0), "{shown:?}");
    assert_eq!(shown.not_drawn.len(), 1, "{shown:?}");
    assert_eq!(shown.not_drawn[0].reason, NO_PICTURE_YET);
}

/// Record over the canvas: the fake encoder and muxer of the program
/// tests, with the canvas as the pipeline's capture source.
mod program {
    use super::*;
    use crate::ports::encoding::{
        BackendId, GopConfig, LatencyMode, QualityPreset, VideoCodec, VideoEncoderConfig,
    };
    use crate::ports::muxing::{Container, MuxingPort};
    use crate::ports::streaming::NalFraming;
    use crate::services::mux_loop::SyncPolicy;
    use crate::services::program_output::fakes::{
        fake_rate, wait_until, FakeEncoding, KeepingMuxing, GOP,
    };
    use crate::services::program_output::{
        ProgramLauncher, ProgramOutputs, ProgramPipeline, ProgramPlan, ProgramRate, RecordingTarget,
    };
    use crate::services::recording::RecordingOutput;

    struct CanvasLauncher {
        canvas: Arc<ProgramCanvas>,
        encoding: FakeEncoding,
        clock: Arc<dyn MediaClock>,
    }

    impl ProgramLauncher for CanvasLauncher {
        fn setup(&self) -> Result<String, String> {
            Ok("The scene".into())
        }

        fn launch(&self, rate: ProgramRate) -> Result<ProgramPipeline, String> {
            let plan = ProgramPlan {
                source: self.canvas.descriptor(),
                capture: VideoCaptureConfig {
                    frame_rate: FrameRate::FPS_30,
                    frame_queue_capacity: 4,
                    ..VideoCaptureConfig::default()
                },
                encoder_backend: BackendId::new("fake"),
                encoder: VideoEncoderConfig {
                    codec: VideoCodec::H264,
                    input_pixel_format: CANVAS.pixel_format,
                    width: CANVAS.width,
                    height: CANVAS.height,
                    frame_rate: FrameRate::FPS_30,
                    color_space: CANVAS.color_space,
                    rate_control: fake_rate(rate),
                    gop: GopConfig {
                        keyframe_interval_frames: u32::try_from(GOP).unwrap(),
                        max_b_frames: 0,
                        scene_cut_detection: false,
                    },
                    preset: QualityPreset::Balanced,
                    latency: LatencyMode::LowLatency,
                },
                repeat_after: None,
                nal_framing: NalFraming::LengthPrefixed,
                packet_queue_capacity: 8,
                drain_timeout: Duration::from_secs(5),
            };
            block_on(ProgramPipeline::start_with_audio(
                plan,
                None,
                Arc::clone(&self.clock),
                self.canvas.as_ref(),
                &self.encoding,
                Box::new(self.canvas.pass_through(FrameStorage::Cpu)),
            ))
            .map_err(|error| error.to_string())
        }
    }

    #[test]
    fn a_recording_on_the_canvas_gets_its_frames_and_leaves_its_pause_out() {
        let f = fixture();
        f.scenes
            .add_source(f.scene, SourceKindTag::Color.default_kind(), None)
            .unwrap();
        let muxing = Arc::new(KeepingMuxing::default());
        let outputs = ProgramOutputs::new(
            Arc::new(CanvasLauncher {
                canvas: Arc::clone(&f.canvas),
                encoding: FakeEncoding::default(),
                clock: Arc::new(SystemMediaClock::new()),
            }),
            Arc::clone(&muxing) as Arc<dyn MuxingPort>,
        );
        let recording = outputs
            .start_recording(RecordingTarget {
                container: Container::FMp4,
                sync_policy: SyncPolicy::Never,
                output: RecordingOutput {
                    sink: Box::new(Vec::<u8>::new()),
                    journal: None,
                },
            })
            .expect("the recording starts on the canvas");
        wait_until("10 packets", || muxing.len(0) >= 10);
        outputs.pause_recording().expect("it pauses");
        // The pause starts on the next frame of the grid: read once that
        // frame has passed.
        std::thread::sleep(Duration::from_millis(100));
        let at_pause = recording.recorded();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(recording.recorded(), at_pause, "frozen while paused");
        outputs.resume_recording().expect("it resumes");
        let before = muxing.len(0);
        wait_until("10 more packets", || muxing.len(0) >= before + 10);
        let report = outputs.stop_recording().expect("it stops");
        assert_eq!(report.pauses.len(), 1);
        assert!(report.sent >= 20, "{} sent", report.sent);
        // The canvas composed the colour for every frame it delivered.
        assert!(f
            .composed
            .lock()
            .unwrap()
            .iter()
            .all(|&(layers, _, _)| layers <= 1));
        // Its first packet is a keyframe, and the timestamps rise.
        let file = muxing.file(0);
        assert!(file[0].1, "the first packet is a keyframe");
        assert!(file.windows(2).all(|pair| pair[0].0 < pair[1].0));
        println!(
            "{} packets, {} sent, recorded {:?}, pause {:?}",
            file.len(),
            report.sent,
            report.recorded,
            report.pauses
        );
    }
}

/// Each scene composed, with its source count.
type Scenes = Arc<Mutex<Vec<(Scene, usize)>>>;

/// Records the scene of each compose: what blend modes and sources reach
/// the composer.
#[derive(Debug)]
struct SceneRecorder {
    scenes: Scenes,
}

impl SceneComposer for SceneRecorder {
    fn canvas(&self) -> CanvasFormat {
        CANVAS
    }

    fn compose(
        &mut self,
        scene: &Scene,
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        self.scenes
            .lock()
            .unwrap()
            .push((scene.clone(), sources.len()));
        let size = (CANVAS.width * CANVAS.height * 3 / 2) as usize;
        Ok(VideoFrame::Cpu {
            format: CANVAS.pixel_format,
            width: CANVAS.width,
            height: CANVAS.height,
            stride: CANVAS.width,
            data: Arc::from(vec![128_u8; size].into_boxed_slice()),
            color_space: CANVAS.color_space,
            pts,
        })
    }
}

/// Points every layer with a chain at a copy of its source appended to
/// the sources, as the compositors' filterers do, and says what chains it
/// was given; or refuses, when `fails`.
struct ChainFilterer {
    chains: Arc<Mutex<Vec<Vec<Vec<LayerFilter>>>>>,
    fails: bool,
}

impl SceneFilterer for ChainFilterer {
    fn filter_scene(
        &self,
        scene: &Scene,
        filters: &[Vec<LayerFilter>],
        sources: &[VideoFrame],
    ) -> Result<(Scene, Vec<VideoFrame>), CompositorError> {
        self.chains.lock().unwrap().push(filters.to_vec());
        if self.fails {
            return Err(CompositorError::Unsupported("no filters here".into()));
        }
        let mut scene = scene.clone();
        let mut sources = sources.to_vec();
        for (layer, chain) in scene.layers.iter_mut().zip(filters) {
            if !chain.is_empty() {
                sources.push(sources[layer.source].clone());
                layer.source = sources.len() - 1;
            }
        }
        Ok((scene, sources))
    }
}

/// A canvas over an active scene of two colours, the upper one in Screen
/// with a colour correction, composed through `filterer`.
fn effects_canvas(filterer: Option<Arc<dyn SceneFilterer>>) -> (Scenes, ProgramCanvas) {
    use openrecord_domain::scene::{BlendMode as SceneBlend, ColorCorrection, SourceFilter};

    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Effects")).unwrap();
    scenes.set_active(scene).unwrap();
    scenes
        .add_source(scene, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    let (_, upper) = scenes
        .add_source(scene, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    scenes
        .set_item_blend(scene, upper, SceneBlend::Screen)
        .unwrap();
    let brighter = ColorCorrection {
        brightness: 0.2,
        ..ColorCorrection::default()
    };
    scenes
        .add_item_filter(scene, upper, SourceFilter::ColorCorrection(brighter))
        .unwrap();
    let recorded = Arc::new(Mutex::new(Vec::new()));
    let made = Arc::clone(&recorded);
    let canvas = ProgramCanvas::new(
        scenes,
        CanvasPorts {
            capture: None,
            capture_unavailable: "No capture here.".into(),
            images: Arc::new(NoImages),
            composer: Arc::new(move |_| {
                Ok(Box::new(SceneRecorder {
                    scenes: Arc::clone(&made),
                }) as Box<dyn SceneComposer>)
            }),
        },
        CanvasConfig {
            canvas: CANVAS,
            background: [0, 0, 0],
        },
        Arc::new(SystemMediaClock::new()),
    );
    let canvas = match filterer {
        Some(filterer) => canvas.with_filterer(filterer),
        None => canvas,
    };
    (recorded, canvas)
}

/// Run `canvas` until it composed a scene of two layers; that scene and
/// its source count.
fn first_two_layer_compose(recorded: &Scenes, canvas: &ProgramCanvas) -> (Scene, usize) {
    let mut opened = block_on(canvas.open(
        &canvas.descriptor(),
        config(FrameRate { num: 200, den: 1 }, 512),
    ))
    .expect("it opens");
    opened.session.start().unwrap();
    wait_for("two layers composed", || {
        recorded
            .lock()
            .unwrap()
            .iter()
            .any(|(scene, _)| scene.layers.len() == 2)
    });
    opened.session.stop().unwrap();
    let found = recorded
        .lock()
        .unwrap()
        .iter()
        .find(|(scene, _)| scene.layers.len() == 2)
        .cloned()
        .unwrap();
    found
}

#[test]
fn layers_are_composed_in_their_blend_modes_through_their_filters() {
    use crate::ports::compositor::BlendMode;
    use openrecord_domain::scene::ColorCorrection;

    let chains = Arc::new(Mutex::new(Vec::new()));
    let filterer = ChainFilterer {
        chains: Arc::clone(&chains),
        fails: false,
    };
    let (recorded, canvas) = effects_canvas(Some(Arc::new(filterer)));
    let (scene, sources) = first_two_layer_compose(&recorded, &canvas);
    assert_eq!(scene.layers[0].blend, BlendMode::Normal);
    assert_eq!(scene.layers[1].blend, BlendMode::Screen);
    // The upper layer draws the filtered copy appended after the sources.
    assert_eq!(sources, 3);
    assert_eq!(scene.layers[1].source, 2);
    let given = chains.lock().unwrap()[0].clone();
    assert_eq!(
        given,
        [
            Vec::new(),
            vec![LayerFilter::ColorCorrection(ColorCorrection {
                brightness: 0.2,
                ..ColorCorrection::default()
            })]
        ]
    );
    assert_eq!(canvas.shown().not_drawn, Vec::new());
}

#[test]
fn without_a_working_filterer_the_layers_keep_their_blend_modes_unfiltered() {
    use crate::ports::compositor::BlendMode;

    let chains = Arc::new(Mutex::new(Vec::new()));
    let failing = ChainFilterer {
        chains: Arc::clone(&chains),
        fails: true,
    };
    for filterer in [None, Some(Arc::new(failing) as Arc<dyn SceneFilterer>)] {
        let (recorded, canvas) = effects_canvas(filterer);
        let (scene, sources) = first_two_layer_compose(&recorded, &canvas);
        assert_eq!(scene.layers[1].blend, BlendMode::Screen);
        assert_eq!(sources, 2, "drawn from the unfiltered sources");
        assert!(scene.layers.iter().all(|layer| layer.source < 2));
    }
    assert!(!chains.lock().unwrap().is_empty(), "the filterer was asked");
}

/// What the canvas recorded through its render metrics.
#[derive(Default)]
struct Timings {
    frame_times: Mutex<Vec<Duration>>,
    to_output: Mutex<Vec<Duration>>,
    placed: Mutex<Vec<i64>>,
}

impl RenderMetrics for Timings {
    fn frame_composed(&self, took: Duration) {
        self.frame_times.lock().unwrap().push(took);
    }

    fn capture_composed(&self, since_capture: Duration) {
        self.to_output.lock().unwrap().push(since_capture);
    }

    fn capture_presented(&self, _since_capture: Duration) {
        unreachable!("the canvas presents nothing");
    }

    fn picture_placed(&self, late: i64) {
        self.placed.lock().unwrap().push(late);
    }
}

/// A display frame captured at `millis` on the media clock.
fn display_frame(millis: i64) -> CapturedVideoFrame {
    let pts = Timestamp::from_nanos(millis * 1_000_000);
    CapturedVideoFrame {
        frame: VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width: 64,
            height: 36,
            stride: 64 * 4,
            data: Arc::from(vec![0x40_u8; 64 * 36 * 4]),
            color_space: ColorSpace::SRGB,
            pts,
        },
        source: CaptureSourceId::new("display:one"),
        capture_pts: pts,
        dropped_since_last: 0,
    }
}

#[test]
fn each_captured_frame_counts_once_from_its_capture_to_the_output() {
    let display = Arc::new(LateDisplay {
        delay: None,
        senders: Mutex::default(),
    });
    let f = display_fixture(LateDisplay {
        delay: None,
        senders: Mutex::default(),
    });
    let clock = Arc::new(openrecord_media_core::ManualMediaClock::new());
    clock.set(Timestamp::from_nanos(40_000_000)).unwrap();
    let timings = Arc::new(Timings::default());
    let canvas = ProgramCanvas {
        ports: CanvasPorts {
            capture: Some(Arc::clone(&display) as _),
            ..f.canvas.ports.clone()
        },
        clock: Arc::clone(&clock) as _,
        ..ProgramCanvas::clone(&f.canvas)
    }
    .with_render_metrics(Arc::clone(&timings) as _);
    let mut opened = block_on(canvas.open(
        &canvas.descriptor(),
        config(FrameRate { num: 100, den: 1 }, 256),
    ))
    .expect("it opens");
    opened.session.start().unwrap();
    wait_for("the display to open", || {
        !display.senders.lock().unwrap().is_empty()
    });
    let sender = display.senders.lock().unwrap()[0].clone();

    // Captured at 10 ms, composed at 40 ms; the frames after it show the
    // same picture and add nothing.
    sender.send(display_frame(10)).unwrap();
    wait_for("the first capture to count", || {
        !timings.to_output.lock().unwrap().is_empty()
    });
    for _ in 0..4 {
        opened
            .frames
            .recv_timeout(Duration::from_secs(30))
            .expect("a frame");
    }
    assert_eq!(
        *timings.to_output.lock().unwrap(),
        [Duration::from_millis(30)]
    );

    // The next one, captured at 25 ms, counts once too.
    sender.send(display_frame(25)).unwrap();
    wait_for("the second capture to count", || {
        timings.to_output.lock().unwrap().len() == 2
    });
    for _ in 0..3 {
        opened
            .frames
            .recv_timeout(Duration::from_secs(30))
            .expect("a frame");
    }
    opened.session.stop().unwrap();
    assert_eq!(
        *timings.to_output.lock().unwrap(),
        [Duration::from_millis(30), Duration::from_millis(15)]
    );
    // Each is told once too, with the time its picture has in the program.
    let placed = timings.placed.lock().unwrap().clone();
    assert_eq!(placed.len(), 2, "{placed:?}");
    // Its slot began at the clock's 40 ms, or just before.
    assert!(placed[0] <= 30_000_000 && placed[1] <= 15_000_000);
    assert!(placed[0] > 0, "{placed:?}");
    // One frame time for each frame delivered, none for the first frame
    // held for the display.
    let delivered = opened.session.metrics().frames_delivered;
    assert_eq!(timings.frame_times.lock().unwrap().len() as u64, delivered);
    assert!(delivered >= 7, "{delivered} frames");
}

#[test]
fn a_capture_stamped_after_the_canvas_clock_counts_as_no_time() {
    let at = |millis: i64| Timestamp::from_nanos(millis * 1_000_000);
    assert_eq!(since(at(10), at(40)), Some(Duration::from_millis(30)));
    assert_eq!(since(at(41), at(40)), Some(Duration::ZERO));
}
