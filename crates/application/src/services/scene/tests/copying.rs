//! Items and filters copied from one scene to another: the copies share
//! the source and nothing else, one undo takes them back, and what cannot
//! be copied changes nothing.

use openrecord_domain::scene::{BlendMode, ChromaKey, ColorCorrection, SourceFilter};

use super::*;

fn chain() -> Vec<SourceFilter> {
    vec![
        SourceFilter::ColorCorrection(ColorCorrection {
            brightness: 0.25,
            ..ColorCorrection::default()
        }),
        SourceFilter::ChromaKey(ChromaKey::default()),
    ]
}

/// Main's backdrop with two filters, the second off, moved to (30, 40).
fn dressed() -> Show {
    let show = show();
    for filter in chain() {
        show.service
            .add_item_filter(show.main, show.backdrop_item, filter)
            .unwrap();
    }
    show.service
        .set_item_filter_enabled(show.main, show.backdrop_item, 1, false)
        .unwrap();
    show.service
        .set_item_transform(
            show.main,
            show.backdrop_item,
            Transform {
                position: Vec2::new(30.0, 40.0),
                ..Transform::default()
            },
            None,
        )
        .unwrap();
    show
}

#[test]
fn a_copied_item_keeps_its_look_shares_its_source_and_is_edited_apart() {
    let show = dressed();
    let service = &show.service;
    let before = service.snapshot();
    let copies = service
        .copy_items(show.main, &[show.backdrop_item], show.empty)
        .unwrap();
    assert_eq!(copies.len(), 1);
    assert_ne!(copies[0], show.backdrop_item);
    assert_eq!(service.undo_label(), Some(EditLabel::PasteItems));

    let now = service.snapshot();
    assert_eq!(now.sources().len(), before.sources().len());
    let original = now.item(show.main, show.backdrop_item).unwrap();
    let copy = now.item(show.empty, copies[0]).unwrap();
    assert_eq!(copy.content, ItemContent::Source(show.backdrop));
    assert_eq!(copy.filters, original.filters);
    assert_eq!(copy.disabled_filters, original.disabled_filters);
    assert_eq!(copy.transform, original.transform);

    // The look of the copy is its own.
    service
        .set_item_blend(show.empty, copies[0], BlendMode::Screen)
        .unwrap();
    service
        .remove_item_filter(show.empty, copies[0], 0)
        .unwrap();
    let now = service.snapshot();
    let original = now.item(show.main, show.backdrop_item).unwrap();
    assert_eq!(original.blend, BlendMode::Normal);
    assert_eq!(original.filters, chain());

    // The source outlives the item it was copied from.
    service
        .remove_items(show.main, &[show.backdrop_item])
        .unwrap();
    assert!(service.snapshot().source(show.backdrop).is_some());
    for _ in 0..4 {
        service.undo().unwrap();
    }
    assert_eq!(*service.snapshot(), *before);
}

#[test]
fn a_member_of_a_group_keeps_its_place_on_the_canvas_and_is_copied_once() {
    let show = dressed();
    let service = &show.service;
    let group = service
        .group_items(show.main, &[show.backdrop_item, show.overlay_in_main])
        .unwrap();
    service
        .set_item_transform(
            show.main,
            group,
            Transform {
                position: Vec2::new(100.0, 0.0),
                ..Transform::default()
            },
            None,
        )
        .unwrap();
    let member = service
        .copy_items(show.main, &[show.backdrop_item], show.empty)
        .unwrap();
    let place = |scene, item| {
        let snapshot = service.snapshot();
        let position = snapshot.item(scene, item).unwrap().transform.position;
        (position.x, position.y)
    };
    let inside = place(show.main, show.backdrop_item);
    let outside = place(show.empty, member[0]);
    assert_eq!(outside, (inside.0 + 100.0, inside.1));

    // A group and one of its members: the group comes whole, once.
    let copies = service
        .copy_items(show.main, &[show.backdrop_item, group], show.empty)
        .unwrap();
    assert_eq!(copies.len(), 1);
    let snapshot = service.snapshot();
    let ItemContent::Group(members) = &snapshot.item(show.empty, copies[0]).unwrap().content else {
        panic!("the group was copied");
    };
    assert_eq!(members.len(), 2);
}

#[test]
fn a_copy_that_would_nest_a_scene_in_itself_or_of_an_item_gone_changes_nothing() {
    let show = show();
    let service = &show.service;
    let revision = service.revision();
    assert_eq!(
        service.copy_items(show.main, &[show.overlay_in_main], show.overlay),
        Err(SceneError::Cycle)
    );
    let gone = SceneItemId::from_raw(9_999);
    assert_eq!(
        service.copy_items(show.main, &[show.backdrop_item, gone], show.empty),
        Err(SceneError::UnknownItem(gone))
    );
    assert_eq!(
        service.copy_items(show.main, &[], show.empty),
        Err(SceneError::NothingSelected)
    );
    assert_eq!(service.revision(), revision);
}

#[test]
fn filters_are_copied_in_order_with_their_switches_as_one_undo_step() {
    let show = dressed();
    let service = &show.service;
    let targets = service
        .copy_items(show.overlay, &title_items(&show), show.empty)
        .unwrap();
    let (_, other) = service.add_source(show.empty, color(), None).unwrap();
    service
        .add_item_filter(
            show.empty,
            other,
            SourceFilter::ChromaKey(ChromaKey::default()),
        )
        .unwrap();
    let before = service.snapshot();
    service
        .copy_filters(
            (show.main, show.backdrop_item),
            show.empty,
            &[targets[0], other],
        )
        .unwrap();
    assert_eq!(service.undo_label(), Some(EditLabel::PasteFilters));
    let now = service.snapshot();
    for item in [targets[0], other] {
        let item = now.item(show.empty, item).unwrap();
        assert_eq!(item.filters, chain());
        assert!(!item.disabled_filters.contains(0));
        assert!(item.disabled_filters.contains(1));
    }
    service.undo().unwrap();
    assert_eq!(*service.snapshot(), *before);

    // A nested scene takes no filter: nothing changes, not even the
    // source beside it.
    assert!(service
        .copy_filters(
            (show.main, show.backdrop_item),
            show.main,
            &[show.backdrop_item, show.overlay_in_main],
        )
        .is_err());
    assert_eq!(*service.snapshot(), *before);
}

/// The items of the overlay: its title.
fn title_items(show: &Show) -> Vec<SceneItemId> {
    show.service
        .snapshot()
        .scene(show.overlay)
        .unwrap()
        .items
        .iter()
        .map(|item| item.id)
        .collect()
}
