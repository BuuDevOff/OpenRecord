//! Several items transformed at once (ADR-0272): one edit, one undo
//! step per gesture, nothing changed when one item refuses.

use openrecord_domain::scene::{Alignment, Bounds, BoundsFit, Crop};

use super::*;

fn at(x: f32, y: f32) -> Transform {
    Transform {
        position: Vec2::new(x, y),
        ..Transform::IDENTITY
    }
}

fn transform_of(service: &SceneService, scene: SceneId, item: SceneItemId) -> Transform {
    service.snapshot().item(scene, item).unwrap().transform
}

#[test]
fn several_items_change_in_one_step_that_undoes_and_redoes_whole() {
    let show = show();
    let service = &show.service;
    let (main, a, b) = (show.main, show.backdrop_item, show.overlay_in_main);
    let depth = service.undo_depth();
    let turned = Transform {
        rotation_deg: 30.0,
        crop: Crop {
            left: 4,
            ..Crop::NONE
        },
        bounds: Some(Bounds {
            size: Vec2::new(640.0, 360.0),
            fit: BoundsFit::Contain,
            align: Alignment::Center,
        }),
        ..at(5.0, 6.0)
    };
    service
        .set_item_transforms(main, &[(a, at(10.0, 20.0)), (b, turned)], None)
        .unwrap();
    assert_eq!(service.undo_depth(), depth + 1);
    assert_eq!(service.undo_label(), Some(EditLabel::TransformItem));
    assert_eq!(transform_of(service, main, a), at(10.0, 20.0));
    assert_eq!(transform_of(service, main, b), turned);

    service.undo().unwrap();
    assert_eq!(transform_of(service, main, a), Transform::IDENTITY);
    assert_eq!(transform_of(service, main, b), Transform::IDENTITY);
    service.redo().unwrap();
    assert_eq!(transform_of(service, main, a), at(10.0, 20.0));
    assert_eq!(transform_of(service, main, b), turned);
}

#[test]
fn a_gesture_of_many_moves_is_one_entry_back_to_before_it() {
    let show = show();
    let service = &show.service;
    let (main, a, b) = (show.main, show.backdrop_item, show.overlay_in_main);
    service
        .set_item_transform(main, b, at(100.0, 0.0), None)
        .unwrap();
    let depth = service.undo_depth();
    let gesture = service.begin_gesture();
    for step in 1..=40_u8 {
        let d = f32::from(step);
        service
            .set_item_transforms(main, &[(a, at(d, d)), (b, at(100.0 + d, d))], Some(gesture))
            .unwrap();
    }
    service.end_gesture(gesture);
    assert_eq!(service.undo_depth(), depth + 1);
    // The next gesture starts a new entry.
    let next = service.begin_gesture();
    service
        .set_item_transforms(main, &[(a, at(0.0, 1.0)), (b, at(0.0, 2.0))], Some(next))
        .unwrap();
    service.end_gesture(next);
    assert_eq!(service.undo_depth(), depth + 2);

    service.undo().unwrap();
    assert_eq!(transform_of(service, main, a), at(40.0, 40.0));
    service.undo().unwrap();
    assert_eq!(transform_of(service, main, a), Transform::IDENTITY);
    assert_eq!(transform_of(service, main, b), at(100.0, 0.0));
}

#[test]
fn a_locked_unknown_or_repeated_item_refuses_the_whole_change() {
    let show = show();
    let service = &show.service;
    let (main, a, b) = (show.main, show.backdrop_item, show.overlay_in_main);
    service.set_item_locked(main, b, true).unwrap();
    refused(service, &SceneError::Locked, || {
        service.set_item_transforms(main, &[(a, at(1.0, 1.0)), (b, at(2.0, 2.0))], None)
    });
    let stranger = SceneItemId::from_raw(999);
    refused(service, &SceneError::UnknownItem(stranger), || {
        service.set_item_transforms(main, &[(a, at(1.0, 1.0)), (stranger, at(2.0, 2.0))], None)
    });
    refused(service, &SceneError::DuplicateId(a.get()), || {
        service.set_item_transforms(main, &[(a, at(1.0, 1.0)), (a, at(2.0, 2.0))], None)
    });
    refused(service, &SceneError::UnknownItem(a), || {
        service.set_item_transforms(show.empty, &[(a, at(1.0, 1.0))], None)
    });
    let nowhere = SceneId::from_raw(999);
    refused(service, &SceneError::UnknownScene(nowhere), || {
        service.set_item_transforms(nowhere, &[(a, at(1.0, 1.0))], None)
    });
    // Nothing to change records nothing.
    let depth = service.undo_depth();
    service.set_item_transforms(main, &[], None).unwrap();
    service
        .set_item_transforms(main, &[(a, Transform::IDENTITY)], None)
        .unwrap();
    assert_eq!(service.undo_depth(), depth);
}

#[test]
fn members_of_a_group_change_with_items_at_the_root() {
    let show = show();
    let service = &show.service;
    let main = show.main;
    let (_, second) = service.add_source(main, color(), Some("Second")).unwrap();
    let group = service
        .group_items(main, &[show.backdrop_item, second])
        .unwrap();
    service
        .set_item_transforms(
            main,
            &[
                (show.backdrop_item, at(7.0, 8.0)),
                (show.overlay_in_main, at(9.0, 9.0)),
            ],
            None,
        )
        .unwrap();
    assert_eq!(
        transform_of(service, main, show.backdrop_item),
        at(7.0, 8.0)
    );
    assert_eq!(transform_of(service, main, group), Transform::IDENTITY);
}
