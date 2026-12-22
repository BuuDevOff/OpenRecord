//! Blend modes and filter chains through the service (ADR-0127,
//! ADR-0144): each intent is one undo step that restores the item
//! exactly, a gesture on a filter is one, and refused intents change
//! nothing.

use openrecord_domain::scene::limits::MAX_FILTERS;
use openrecord_domain::scene::{
    BlendMode, ChromaKey, ColorCorrection, DisabledFilters, EffectProblem, ImageMask, SceneItem,
    SourceFilter,
};

use super::*;

fn key() -> SourceFilter {
    SourceFilter::ChromaKey(ChromaKey::default())
}

fn warm(brightness: f32) -> SourceFilter {
    SourceFilter::ColorCorrection(ColorCorrection {
        brightness,
        ..ColorCorrection::default()
    })
}

fn mask() -> SourceFilter {
    SourceFilter::ImageMask(ImageMask::default())
}

fn backdrop(show: &Show) -> SceneItem {
    show.service
        .snapshot()
        .item(show.main, show.backdrop_item)
        .unwrap()
        .clone()
}

fn off(item: &SceneItem) -> Vec<usize> {
    (0..MAX_FILTERS)
        .filter(|&index| item.disabled_filters.contains(index))
        .collect()
}

#[test]
fn the_blend_mode_is_one_undo_step_and_only_a_source_takes_one() {
    let show = show();
    let service = &show.service;
    let revision = service.revision();
    service
        .set_item_blend(show.main, show.backdrop_item, BlendMode::Screen)
        .unwrap();
    assert_eq!(backdrop(&show).blend, BlendMode::Screen);
    assert_eq!(service.undo_label(), Some(EditLabel::BlendItem));
    assert!(service.revision() > revision);
    // The same mode again changes nothing and records nothing.
    let depth = service.undo_depth();
    service
        .set_item_blend(show.main, show.backdrop_item, BlendMode::Screen)
        .unwrap();
    assert_eq!(service.undo_depth(), depth);
    // A nested scene keeps Normal.
    let before = service.snapshot();
    assert_eq!(
        service.set_item_blend(show.main, show.overlay_in_main, BlendMode::Multiply),
        Err(SceneError::InvalidEffect(EffectProblem::NotASource))
    );
    assert_eq!(service.snapshot(), before);
    assert_eq!(service.undo_depth(), depth);
    assert_eq!(service.undo().unwrap(), Some(EditLabel::BlendItem));
    assert_eq!(backdrop(&show).blend, BlendMode::Normal);
    assert_eq!(service.redo().unwrap(), Some(EditLabel::BlendItem));
    assert_eq!(backdrop(&show).blend, BlendMode::Screen);
}

#[test]
fn adding_moving_switching_and_removing_filters_undo_one_by_one() {
    let show = show();
    let service = &show.service;
    let (scene, item) = (show.main, show.backdrop_item);
    let start = service.snapshot();
    assert_eq!(service.add_item_filter(scene, item, warm(0.2)), Ok(0));
    assert_eq!(service.add_item_filter(scene, item, key()), Ok(1));
    assert_eq!(service.add_item_filter(scene, item, mask()), Ok(2));
    assert_eq!(service.undo_label(), Some(EditLabel::AddFilter));
    service
        .set_item_filter_enabled(scene, item, 1, false)
        .unwrap();
    assert_eq!(service.undo_label(), Some(EditLabel::DisableFilter));
    assert_eq!(off(&backdrop(&show)), [1]);
    // The switch follows its filter: the key moves to the front.
    service.move_item_filter(scene, item, 1, 0).unwrap();
    let moved = backdrop(&show);
    assert_eq!(moved.filters, [key(), warm(0.2), mask()]);
    assert_eq!(off(&moved), [0]);
    // Removing the first filter pulls the switch away with it.
    service.remove_item_filter(scene, item, 0).unwrap();
    let removed = backdrop(&show);
    assert_eq!(removed.filters, [warm(0.2), mask()]);
    assert!(removed.disabled_filters.is_none());
    service
        .set_item_filter_enabled(scene, item, 1, false)
        .unwrap();
    service
        .set_item_filter_enabled(scene, item, 1, true)
        .unwrap();
    assert_eq!(service.undo_label(), Some(EditLabel::EnableFilter));

    // Each step undoes alone, back to the bare item.
    let mut labels = Vec::new();
    while let Some(label) = service.undo().unwrap() {
        labels.push(label);
        if *service.snapshot() == *start {
            break;
        }
    }
    assert_eq!(
        labels,
        [
            EditLabel::EnableFilter,
            EditLabel::DisableFilter,
            EditLabel::RemoveFilter,
            EditLabel::MoveFilter,
            EditLabel::DisableFilter,
            EditLabel::AddFilter,
            EditLabel::AddFilter,
            EditLabel::AddFilter,
        ]
    );
    assert_eq!(service.snapshot(), start);
    // And redoes to the same chain.
    while service.redo().unwrap().is_some() {}
    assert_eq!(backdrop(&show).filters, [warm(0.2), mask()]);
    assert!(backdrop(&show).disabled_filters.is_none());
}

