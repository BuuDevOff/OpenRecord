//! A scene that did not change is composed once and its picture sent on
//! every slot; anything the picture is made of that changes composes again
//! (ADR-0429). The canvas here keeps a picture for ever, so that nothing
//! but the change composes again, except where a test says otherwise.

use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::time::Duration;

use futures::executor::block_on;
use openrecord_domain::ids::SceneId;
use openrecord_domain::scene::{ChromaKey, ColorCorrection, MaskChannel, SourceFilter, Transform};
use openrecord_domain::source::SourceKindTag;
use openrecord_domain::studio::{CanvasTarget, StudioCanvas, Transition};
use openrecord_media_core::{ColorSpace, GpuTextureHandle, PixelFormat, SystemMediaClock};

use super::still::Made;
use super::*;
use crate::ports::compositor::{
    BlendMode, ClipEdge, Crop, ProgramTransition, StingerMoment, StingerOverlay, TransitionComposer,
};
use crate::services::studio::StudioService;

const CANVAS: CanvasFormat = crate::services::program_output::fakes::CANVAS;

// What a picture is made of.

fn cpu(data: &Arc<[u8]>) -> VideoFrame {
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: 2,
        height: 1,
        stride: 8,
        data: Arc::clone(data),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    }
}

fn gpu(texture: &Arc<u32>) -> VideoFrame {
    VideoFrame::Gpu {
        format: PixelFormat::Bgra8,
        width: 2,
        height: 1,
        handle: GpuTextureHandle::new("test", Arc::clone(texture)),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    }
}

fn pixels() -> Arc<[u8]> {
    Arc::from(vec![7_u8; 8].into_boxed_slice())
}

/// Two layers with a chain each, a mask image among the sources.
fn laid(sources: &[VideoFrame]) -> Laid {
    let rect = Rect::new(1.0, 2.0, 30.0, 20.0);
    Laid {
        scene: Scene {
            background: [1, 2, 3],
            layers: vec![Layer::new(0, rect), Layer::new(1, rect)],
        },
        chains: vec![
            vec![LayerFilter::ColorCorrection(ColorCorrection::default())],
            vec![
                LayerFilter::ChromaKey(ChromaKey::default()),
                LayerFilter::ImageMask {
                    mask: 2,
                    channel: MaskChannel::Alpha,
                    invert: false,
                },
            ],
        ],
        sources: sources.to_vec(),
        outgoing: None,
        over: crate::services::scene_sources::over::Over::default(),
    }
}

/// Whether a canvas that composed `before` sends its picture again for
/// `after`.
fn sent_again(before: &Laid, after: &Laid) -> bool {
    let mut still = Still::new(Duration::MAX);
    if let Some(made) = Made::of(before) {
        still.keep(made, cpu(&pixels()));
    }
    Made::of(after).is_some_and(|made| still.picture(&made).is_some())
}

#[test]
fn the_same_frames_in_the_same_scene_are_the_same_picture_whatever_their_times() {
    let (image, texture, mask) = (pixels(), Arc::new(1), pixels());
    let sources = [cpu(&image), gpu(&texture), cpu(&mask)];
    let later = sources
        .clone()
        .map(|frame| frame.with_pts(Timestamp::from_nanos(5)));
    assert!(sent_again(&laid(&sources), &laid(&later)));
    assert!(!sent_again(&laid(&[]), &laid(&sources)));
    // Nothing is kept yet, or not any more.
    let made = Made::of(&laid(&sources)).unwrap();
    let mut still = Still::new(Duration::MAX);
    assert!(still.picture(&made).is_none());
    still.keep(Made::of(&laid(&sources)).unwrap(), cpu(&image));
    assert!(still.picture(&made).is_some());
    still.forget();
    assert!(still.picture(&made).is_none());
    // Nor for longer than it may be.
    let mut still = Still::new(Duration::ZERO);
    still.keep(Made::of(&laid(&sources)).unwrap(), cpu(&image));
    assert!(still.picture(&made).is_none());
}

