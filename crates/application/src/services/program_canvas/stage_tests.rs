//! A canvas of another size than the stage's draws the layout arranged
//! there, whole.

use std::sync::Mutex;
use std::time::Duration;

use futures::executor::block_on;
use openrecord_domain::ids::SceneId;
use openrecord_domain::source::SourceKind;
use openrecord_domain::studio::{CanvasTarget, StudioCanvas, Transition};
use openrecord_media_core::{ColorSpace, PixelFormat, SystemMediaClock, Timestamp};

use super::*;
use crate::ports::compositor::{ProgramTransition, TransitionComposer};
use crate::services::studio::StudioService;

/// Scenes composed, newest last.
type Composed = Arc<Mutex<Vec<Scene>>>;

/// The two scenes of each transition frame, newest last.
type Mixed = Arc<Mutex<Vec<[Scene; 2]>>>;

#[derive(Debug)]
struct Recorder {
    canvas: CanvasFormat,
    composed: Composed,
    mixed: Mixed,
}

impl SceneComposer for Recorder {
    fn canvas(&self) -> CanvasFormat {
        self.canvas
    }

    fn compose(
        &mut self,
        scene: &Scene,
        _sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        self.composed.lock().unwrap().push(scene.clone());
        let CanvasFormat { width, height, .. } = self.canvas;
        Ok(VideoFrame::Cpu {
            format: self.canvas.pixel_format,
            width,
            height,
            stride: width,
            data: Arc::from(vec![128_u8; (width * height * 3 / 2) as usize].into_boxed_slice()),
            color_space: self.canvas.color_space,
            pts,
        })
    }
}

struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _path: &std::path::Path) -> Result<VideoFrame, String> {
        Err("No images here.".into())
    }
}

impl TransitionComposer for Recorder {
    /// Keeps the outgoing scene, then the incoming one.
    fn compose_transition(
        &mut self,
        frame: &ProgramTransition<'_>,
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        self.mixed
            .lock()
            .unwrap()
            .push([frame.from.clone(), frame.to.clone()]);
        self.compose(frame.to, sources, pts)
    }
}

/// A colour of `width` × `height`.
fn colour(width: u32, height: u32) -> SourceKind {
    SourceKind::Color {
        rgba: 0xffff_ffff,
        size: Size::new(width, height),
    }
}

/// An active scene.
fn on_air() -> (Arc<SceneService>, SceneId) {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("On air")).unwrap();
    scenes.set_active(scene).unwrap();
    (scenes, scene)
}

/// The x, y, width and height of each layer of `scene`.
fn rects(scene: &Scene) -> Vec<(f32, f32, f32, f32)> {
    let rect = |layer: &Layer| {
        let rect = layer.rect;
        (rect.x, rect.y, rect.width, rect.height)
    };
    scene.layers.iter().map(rect).collect()
}

/// A canvas of `width` × `height` over `scenes`, which keeps what it
/// composes and the transitions it mixes.
fn canvas_of(
    scenes: &Arc<SceneService>,
    (width, height): (u32, u32),
    composed: &Composed,
    mixed: &Mixed,
) -> ProgramCanvas {
    let recorder = {
        let (composed, mixed) = (Arc::clone(composed), Arc::clone(mixed));
        move |canvas| Recorder {
            canvas,
            composed: Arc::clone(&composed),
            mixed: Arc::clone(&mixed),
        }
    };
    let for_transitions = recorder.clone();
    ProgramCanvas::new(
        Arc::clone(scenes),
        CanvasPorts {
            capture: None,
            capture_unavailable: "No capture here.".into(),
            images: Arc::new(NoImages),
            composer: Arc::new(move |canvas| {
                Ok(Box::new(recorder(canvas)) as Box<dyn SceneComposer>)
            }),
        },
        CanvasConfig {
            canvas: CanvasFormat {
                width,
                height,
                pixel_format: PixelFormat::I420,
                color_space: ColorSpace::BT709_SDR,
            },
            background: [0, 0, 0],
        },
        Arc::new(SystemMediaClock::new()),
    )
    .with_transitions(Arc::new(move |canvas| {
        Ok(Box::new(for_transitions(canvas)) as Box<dyn TransitionComposer>)
    }))
}

fn open(canvas: &ProgramCanvas) -> VideoCaptureOpenResult {
    let config = VideoCaptureConfig {
        frame_rate: FrameRate::FPS_30,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).expect("it opens");
    opened.session.start().unwrap();
    opened
}

/// The first scene a canvas of `size` composes of `scenes`, laid out as on
/// the stage or not.
fn first_on(scenes: &Arc<SceneService>, size: (u32, u32), as_on_the_stage: bool) -> Scene {
    let composed = Composed::default();
    let canvas = canvas_of(scenes, size, &composed, &Mixed::default());
    let canvas = if as_on_the_stage {
        canvas.laid_out_as_on_the_stage()
    } else {
        canvas
    };
    let mut opened = open(&canvas);
    // The first frame waits for the sources of the scene.
    opened
        .frames
        .recv_timeout(Duration::from_secs(30))
        .expect("a frame");
    opened.session.stop().unwrap();
    let composed = composed.lock().unwrap();
    composed[0].clone()
}

