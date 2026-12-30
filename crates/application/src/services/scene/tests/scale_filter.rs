//! The scale filter through the service (ADR-0293): one undo step for one
//! item or several, all or none, and saved with the scene.

use openrecord_domain::scene::{EffectProblem, ScaleFilter};

use super::*;

fn filter_of(show: &Show, item: SceneItemId) -> ScaleFilter {
    show.service
        .snapshot()
        .item(show.main, item)
        .unwrap()
        .scale_filter
}

#[test]
fn several_items_change_as_one_undo_step() {
    let show = show();
    let service = &show.service;
    let other = service
        .duplicate_item(show.main, show.backdrop_item)
        .unwrap();
    let items = [show.backdrop_item, other];
    let depth = service.undo_depth();
    service
        .set_item_scale_filter(show.main, &items, ScaleFilter::Nearest)
        .unwrap();
    assert_eq!(service.undo_label(), Some(EditLabel::ScaleItem));
    assert_eq!(service.undo_depth(), depth + 1);
    assert!(items
        .iter()
        .all(|item| filter_of(&show, *item) == ScaleFilter::Nearest));
    // The same filter again, or no item, records nothing.
    service
        .set_item_scale_filter(show.main, &items, ScaleFilter::Nearest)
        .unwrap();
    service
        .set_item_scale_filter(show.main, &[], ScaleFilter::Area)
        .unwrap();
    assert_eq!(service.undo_depth(), depth + 1);
    assert_eq!(service.undo().unwrap(), Some(EditLabel::ScaleItem));
    assert!(items
        .iter()
        .all(|item| filter_of(&show, *item) == ScaleFilter::Automatic));
    assert_eq!(service.redo().unwrap(), Some(EditLabel::ScaleItem));
    assert_eq!(filter_of(&show, other), ScaleFilter::Nearest);
    // A copy keeps the filter of what it copies, and a lock leaves it
    // editable.
    let copy = service.duplicate_item(show.main, other).unwrap();
    assert_eq!(filter_of(&show, copy), ScaleFilter::Nearest);
    service.set_item_locked(show.main, copy, true).unwrap();
    service
        .set_item_scale_filter(show.main, &[copy], ScaleFilter::Bicubic)
        .unwrap();
    assert_eq!(filter_of(&show, copy), ScaleFilter::Bicubic);
}

#[test]
fn one_item_that_cannot_take_the_filter_refuses_all() {
    let show = show();
    let service = &show.service;
    let (before, depth) = (service.snapshot(), service.undo_depth());
    let nested = show.overlay_in_main;
    assert_eq!(
        service.set_item_scale_filter(show.main, &[show.backdrop_item, nested], ScaleFilter::Area),
        Err(SceneError::InvalidEffect(EffectProblem::NotASource))
    );
    let unknown = SceneItemId::from_raw(9_999);
    assert_eq!(
        service.set_item_scale_filter(show.main, &[show.backdrop_item, unknown], ScaleFilter::Area),
        Err(SceneError::UnknownItem(unknown))
    );
    assert_eq!(service.snapshot(), before);
    assert_eq!(service.undo_depth(), depth);
}

#[test]
fn a_blurred_background_is_one_undo_step_and_only_for_a_source() {
    let show = show();
    let service = &show.service;
    let item = show.backdrop_item;
    let blurred = || {
        let snapshot = service.snapshot();
        snapshot.item(show.main, item).unwrap().blurred_background
    };
    service
        .set_item_blurred_background(show.main, item, true)
        .unwrap();
    assert!(blurred());
    assert_eq!(service.undo().unwrap(), Some(EditLabel::BackgroundItem));
    assert!(!blurred());
    assert_eq!(service.redo().unwrap(), Some(EditLabel::BackgroundItem));
    assert!(blurred());
    assert_eq!(
        service.set_item_blurred_background(show.main, show.overlay_in_main, true),
        Err(SceneError::InvalidEffect(EffectProblem::NotASource))
    );
}
