//! An item's own keys (ADR-0168), the ones its menu lists, in the
//! headless Production window of `arrange_tests`: from the preview stage
//! after a click on the canvas, and from the rail's Sources list. Each
//! goes through GPUI's dispatch to the scene service, one undo entry per
//! press.

use gpui::{Modifiers, Window};
use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::scene::{BoundsFit, SceneItem, Transform, Vec2};

use super::arrange_tests::{frames, open, tap, Opened};
use crate::views::production::scenes::keys::{
    FIT_KEYS, LOCK_KEYS, RESET_TRANSFORM_KEYS, UNDO_KEYS, VISIBILITY_KEYS,
};

/// The scene of `arrange_tests`.
const SCENE: SceneId = SceneId::from_raw(10);
/// A 400 x 200 colour at (100, 100).
const FIRST: SceneItemId = SceneItemId::from_raw(11);
/// A 300 x 300 colour at (1000, 500).
const SECOND: SceneItemId = SceneItemId::from_raw(12);

impl Opened {
    fn item(&self, item: SceneItemId) -> SceneItem {
        self.service
            .snapshot()
            .item(SCENE, item)
            .expect("the item is in the scene")
            .clone()
    }
}

fn first_key(keys: &'static [&'static str]) -> &'static str {
    keys.first().expect("the action has a key on this system")
}

/// Fitted to the 1920 x 1080 canvas: at its origin, in bounds the
/// canvas's size, the content kept whole and centred.
fn is_fitted(transform: Transform) -> bool {
    let bounds = transform.bounds.expect("fitted into bounds");
    transform.position == Vec2::ZERO
        && transform.rotation_deg == 0.0
        && bounds.size == Vec2::new(1920.0, 1080.0)
        && bounds.fit == BoundsFit::Contain
}

#[test]
fn the_item_keys_fit_reset_hide_and_lock_the_selected_item_from_the_canvas() {
    let mut opened = open();
    opened.select(&[FIRST]);
    opened.focus_stage();
    let before = opened.item(FIRST).transform;

    tap(&mut opened.cx, first_key(FIT_KEYS));
    assert!(is_fitted(opened.item(FIRST).transform));
    tap(&mut opened.cx, first_key(RESET_TRANSFORM_KEYS));
    assert_eq!(opened.item(FIRST).transform, Transform::IDENTITY);

    tap(&mut opened.cx, first_key(VISIBILITY_KEYS));
    assert!(!opened.item(FIRST).visible);
    tap(&mut opened.cx, first_key(VISIBILITY_KEYS));
    assert!(opened.item(FIRST).visible);

    tap(&mut opened.cx, first_key(LOCK_KEYS));
    assert!(opened.item(FIRST).locked);
    // Locked, it keeps its place: neither a nudge nor Fit moves it.
    tap(&mut opened.cx, "right");
    tap(&mut opened.cx, first_key(FIT_KEYS));
    assert_eq!(opened.item(FIRST).transform, Transform::IDENTITY);
    tap(&mut opened.cx, first_key(LOCK_KEYS));
    assert!(!opened.item(FIRST).locked);

    // The other item stays as it was.
    assert_eq!(opened.position(SECOND), (1000.0, 500.0));
    // Fit, reset, hide, show, lock, unlock: six entries, walked back.
    assert_eq!(opened.service.undo_depth(), 6);
    for _ in 0..6 {
        tap(&mut opened.cx, UNDO_KEYS[0]);
    }
    assert_eq!(opened.item(FIRST).transform, before);
}

#[test]
fn the_item_keys_need_one_selected_item_and_the_focus() {
    let mut opened = open();
    opened.select(&[]);
    opened.focus_stage();
    tap(&mut opened.cx, first_key(FIT_KEYS));
    tap(&mut opened.cx, first_key(VISIBILITY_KEYS));

    opened.select(&[FIRST, SECOND]);
    opened.focus_stage();
    tap(&mut opened.cx, first_key(RESET_TRANSFORM_KEYS));
    tap(&mut opened.cx, first_key(LOCK_KEYS));

    // Selected, but neither the canvas nor the list has the focus.
    opened.select(&[FIRST]);
    opened.cx.update(Window::blur);
    frames(&mut opened.cx, 1);
    tap(&mut opened.cx, first_key(FIT_KEYS));

    assert_eq!(opened.service.undo_depth(), 0);
    assert_eq!(opened.position(FIRST), (100.0, 100.0));
    assert!(opened.item(FIRST).visible && !opened.item(FIRST).locked);
}

#[test]
fn the_item_keys_work_on_the_row_pressed_in_the_sources_list() {
    let mut opened = open();
    let row: &'static str = Box::leak(format!("source-row-{}", SECOND.get()).into_boxed_str());
    let at = opened
        .cx
        .debug_bounds(row)
        .expect("the row is drawn")
        .center();
    opened.cx.simulate_click(at, Modifiers::none());
    frames(&mut opened.cx, 2);

    tap(&mut opened.cx, first_key(FIT_KEYS));
    assert!(is_fitted(opened.item(SECOND).transform));
    tap(&mut opened.cx, first_key(VISIBILITY_KEYS));
    assert!(!opened.item(SECOND).visible);
    tap(&mut opened.cx, first_key(LOCK_KEYS));
    assert!(opened.item(SECOND).locked);
    // Locked, Reset is refused and the transform stays fitted.
    tap(&mut opened.cx, first_key(RESET_TRANSFORM_KEYS));
    assert!(is_fitted(opened.item(SECOND).transform));
    assert_eq!(opened.position(FIRST), (100.0, 100.0));
    assert_eq!(opened.service.undo_depth(), 3);
}