#[test]
fn a_source_with_another_frame_is_another_picture() {
    let (image, texture, mask) = (pixels(), Arc::new(1), pixels());
    let sources = [cpu(&image), gpu(&texture), cpu(&mask)];
    let before = laid(&sources);
    // The same bytes in other memory are another frame: a texture's pixels
    // cannot be compared.
    for (index, other) in [
        (0, cpu(&pixels())),
        (1, gpu(&Arc::new(1))),
        (2, cpu(&pixels())),
        (0, gpu(&texture)),
        (1, cpu(&image)),
    ] {
        let mut changed = sources.clone();
        changed[index] = other;
        assert!(!sent_again(&before, &laid(&changed)), "source {index}");
    }
    assert!(!sent_again(&before, &laid(&sources[..2])));
}

#[test]
fn the_same_memory_read_another_way_is_another_picture() {
    let (image, texture) = (pixels(), Arc::new(1));
    let sources = [cpu(&image), gpu(&texture)];
    let before = laid(&sources);
    let changed = |index: usize, change: &dyn Fn(&mut VideoFrame)| {
        let mut sources = sources.clone();
        change(&mut sources[index]);
        sent_again(&before, &laid(&sources))
    };
    assert!(changed(0, &|_| {}));
    for index in [0, 1] {
        assert!(!changed(index, &|frame| {
            let (VideoFrame::Cpu { format, .. } | VideoFrame::Gpu { format, .. }) = frame;
            *format = PixelFormat::Rgba8;
        }));
        assert!(!changed(index, &|frame| {
            let (VideoFrame::Cpu { width, .. } | VideoFrame::Gpu { width, .. }) = frame;
            *width = 1;
        }));
        assert!(!changed(index, &|frame| {
            let (VideoFrame::Cpu { height, .. } | VideoFrame::Gpu { height, .. }) = frame;
            *height = 2;
        }));
        assert!(!changed(index, &|frame| {
            let (VideoFrame::Cpu { color_space, .. } | VideoFrame::Gpu { color_space, .. }) = frame;
            *color_space = ColorSpace::BT709_SDR;
        }));
    }
    assert!(!changed(0, &|frame| {
        if let VideoFrame::Cpu { stride, .. } = frame {
            *stride = 4;
        }
    }));
    assert!(!changed(1, &|frame| {
        if let VideoFrame::Gpu { handle, .. } = frame {
            handle.backend = "other";
        }
    }));
}

#[test]
fn every_property_of_a_layer_is_part_of_the_picture() {
    let sources = [cpu(&pixels()), gpu(&Arc::new(1)), cpu(&pixels())];
    let before = laid(&sources);
    let changes: [&dyn Fn(&mut Layer); 14] = [
        &|layer| layer.source = 1,
        &|layer| {
            layer.crop = Some(Crop {
                x: 0,
                y: 0,
                width: 1,
                height: 1,
            });
        },
        &|layer| layer.rect.x += 0.5,
        &|layer| layer.rect.y += 0.5,
        &|layer| layer.rect.width += 0.5,
        &|layer| layer.rect.height += 0.5,
        &|layer| layer.rotation_degrees = 0.1,
        &|layer| layer.mirrored = true,
        &|layer| layer.skew = 0.1,
        &|layer| {
            assert!(layer.clip.push(ClipEdge {
                normal: [1.0, 0.0],
                offset: 2.0,
            }));
        },
        &|layer| layer.opacity = 0.99,
        &|layer| layer.blend = BlendMode::Screen,
        &|layer| layer.scale_filter = openrecord_domain::scene::ScaleFilter::Nearest,
        // Never equal to itself: composed on every slot.
        &|layer| layer.opacity = f32::NAN,
    ];
    for (index, change) in changes.iter().enumerate() {
        let mut after = laid(&sources);
        change(&mut after.scene.layers[0]);
        assert!(!sent_again(&before, &after), "change {index}");
    }
    let mut after = laid(&sources);
    after.scene.background = [1, 2, 4];
    assert!(!sent_again(&before, &after));
    let mut after = laid(&sources);
    after.scene.layers.reverse();
    assert!(!sent_again(&before, &after), "the order of the layers");
    let mut after = laid(&sources);
    after.scene.layers.pop();
    assert!(!sent_again(&before, &after));
}

/// A change of the chains of filters of a scene.
type Change<'a> = &'a dyn Fn(&mut Vec<Vec<LayerFilter>>);

