//! Several selected items dragged and nudged together on the PC canvas
//! (ADR-0272), in the headless Production window of `arrange_tests`: one
//! undo entry per drag or held key, Escape undoing a drag, locked items
//! staying.

use gpui::Modifiers;

use super::super::scenes::keys::UNDO_KEYS;
use super::arrange_tests::{frames, key_down, key_up, open, tap, Opened};
use openrecord_domain::ids::{SceneId, SceneItemId};

const SCENE: SceneId = SceneId::from_raw(10);
/// A 400 x 200 colour at (100, 100).
const FIRST: SceneItemId = SceneItemId::from_raw(11);
/// A 300 x 300 colour at (1000, 500).
const SECOND: SceneItemId = SceneItemId::from_raw(12);

fn moved_by(opened: &Opened, item: SceneItemId, from: (f32, f32)) -> (f32, f32) {
    let now = opened.position(item);
    (now.0 - from.0, now.1 - from.1)
}

#[test]
fn a_press_on_one_of_several_selected_items_drags_all_of_them_as_one_entry() {
    let mut opened = open();
    opened.select(&[FIRST, SECOND]);
    opened.press_at(300.0, 200.0);
    opened.drag_to(330.0, 230.0, Modifiers::none());
    opened.drag_to(360.0, 250.0, Modifiers::none());
    opened.release_at(360.0, 250.0);
    let first = moved_by(&opened, FIRST, (100.0, 100.0));
    let second = moved_by(&opened, SECOND, (1000.0, 500.0));
    // The pointer lands on whole screen pixels; both move alike.
    assert!(
        (first.0 - second.0).abs() < 1e-3 && (first.1 - second.1).abs() < 1e-3,
        "{first:?} {second:?}"
    );
    assert!(
        (first.0 - 60.0).abs() < 2.0 && (first.1 - 50.0).abs() < 2.0,
        "{first:?}"
    );
    assert_eq!(opened.service.undo_depth(), 1);
    tap(&mut opened.cx, UNDO_KEYS[0]);
    assert_eq!(opened.position(FIRST), (100.0, 100.0));
    assert_eq!(opened.position(SECOND), (1000.0, 500.0));
}

#[test]
fn escape_puts_back_every_item_of_a_drag() {
    let mut opened = open();
    opened.select(&[FIRST, SECOND]);
    opened.press_at(300.0, 200.0);
    opened.drag_to(420.0, 260.0, Modifiers::none());
    assert_ne!(opened.position(SECOND), (1000.0, 500.0));
    tap(&mut opened.cx, "escape");
    frames(&mut opened.cx, 2);
    assert_eq!(opened.position(FIRST), (100.0, 100.0));
    assert_eq!(opened.position(SECOND), (1000.0, 500.0));
    assert_eq!(opened.service.undo_depth(), 0);
    opened.release_at(420.0, 260.0);
    assert_eq!(opened.service.undo_depth(), 0);
}

#[test]
fn a_held_arrow_key_nudges_every_unlocked_item_as_one_entry() {
    let mut opened = open();
    opened.select(&[FIRST, SECOND]);
    opened.focus_stage();
    key_down(&mut opened.cx, "right", 4);
    key_up(&mut opened.cx, "right");
    assert_eq!(opened.position(FIRST), (105.0, 100.0));
    assert_eq!(opened.position(SECOND), (1005.0, 500.0));
    key_down(&mut opened.cx, "shift-up", 1);
    key_up(&mut opened.cx, "shift-up");
    assert_eq!(opened.position(FIRST), (105.0, 80.0));
    assert_eq!(opened.service.undo_depth(), 2);
    tap(&mut opened.cx, UNDO_KEYS[0]);
    tap(&mut opened.cx, UNDO_KEYS[0]);
    assert_eq!(opened.position(FIRST), (100.0, 100.0));
    assert_eq!(opened.position(SECOND), (1000.0, 500.0));

    // A locked item stays, and a drag on the other moves it alone with
    // nothing else selected that can move.
    opened
        .service
        .set_item_locked(SCENE, FIRST, true)
        .expect("the item locks");
    opened.select(&[FIRST, SECOND]);
    opened.press_at(1150.0, 650.0);
    opened.drag_to(1170.0, 650.0, Modifiers::none());
    opened.release_at(1170.0, 650.0);
    assert_eq!(opened.position(FIRST), (100.0, 100.0));
    assert!((opened.position(SECOND).0 - 1020.0).abs() < 2.0);
}
