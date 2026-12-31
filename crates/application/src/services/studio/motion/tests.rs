//! Tests of the stage of a motion, driven by a track over a real studio as
//! a view drives it.

use openrecord_domain::canvas::Size;
use openrecord_domain::scene::{render_list_with_effects, PointF, Vec2};
use openrecord_domain::source::SourceKind;
use openrecord_domain::studio::{CanvasTarget, Easing, Motion, StudioCanvas};

use super::*;
use crate::services::scene::playback::PlayClock;
use crate::services::scene::SceneService;
use crate::services::studio::{ProgramFrame, ProgramTrack, StudioService};

const STAGE: Size = Size::new(1920, 1080);

/// A view of the PC Program over three scenes that show one source at 0, at
/// 1000 and, 500 lower, at 0.
struct View {
    scenes: Arc<SceneService>,
    studio: StudioService,
    track: ProgramTrack,
    stage: MotionStage,
    ids: [SceneId; 3],
    now: i64,
    /// The outgoing scene of the last frame, if it had one.
    outgoing: Option<LaidOut>,
}

fn linear(ms: u32, delay_ms: u32) -> Transition {
    let motion = Motion {
        easing: Easing::Linear,
        delay_ms,
        ..Motion::default()
    };
    Transition::motion(ms, motion).unwrap()
}

fn view(transition: Transition) -> View {
    let scenes = Arc::new(SceneService::in_memory());
    let ids = ["One", "Two", "Three"].map(|name| scenes.add_scene(Some(name)).unwrap());
    let kind = SourceKind::Color {
        rgba: u32::MAX,
        size: Size::new(100, 100),
    };
    let (source, first) = scenes.add_source(ids[0], kind, None).unwrap();
    for (scene, x, y) in [(ids[1], 1000.0, 0.0), (ids[2], 0.0, 500.0)] {
        let item = scenes.place_source(scene, source).unwrap();
        let mut transform = scenes.snapshot().item(scene, item).unwrap().transform;
        transform.position = Vec2::new(x, y);
        scenes
            .set_item_transform(scene, item, transform, None)
            .unwrap();
    }
    let mut transform = scenes.snapshot().item(ids[0], first).unwrap().transform;
    transform.position = Vec2::ZERO;
    scenes
        .set_item_transform(ids[0], first, transform, None)
        .unwrap();
    scenes.set_active(ids[0]).unwrap();
    let studio = StudioService::new(Arc::clone(&scenes));
    studio.set_transition(transition);
    let track = ProgramTrack::new(StudioCanvas::Pc, &studio);
    View {
        scenes,
        studio,
        track,
        stage: MotionStage::default(),
        ids,
        now: 0,
        outgoing: None,
    }
}

impl View {
    /// The frame `ms` after the last one.
    fn after(&mut self, ms: i64) -> Layout {
        self.now += ms * 1_000_000;
        let now = Timestamp::from_nanos(self.now);
        let (track, studio) = (&mut self.track, &self.studio);
        let (frame, on_air) = studio.on_air(StudioCanvas::Pc, || track.frame(studio, now));
        let laid = |scene| {
            let size = |_| None;
            (
                scene,
                render_list_with_effects(&on_air.scenes, scene, STAGE, &size).unwrap(),
            )
        };
        match frame {
            ProgramFrame::Empty => panic!("a scene is on air"),
            ProgramFrame::Scene(scene) => self.stage.direct(&on_air, None, laid(scene), None),
            ProgramFrame::Transition {
                from,
                to,
                transition,
                start,
            } => {
                let playing = Playing {
                    from,
                    to,
                    transition,
                    start,
                    now,
                };
                let mut other = laid(from).1;
                let drawn = self
                    .stage
                    .direct(&on_air, Some(&playing), laid(to), Some(&mut other));
                self.outgoing = Some(other);
                drawn
            }
        }
    }

    fn pick(&self, scene: usize) {
        self.studio
            .pick_scene(CanvasTarget::Both, self.ids[scene])
            .unwrap();
    }
}

/// Where the one layer of `list` is.
fn place(list: &RenderList) -> (f64, f64) {
    assert_eq!(list.layers.len(), 1);
    let at = list.layers[0].transform.apply(PointF::new(0.0, 0.0));
    (at.x, at.y)
}