#[test]
fn every_filter_is_part_of_the_picture() {
    let sources = [cpu(&pixels()), gpu(&Arc::new(1)), cpu(&pixels())];
    let before = laid(&sources);
    let changes: [Change<'_>; 7] = [
        &|chains| {
            chains[0][0] = LayerFilter::ColorCorrection(ColorCorrection {
                contrast: ColorCorrection::default().contrast + 0.1,
                ..ColorCorrection::default()
            });
        },
        &|chains| {
            chains[1][0] = LayerFilter::ChromaKey(ChromaKey {
                similarity: ChromaKey::default().similarity + 0.1,
                ..ChromaKey::default()
            });
        },
        &|chains| {
            chains[1][1] = LayerFilter::ImageMask {
                mask: 2,
                channel: MaskChannel::Luma,
                invert: false,
            };
        },
        &|chains| {
            chains[1][1] = LayerFilter::ImageMask {
                mask: 2,
                channel: MaskChannel::Alpha,
                invert: true,
            };
        },
        // The mask image is not there any more.
        &|chains| chains[1].truncate(1),
        &|chains| chains[1].reverse(),
        &Vec::clear,
    ];
    for (index, change) in changes.iter().enumerate() {
        let mut after = laid(&sources);
        change(&mut after.chains);
        assert!(!sent_again(&before, &after), "change {index}");
    }
}

#[test]
fn two_scenes_mixed_are_never_kept() {
    let sources = [cpu(&pixels()), gpu(&Arc::new(1)), cpu(&pixels())];
    let mut mixed = laid(&sources);
    mixed.outgoing = Some(Outgoing {
        scene: Scene::default(),
        chains: Vec::new(),
    });
    assert!(Made::of(&mixed).is_none());
}

// The canvas.

/// Counts what it draws; each picture's bytes say which it is.
#[derive(Debug, Default)]
struct Counts {
    scenes: AtomicUsize,
    mixes: AtomicUsize,
    /// The next pictures fail.
    failing: AtomicBool,
}

impl Counts {
    fn scenes(&self) -> usize {
        self.scenes.load(Ordering::SeqCst)
    }
}

#[derive(Debug)]
struct Counting(Arc<Counts>);

impl SceneComposer for Counting {
    fn canvas(&self) -> CanvasFormat {
        CANVAS
    }

    fn compose(
        &mut self,
        _scene: &Scene,
        _sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        self.0.scenes.fetch_add(1, Ordering::SeqCst);
        self.0.picture(pts)
    }
}

impl Counts {
    fn picture(&self, pts: Timestamp) -> Result<VideoFrame, CompositorError> {
        if self.failing.load(Ordering::SeqCst) {
            return Err(CompositorError::Unsupported("not now".into()));
        }
        let size = (CANVAS.width * CANVAS.height * 3 / 2) as usize;
        Ok(VideoFrame::Cpu {
            format: CANVAS.pixel_format,
            width: CANVAS.width,
            height: CANVAS.height,
            stride: CANVAS.width,
            data: Arc::from(vec![0_u8; size].into_boxed_slice()),
            color_space: CANVAS.color_space,
            pts,
        })
    }
}

impl TransitionComposer for Counting {
    fn compose_transition(
        &mut self,
        _frame: &ProgramTransition<'_>,
        _sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        self.0.mixes.fetch_add(1, Ordering::SeqCst);
        self.0.picture(pts)
    }
}

/// Filters nothing, or fails.
#[derive(Default)]
struct Filterer {
    calls: AtomicUsize,
    failing: AtomicBool,
    rests: AtomicUsize,
}

impl SceneFilterer for Filterer {
    fn filter_scene(
        &self,
        scene: &Scene,
        _filters: &[Vec<LayerFilter>],
        sources: &[VideoFrame],
    ) -> Result<(Scene, Vec<VideoFrame>), CompositorError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.failing.load(Ordering::SeqCst) {
            return Err(CompositorError::Unsupported("not now".into()));
        }
        Ok((scene.clone(), sources.to_vec()))
    }

    fn rest(&self) {
        self.rests.fetch_add(1, Ordering::SeqCst);
    }
}

struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _path: &std::path::Path) -> Result<VideoFrame, String> {
        Err("No images here.".into())
    }
}

