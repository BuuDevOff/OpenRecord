use super::*;
use crate::ids::{SceneId, SourceId};
use crate::scene::ItemContent;

const PC: StudioCanvas = StudioCanvas::Pc;
const MOBILE: StudioCanvas = StudioCanvas::Mobile;

fn id(raw: u64) -> SceneItemId {
    SceneItemId::from_raw(raw)
}

fn camera(raw: u64) -> SceneItem {
    SceneItem::new(id(raw), ItemContent::Source(SourceId::from_raw(100)))
}

fn made_for(raw: u64, other: u64) -> SceneItem {
    SceneItem {
        stands_for: Some(id(other)),
        ..camera(raw)
    }
}

fn named(raw: u64, name: &str) -> SceneItem {
    SceneItem {
        name: Some(name.into()),
        ..camera(raw)
    }
}

fn group(raw: u64, members: Vec<SceneItem>) -> SceneItem {
    SceneItem::new(id(raw), ItemContent::Group(members))
}

fn scene(pc: Vec<SceneItem>, mobile: Vec<SceneItem>) -> Scene {
    Scene {
        items: pc,
        mobile_items: Some(mobile),
        ..Scene::new(SceneId::from_raw(1), "Main")
    }
}

fn paired(scene: &Scene, raw: u64) -> Option<u64> {
    let item = scene.item(id(raw)).expect("an item");
    scene.paired(item).map(SceneItemId::get)
}

#[test]
fn of_two_instances_the_one_put_on_the_other_canvas_is_the_one_shown_there() {
    // The second one, whatever the order.
    let scene = scene(vec![camera(10), camera(11)], vec![made_for(20, 11)]);
    let on = |raw| scene.item(id(raw)).unwrap();
    assert_eq!(paired(&scene, 11), Some(20));
    assert_eq!(paired(&scene, 20), Some(11));
    assert_eq!(paired(&scene, 10), None);
    assert!(scene.is_shown_on(MOBILE, on(11)));
    assert!(!scene.is_shown_on(MOBILE, on(10)));
    assert_eq!(scene.counterparts(MOBILE, on(11)), [id(20)]);
    assert_eq!(scene.counterparts(MOBILE, on(10)), []);
    assert_eq!(scene.counterparts(PC, on(20)), [id(11)]);
}

#[test]
fn the_link_holds_from_either_canvas_and_through_another_order() {
    let scene = scene(
        vec![camera(10), camera(11), made_for(12, 20)],
        vec![made_for(22, 10), camera(20), made_for(21, 11)],
    );
    let pairs = [10, 11, 12].map(|raw| paired(&scene, raw));
    assert_eq!(pairs, [Some(22), Some(21), Some(20)]);
}

#[test]
fn instances_without_a_link_pair_by_name_then_in_order() {
    let scene = scene(
        vec![camera(10), named(11, "Face"), camera(12)],
        vec![named(20, "Face"), camera(21), named(22, "Hands")],
    );
    let pairs = [10, 11, 12].map(|raw| paired(&scene, raw));
    assert_eq!(pairs, [Some(21), Some(20), Some(22)]);
}

#[test]
fn a_link_to_an_item_that_is_gone_or_shows_something_else_is_no_link() {
    let gone = scene(vec![camera(10)], vec![made_for(20, 99)]);
    assert_eq!(paired(&gone, 10), Some(20));
    let screen = SceneItem {
        content: ItemContent::Source(SourceId::from_raw(101)),
        ..camera(10)
    };
    let other = scene(vec![screen], vec![made_for(20, 10)]);
    assert_eq!(paired(&other, 10), None);
}

#[test]
fn an_item_pairs_once() {
    let scene = scene(
        vec![camera(10)],
        vec![made_for(20, 10), made_for(21, 10), camera(22)],
    );
    assert_eq!(paired(&scene, 20), Some(10));
    assert_eq!(paired(&scene, 21), None);
    assert_eq!(paired(&scene, 22), None);
}

#[test]
fn following_every_instance_is_on_both_and_stands_for_itself_only() {
    let scene = Scene {
        items: vec![camera(10), camera(11)],
        ..Scene::new(SceneId::from_raw(1), "Main")
    };
    for item in &scene.items {
        assert!(scene.is_shown_on(MOBILE, item));
        assert_eq!(scene.counterparts(MOBILE, item), [item.id]);
        assert_eq!(scene.paired(item), None);
    }
}

#[test]
fn a_group_goes_by_the_instances_it_holds() {
    let scene = scene(
        vec![camera(10), group(11, vec![camera(12)])],
        vec![camera(20), group(21, vec![made_for(22, 12)])],
    );
    let on = |raw| scene.item(id(raw)).unwrap();
    assert_eq!(scene.counterparts(MOBILE, on(11)), [id(21)]);
    assert_eq!(scene.counterparts(MOBILE, on(10)), [id(20)]);
}
