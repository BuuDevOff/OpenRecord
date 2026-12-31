//! Tests of the timelines: where an item is at each time, and what is
//! refused.

use super::*;
use crate::canvas::Size;
use crate::ids::{SceneId, SceneItemId, SourceId};
use crate::scene::{
    render_list_played, render_list_with_effects, Alignment, Bounds, BoundsFit, Scene,
    SceneCollection, SceneError,
};
use crate::source::{Source, SourceKind};

fn key(at_ms: u32, x: f32) -> Keyframe {
    Keyframe {
        offset: Vec2::new(x, 0.0),
        ..Keyframe::at_rest(at_ms)
    }
}

fn timeline(keys: Vec<Keyframe>) -> Timeline {
    Timeline {
        keys,
        easing: Easing::Linear,
        ..Timeline::new()
    }
}

fn x_at(timeline: &Timeline, ms: f64) -> Option<f32> {
    timeline.at(ms).map(|place| place.offset.x)
}

#[test]
fn an_item_goes_through_its_keys_and_ends_at_its_own_place() {
    let two = timeline(vec![key(0, -200.0), key(500, 200.0)]);
    for (ms, x) in [
        (0.0, Some(-200.0)),
        (250.0, Some(0.0)),
        (500.0, Some(200.0)),
        (750.0, Some(100.0)),
        (1000.0, None),
        (-1.0, None),
    ] {
        assert_eq!(x_at(&two, ms), x, "{ms}");
    }
    // Without a key at the start it leaves from its own place.
    let one = timeline(vec![key(500, 200.0)]);
    assert_eq!(x_at(&one, 0.0), Some(0.0));
    assert_eq!(x_at(&one, 250.0), Some(100.0));
    assert_eq!(x_at(&timeline(Vec::new()), 10.0), None);
}

#[test]
fn one_that_repeats_starts_again() {
    let again = Timeline {
        repeats: true,
        ..timeline(vec![key(500, 200.0)])
    };
    assert_eq!(x_at(&again, 1000.0), Some(0.0));
    assert_eq!(x_at(&again, 10_250.0), Some(100.0));
    assert!(again.plays_at(1e9));
}

/// An item with the timeline `line`, at `transform`.
fn item(transform: Transform, line: Timeline) -> SceneItem {
    let content = ItemContent::Source(SourceId::from_raw(1));
    let mut item = SceneItem::new(SceneItemId::from_raw(3), content);
    item.transform = transform;
    item.timeline = Some(line);
    item
}

#[test]
fn a_key_is_told_from_the_item_s_own_place_with_bounds_or_without() {
    let line = timeline(vec![Keyframe {
        size: 0.5,
        turn_deg: 720.0,
        opacity: 0.25,
        ..key(0, 40.0)
    }]);
    let bounded = Transform {
        position: Vec2::new(100.0, 7.0),
        scale: Vec2::new(-2.0, 3.0),
        bounds: Some(Bounds {
            size: Vec2::new(800.0, 600.0),
            fit: BoundsFit::Contain,
            align: Alignment::Center,
        }),
        ..Transform::IDENTITY
    };
    let mut item = item(bounded, line);
    item.opacity = 0.5;
    let moved = item.played(0.0).unwrap();
    assert_eq!(moved.transform.position, Vec2::new(140.0, 7.0));
    assert_eq!(moved.transform.scale, Vec2::new(-1.0, 1.5));
    assert_eq!(
        moved.transform.bounds.unwrap().size,
        Vec2::new(400.0, 300.0)
    );
    assert!((moved.opacity - 0.125).abs() < 1e-6);
    // Two whole turns on the way back.
    let half = item.played(500.0).unwrap();
    assert!((half.transform.rotation_deg - 360.0).abs() < 1e-3);
    assert_eq!(item.played(1000.0), None);
}

#[test]
fn a_timeline_keeps_its_way_when_the_item_leaves_its_group() {
    let line = || {
        timeline(vec![Keyframe {
            turn_deg: 450.0,
            size: 2.0,
            ..key(0, 100.0)
        }])
    };
    let place = Transform {
        position: Vec2::new(30.0, 20.0),
        rotation_deg: 10.0,
        ..Transform::IDENTITY
    };
    for scale in [Vec2::new(2.0, 2.0), Vec2::new(-0.5, 0.5)] {
        let group = Transform {
            position: Vec2::new(500.0, 300.0),
            rotation_deg: 90.0,
            scale,
            ..Transform::IDENTITY
        };
        let inside = item(place, line());
        let outside = inside
            .moved_by(|transform| transform.leave_group(&group))
            .unwrap();
        for ms in [0.0, 300.0, 800.0] {
            let content = (100.0, 50.0);
            let within = inside.played(ms).unwrap().transform.matrix(content);
            let alone = outside.played(ms).unwrap().transform.matrix(content);
            let within = group.group_matrix().compose(within);
            assert!(within.approx_eq(alone, 1e-2), "{within:?} {alone:?}");
        }
    }
}