fn assert_at(layout: &Layout, x: f64, y: f64) {
    let at = place(layout.list());
    assert!(
        (at.0 - x).abs() < 0.01 && (at.1 - y).abs() < 0.01,
        "{at:?} is not ({x}, {y})"
    );
}

#[test]
fn a_source_goes_from_its_place_to_the_other_after_the_delay() {
    let mut view = view(linear(1000, 200));
    assert_at(&view.after(0), 0.0, 0.0);
    view.pick(1);
    for (ms, x) in [(10, 0.0), (190, 0.0), (10, 0.0), (250, 250.0), (740, 990.0)] {
        assert_at(&view.after(ms), x, 0.0);
    }
    let end = view.after(10);
    assert!(matches!(end, Layout::Rest(..)), "{end:?}");
    assert_at(&end, 1000.0, 0.0);
}

#[test]
fn a_change_of_mind_goes_on_from_the_place_shown() {
    let mut view = view(linear(1000, 200));
    view.after(0);
    view.pick(1);
    view.after(1);
    assert_at(&view.after(600), 400.0, 0.0);
    // To a third scene: from there, and without waiting again.
    view.pick(2);
    assert_at(&view.after(0), 400.0, 0.0);
    assert_at(&view.after(500), 200.0, 250.0);
    // Back to the second one, then back again at once.
    view.pick(1);
    assert_at(&view.after(0), 200.0, 250.0);
    view.pick(2);
    assert_at(&view.after(0), 200.0, 250.0);
    assert_at(&view.after(500), 100.0, 375.0);
    assert_at(&view.after(500), 0.0, 500.0);
    // One that is over waits as asked.
    view.pick(0);
    view.after(0);
    assert_at(&view.after(200), 0.0, 500.0);
}

#[test]
fn a_fade_that_ends_a_motion_leaves_from_the_place_shown() {
    let mut view = view(linear(1000, 0));
    view.after(0);
    view.pick(1);
    view.after(0);
    view.after(300);
    view.studio.set_transition(Transition::fade(1000).unwrap());
    view.pick(2);
    for ms in [0, 400] {
        // The scene to show is at rest, the outgoing one held.
        assert_at(&view.after(ms), 0.0, 500.0);
        let (list, _) = view.outgoing.take().unwrap();
        assert!((place(&list).0 - 300.0).abs() < 0.01);
    }
    assert_eq!(view.stage.sources().count(), 1);
    // A fade from a scene at rest leaves that scene as it is.
    view.after(600);
    view.pick(0);
    view.after(0);
    assert_eq!(view.stage.sources().count(), 0);
}

#[test]
fn a_pair_of_scenes_moves_as_it_says_and_the_others_as_the_canvas() {
    let mut view = view(Transition::CUT);
    let [one, two, _] = view.ids;
    let changed =
        view.studio
            .set_pair_transition(CanvasTarget::Both, (one, two), Some(linear(1000, 0)));
    assert_eq!(changed, Ok(true));
    view.after(0);
    view.pick(1);
    view.after(0);
    assert_at(&view.after(250), 250.0, 0.0);
    // The way back is the canvas's: a cut.
    view.pick(0);
    assert_at(&view.after(0), 0.0, 0.0);
}

#[test]
fn a_removed_scene_ends_its_motion() {
    let mut view = view(linear(1000, 0));
    view.after(0);
    view.pick(1);
    view.after(0);
    view.after(500);
    view.scenes.remove_scene(view.ids[1]).unwrap();
    let shown = view.after(10);
    assert!(matches!(shown, Layout::Rest(..)), "{shown:?}");
}

#[test]
fn another_collection_forgets_what_was_shown() {
    let mut view = view(linear(1000, 0));
    view.after(0);
    let laid = {
        let scenes = view.scenes.snapshot();
        render_list_with_effects(&scenes, view.ids[1], STAGE, &|_| None).unwrap()
    };
    let now = Timestamp::from_nanos(0);
    let playing = Playing {
        from: view.ids[0],
        to: view.ids[1],
        transition: linear(1000, 0),
        start: now,
        now,
    };
    let on_air = CollectionOnAir {
        scenes: view.scenes.snapshot(),
        opened: 7,
        copy: 0,
        clock: PlayClock::new(std::time::Instant::now(), Vec::new(), Arc::default()),
    };
    // Nothing to leave from: the scene, at once.
    let shown = view
        .stage
        .direct(&on_air, Some(&playing), (view.ids[1], laid), None);
    assert_at(&shown, 1000.0, 0.0);
}
