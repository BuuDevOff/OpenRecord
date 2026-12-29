//! A program canvas that follows a studio canvas's Program: the stinger
//! drawn over a Program change on the outgoing then the incoming scene,
//! a fade drawn as a cut without a transition composer (with one, see
//! `mix_tests`), and the Program rather than the active scene in studio
//! mode (TASK.md 5.7a, 5.7b; ADR-0141, ADR-0260).

use std::sync::Mutex;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_domain::ids::SceneId;
use openrecord_domain::source::SourceKindTag;
use openrecord_domain::studio::{CanvasTarget, StudioCanvas, Transition};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp};

use super::*;
use crate::ports::compositor::{BlendMode, StingerMoment, StingerOverlay};
use crate::services::studio::StudioService;

const CANVAS: CanvasFormat = crate::services::program_output::fakes::CANVAS;

/// Media time set by the test.
#[derive(Debug, Default)]
struct Clock(Mutex<i64>);

impl Clock {
    fn set_ms(&self, ms: i64) {
        *self.0.lock().unwrap() = ms * 1_000_000;
    }
}

impl MediaClock for Clock {
    fn now(&self) -> Timestamp {
        Timestamp::from_nanos(*self.0.lock().unwrap())
    }
}

/// A 3 × 3 RGBA frame.
fn small_frame() -> VideoFrame {
    VideoFrame::Cpu {
        format: PixelFormat::Rgba8,
        width: 3,
        height: 3,
        stride: 12,
        data: Arc::from(vec![200_u8; 36].into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    }
}

/// A one-second stinger cutting at 500 ms.
struct Stinger;

impl StingerOverlay for Stinger {
    fn moment(&self, start: Timestamp, now: Timestamp) -> Result<StingerMoment, CompositorError> {
        let elapsed = now.as_nanos().unwrap() - start.as_nanos().unwrap();
        Ok(StingerMoment {
            overlay: (elapsed < 1_000_000_000).then(small_frame),
            incoming: elapsed >= 500_000_000,
        })
    }
}

/// Each scene composed with its source count.
type Composed = Arc<Mutex<Vec<(Scene, usize)>>>;

#[derive(Debug)]
struct Recorder {
    composed: Composed,
}

impl SceneComposer for Recorder {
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
            .push((scene.clone(), sources.len()));
        let size = (CANVAS.width * CANVAS.height * 3 / 2) as usize;
        // The picture says how many layers it has.
        let layers = u8::try_from(scene.layers.len()).unwrap();
        Ok(VideoFrame::Cpu {
            format: CANVAS.pixel_format,
            width: CANVAS.width,
            height: CANVAS.height,
            stride: CANVAS.width,
            data: Arc::from(vec![layers; size].into_boxed_slice()),
            color_space: CANVAS.color_space,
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

struct Rig {
    scenes: Arc<SceneService>,
    first: SceneId,
    second: SceneId,
    studio: Arc<StudioService>,
    program: FollowedProgram,
    clock: Arc<Clock>,
    composed: Composed,
    canvas: ProgramCanvas,
}

/// An active scene of one colour, a second scene of three, a studio over
/// them with `transition`, and a canvas following the PC canvas's
/// Program.
fn rig(transition: Transition) -> Rig {
    let (scenes, first, second) = two_scenes();
    rig_over(Arc::new(scenes), (first, second), transition)
}

/// An active scene of one colour and a second scene of three.
fn two_scenes() -> (SceneService, SceneId, SceneId) {
    let scenes = SceneService::in_memory();
    let color = SourceKindTag::Color.default_kind();
    let first = scenes.add_scene(Some("First")).unwrap();
    scenes.set_active(first).unwrap();
    scenes.add_source(first, color.clone(), None).unwrap();
    let second = scenes.add_scene(Some("Second")).unwrap();
    for _ in 0..3 {
        scenes.add_source(second, color.clone(), None).unwrap();
    }
    (scenes, first, second)
}

fn rig_over(
    scenes: Arc<SceneService>,
    (first, second): (SceneId, SceneId),
    transition: Transition,
) -> Rig {
    let studio = Arc::new(StudioService::new(Arc::clone(&scenes)));
    studio.set_canvas_transition(CanvasTarget::Both, transition);
    let program = FollowedProgram::new(Arc::clone(&studio), StudioCanvas::Pc);
    let clock = Arc::new(Clock::default());
    let composed = Composed::default();
    let made = Arc::clone(&composed);
    let canvas = ProgramCanvas::new(
        Arc::clone(&scenes),
        CanvasPorts {
            capture: None,
            capture_unavailable: "No capture here.".into(),
            images: Arc::new(NoImages),
            composer: Arc::new(move |_| {
                Ok(Box::new(Recorder {
                    composed: Arc::clone(&made),
                }) as Box<dyn SceneComposer>)
            }),
        },
        CanvasConfig {
            canvas: CANVAS,
            background: [0, 0, 0],
        },
        Arc::clone(&clock) as Arc<dyn MediaClock>,
    )
    .with_program(program.clone());
    Rig {
        scenes,
        first,
        second,
        studio,
        program,
        clock,
        composed,
        canvas,
    }
}

fn open(rig: &Rig) -> VideoCaptureOpenResult {
    let config = VideoCaptureConfig {
        frame_rate: FrameRate { num: 200, den: 1 },
        frame_queue_capacity: 4_096,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(rig.canvas.open(&rig.canvas.descriptor(), config)).expect("it opens");
    opened.session.start().unwrap();
    opened
}

/// Wait for a frame composed with `layers` layers, and return the last
/// such scene with its source count.
fn composed_with(rig: &Rig, layers: usize) -> (Scene, usize) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let found = rig
            .composed
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|(scene, _)| scene.layers.len() == layers)
            .cloned();
        if let Some(found) = found {
            return found;
        }
        assert!(
            Instant::now() < deadline,
            "no frame of {layers} layers: last {:?}",
            rig.composed.lock().unwrap().last()
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The layers in the picture of the third frame sent from now on, composed
/// for it or sent again (ADR-0429).
fn next_layers(opened: &VideoCaptureOpenResult) -> usize {
    while opened.frames.try_recv().is_ok() {}
    let mut layers = 0;
    for _ in 0..3 {
        let sent = opened.frames.recv_timeout(Duration::from_secs(30));
        let VideoFrame::Cpu { data, .. } = sent.expect("a frame").frame else {
            panic!("a CPU frame");
        };
        layers = data[0].into();
    }
    layers
}

#[test]
fn a_stinger_plays_over_the_outgoing_then_the_incoming_program() {
    let rig = rig(Transition::stinger(1_000, 500).unwrap());
    rig.program.set_stinger(Some(Arc::new(Stinger)));
    let mut opened = open(&rig);
    composed_with(&rig, 1);
    assert_eq!(next_layers(&opened), 1, "the first scene on air");

    rig.clock.set_ms(10);
    rig.studio
        .pick_scene(CanvasTarget::Both, rig.second)
        .unwrap();
    // Before the cut point: the outgoing Program under the stinger frame,
    // over the whole canvas, drawn from the last source.
    let (scene, sources) = composed_with(&rig, 2);
    let overlay = scene.layers[1];
    assert_eq!(overlay.source, sources - 1);
    assert_eq!(overlay.blend, BlendMode::Normal);
    assert_eq!((overlay.rect.x, overlay.rect.y), (0.0, 0.0));
    #[allow(clippy::cast_precision_loss)]
    let size = (CANVAS.width as f32, CANVAS.height as f32);
    assert_eq!((overlay.rect.width, overlay.rect.height), size);
    assert_eq!(next_layers(&opened), 2);

    // From the cut point on: the incoming Program under it.
    rig.clock.set_ms(610);
    composed_with(&rig, 4);
    assert_eq!(next_layers(&opened), 4);

    // Once it has played: the incoming Program alone.
    rig.clock.set_ms(1_010);
    composed_with(&rig, 3);
    assert_eq!(next_layers(&opened), 3);
    opened.session.stop().unwrap();
    // The stinger frames went over the scene, never into what it showed.
    assert_eq!(rig.canvas.shown().layers, 3);
}

#[test]
fn a_fade_and_a_stinger_without_frames_are_drawn_as_a_cut() {
    for transition in [
        Transition::fade(1_000).unwrap(),
        Transition::stinger(1_000, 500).unwrap(),
    ] {
        let rig = rig(transition);
        let mut opened = open(&rig);
        composed_with(&rig, 1);
        rig.clock.set_ms(10);
        rig.studio
            .pick_scene(CanvasTarget::Both, rig.second)
            .unwrap();
        composed_with(&rig, 3);
        assert_eq!(next_layers(&opened), 3, "{transition:?}");
        opened.session.stop().unwrap();
    }
}

#[test]
fn the_program_is_composed_and_not_the_active_scene_in_studio_mode() {
    let rig = rig(Transition::CUT);
    let mut opened = open(&rig);
    composed_with(&rig, 1);
    // In studio mode a picked scene goes to the Preview: the Program, and
    // so the recording, stays on the first scene.
    rig.studio.enter();
    rig.scenes.set_active(rig.second).unwrap();
    rig.studio
        .pick_scene(CanvasTarget::Both, rig.second)
        .unwrap();
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(next_layers(&opened), 1);
    assert_eq!(rig.program.scene(), Some(rig.first));
    // The Transition sends it to the Program.
    rig.studio.transition(CanvasTarget::Both).unwrap();
    assert_eq!(rig.program.scene(), Some(rig.second));
    composed_with(&rig, 3);
    assert_eq!(next_layers(&opened), 3);
    opened.session.stop().unwrap();
}

#[test]
fn outside_studio_mode_the_program_moves_with_a_pick_not_with_the_active_scene_alone() {
    // The studio's Program follows the scene picked through it (the
    // studio bar picks each scene the user makes active); a bare change
    // of the active scene does not move what is recorded.
    let rig = rig(Transition::CUT);
    let mut opened = open(&rig);
    composed_with(&rig, 1);
    rig.scenes.set_active(rig.second).unwrap();
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(next_layers(&opened), 1);
    assert_eq!(rig.program.scene(), Some(rig.first));
    rig.studio
        .pick_scene(CanvasTarget::Both, rig.second)
        .unwrap();
    composed_with(&rig, 3);
    assert_eq!(next_layers(&opened), 3);
    opened.session.stop().unwrap();
}

/// Identifiers are per collection (ADR-0129): from the first slot after a
/// switch on, before anything else brings the studio to the new
/// collection, the canvas composes its active scene, and never the scene
/// that has the number of the one that was on air.
#[test]
fn a_collection_switch_never_composes_the_scene_with_the_former_program_number() {
    use crate::in_memory::InMemorySceneLibrary;
    use crate::ports::scenes::SceneCollectionLibrary;
    use crate::services::scene::SceneCollections;

    let (scenes, first, second) = two_scenes();
    scenes.set_active(second).unwrap();
    let library = Arc::new(InMemorySceneLibrary::default());
    library.create(&scenes.document()).unwrap();
    // The other collection: the same scenes, the first one active, and
    // two more layers in the scene that has the Program's number.
    let color = SourceKindTag::Color.default_kind();
    for _ in 0..2 {
        scenes.add_source(second, color.clone(), None).unwrap();
    }
    scenes.set_active(first).unwrap();
    let other = library.create(&scenes.document()).unwrap();
    let collections = SceneCollections::open(library).unwrap().collections;
    let scenes = Arc::clone(collections.service());
    let rig = rig_over(scenes, (first, second), Transition::CUT);
    let mut opened = open(&rig);
    composed_with(&rig, 3);

    rig.composed.lock().unwrap().clear();
    collections.switch(&other).unwrap();
    composed_with(&rig, 1);
    let layers: Vec<usize> = rig
        .composed
        .lock()
        .unwrap()
        .iter()
        .map(|(scene, _)| scene.layers.len())
        .collect();
    assert!(!layers.contains(&5), "a scene never put on air: {layers:?}");
    assert_eq!(rig.studio.program(StudioCanvas::Pc), Some(rig.first));
    opened.session.stop().unwrap();
}

/// In studio mode an edit of the scene on air, made in the Preview (the
/// stage edits the active scene, which a Transition leaves on air too),
/// reaches the composed Program with the next Transition only, and an
/// edit made then goes on air when studio mode is left (ADR-0273).
#[test]
fn an_edit_made_in_the_preview_reaches_the_program_with_the_transition_only() {
    let rig = rig(Transition::CUT);
    let mut opened = open(&rig);
    composed_with(&rig, 1);
    rig.studio.enter();
    let color = SourceKindTag::Color.default_kind();
    rig.scenes
        .add_source(rig.first, color.clone(), None)
        .unwrap();
    rig.studio.reconcile();
    assert_eq!(next_layers(&opened), 1, "the edit stays off the Program");
    rig.studio.transition(CanvasTarget::Both).unwrap();
    composed_with(&rig, 2);
    assert_eq!(next_layers(&opened), 2, "the Transition took the edit");
    rig.scenes.add_source(rig.first, color, None).unwrap();
    assert_eq!(next_layers(&opened), 2);
    rig.studio.leave();
    composed_with(&rig, 3);
    opened.session.stop().unwrap();
}

/// A follower of the other canvas shares the studio and the stingers but
/// follows that canvas's Program, with its own stinger: a 9:16 canvas
/// composes the Mobile Program (TASK.md 5.7a).
#[test]
fn the_follower_of_the_mobile_canvas_follows_the_mobile_program_and_its_stinger() {
    let rig = rig(Transition::CUT);
    let mobile = rig.program.on(StudioCanvas::Mobile);
    assert_eq!(mobile.canvas(), StudioCanvas::Mobile);
    rig.studio
        .pick_scene(CanvasTarget::One(StudioCanvas::Mobile), rig.second)
        .unwrap();
    assert_eq!(mobile.scene(), Some(rig.second));
    assert_eq!(rig.program.scene(), Some(rig.first));
    rig.program.set_stinger(Some(Arc::new(Stinger)));
    assert!(format!("{:?}", rig.program).contains("stinger: true"));
    assert!(format!("{mobile:?}").contains("stinger: false"));
    // Set through a later follower of the same canvas, it reaches this one.
    rig.program
        .on(StudioCanvas::Mobile)
        .set_stinger(Some(Arc::new(Stinger)));
    assert!(format!("{mobile:?}").contains("stinger: true"));
    // In studio mode each canvas has its own copy of the collection.
    rig.studio.enter();
    assert!(mobile.scenes().is_some());
}

/// Removing the scene on air puts the active scene in its place in the
/// same frame: nothing else has to repair the studio first.
#[test]
fn removing_the_scene_on_air_never_leaves_a_frame_without_a_scene() {
    let rig = rig(Transition::CUT);
    rig.studio
        .pick_scene(CanvasTarget::Both, rig.second)
        .unwrap();
    let mut opened = open(&rig);
    composed_with(&rig, 3);
    rig.composed.lock().unwrap().clear();
    rig.scenes.remove_scene(rig.second).unwrap();
    composed_with(&rig, 1);
    let empty = rig
        .composed
        .lock()
        .unwrap()
        .iter()
        .filter(|(scene, _)| scene.layers.is_empty())
        .count();
    assert_eq!(empty, 0, "frames without a scene");
    assert_eq!(rig.studio.program(StudioCanvas::Pc), Some(rig.first));
    opened.session.stop().unwrap();
}