#[test]
fn a_gesture_on_a_filter_is_one_undo_step() {
    let show = show();
    let service = &show.service;
    let (scene, item) = (show.main, show.backdrop_item);
    service.add_item_filter(scene, item, warm(0.0)).unwrap();
    service
        .set_item_filter_enabled(scene, item, 0, false)
        .unwrap();
    let depth = service.undo_depth();
    let drag = service.begin_gesture();
    for step in 1..=10_u8 {
        let brightness = f32::from(step) / 20.0;
        service
            .set_item_filter(scene, item, 0, warm(brightness), Some(drag))
            .unwrap();
    }
    service.end_gesture(drag);
    assert_eq!(service.undo_depth(), depth + 1);
    let dragged = backdrop(&show);
    assert_eq!(dragged.filters, [warm(0.5)]);
    assert_eq!(off(&dragged), [0], "an edit keeps the switch");
    // A second drag is a second step.
    let again = service.begin_gesture();
    service
        .set_item_filter(scene, item, 0, warm(-0.5), Some(again))
        .unwrap();
    service.end_gesture(again);
    assert_eq!(service.undo_depth(), depth + 2);
    assert_eq!(service.undo().unwrap(), Some(EditLabel::EditFilter));
    assert_eq!(backdrop(&show).filters, [warm(0.5)]);
    assert_eq!(service.undo().unwrap(), Some(EditLabel::EditFilter));
    let back = backdrop(&show);
    assert_eq!(back.filters, [warm(0.0)]);
    assert_eq!(off(&back), [0]);
}

#[test]
fn refused_filter_intents_change_nothing() {
    let show = show();
    let service = &show.service;
    let (scene, item) = (show.main, show.backdrop_item);
    service.add_item_filter(scene, item, key()).unwrap();
    let before = service.snapshot();
    let depth = service.undo_depth();
    let revision = service.revision();
    let out_of_range = Err(SceneError::IndexOutOfRange);
    assert_eq!(service.remove_item_filter(scene, item, 1), out_of_range);
    assert_eq!(service.move_item_filter(scene, item, 0, 1), out_of_range);
    assert_eq!(service.move_item_filter(scene, item, 1, 0), out_of_range);
    assert_eq!(
        service.set_item_filter(scene, item, 1, key(), None),
        out_of_range
    );
    assert_eq!(
        service.set_item_filter_enabled(scene, item, 1, false),
        out_of_range
    );
    assert_eq!(
        service.set_item_filter(scene, item, 0, warm(1.5), None),
        Err(SceneError::InvalidEffect(EffectProblem::Brightness))
    );
    assert_eq!(
        service.add_item_filter(show.main, show.overlay_in_main, key()),
        Err(SceneError::InvalidEffect(EffectProblem::NotASource))
    );
    assert_eq!(
        service.add_item_filter(show.empty, item, key()),
        Err(SceneError::UnknownItem(item))
    );
    let nowhere = SceneId::from_raw(9999);
    assert_eq!(
        service.add_item_filter(nowhere, item, key()),
        Err(SceneError::UnknownScene(nowhere))
    );
    for _ in 1..MAX_FILTERS {
        service.add_item_filter(scene, item, key()).unwrap();
    }
    let full = service.snapshot();
    assert_eq!(
        service.add_item_filter(scene, item, key()),
        Err(SceneError::InvalidEffect(EffectProblem::TooManyFilters))
    );
    assert_eq!(service.snapshot(), full);
    // Back to the state before the full chain: nothing refused counted.
    for _ in 1..MAX_FILTERS {
        service.undo().unwrap();
    }
    assert_eq!(service.snapshot(), before);
    assert_eq!(service.undo_depth(), depth);
    assert!(service.revision() > revision);
}

#[test]
fn a_locked_item_keeps_its_effects_editable() {
    let show = show();
    let service = &show.service;
    let (scene, item) = (show.main, show.backdrop_item);
    service.set_item_locked(scene, item, true).unwrap();
    service
        .set_item_blend(scene, item, BlendMode::Additive)
        .unwrap();
    service.add_item_filter(scene, item, key()).unwrap();
    let locked = backdrop(&show);
    assert!(locked.locked);
    assert_eq!(locked.blend, BlendMode::Additive);
    assert_eq!(locked.filters, [key()]);
}

#[test]
fn the_effects_reach_the_render_list_and_the_saved_document() {
    let show = show();
    let service = &show.service;
    let (scene, item) = (show.main, show.backdrop_item);
    service
        .set_item_blend(scene, item, BlendMode::Multiply)
        .unwrap();
    service.add_item_filter(scene, item, warm(0.1)).unwrap();
    service.add_item_filter(scene, item, key()).unwrap();
    service
        .set_item_filter_enabled(scene, item, 0, false)
        .unwrap();
    let snapshot = service.snapshot();
    let (_, effects) = openrecord_domain::scene::render_list_with_effects(
        &snapshot,
        scene,
        Size::new(1920, 1080),
        &|_| Some(Size::new(64, 64)),
    )
    .unwrap();
    let backdrop_effects = effects
        .iter()
        .find(|effects| effects.blend == BlendMode::Multiply)
        .expect("the backdrop's layer");
    assert_eq!(backdrop_effects.filters, [key()]);
    let document = service.document();
    let stored = document.collection.item(scene, item).unwrap();
    assert_eq!(stored.filters, [warm(0.1), key()]);
    assert_eq!(stored.disabled_filters, DisabledFilters::NONE.with(0, true));
}
