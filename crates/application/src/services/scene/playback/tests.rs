//! Tests of when timelines play, through the clock a view gets for a frame.

use std::time::Duration;

use openrecord_domain::canvas::Size;
use openrecord_domain::scene::{Keyframe, Vec2};
use openrecord_domain::source::SourceKindTag;
use openrecord_domain::studio::CanvasTarget;

use super::*;
use crate::in_memory::InMemorySceneRepository;
use crate::ports::scenes::SceneCollectionRepository;
use crate::services::studio::CollectionOnAir;

const PC: StudioCanvas = StudioCanvas::Pc;

/// 200 pixels away at the start, an hour or so before the end.
fn line(on_start: bool) -> Timeline {
    Timeline {
        on_start,
        length_ms: 600_000,
        keys: vec![Keyframe {
            offset: Vec2::new(200.0, 0.0),
            ..Keyframe::at_rest(0)
        }],
        ..Timeline::new()
    }
}

/// Two scenes; the second has one item, with a timeline.
fn scenes(on_start: bool) -> (Arc<SceneService>, [SceneId; 2], SceneItemId) {
    let scenes = Arc::new(SceneService::in_memory());
    let ids = ["One", "Two"].map(|name| scenes.add_scene(Some(name)).unwrap());
    let color = SourceKindTag::Color.default_kind();
    let (_, item) = scenes.add_source(ids[1], color, None).unwrap();
    scenes
        .set_item_timeline_on(ids[1], PC, item, Some(line(on_start)))
        .unwrap();
    scenes.set_active(ids[0]).unwrap();
    (scenes, ids, item)
}

/// How far the item is from the left on the next frame of the active scene.
fn left(scenes: &SceneService) -> f64 {
    let (active, on_air) = CollectionOnAir::live(scenes);
    let laid = on_air.lay_out(active.unwrap(), Size::new(1920, 1080), &|_| None);
    laid.unwrap().0.layers[0].transform.tx
}

fn moves(scenes: &SceneService) -> bool {
    moves_on(scenes, PC)
}

fn moves_on(scenes: &SceneService, canvas: StudioCanvas) -> bool {
    let (active, on_air) = CollectionOnAir::live(scenes);
    on_air.moves(active.unwrap(), canvas)
}

#[test]
fn a_timeline_plays_when_its_scene_starts() {
    let (scenes, [_, two], item) = scenes(true);
    assert!(!moves(&scenes));
    scenes.set_active(two).unwrap();
    assert!(moves(&scenes));
    assert!(left(&scenes) > 190.0);
    // Stopped: at its own place, until it is asked for.
    scenes.play_item(two, item, false).unwrap();
    assert!(!moves(&scenes));
    assert!(left(&scenes).abs() < 1e-6);
    scenes.play_item(two, item, true).unwrap();
    assert!(moves(&scenes));
}

#[test]
fn one_on_demand_waits_to_be_asked_for() {
    let (scenes, [_, two], item) = scenes(false);
    scenes.set_active(two).unwrap();
    assert!(!moves(&scenes));
    let revision = scenes.revision();
    scenes.play_item(two, item, true).unwrap();
    assert!(left(&scenes) > 190.0);
    assert_eq!(scenes.revision(), revision, "nothing to save");
    assert!(scenes
        .play_item(two, SceneItemId::from_raw(999), true)
        .is_err());
}

#[test]
fn the_scene_the_app_starts_with_is_at_rest() {
    let (scenes, [one, two], _) = scenes(true);
    scenes.set_active(two).unwrap();
    let repository = Arc::new(InMemorySceneRepository::default());
    repository.save(&scenes.document()).unwrap();
    let again = SceneService::new(repository).unwrap();
    assert!(!moves(&again));
    again.set_active(one).unwrap();
    again.set_active(two).unwrap();
    assert!(moves(&again));
}