struct Rig {
    scenes: Arc<SceneService>,
    scene: SceneId,
    counts: Arc<Counts>,
    filterer: Arc<Filterer>,
    canvas: ProgramCanvas,
}

/// A canvas over a scene of one colour.
fn rig() -> Rig {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    scenes
        .add_source(scene, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    let (counts, filterer) = (Arc::new(Counts::default()), Arc::new(Filterer::default()));
    let made = Arc::clone(&counts);
    let mut canvas = ProgramCanvas::new(
        Arc::clone(&scenes),
        CanvasPorts {
            capture: None,
            capture_unavailable: "No capture here.".into(),
            images: Arc::new(NoImages),
            composer: Arc::new(|_| Err("The ports' composer is not used.".into())),
        },
        CanvasConfig {
            canvas: CANVAS,
            background: [0, 0, 0],
        },
        Arc::new(SystemMediaClock::new()),
    )
    .with_filterer(Arc::clone(&filterer) as _)
    .with_transitions(Arc::new(move |_| {
        Ok(Box::new(Counting(Arc::clone(&made))) as Box<dyn TransitionComposer>)
    }));
    canvas.kept_for = Duration::MAX;
    Rig {
        scenes,
        scene,
        counts,
        filterer,
        canvas,
    }
}

fn start(canvas: &ProgramCanvas) -> VideoCaptureOpenResult {
    let config = VideoCaptureConfig {
        frame_rate: FrameRate { num: 200, den: 1 },
        frame_queue_capacity: 8_192,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).expect("it opens");
    opened.session.start().unwrap();
    opened
}

fn wait_for(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Wait until the canvas composes nothing more, then `count` more frames.
fn stands_still(rig: &Rig, opened: &VideoCaptureOpenResult, count: usize) {
    wait_for("a still canvas", || {
        let (composed, sent) = (rig.counts.scenes(), opened.frames.len());
        wait_for("more frames", || opened.frames.len() >= sent + count);
        rig.counts.scenes() == composed
    });
}

/// Do `change`, which must be composed.
fn composed_again(rig: &Rig, opened: &VideoCaptureOpenResult, change: impl FnOnce()) {
    stands_still(rig, opened, 10);
    let composed = rig.counts.scenes();
    change();
    wait_for("the change composed", || rig.counts.scenes() > composed);
}

fn address(frame: &VideoFrame) -> *const u8 {
    let VideoFrame::Cpu { data, .. } = frame else {
        panic!("a CPU frame");
    };
    data.as_ptr()
}

#[test]
fn a_still_scene_is_composed_once_and_sent_on_every_slot() {
    let rig = rig();
    let mut opened = start(&rig.canvas);
    stands_still(&rig, &opened, 40);
    let composed = rig.counts.scenes();
    assert!(
        composed <= 2,
        "{composed} pictures of a scene that is still"
    );
    opened.session.stop().unwrap();
    let frames: Vec<_> = opened.frames.try_iter().collect();
    assert_eq!(
        opened.session.metrics().frames_delivered,
        frames.len() as u64
    );
    // Each slot has its own time, in the frame and beside it.
    for pair in frames.windows(2) {
        assert!(pair[0].capture_pts.as_nanos().unwrap() < pair[1].capture_pts.as_nanos().unwrap());
    }
    for frame in &frames {
        assert_eq!(frame.frame.pts(), frame.capture_pts);
    }
    let last = &frames[frames.len() - 40..];
    assert!(last
        .iter()
        .all(|frame| address(&frame.frame) == address(&last[0].frame)));
}

#[test]
fn an_edit_and_a_filter_are_composed() {
    let rig = rig();
    let color = SourceKindTag::Color.default_kind();
    let (source, item) = rig.scenes.add_source(rig.scene, color, None).unwrap();
    let mut opened = start(&rig.canvas);
    composed_again(&rig, &opened, || {
        let moved = Transform {
            rotation_deg: 10.0,
            ..Transform::IDENTITY
        };
        rig.scenes
            .set_item_transform(rig.scene, item, moved, None)
            .unwrap();
    });
    composed_again(&rig, &opened, || {
        rig.scenes
            .add_item_filter(
                rig.scene,
                item,
                SourceFilter::ColorCorrection(ColorCorrection {
                    contrast: 0.2,
                    ..ColorCorrection::default()
                }),
            )
            .unwrap();
    });
    // Its filters do not run again either.
    stands_still(&rig, &opened, 10);
    let filtered = rig.filterer.calls.load(Ordering::SeqCst);
    assert!(filtered > 0);
    stands_still(&rig, &opened, 10);
    assert_eq!(rig.filterer.calls.load(Ordering::SeqCst), filtered);
    // Another colour is another frame of the source.
    composed_again(&rig, &opened, || {
        let mut color = SourceKindTag::Color.default_kind();
        let SourceKind::Color { rgba, .. } = &mut color else {
            panic!("a colour");
        };
        *rgba ^= 0x00FF_0000;
        rig.scenes.set_source_kind(source, color, None).unwrap();
    });
    opened.session.stop().unwrap();
}

/// Two more instances of the source, one of them half through, are drawn
/// from its one frame, and a still scene of them is composed once.
#[test]
fn a_still_scene_of_instances_is_composed_once() {
    let rig = rig();
    let color = SourceKindTag::Color.default_kind();
    let (source, _) = rig.scenes.add_source(rig.scene, color, None).unwrap();
    let mut opened = start(&rig.canvas);
    composed_again(&rig, &opened, || {
        rig.scenes.place_source(rig.scene, source).unwrap();
    });
    let last = rig.scenes.place_source(rig.scene, source).unwrap();
    composed_again(&rig, &opened, || {
        rig.scenes
            .set_item_opacity_on(rig.scene, StudioCanvas::Pc, last, 0.5, None)
            .unwrap();
    });
    stands_still(&rig, &opened, 10);
    let composed = rig.counts.scenes();
    let sent = opened.frames.len();
    wait_for("many more frames", || opened.frames.len() >= sent + 40);
    assert_eq!(rig.counts.scenes(), composed);
    opened.session.stop().unwrap();
}

/// The filterer lets go of the graphics card's memory once no layer has a
/// filter, still scene or not, and not while one has.
#[test]
fn a_filterer_with_nothing_to_filter_any_more_is_told_to_rest_once() {
    let mut rig = rig();
    rig.canvas.kept_for = Duration::from_millis(20);
    rig.canvas.filterer_kept_for = Duration::from_millis(60);
    let color = SourceKindTag::Color.default_kind();
    let (_, item) = rig.scenes.add_source(rig.scene, color, None).unwrap();
    let warm = SourceFilter::ColorCorrection(ColorCorrection {
        contrast: 0.2,
        ..ColorCorrection::default()
    });
    let filter = rig.scenes.add_item_filter(rig.scene, item, warm).unwrap();
    let mut opened = start(&rig.canvas);
    wait_for("many pictures", || {
        rig.filterer.calls.load(Ordering::SeqCst) >= 10
    });
    assert_eq!(rig.filterer.rests.load(Ordering::SeqCst), 0);
    rig.scenes
        .remove_item_filter(rig.scene, item, filter)
        .unwrap();
    wait_for("the rest", || {
        rig.filterer.rests.load(Ordering::SeqCst) == 1
    });
    let composed = rig.counts.scenes();
    wait_for("more pictures", || rig.counts.scenes() >= composed + 10);
    assert_eq!(rig.filterer.rests.load(Ordering::SeqCst), 1);
    opened.session.stop().unwrap();
}

#[test]
fn a_filter_that_fails_is_tried_again_on_every_slot() {
    let rig = rig();
    let color = SourceKindTag::Color.default_kind();
    let (_, item) = rig.scenes.add_source(rig.scene, color, None).unwrap();
    rig.scenes
        .add_item_filter(
            rig.scene,
            item,
            SourceFilter::ColorCorrection(ColorCorrection {
                contrast: 0.2,
                ..ColorCorrection::default()
            }),
        )
        .unwrap();
    rig.filterer.failing.store(true, Ordering::SeqCst);
    let mut opened = start(&rig.canvas);
    wait_for("many tries", || {
        rig.filterer.calls.load(Ordering::SeqCst) >= 20
    });
    rig.filterer.failing.store(false, Ordering::SeqCst);
    stands_still(&rig, &opened, 20);
    opened.session.stop().unwrap();
}

#[test]
fn a_picture_that_fails_is_tried_again_on_every_slot() {
    let rig = rig();
    rig.counts.failing.store(true, Ordering::SeqCst);
    let mut opened = start(&rig.canvas);
    wait_for("many tries", || rig.counts.scenes() >= 20);
    assert_eq!(opened.frames.len(), 0);
    rig.counts.failing.store(false, Ordering::SeqCst);
    stands_still(&rig, &opened, 20);
    opened.session.stop().unwrap();
}

/// A canvas whose device is gone cannot compose: it falls silent, which
/// makes the virtual camera open another, even when its scene is still.
#[test]
fn a_still_canvas_that_cannot_compose_any_more_falls_silent() {
    let mut rig = rig();
    rig.canvas.kept_for = Duration::from_millis(50);
    let mut opened = start(&rig.canvas);
    wait_for("the picture composed anew", || rig.counts.scenes() >= 3);
    assert!(opened.frames.len() > rig.counts.scenes());
    rig.counts.failing.store(true, Ordering::SeqCst);
    let composed = rig.counts.scenes();
    wait_for("many tries", || rig.counts.scenes() >= composed + 20);
    let sent = opened.frames.len();
    let tried = rig.counts.scenes();
    wait_for("more tries", || rig.counts.scenes() >= tried + 20);
    assert_eq!(opened.frames.len(), sent);
    opened.session.stop().unwrap();
}

#[test]
fn a_picture_is_kept_for_a_second_at_most() {
    assert_eq!(super::still::KEPT_FOR, Duration::from_secs(1));
}

/// Media time set by the test.
#[derive(Debug, Default)]
struct Clock(Mutex<i64>);

impl MediaClock for Clock {
    fn now(&self) -> Timestamp {
        Timestamp::from_nanos(*self.0.lock().unwrap())
    }
}

/// A stinger that shows one same frame while it plays, for a second.
struct Stinger(VideoFrame);

impl StingerOverlay for Stinger {
    fn moment(&self, start: Timestamp, now: Timestamp) -> Result<StingerMoment, CompositorError> {
        let elapsed = now.as_nanos().unwrap() - start.as_nanos().unwrap();
        Ok(StingerMoment {
            overlay: (elapsed < 1_000_000_000).then(|| self.0.clone()),
            incoming: elapsed >= 500_000_000,
        })
    }
}

/// While a transition plays every slot is composed, even with the media
/// clock and both scenes at rest, and the first picture after it is
/// composed of the scene alone.
#[test]
fn a_transition_is_composed_on_every_slot_and_its_last_picture_is_not_kept() {
    for transition in [
        Transition::fade(1_000).unwrap(),
        Transition::wipe(1_000).unwrap(),
        Transition::stinger(1_000, 500).unwrap(),
    ] {
        let rig = rig();
        let second = rig.scenes.add_scene(Some("Second")).unwrap();
        rig.scenes
            .add_source(second, SourceKindTag::Color.default_kind(), None)
            .unwrap();
        let studio = Arc::new(StudioService::new(Arc::clone(&rig.scenes)));
        studio.set_canvas_transition(CanvasTarget::Both, transition);
        let program = FollowedProgram::new(Arc::clone(&studio), StudioCanvas::Pc);
        program.set_stinger(Some(Arc::new(Stinger(cpu(&pixels())))));
        let clock = Arc::new(Clock::default());
        let mut canvas = rig.canvas.clone().with_program(program);
        canvas.clock = Arc::clone(&clock) as Arc<dyn MediaClock>;
        let mut opened = start(&canvas);
        stands_still(&rig, &opened, 10);

        *clock.0.lock().unwrap() = 10_000_000;
        let drawn = || rig.counts.scenes() + rig.counts.mixes.load(Ordering::SeqCst);
        let before = drawn();
        studio.pick_scene(CanvasTarget::Both, second).unwrap();
        // It starts at the slot that sees it.
        wait_for("the transition", || drawn() > before);
        *clock.0.lock().unwrap() = 700_000_000;
        let before = drawn();
        wait_for("a picture for every slot", || drawn() >= before + 30);

        let scenes = rig.counts.scenes();
        *clock.0.lock().unwrap() = 1_010_000_000;
        wait_for("the scene alone", || rig.counts.scenes() > scenes);
        stands_still(&rig, &opened, 20);
        opened.session.stop().unwrap();
    }
}
