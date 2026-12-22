//! The scale filter in the transform editor (ADR-0293): pressed for one
//! item and for several, each press one undo step, and kept editable on a
//! locked item.

use openrecord_domain::scene::ScaleFilter;

use super::*;

const SCALES: [&str; 5] = [
    "transform-scale-0",
    "transform-scale-1",
    "transform-scale-2",
    "transform-scale-3",
    "transform-scale-4",
];

fn scale(rig: &Rig, item: SceneItemId) -> ScaleFilter {
    rig.service
        .snapshot()
        .item(SCENE, item)
        .expect("the item is in the scene")
        .scale_filter
}

/// Which filter the editor marks.
fn marked(rig: &mut Rig) -> Option<ScaleFilter> {
    let editor = rig.editor();
    editor.read_with(&rig.cx, |editor, _| {
        let shown = editor.shown.as_ref().expect("something is shown");
        shown.scale.as_ref().expect("a scale filter").shared()
    })
}

#[test]
fn each_filter_is_a_press_and_one_undo_step() {
    let mut rig = open();
    rig.select(&[FIRST]);
    rig.open_editor();
    assert_eq!(marked(&mut rig), Some(ScaleFilter::Automatic));
    for (filter, selector) in ScaleFilter::ALL.into_iter().zip(SCALES).skip(1) {
        rig.click(selector);
        assert_eq!(scale(&rig, FIRST), filter);
        assert_eq!(marked(&mut rig), Some(filter));
    }
    assert_eq!(scale(&rig, SECOND), ScaleFilter::Automatic);
    assert_eq!(rig.service.undo_depth(), 4);
    tap(&mut rig, UNDO_KEYS[0]);
    assert_eq!(scale(&rig, FIRST), ScaleFilter::Bicubic);
    assert_eq!(marked(&mut rig), Some(ScaleFilter::Bicubic));
    tap(&mut rig, REDO_KEYS[0]);
    assert_eq!(scale(&rig, FIRST), ScaleFilter::Area);
    // Reset is of the transform.
    rig.click("transform-reset");
    assert_eq!(scale(&rig, FIRST), ScaleFilter::Area);
}

#[test]
fn several_items_take_one_filter_together_locked_ones_too() {
    let mut rig = open();
    rig.service
        .set_item_locked(SCENE, SECOND, true)
        .expect("the item locks");
    rig.service
        .set_item_scale_filter(SCENE, &[SECOND], ScaleFilter::Area)
        .expect("a lock holds the transform only");
    let depth = rig.service.undo_depth();
    rig.select(&[FIRST, SECOND]);
    rig.open_editor();
    assert_eq!(marked(&mut rig), None, "they do not share one");
    rig.click(SCALES[1]);
    assert_eq!(scale(&rig, FIRST), ScaleFilter::Nearest);
    assert_eq!(scale(&rig, SECOND), ScaleFilter::Nearest);
    assert_eq!(marked(&mut rig), Some(ScaleFilter::Nearest));
    assert_eq!(rig.service.undo_depth(), depth + 1);
    tap(&mut rig, UNDO_KEYS[0]);
    assert_eq!(scale(&rig, FIRST), ScaleFilter::Automatic);
    assert_eq!(scale(&rig, SECOND), ScaleFilter::Area);
}

/// A hidden item, or one whose source has no size yet, is not laid out:
/// it has no part in the extent, but its filter changes with the others.
#[test]
fn a_selected_item_that_is_not_drawn_takes_the_filter_too() {
    let mut rig = open();
    let third = rig
        .service
        .duplicate_item(SCENE, FIRST)
        .expect("a third item");
    let everyone = [FIRST, SECOND, third];
    rig.service
        .set_item_visible(SCENE, third, false)
        .expect("it hides");
    rig.select(&everyone);
    rig.open_editor();
    rig.click(SCALES[1]);
    assert_eq!(
        everyone.map(|item| scale(&rig, item)),
        [ScaleFilter::Nearest; 3]
    );
    // One left drawn: the title is its name, the filter says for whom.
    rig.service
        .set_item_visible(SCENE, SECOND, false)
        .expect("it hides");
    frames(&mut rig.cx, 2);
    rig.click(SCALES[4]);
    assert_eq!(
        everyone.map(|item| scale(&rig, item)),
        [ScaleFilter::Area; 3]
    );
    let editor = rig.editor();
    let whose = editor.read_with(&rig.cx, |editor, _| {
        let shown = editor.shown.as_ref().expect("something is shown");
        shown.scale.as_ref().expect("a scale filter").whose()
    });
    assert_eq!(whose.as_deref(), Some("3 items"));
}

#[test]
fn a_group_offers_no_filter() {
    let mut rig = open();
    let group = rig
        .service
        .group_items(SCENE, &[FIRST, SECOND])
        .expect("they group");
    rig.select(&[group]);
    rig.open_editor();
    assert!(!rig.drawn(SCALES[0]));
}
