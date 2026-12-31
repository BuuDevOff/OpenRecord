//! A program canvas with a transition composer that follows a studio
//! canvas's Program: a fade or a wipe reaches the transition composer
//! with both scenes over one source list until it ends, a stinger never
//! does, and a failed mix is a cut (TASK.md 5.7b, ADR-0260).

use std::sync::Mutex;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_domain::ids::SceneId;
use openrecord_domain::source::SourceKindTag;
use openrecord_domain::studio::{CanvasTarget, StudioCanvas, Transition};
use openrecord_media_core::Timestamp;

use super::*;
use crate::ports::compositor::{
    ProgramTransition, StingerMoment, StingerOverlay, TransitionComposer,
};
use crate::services::studio::StudioService;

const CANVAS: CanvasFormat = crate::services::program_output::fakes::CANVAS;

/// Media time set by the test.
#[derive(Debug, Default)]
pub(super) struct Clock(Mutex<i64>);

impl Clock {
    pub(super) fn set_ms(&self, ms: i64) {
        *self.0.lock().unwrap() = ms * 1_000_000;
    }
}

impl MediaClock for Clock {
    fn now(&self) -> Timestamp {
        Timestamp::from_nanos(*self.0.lock().unwrap())
    }
}

/// What the composer was asked.
#[derive(Debug, Clone)]
pub(super) enum Call {
    /// One scene.
    Scene(Scene),
    /// A transition frame.
    Mix {
        from: Scene,
        to: Scene,
        transition: Transition,
        start: Timestamp,
        pts: Timestamp,
        sources: usize,
    },
}

pub(super) type Calls = Arc<Mutex<Vec<Call>>>;

#[derive(Debug)]
struct Mixer {
    calls: Calls,
    fails: bool,
}

fn blank(pts: Timestamp) -> VideoFrame {
    let size = (CANVAS.width * CANVAS.height * 3 / 2) as usize;
    VideoFrame::Cpu {
        format: CANVAS.pixel_format,
        width: CANVAS.width,
        height: CANVAS.height,
        stride: CANVAS.width,
        data: Arc::from(vec![128_u8; size].into_boxed_slice()),
        color_space: CANVAS.color_space,
        pts,
    }
}

impl SceneComposer for Mixer {
    fn canvas(&self) -> CanvasFormat {
        CANVAS
    }

    fn compose(
        &mut self,
        scene: &Scene,
        _sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        self.calls.lock().unwrap().push(Call::Scene(scene.clone()));
        Ok(blank(pts))
    }
}

impl TransitionComposer for Mixer {
    fn compose_transition(
        &mut self,
        frame: &ProgramTransition<'_>,
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        self.calls.lock().unwrap().push(Call::Mix {
            from: frame.from.clone(),
            to: frame.to.clone(),
            transition: frame.transition,
            start: frame.start,
            pts,
            sources: sources.len(),
        });
        if self.fails {
            return Err(CompositorError::Unsupported("no mixing here".into()));
        }
        Ok(blank(pts))
    }
}

/// A one-second stinger cutting at 500 ms, of one blank frame.
pub(super) struct Stinger;

impl StingerOverlay for Stinger {
    fn moment(&self, start: Timestamp, now: Timestamp) -> Result<StingerMoment, CompositorError> {
        let elapsed = now.as_nanos().unwrap() - start.as_nanos().unwrap();
        Ok(StingerMoment {
            overlay: (elapsed < 1_000_000_000).then(|| blank(now)),
            incoming: elapsed >= 500_000_000,
        })
    }
}

struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _path: &std::path::Path) -> Result<VideoFrame, String> {
        Err("No images here.".into())
    }
}

pub(super) struct Rig {
    pub(super) second: SceneId,
    pub(super) studio: Arc<StudioService>,
    pub(super) program: FollowedProgram,
    pub(super) clock: Arc<Clock>,
    pub(super) calls: Calls,
    pub(super) canvas: ProgramCanvas,
}

/// A scene of one colour on air, a second of three, a studio over them
/// with `transition`, and a canvas following the PC Program that mixes
/// with a transition composer, failing when `fails`.
fn rig(transition: Transition, fails: bool) -> Rig {
    let (scenes, second) = two_scenes();
    rig_over(&Arc::new(scenes), second, transition, fails)
}