/// Where a colour of 960 × 540 at the top left of its scene is drawn on a
/// canvas of `width` × `height`, laid out as on the stage or not.
fn drawn_on(width: u32, height: u32, as_on_the_stage: bool) -> (f32, f32, f32, f32) {
    let (scenes, scene) = on_air();
    scenes.add_source(scene, colour(960, 540), None).unwrap();
    rects(&first_on(&scenes, (width, height), as_on_the_stage))[0]
}

#[test]
fn a_canvas_of_another_size_draws_the_layout_of_the_stage_to_its_scale() {
    // A quarter of the stage is a quarter of any canvas of its shape.
    assert_eq!(drawn_on(128, 72, true), (0.0, 0.0, 64.0, 36.0));
    assert_eq!(drawn_on(384, 216, true), (0.0, 0.0, 192.0, 108.0));
    // On a canvas taller than wide, the stage of the Mobile canvas.
    assert_eq!(drawn_on(108, 192, true), (0.0, 0.0, 96.0, 54.0));
    // Not asked, the canvas has pixels of its own.
    assert_eq!(drawn_on(128, 72, false), (0.0, 0.0, 960.0, 540.0));
}

/// What the Mobile canvas shows is placed on 1080 × 1920 (ADR-0419): a
/// recording or a stream of 720 × 1280 draws the same arrangement.
#[test]
fn a_canvas_taller_than_wide_draws_the_mobile_items_at_any_size() {
    let (scenes, scene) = on_air();
    scenes
        .add_source_to(scene, StudioCanvas::Pc.into(), colour(960, 540), None)
        .unwrap();
    scenes
        .add_source_to(scene, StudioCanvas::Mobile.into(), colour(400, 400), None)
        .unwrap();
    let on = |width, height| rects(&first_on(&scenes, (width, height), true));
    // As wide as the canvas and in its middle, where a new item starts.
    assert_eq!(on(1080, 1920), [(0.0, 420.0, 1080.0, 1080.0)]);
    let [(x, y, width, height)] = on(720, 1280)[..] else {
        panic!("one layer");
    };
    for (at, expected) in [(x, 0.0), (y, 280.0), (width, 720.0), (height, 720.0)] {
        assert!((at - expected).abs() < 1e-3, "{at} for {expected}");
    }
    assert_eq!(on(1920, 1080), [(0.0, 0.0, 960.0, 540.0)]);
}

/// Each instance of a source is a layer with its own place and opacity, and
/// all of them draw the one frame the canvas has of it.
#[test]
fn the_instances_of_a_source_are_layers_of_one_frame() {
    let (scenes, scene) = on_air();
    let (source, first) = scenes.add_source(scene, colour(960, 540), None).unwrap();
    let second = scenes.place_source(scene, source).unwrap();
    let moved = openrecord_domain::scene::Transform {
        position: openrecord_domain::scene::Vec2::new(480.0, 270.0),
        ..openrecord_domain::scene::Transform::IDENTITY
    };
    scenes
        .set_item_transform(scene, second, moved, None)
        .unwrap();
    for (item, opacity) in [(first, 1.0), (second, 0.25)] {
        scenes
            .set_item_opacity_on(scene, StudioCanvas::Pc, item, opacity, None)
            .unwrap();
    }
    let drawn = first_on(&scenes, (1920, 1080), true);
    assert_eq!(
        rects(&drawn),
        [(0.0, 0.0, 960.0, 540.0), (480.0, 270.0, 960.0, 540.0)]
    );
    let sources: Vec<usize> = drawn.layers.iter().map(|layer| layer.source).collect();
    assert_eq!(sources, [0, 0]);
    let opacities: Vec<f32> = drawn.layers.iter().map(|layer| layer.opacity).collect();
    assert_eq!(opacities, [1.0, 0.25]);
}

/// Both scenes of a fade are drawn from what the Mobile canvas shows of
/// them.
#[test]
fn a_fade_of_the_mobile_program_mixes_the_mobile_items_of_both_scenes() {
    let (scenes, first) = on_air();
    let second = scenes.add_scene(Some("Next")).unwrap();
    // One, then two, on the Mobile canvas; three of each on the PC one.
    for (scene, own) in [(first, 1), (second, 2)] {
        for (canvas, count) in [(StudioCanvas::Pc, 3), (StudioCanvas::Mobile, own)] {
            for _ in 0..count {
                scenes
                    .add_source_to(scene, canvas.into(), colour(40, 40), None)
                    .unwrap();
            }
        }
    }
    let studio = Arc::new(StudioService::new(Arc::clone(&scenes)));
    studio.set_transition(Transition::fade(5_000).unwrap());
    let (composed, mixed) = (Composed::default(), Mixed::default());
    let canvas = canvas_of(&scenes, (108, 192), &composed, &mixed)
        .laid_out_as_on_the_stage()
        .with_program(FollowedProgram::new(
            Arc::clone(&studio),
            StudioCanvas::Mobile,
        ));
    let mut opened = open(&canvas);
    let frame = || opened.frames.recv_timeout(Duration::from_secs(30));
    frame().expect("a frame");
    assert_eq!(composed.lock().unwrap()[0].layers.len(), 1);
    studio.pick_scene(CanvasTarget::Both, second).unwrap();
    while mixed.lock().unwrap().is_empty() {
        frame().expect("a frame");
    }
    opened.session.stop().unwrap();
    let mixed = mixed.lock().unwrap();
    let layers = mixed[0].each_ref().map(|scene| scene.layers.len());
    assert_eq!(layers, [1, 2]);
}