#[test]
fn a_key_takes_the_place_of_the_one_at_its_time() {
    let mut line = timeline(vec![key(100, 1.0), key(300, 3.0)]);
    assert_eq!(line.insert(key(200, 2.0)), 1);
    assert_eq!(line.insert(key(300, 4.0)), 2);
    let places: Vec<f32> = line.keys.iter().map(|key| key.offset.x).collect();
    assert_eq!(places, [1.0, 2.0, 4.0]);
}

/// A scene with a group of one source, the group and the source each with
/// the timeline given.
fn collection(
    group: Option<Timeline>,
    member: Option<Timeline>,
) -> Result<SceneCollection, SceneError> {
    let source = Source::new(
        SourceId::from_raw(1),
        "Color",
        SourceKind::Color {
            rgba: 0,
            size: Size::new(100, 100),
        },
    );
    let content = ItemContent::Source(SourceId::from_raw(1));
    let mut inside = SceneItem::new(SceneItemId::from_raw(3), content);
    inside.timeline = member;
    let content = ItemContent::Group(vec![inside]);
    let mut around = SceneItem::new(SceneItemId::from_raw(4), content);
    around.timeline = group;
    let mut scene = Scene::new(SceneId::from_raw(2), "Scene");
    scene.items = vec![around];
    SceneCollection::from_parts("Test".into(), vec![source], vec![scene])
}

#[test]
fn a_group_and_its_member_move_together_in_the_render_list() {
    let line = |x| Some(timeline(vec![key(0, x)]));
    let all = collection(line(1000.0), line(10.0)).unwrap();
    let canvas = Size::new(1920, 1080);
    let scene = SceneId::from_raw(2);
    let played = |clock: &dyn Fn(&SceneItem) -> Option<f64>| {
        let laid = render_list_played(&all, scene, canvas, &|_| None, clock).unwrap();
        laid.0.layers[0].transform.tx
    };
    assert!((played(&|_| Some(0.0)) - 1010.0).abs() < 1e-6);
    let member_only = |item: &SceneItem| (item.id.get() == 3).then_some(500.0);
    assert!((played(&member_only) - 5.0).abs() < 1e-6);
    let rest = render_list_with_effects(&all, scene, canvas, &|_| None).unwrap();
    let ended = render_list_played(&all, scene, canvas, &|_| None, &|_| Some(1000.0));
    assert_eq!(ended.unwrap(), rest);
}

#[test]
fn what_is_no_timeline_is_refused() {
    let refused = |line: Timeline| match collection(None, Some(line)) {
        Err(SceneError::InvalidTimeline(problem)) => problem,
        other => panic!("{other:?}"),
    };
    let long = |length_ms| Timeline {
        length_ms,
        ..timeline(Vec::new())
    };
    assert_eq!(refused(long(0)), TimelineProblem::Length);
    assert_eq!(refused(long(600_001)), TimelineProblem::Length);
    for keys in [
        vec![key(1000, 0.0)],
        vec![key(200, 0.0), key(100, 0.0)],
        vec![key(100, 0.0), key(100, 1.0)],
    ] {
        assert_eq!(refused(timeline(keys)), TimelineProblem::Order);
    }
    for wrong in [
        key(0, f32::NAN),
        key(0, 1e6),
        Keyframe {
            size: 10.5,
            ..key(0, 0.0)
        },
        Keyframe {
            opacity: -0.1,
            ..key(0, 0.0)
        },
        Keyframe {
            turn_deg: f32::INFINITY,
            ..key(0, 0.0)
        },
    ] {
        assert_eq!(refused(timeline(vec![wrong])), TimelineProblem::Value);
    }
    let many = (0..65).map(|at| key(at, 0.0)).collect();
    assert_eq!(refused(timeline(many)), TimelineProblem::TooManyKeys);
    let faded = timeline(vec![Keyframe {
        opacity: 0.5,
        ..key(0, 0.0)
    }]);
    assert!(collection(None, Some(faded.clone())).is_ok());
    assert_eq!(
        collection(Some(faded), None),
        Err(SceneError::InvalidTimeline(TimelineProblem::NotASource))
    );
}