/// An active scene of one colour, then a second of three, returned.
pub(super) fn two_scenes() -> (SceneService, SceneId) {
    let scenes = SceneService::in_memory();
    let color = SourceKindTag::Color.default_kind();
    let first = scenes.add_scene(Some("First")).unwrap();
    scenes.set_active(first).unwrap();
    scenes.add_source(first, color.clone(), None).unwrap();
    let second = scenes.add_scene(Some("Second")).unwrap();
    for _ in 0..3 {
        scenes.add_source(second, color.clone(), None).unwrap();
    }
    (scenes, second)
}

pub(super) fn rig_over(
    scenes: &Arc<SceneService>,
    second: SceneId,
    transition: Transition,
    fails: bool,
) -> Rig {
    let studio = Arc::new(StudioService::new(Arc::clone(scenes)));
    studio.set_canvas_transition(CanvasTarget::Both, transition);
    let program = FollowedProgram::new(Arc::clone(&studio), StudioCanvas::Pc);
    let clock = Arc::new(Clock::default());
    let calls = Calls::default();
    let made = Arc::clone(&calls);
    let canvas = ProgramCanvas::new(
        Arc::clone(scenes),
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
        Arc::clone(&clock) as Arc<dyn MediaClock>,
    )
    .with_program(program.clone())
    .with_transitions(Arc::new(move |_| {
        Ok(Box::new(Mixer {
            calls: Arc::clone(&made),
            fails,
        }) as Box<dyn TransitionComposer>)
    }));
    Rig {
        second,
        studio,
        program,
        clock,
        calls,
        canvas,
    }
}