#[test]
fn a_timeline_ends_and_a_nested_one_counts() {
    let (scenes, [one, two], item) = scenes(true);
    scenes.add_nested_scene(one, two).unwrap();
    let collection = scenes.snapshot();
    let start = Instant::now();
    let after = |ms| {
        let now = start + Duration::from_millis(ms);
        PlayClock::new(now, vec![(one, start)], Arc::default())
    };
    assert!(after(10).moves(&collection, one, PC));
    assert!(!after(600_000).moves(&collection, one, PC));
    // It is the scene shown that starts, not the one inside.
    let inside = collection.item(two, item).unwrap();
    assert_eq!(after(10).elapsed(one, inside), Some(10.0));
    assert_eq!(after(10).elapsed(two, inside), None);
}

#[test]
fn the_timeline_is_one_entry_of_the_history() {
    let (scenes, [_, two], item) = scenes(true);
    let read = || scenes.snapshot().item(two, item).unwrap().timeline.clone();
    assert_eq!(read(), Some(line(true)));
    scenes.set_item_timeline_on(two, PC, item, None).unwrap();
    assert_eq!(read(), None);
    scenes.undo().unwrap();
    assert_eq!(read(), Some(line(true)));
}

#[test]
fn a_timeline_nobody_sees_keeps_no_picture_moving() {
    let (scenes, [_, two], item) = scenes(true);
    scenes.set_active(two).unwrap();
    assert!(moves(&scenes));
    // Hidden with its group: the scene is a still picture.
    let group = scenes.group_items(two, &[item]).unwrap();
    assert!(moves(&scenes));
    scenes.set_item_visible(two, group, false).unwrap();
    assert!(!moves(&scenes));
    scenes.set_item_visible(two, group, true).unwrap();
    scenes.set_item_visible(two, item, false).unwrap();
    assert!(!moves(&scenes));
}

#[test]
fn a_timeline_of_one_canvas_keeps_the_other_still() {
    const MOBILE: StudioCanvas = StudioCanvas::Mobile;
    let scenes = Arc::new(SceneService::in_memory());
    let [one, two] = ["One", "Two"].map(|name| scenes.add_scene(Some(name)).unwrap());
    let color = SourceKindTag::Color.default_kind();
    let only = |canvas| CanvasTarget::One(canvas);
    // A scene whose Mobile canvas has its own item, which alone moves.
    scenes.add_source(two, color.clone(), None).unwrap();
    let (_, placed) = scenes
        .add_source_to(two, only(MOBILE), color.clone(), None)
        .unwrap();
    let item = placed.mobile.unwrap();
    scenes
        .set_item_timeline_on(two, MOBILE, item, Some(line(true)))
        .unwrap();
    scenes.set_active(one).unwrap();
    scenes.set_active(two).unwrap();
    assert!(moves_on(&scenes, MOBILE));
    assert!(!moves_on(&scenes, PC), "the PC picture is still");
    // The other way round: only the PC canvas moves.
    scenes
        .set_item_timeline_on(two, MOBILE, item, None)
        .unwrap();
    let (_, placed) = scenes
        .add_source_to(two, only(PC), color.clone(), None)
        .unwrap();
    let item = placed.pc.unwrap();
    scenes
        .set_item_timeline_on(two, PC, item, Some(line(true)))
        .unwrap();
    assert!(moves_on(&scenes, PC));
    assert!(!moves_on(&scenes, MOBILE), "the Mobile picture is still");
    // Nested, each canvas still reads its own list of the scene inside.
    scenes.add_nested_scene(one, two).unwrap();
    scenes.set_active(one).unwrap();
    assert!(moves_on(&scenes, PC));
    assert!(!moves_on(&scenes, MOBILE));
}

#[test]
fn a_mobile_canvas_that_follows_moves_with_the_pc_one() {
    let (scenes, [_, two], _) = scenes(true);
    scenes.set_active(two).unwrap();
    assert!(moves_on(&scenes, PC));
    assert!(moves_on(&scenes, StudioCanvas::Mobile));
}