pub(super) fn open(rig: &Rig) -> VideoCaptureOpenResult {
    let config = VideoCaptureConfig {
        frame_rate: FrameRate { num: 200, den: 1 },
        frame_queue_capacity: 4_096,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(rig.canvas.open(&rig.canvas.descriptor(), config)).expect("it opens");
    opened.session.start().unwrap();
    opened
}

/// Forget the calls so far, then wait for `count` more and return them.
fn next_calls(rig: &Rig, count: usize) -> Vec<Call> {
    rig.calls.lock().unwrap().clear();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let calls = rig.calls.lock().unwrap().clone();
        if calls.len() >= count {
            return calls;
        }
        assert!(Instant::now() < deadline, "only {} calls", calls.len());
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Wait for `count` more frames of `opened`, and return the calls made
/// meanwhile: none for a scene that stands still (ADR-0429).
pub(super) fn calls_of_frames(
    rig: &Rig,
    opened: &VideoCaptureOpenResult,
    count: usize,
) -> Vec<Call> {
    let from = opened.frames.len();
    rig.calls.lock().unwrap().clear();
    let deadline = Instant::now() + Duration::from_secs(30);
    while opened.frames.len() < from + count {
        assert!(Instant::now() < deadline, "only {}", opened.frames.len());
        std::thread::sleep(Duration::from_millis(2));
    }
    rig.calls.lock().unwrap().clone()
}

/// Wait until a call passes `found`, and return it.
pub(super) fn call_where(rig: &Rig, found: impl Fn(&Call) -> bool) -> Call {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let call = rig
            .calls
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|c| found(c))
            .cloned();
        if let Some(call) = call {
            return call;
        }
        assert!(
            Instant::now() < deadline,
            "no such call: last {:?}",
            rig.calls.lock().unwrap().last()
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

pub(super) fn is_scene_of(call: &Call, layers: usize) -> bool {
    matches!(call, Call::Scene(scene) if scene.layers.len() == layers)
}

fn ms(ms: i64) -> Timestamp {
    Timestamp::from_nanos(ms * 1_000_000)
}

#[test]
fn a_fade_reaches_the_transition_composer_with_both_scenes_until_it_ends() {
    let fade = Transition::fade(1_000).unwrap();
    let rig = rig(fade, false);
    let mut opened = open(&rig);
    call_where(&rig, |call| is_scene_of(call, 1));

    rig.clock.set_ms(10);
    rig.studio
        .pick_scene(CanvasTarget::Both, rig.second)
        .unwrap();
    call_where(&rig, |call| matches!(call, Call::Mix { .. }));
    rig.clock.set_ms(510);
    call_where(
        &rig,
        |call| matches!(call, Call::Mix { pts, .. } if *pts == ms(510)),
    );
    // Every frame of the fade is a mix, never one scene alone: the
    // outgoing scene keeps its source open and its one layer.
    for call in next_calls(&rig, 20) {
        let Call::Mix {
            from,
            to,
            transition,
            start,
            pts,
            sources,
        } = call
        else {
            panic!("a frame of one scene during the fade: {call:?}");
        };
        assert_eq!(from.layers.len(), 1);
        assert_eq!(to.layers.len(), 3);
        assert_eq!(transition, fade);
        assert_eq!(start, ms(10));
        assert_eq!(pts, ms(510));
        // One source list for both scenes, each layer naming one in it.
        assert_eq!(sources, 4);
        for layer in from.layers.iter().chain(&to.layers) {
            assert!(layer.source < sources);
        }
    }
    // What the canvas shows is the incoming scene.
    assert_eq!(rig.canvas.shown().layers, 3);

    // Once it ends: the incoming scene alone.
    rig.clock.set_ms(1_010);
    call_where(&rig, |call| is_scene_of(call, 3));
    for call in calls_of_frames(&rig, &opened, 5) {
        assert!(is_scene_of(&call, 3), "{call:?}");
    }
    opened.session.stop().unwrap();
}

#[test]
fn a_wipe_reaches_it_and_a_stinger_never_does() {
    let wiping = rig(Transition::wipe(1_000).unwrap(), false);
    let mut opened = open(&wiping);
    call_where(&wiping, |call| is_scene_of(call, 1));
    wiping.clock.set_ms(10);
    wiping
        .studio
        .pick_scene(CanvasTarget::Both, wiping.second)
        .unwrap();
    let call = call_where(&wiping, |call| matches!(call, Call::Mix { .. }));
    assert!(
        matches!(call, Call::Mix { transition, .. } if transition == Transition::wipe(1_000).unwrap())
    );
    opened.session.stop().unwrap();

    let stinging = rig(Transition::stinger(1_000, 500).unwrap(), false);
    stinging.program.set_stinger(Some(Arc::new(Stinger)));
    let mut opened = open(&stinging);
    call_where(&stinging, |call| is_scene_of(call, 1));
    stinging.clock.set_ms(10);
    stinging
        .studio
        .pick_scene(CanvasTarget::Both, stinging.second)
        .unwrap();
    // The stinger frame over the outgoing scene, then the incoming one.
    call_where(&stinging, |call| is_scene_of(call, 2));
    stinging.clock.set_ms(610);
    call_where(&stinging, |call| is_scene_of(call, 4));
    stinging.clock.set_ms(1_010);
    call_where(&stinging, |call| is_scene_of(call, 3));
    // Not one mix since the canvas opened.
    assert!(!stinging
        .calls
        .lock()
        .unwrap()
        .iter()
        .any(|call| matches!(call, Call::Mix { .. })));
    opened.session.stop().unwrap();
}

#[test]
fn a_mix_that_fails_is_drawn_as_a_cut() {
    let rig = rig(Transition::fade(1_000).unwrap(), true);
    let mut opened = open(&rig);
    call_where(&rig, |call| is_scene_of(call, 1));
    rig.clock.set_ms(10);
    rig.studio
        .pick_scene(CanvasTarget::Both, rig.second)
        .unwrap();
    rig.clock.set_ms(300);
    call_where(
        &rig,
        |call| matches!(call, Call::Mix { pts, .. } if *pts == ms(300)),
    );
    // Each failed mix is followed by the incoming scene alone, and that
    // frame is delivered.
    let calls = next_calls(&rig, 10);
    for pair in calls.windows(2) {
        if let [Call::Mix { .. }, next] = pair {
            assert!(is_scene_of(next, 3), "{next:?}");
        }
    }
    opened.session.stop().unwrap();
    let delivered: Vec<_> = opened.frames.try_iter().collect();
    // Stamped with its slot, begun a little before.
    assert!(delivered.iter().any(|frame| {
        let at = frame.capture_pts.as_nanos().unwrap();
        (250_000_001..=300_000_000).contains(&at)
    }));
}

/// Identifiers are per collection (ADR-0129): a switch made while a fade
/// plays ends the fade, even when the new active scene has the number of
/// the scene that was coming, which leaves the Program's number as it was.
/// The scene that has the number of the one going out was never on air.
#[test]
fn a_collection_switched_during_a_fade_mixes_no_scene_of_the_new_one() {
    use crate::in_memory::InMemorySceneLibrary;
    use crate::ports::scenes::SceneCollectionLibrary;
    use crate::services::scene::SceneCollections;

    let (scenes, second) = two_scenes();
    let first = scenes.active().unwrap();
    let library = Arc::new(InMemorySceneLibrary::default());
    library.create(&scenes.document()).unwrap();
    // The other collection: the same numbers, two layers in the scene
    // that goes out and four in the one coming, which is active there.
    let color = SourceKindTag::Color.default_kind();
    scenes.add_source(first, color.clone(), None).unwrap();
    scenes.add_source(second, color, None).unwrap();
    scenes.set_active(second).unwrap();
    let other = library.create(&scenes.document()).unwrap();
    let collections = SceneCollections::open(library).unwrap().collections;
    let rig = rig_over(
        collections.service(),
        second,
        Transition::fade(1_000).unwrap(),
        false,
    );
    let mut opened = open(&rig);
    call_where(&rig, |call| is_scene_of(call, 1));
    rig.clock.set_ms(10);
    rig.studio.pick_scene(CanvasTarget::Both, second).unwrap();
    call_where(&rig, |call| matches!(call, Call::Mix { .. }));

    collections.switch(&other).unwrap();
    call_where(&rig, |call| is_scene_of(call, 4));
    // A canvas that starts now does not play the former change either.
    rig.calls.lock().unwrap().clear();
    let mut late = open(&rig);
    call_where(&rig, |call| is_scene_of(call, 4));
    for call in calls_of_frames(&rig, &late, 20) {
        assert!(is_scene_of(&call, 4), "{call:?}");
    }
    let mixed_new = rig.calls.lock().unwrap().iter().any(|call| {
        matches!(call, Call::Mix { from, to, .. } if from.layers.len() == 2 || to.layers.len() == 4)
    });
    assert!(!mixed_new);
    late.session.stop().unwrap();
    opened.session.stop().unwrap();
}

/// Two scenes of one colour source, 0 and 60 pixels from the left of the
/// stage, the second moved to with a motion.
fn moving(motion: Transition) -> Rig {
    let scenes = SceneService::in_memory();
    let first = scenes.add_scene(Some("First")).unwrap();
    scenes.set_active(first).unwrap();
    let kind = SourceKindTag::Color.default_kind();
    let (source, item) = scenes.add_source(first, kind, None).unwrap();
    let place = |scene, item, x| {
        let mut transform = scenes.snapshot().item(scene, item).unwrap().transform;
        transform.position.x = x;
        scenes
            .set_item_transform(scene, item, transform, None)
            .unwrap();
    };
    place(first, item, 0.0);
    let second = scenes.add_scene(Some("Second")).unwrap();
    let item = scenes.place_source(second, source).unwrap();
    place(second, item, 60.0);
    scenes.set_active(first).unwrap();
    rig_over(&Arc::new(scenes), second, motion, false)
}

#[test]
fn a_motion_is_one_scene_whose_source_moves_and_turns_back_without_a_jump() {
    let motion = openrecord_domain::studio::Motion {
        easing: openrecord_domain::studio::Easing::Linear,
        ..Default::default()
    };
    let rig = moving(Transition::motion(1_000, motion).unwrap());
    let mut opened = open(&rig);
    let left = |call: &Call| match call {
        Call::Scene(scene) if scene.layers.len() == 1 => scene.layers[0].rect.x,
        other => panic!("not one source: {other:?}"),
    };
    let start = left(&call_where(&rig, |_| true));
    let at = |x: f32| {
        let found = |call: &Call| (left(call) - x).abs() < 0.01;
        call_where(&rig, found);
    };
    rig.clock.set_ms(10);
    let first = rig.studio.program(StudioCanvas::Pc).unwrap();
    rig.studio
        .pick_scene(CanvasTarget::Both, rig.second)
        .unwrap();
    // The first frame of the motion is stamped 10 ms.
    calls_of_frames(&rig, &opened, 5);
    rig.clock.set_ms(510);
    at(start + 30.0);
    // Back from there: the same place on the first frame.
    rig.studio.pick_scene(CanvasTarget::Both, first).unwrap();
    for call in calls_of_frames(&rig, &opened, 10) {
        assert!((left(&call) - start - 30.0).abs() < 0.01, "{call:?}");
    }
    rig.clock.set_ms(1_010);
    at(start + 15.0);
    rig.clock.set_ms(1_510);
    at(start);
    // Then the scene stands still, and is not composed at each slot.
    calls_of_frames(&rig, &opened, 5);
    assert!(calls_of_frames(&rig, &opened, 20).len() <= 2);
    opened.session.stop().unwrap();
}
