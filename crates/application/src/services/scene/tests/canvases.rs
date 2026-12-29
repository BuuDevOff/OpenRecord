//! What each canvas shows (ADR-0419): the Mobile canvas follows the PC one
//! until the first edit that needs a list of its own, in one undo entry; an
//! edit of one canvas then leaves the other as it was; and the source goes
//! only when neither shows it.

use openrecord_domain::scene::{BlendMode, Crop, RenderLayer, Scene, SceneItem};
use openrecord_domain::source::{ChatWidget, PortraitPlace};
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};

use super::*;

const PC: StudioCanvas = StudioCanvas::Pc;
const MOBILE: StudioCanvas = StudioCanvas::Mobile;

fn at(x: f32, y: f32) -> Transform {
    Transform {
        position: Vec2::new(x, y),
        ..Transform::IDENTITY
    }
}

fn scene_now(service: &SceneService, scene: SceneId) -> Scene {
    service.snapshot().scene(scene).unwrap().clone()
}

/// What `canvas` shows in `scene`.
fn shown(service: &SceneService, scene: SceneId, canvas: StudioCanvas) -> Vec<SceneItem> {
    scene_now(service, scene).items_on(canvas).to_vec()
}

fn contents(items: &[SceneItem]) -> Vec<ItemContent> {
    items.iter().map(|item| item.content.clone()).collect()
}

fn follows(service: &SceneService, scene: SceneId) -> bool {
    !scene_now(service, scene).has_own_mobile_items()
}

/// The layers of `scene` on `canvas`, without the identifiers of its items.
fn drawn(service: &SceneService, scene: SceneId, canvas: StudioCanvas) -> Vec<RenderLayer> {
    let size_of = |_| Some(Size::new(400, 300));
    let list = service
        .render_list(scene, canvas.stage(), &size_of)
        .unwrap();
    list.layers
        .into_iter()
        .map(|layer| RenderLayer {
            path: Vec::new(),
            ..layer
        })
        .collect()
}

/// [`show`] whose Main scene has a list for the Mobile canvas; returns its
/// backdrop there.
fn apart() -> (Show, SceneItemId) {
    let show = show();
    let backdrop = show
        .service
        .set_item_transforms_on(
            show.main,
            MOBILE,
            &[(show.backdrop_item, at(1.0, 2.0))],
            None,
        )
        .unwrap()[0];
    (show, backdrop)
}

#[test]
fn the_first_drag_on_mobile_is_one_entry_that_goes_back_to_following() {
    let show = show();
    let service = &show.service;
    let before = service.snapshot();
    let depth = service.undo_depth();
    let gesture = service.begin_gesture();
    let mut dragged = vec![show.backdrop_item, show.overlay_in_main];
    for step in [10.0, 20.0, 30.0] {
        let changes: Vec<_> = dragged.iter().map(|id| (*id, at(step, 5.0))).collect();
        dragged = service
            .set_item_transforms_on(show.main, MOBILE, &changes, Some(gesture))
            .unwrap();
    }
    assert_ne!(dragged[0], show.backdrop_item);
    assert_eq!(service.undo_depth(), depth + 1);
    assert_eq!(service.undo_label(), Some(EditLabel::TransformItem));
    let after = service.snapshot();
    let main = after.scene(show.main).unwrap();
    assert_eq!(main.items, before.scene(show.main).unwrap().items);
    for id in &dragged {
        assert_eq!(main.canvas_of(*id), Some(MOBILE));
        assert_eq!(main.item(*id).unwrap().transform, at(30.0, 5.0));
    }

    service.undo().unwrap();
    assert_eq!(*service.snapshot(), *before);
    assert!(follows(service, show.main));
    service.redo().unwrap();
    assert_eq!(*service.snapshot(), *after, "the same identifiers");
}

#[test]
fn a_drag_of_one_item_goes_on_with_the_identifier_it_got() {
    let show = show();
    let service = &show.service;
    let before = service.snapshot();
    let depth = service.undo_depth();
    let gesture = Some(service.begin_gesture());
    let mut item = show.backdrop_item;
    // The first step does not move it: nothing is made yet.
    for step in [0.0, 4.0, 8.0] {
        item = service
            .set_item_transforms_on(show.main, MOBILE, &[(item, at(step, 0.0))], gesture)
            .unwrap()[0];
    }
    assert_eq!(service.undo_depth(), depth + 1);
    // The list moved with one gesture is one entry too.
    let gesture = Some(service.begin_gesture());
    for index in [1, 0, 1] {
        let to = ItemLocation { group: None, index };
        let same = service
            .move_item_on(show.main, MOBILE, item, to, gesture)
            .unwrap();
        assert_eq!(same, item);
    }
    assert_eq!(service.undo_depth(), depth + 2);
    service.undo().unwrap();
    service.undo().unwrap();
    assert_eq!(*service.snapshot(), *before);
}

#[test]
fn an_edit_that_changes_nothing_on_mobile_makes_no_list() {
    let show = show();
    let service = &show.service;
    let item = show.backdrop_item;
    let before = service.document();
    let (depth, revision) = (service.undo_depth(), service.revision());
    let place = scene_now(service, show.main).locate(item).unwrap();
    assert_eq!(
        service.set_item_transforms_on(show.main, MOBILE, &[(item, Transform::IDENTITY)], None),
        Ok(vec![item])
    );
    assert_eq!(
        service.set_item_visible_on(show.main, MOBILE, item, true),
        Ok(item)
    );
    assert_eq!(
        service.set_item_locked_on(show.main, MOBILE, item, false),
        Ok(item)
    );
    assert_eq!(
        service.move_item_on(show.main, MOBILE, item, place, None),
        Ok(item)
    );
    assert_eq!(
        service.set_item_transforms_on(show.main, MOBILE, &[], None),
        Ok(Vec::new())
    );
    // What both canvases show is on Mobile already.
    assert_eq!(
        service.put_items_on(show.main, &[item], MOBILE),
        Ok(vec![item])
    );
    assert_eq!(service.document(), before, "nor an identifier used");
    assert_eq!(service.undo_depth(), depth);
    assert_eq!(service.revision(), revision);
}

#[test]
fn an_edit_of_one_canvas_leaves_the_other_as_it_was() {
    let (show, backdrop) = apart();
    let service = &show.service;
    let mobile = shown(service, show.main, MOBILE);
    service
        .set_item_transform(show.main, show.backdrop_item, at(500.0, 0.0), None)
        .unwrap();
    service
        .set_item_visible_on(show.main, PC, show.backdrop_item, false)
        .unwrap();
    service
        .set_item_locked_on(show.main, PC, show.backdrop_item, true)
        .unwrap();
    let front = ItemLocation {
        group: None,
        index: 1,
    };
    service
        .move_item_on(show.main, PC, show.backdrop_item, front, None)
        .unwrap();
    assert_eq!(shown(service, show.main, MOBILE), mobile);

    let pc = shown(service, show.main, PC);
    let copy = service
        .duplicate_item_on(show.main, MOBILE, backdrop)
        .unwrap();
    let group = service
        .group_items_on(show.main, MOBILE, &[backdrop, copy])
        .unwrap();
    // The functions that name no canvas work on the one that has the item.
    service
        .set_item_transform(show.main, group, at(3.0, 3.0), None)
        .unwrap();
    service
        .set_item_visible(show.main, backdrop, false)
        .unwrap();
    service.duplicate_item(show.main, group).unwrap();
    service.ungroup_on(show.main, MOBILE, group).unwrap();
    assert_eq!(shown(service, show.main, PC), pc);
    let front = ItemLocation {
        group: None,
        index: 0,
    };
    service.move_item(show.main, backdrop, front, None).unwrap();
    assert_eq!(shown(service, show.main, MOBILE)[0].id, backdrop);
    assert_eq!(shown(service, show.main, PC), pc);
}

#[test]
fn while_mobile_follows_an_arrangement_on_pc_shows_on_it() {
    let show = show();
    let service = &show.service;
    service
        .set_item_transforms_on(show.main, PC, &[(show.backdrop_item, at(9.0, 9.0))], None)
        .unwrap();
    service
        .duplicate_item_on(show.main, PC, show.backdrop_item)
        .unwrap();
    assert!(follows(service, show.main));
    let places = |canvas| -> Vec<_> {
        let layers = drawn(service, show.main, canvas);
        let place = |layer: &RenderLayer| (layer.source, layer.transform);
        layers.iter().map(place).collect()
    };
    assert_eq!(places(MOBILE), places(PC));
    assert_eq!(places(MOBILE).len(), 3);
}

#[test]
fn an_identifier_of_the_other_canvas_is_refused() {
    let (show, backdrop) = apart();
    let service = &show.service;
    let old = show.backdrop_item;
    let unknown = SceneError::UnknownItem(old);
    refused(service, &unknown, || {
        service
            .set_item_transforms_on(show.main, MOBILE, &[(old, at(5.0, 5.0))], None)
            .map(drop)
    });
    refused(service, &unknown, || {
        service
            .set_item_visible_on(show.main, MOBILE, old, false)
            .map(drop)
    });
    refused(service, &unknown, || {
        service.remove_items_on(show.main, MOBILE, &[old])
    });
    refused(service, &unknown, || {
        service.put_items_on(show.main, &[old], PC).map(drop)
    });
    refused(service, &SceneError::UnknownItem(backdrop), || {
        service
            .set_item_locked_on(show.main, PC, backdrop, true)
            .map(drop)
    });
    // Items of both canvases are neither grouped nor copied together.
    refused(service, &SceneError::UnknownItem(backdrop), || {
        service.group_items(show.main, &[old, backdrop]).map(drop)
    });
    refused(service, &SceneError::UnknownItem(backdrop), || {
        service
            .copy_items(show.main, &[old, backdrop], show.empty)
            .map(drop)
    });
}

#[test]
fn a_move_into_a_group_and_a_locked_item_are_told_in_the_new_list() {
    let show = show();
    let service = &show.service;
    let group = service
        .group_items(show.main, &[show.overlay_in_main])
        .unwrap();
    // The group is named by the identifier the canvas showed.
    let into = ItemLocation {
        group: Some(group),
        index: 1,
    };
    let moved = service
        .move_item_on(show.main, MOBILE, show.backdrop_item, into, None)
        .unwrap();
    let main = scene_now(service, show.main);
    let there = main.locate(moved).unwrap();
    assert_eq!(there.index, 1);
    assert_ne!(there.group, Some(group));
    assert_eq!(main.items.len(), 2);
    assert_eq!(main.items_on(MOBILE).len(), 1);

    let locked = service
        .set_item_locked_on(show.main, MOBILE, moved, true)
        .unwrap();
    refused(service, &SceneError::Locked, || {
        service
            .set_item_transforms_on(show.main, MOBILE, &[(locked, at(1.0, 1.0))], None)
            .map(drop)
    });
    // The lock is of that canvas only.
    service
        .set_item_transform(show.main, show.backdrop_item, at(1.0, 1.0), None)
        .unwrap();
    refused(
        service,
        &SceneError::DuplicateId(show.backdrop_item.get()),
        || {
            let twice = [(show.backdrop_item, at(2.0, 2.0)); 2];
            service
                .set_item_transforms_on(show.main, PC, &twice, None)
                .map(drop)
        },
    );
}

#[test]
fn the_copy_draws_what_the_canvas_showed() {
    let show = show();
    let service = &show.service;
    let widget = ChatWidget {
        portrait: Some(PortraitPlace::Bottom),
        ..ChatWidget::default()
    };
    let chat = SourceKind::ChatWidget(widget);
    // The widget at the root, in a group and in a scene that still follows.
    let (_, first) = service.add_source(show.main, chat.clone(), None).unwrap();
    let (_, second) = service.add_source(show.main, chat.clone(), None).unwrap();
    service.add_source(show.overlay, chat, None).unwrap();
    let cropped = Transform {
        crop: Crop {
            left: 40,
            ..Crop::NONE
        },
        rotation_deg: 15.0,
        ..at(1500.0, 30.0)
    };
    for item in [first, second] {
        service
            .set_item_transform(show.main, item, cropped, None)
            .unwrap();
    }
    let group = service.group_items(show.main, &[second]).unwrap();
    service
        .set_item_transform(show.main, group, at(11.0, 12.0), None)
        .unwrap();
    let before = [PC, MOBILE].map(|canvas| drawn(service, show.main, canvas));
    assert_eq!(before[1].len(), 5);

    // Adding on PC alone makes the list and changes nothing on it.
    service
        .add_source_to(show.main, PC.into(), color(), None)
        .unwrap();
    assert!(!follows(service, show.main));
    assert!(follows(service, show.overlay));
    assert_eq!(drawn(service, show.main, MOBILE), before[1]);
    assert_eq!(drawn(service, show.main, PC)[..5], before[0]);
}

#[test]
fn a_source_is_added_to_the_canvases_asked_for_in_front_and_fitted_on_mobile() {
    let fitted = Transform::fitted_to_width(MOBILE.stage());
    for own in [false, true] {
        for target in [CanvasTarget::Both, PC.into(), MOBILE.into()] {
            let show = if own { apart().0 } else { show() };
            let service = &show.service;
            let before = service.snapshot();
            let depth = service.undo_depth();
            let had = [PC, MOBILE].map(|canvas| contents(&shown(service, show.main, canvas)));
            let (source, placed) = service
                .add_source_to(show.main, target, color(), None)
                .unwrap();
            assert_eq!(service.undo_depth(), depth + 1);
            assert!(!follows(service, show.main));
            for (canvas, id, start, had) in [
                (PC, placed.pc, Transform::IDENTITY, &had[0]),
                (MOBILE, placed.mobile, fitted, &had[1]),
            ] {
                assert_eq!(id.is_some(), target.includes(canvas), "{target:?}");
                let items = shown(service, show.main, canvas);
                let kept = had.len();
                assert_eq!(contents(&items[..kept]), *had);
                match id {
                    Some(id) => {
                        assert_eq!(items.len(), kept + 1);
                        assert_eq!(items[kept].id, id);
                        assert_eq!(items[kept].content, ItemContent::Source(source));
                        assert_eq!(items[kept].transform, start);
                    }
                    None => assert_eq!(items.len(), kept),
                }
            }
            service.undo().unwrap();
            assert_eq!(*service.snapshot(), *before);
        }
    }
}

#[test]
fn a_nested_scene_is_added_to_one_canvas_and_cycles_are_seen_through_both() {
    let show = show();
    let service = &show.service;
    let placed = service
        .add_nested_scene_to(show.main, MOBILE.into(), show.empty)
        .unwrap();
    assert_eq!(placed.pc, None);
    let main = scene_now(service, show.main);
    assert_eq!(main.canvas_of(placed.mobile.unwrap()), Some(MOBILE));
    refused(service, &SceneError::Cycle, || {
        service
            .add_nested_scene_to(show.empty, PC.into(), show.main)
            .map(drop)
    });
    refused(service, &SceneError::Cycle, || {
        service
            .paste_items_on(show.main, &[show.overlay_in_main], show.overlay, MOBILE)
            .map(drop)
    });
}

#[test]
fn what_is_put_on_the_other_canvas_is_shown_once_with_its_look() {
    let (show, _) = apart();
    let service = &show.service;
    let (camera, placed) = service
        .add_source_to(show.main, PC.into(), color(), Some("Camera"))
        .unwrap();
    let camera_item = placed.pc.unwrap();
    service
        .rename_item(show.main, camera_item, Some("Face"))
        .unwrap();
    service
        .set_item_blend(show.main, camera_item, BlendMode::Screen)
        .unwrap();
    let cropped = Transform {
        crop: Crop {
            top: 7,
            ..Crop::NONE
        },
        ..at(800.0, 100.0)
    };
    service
        .set_item_transform(show.main, camera_item, cropped, None)
        .unwrap();
    service
        .set_item_visible(show.main, camera_item, false)
        .unwrap();
    service
        .set_item_locked(show.main, camera_item, true)
        .unwrap();
    let before = service.snapshot();

    // The backdrop is on Mobile already: its item there is returned.
    let there = shown(service, show.main, MOBILE)[0].id;
    let put = service
        .put_items_on(show.main, &[camera_item, show.backdrop_item], MOBILE)
        .unwrap();
    assert_eq!(service.undo_label(), Some(EditLabel::PutOnCanvas));
    assert_eq!(put.len(), 2);
    assert_eq!(put[0], there);
    let mobile = shown(service, show.main, MOBILE);
    let new = mobile.last().unwrap();
    assert_eq!(new.id, put[1]);
    assert_eq!(new.content, ItemContent::Source(camera));
    assert_eq!(new.name.as_deref(), Some("Face"));
    assert_eq!(new.blend, BlendMode::Screen);
    assert_eq!(new.transform, Transform::fitted_to_width(MOBILE.stage()));
    assert!(new.visible && !new.locked);
    assert_eq!(
        shown(service, show.main, PC),
        before.scene(show.main).unwrap().items
    );

    // Again: nothing changes.
    let revision = service.revision();
    assert_eq!(
        service.put_items_on(show.main, &[camera_item, show.backdrop_item], MOBILE),
        Ok(put)
    );
    assert_eq!(service.revision(), revision);
    service.undo().unwrap();
    assert_eq!(*service.snapshot(), *before);
}

#[test]
fn a_group_is_put_on_the_other_canvas_scaled_as_a_whole() {
    let show = show();
    let service = &show.service;
    let (_, placed) = service
        .add_source_to(show.empty, PC.into(), color(), None)
        .unwrap();
    let member = placed.pc.unwrap();
    let group = service.group_items(show.empty, &[member]).unwrap();
    // The bottom right corner of the PC canvas, turned.
    let placed_group = Transform {
        rotation_deg: 30.0,
        scale: Vec2::new(2.0, -2.0),
        ..at(1920.0, 1080.0)
    };
    service
        .set_item_transform(show.empty, group, placed_group, None)
        .unwrap();
    let put = service.put_items_on(show.empty, &[group], MOBILE).unwrap();
    let copy = scene_now(service, show.empty).item(put[0]).unwrap().clone();
    assert_eq!(copy.members().len(), 1);
    assert_ne!(copy.members()[0].id, member);
    assert_eq!(copy.transform.position, Vec2::new(1080.0, 1263.75));
    assert_eq!(copy.transform.scale, Vec2::new(1.125, -1.125));
    assert!((copy.transform.rotation_deg - 30.0).abs() < f32::EPSILON);

    // And the other way, from the corner of the Mobile canvas.
    service
        .set_item_transform(show.empty, copy.id, at(1080.0, 1920.0), None)
        .unwrap();
    let back = service.put_items_on(show.empty, &[copy.id], PC).unwrap();
    let back = scene_now(service, show.empty)
        .item(back[0])
        .unwrap()
        .clone();
    assert_eq!(back.transform.position, Vec2::new(1263.75, 1080.0));
    assert_eq!(back.transform.scale, Vec2::new(0.5625, 0.5625));

    // A member alone is out of its group, and starts as a source does.
    let (_, lone) = service
        .add_source_to(show.empty, PC.into(), color(), None)
        .unwrap();
    let group = service
        .group_items(show.empty, &[lone.pc.unwrap()])
        .unwrap();
    service
        .set_item_transform(
            show.empty,
            group,
            Transform {
                scale: Vec2::new(1.0, 3.0),
                ..Transform::IDENTITY
            },
            None,
        )
        .unwrap();
    let put = service
        .put_items_on(show.empty, &[lone.pc.unwrap()], MOBILE)
        .unwrap();
    let main = scene_now(service, show.empty);
    assert_eq!(main.locate(put[0]).unwrap().group, None);
    assert_eq!(
        main.item(put[0]).unwrap().transform,
        Transform::fitted_to_width(MOBILE.stage())
    );
}

#[test]
fn removing_from_one_canvas_keeps_the_source_until_neither_shows_it() {
    for first in [PC, MOBILE] {
        let show = show();
        let service = &show.service;
        let before = service.snapshot();
        let other = contents(&shown(service, show.main, first.other()));
        service
            .remove_items_on(show.main, first, &[show.backdrop_item])
            .unwrap();
        assert_eq!(service.undo_label(), Some(EditLabel::RemoveItems));
        assert!(service.snapshot().source(show.backdrop).is_some());
        assert_eq!(shown(service, show.main, first).len(), 1);
        assert_eq!(contents(&shown(service, show.main, first.other())), other);

        let last = shown(service, show.main, first.other())[0].id;
        service
            .remove_items_on(show.main, first.other(), &[last])
            .unwrap();
        assert!(service.snapshot().source(show.backdrop).is_none());
        service.undo().unwrap();
        service.undo().unwrap();
        assert_eq!(*service.snapshot(), *before);
    }
    let show = show();
    refused(&show.service, &SceneError::NothingSelected, || {
        show.service.remove_items_on(show.main, MOBILE, &[])
    });
}

#[test]
fn the_items_of_both_canvases_can_be_removed_at_once() {
    let (show, backdrop) = apart();
    let service = &show.service;
    let before = service.snapshot();
    service
        .remove_items(show.main, &[show.backdrop_item])
        .unwrap();
    assert!(service.snapshot().source(show.backdrop).is_some());
    service.undo().unwrap();
    service
        .remove_items(show.main, &[backdrop, show.backdrop_item])
        .unwrap();
    assert!(service.snapshot().source(show.backdrop).is_none());
    service.undo().unwrap();
    assert_eq!(*service.snapshot(), *before);
}

#[test]
fn removing_a_scene_takes_it_off_both_canvases_with_its_sources() {
    let show = show();
    let service = &show.service;
    // Overlay is on both canvases of Main; a source is on its Mobile
    // canvas only.
    service
        .add_source_to(show.main, CanvasTarget::Both, color(), None)
        .unwrap();
    let (lone, _) = service
        .add_source_to(show.overlay, MOBILE.into(), color(), None)
        .unwrap();
    let before = service.snapshot();
    service.remove_scene(show.overlay).unwrap();
    let after = service.snapshot();
    assert_eq!(after.references_to_scene(show.overlay).len(), 0);
    assert!(after.source(lone).is_none());
    assert!(after.source(show.title).is_none());
    for canvas in [PC, MOBILE] {
        assert_eq!(shown(service, show.main, canvas).len(), 2);
    }
    service.undo().unwrap();
    assert_eq!(*service.snapshot(), *before);
}

#[test]
fn a_duplicated_scene_has_both_lists_and_an_empty_one_stays_empty() {
    let (show, _) = apart();
    let service = &show.service;
    let copy = service.duplicate_scene(show.main).unwrap();
    for canvas in [PC, MOBILE] {
        assert_eq!(
            drawn(service, copy, canvas),
            drawn(service, show.main, canvas)
        );
    }
    let copy = service.duplicate_scene(show.overlay).unwrap();
    assert!(follows(service, copy));
    let title = shown(service, show.overlay, PC)[0].id;
    service
        .remove_items_on(show.overlay, MOBILE, &[title])
        .unwrap();
    let copy = service.duplicate_scene(show.overlay).unwrap();
    assert_eq!(scene_now(service, copy).mobile_items, Some(Vec::new()));
}

#[test]
fn an_import_keeps_what_each_canvas_shows() {
    let from = show();
    let there = &from.service;
    // Empty: a source on Mobile only. Overlay: nothing on Mobile. Main
    // follows.
    there
        .add_source_to(from.empty, MOBILE.into(), color(), None)
        .unwrap();
    let title = shown(there, from.overlay, PC)[0].id;
    there
        .remove_items_on(from.overlay, MOBILE, &[title])
        .unwrap();

    let into = show();
    let service = &into.service;
    let before = service.snapshot();
    let scenes = service.import(&there.document()).unwrap();
    for (new, old) in scenes.iter().zip([from.main, from.overlay, from.empty]) {
        assert_eq!(follows(service, *new), follows(there, old));
        for canvas in [PC, MOBILE] {
            assert_eq!(
                shown(service, *new, canvas).len(),
                shown(there, old, canvas).len()
            );
        }
    }
    assert_eq!(shown(service, scenes[2], MOBILE).len(), 1);
    assert_eq!(scene_now(service, scenes[1]).mobile_items, Some(Vec::new()));
    service.undo().unwrap();
    assert_eq!(*service.snapshot(), *before);
}

#[test]
fn pasted_items_keep_their_place_on_the_same_canvas_only() {
    let (show, backdrop) = apart();
    let service = &show.service;
    let before = service.snapshot();
    let fitted = Transform::fitted_to_width(MOBILE.stage());
    let paste = |copied, canvas| {
        let new = service
            .paste_items_on(show.main, &[copied], show.empty, canvas)
            .unwrap();
        let scene = scene_now(service, show.empty);
        assert_eq!(scene.canvas_of(new[0]), Some(canvas));
        assert_eq!(service.undo_label(), Some(EditLabel::PasteItems));
        let found = (
            scene.item(new[0]).unwrap().transform,
            follows(service, show.empty),
        );
        service.undo().unwrap();
        found
    };
    assert_eq!(paste(backdrop, MOBILE), (at(1.0, 2.0), false));
    assert_eq!(paste(backdrop, PC), (Transform::IDENTITY, true));
    assert_eq!(paste(show.backdrop_item, MOBILE), (fitted, false));
    assert_eq!(*service.snapshot(), *before);
}

#[test]
fn an_item_is_renamed_on_both_canvases_while_the_names_agree() {
    let (show, backdrop) = apart();
    let service = &show.service;
    let depth = service.undo_depth();
    let names = || {
        let main = scene_now(service, show.main);
        [show.backdrop_item, backdrop].map(|id| main.item(id).unwrap().name.clone())
    };
    let both = |name: &str| [Some(name.to_owned()), Some(name.to_owned())];
    service
        .rename_item(show.main, show.backdrop_item, Some("Back"))
        .unwrap();
    assert_eq!(names(), both("Back"));
    service
        .rename_item(show.main, backdrop, Some("Wall"))
        .unwrap();
    assert_eq!(names(), both("Wall"));
    assert_eq!(service.undo_depth(), depth + 2);
    service.undo().unwrap();
    assert_eq!(names(), both("Back"));

    // Two items of one source under one name: the second goes with the
    // second.
    let on_pc = service
        .duplicate_item_on(show.main, PC, show.backdrop_item)
        .unwrap();
    let on_mobile = service
        .duplicate_item_on(show.main, MOBILE, backdrop)
        .unwrap();
    service
        .rename_item(show.main, on_mobile, Some("Second"))
        .unwrap();
    let main = scene_now(service, show.main);
    assert_eq!(main.item(on_pc).unwrap().name.as_deref(), Some("Second"));
    assert_eq!(names(), both("Back"));
}

#[test]
fn the_items_of_a_list_just_made_are_found_by_what_the_canvas_showed() {
    type Edit = fn(&Show) -> Result<(), SceneError>;
    let edits: [(&str, usize, Edit); 5] = [
        ("hide", 0, |show| {
            show.service
                .set_item_visible_on(show.main, MOBILE, show.backdrop_item, false)
                .map(|_| ())
        }),
        ("move", 0, |show| {
            let front = ItemLocation {
                group: None,
                index: 1,
            };
            show.service
                .move_item_on(show.main, MOBILE, show.backdrop_item, front, None)
                .map(|_| ())
        }),
        ("duplicate", 0, |show| {
            show.service
                .duplicate_item_on(show.main, MOBILE, show.backdrop_item)
                .map(|_| ())
        }),
        ("group", 0, |show| {
            show.service
                .group_items_on(show.main, MOBILE, &[show.backdrop_item])
                .map(|_| ())
        }),
        ("remove", 1, |show| {
            show.service
                .remove_items_on(show.main, MOBILE, &[show.backdrop_item])
        }),
    ];
    for (name, gone, edit) in edits {
        let show = show();
        let before = scene_now(&show.service, show.main);
        assert_eq!(copied_ids(&before, &before).len(), 0);
        edit(&show).unwrap();
        let after = scene_now(&show.service, show.main);
        let copied = copied_ids(&before, &after);
        assert_eq!(copied.len(), before.item_count() - gone, "{name}");
        for (old, new) in &copied {
            let (old, new) = (before.item(*old).unwrap(), after.item(*new).unwrap());
            assert_eq!(old.content, new.content, "{name}");
            assert_eq!(after.canvas_of(new.id), Some(MOBILE), "{name}");
        }
        // Undone and done again, the list has the same identifiers.
        show.service.undo().unwrap();
        assert_eq!(
            copied_ids(&after, &scene_now(&show.service, show.main)).len(),
            0
        );
        show.service.redo().unwrap();
        let again = scene_now(&show.service, show.main);
        assert_eq!(copied_ids(&before, &again), copied, "{name}");
        // And the other way, for whoever saw it undone.
        let back = renamed_ids(&after, &before);
        assert_eq!(back.len(), copied.len(), "{name}");
        assert!(copied.iter().all(|(old, new)| back.get(new) == Some(old)));
        assert_eq!(renamed_ids(&before, &after), copied, "{name}");
    }
}

#[test]
fn of_two_items_showing_a_source_the_one_removed_is_told_from_the_other() {
    let show = show();
    show.service
        .remove_items(show.main, &[show.overlay_in_main])
        .unwrap();
    let copy = show
        .service
        .duplicate_item(show.main, show.backdrop_item)
        .unwrap();
    show.service
        .set_item_transform(show.main, copy, at(300.0, 0.0), None)
        .unwrap();
    let before = scene_now(&show.service, show.main);
    for (gone, left) in [(show.backdrop_item, copy), (copy, show.backdrop_item)] {
        show.service
            .remove_items_on(show.main, MOBILE, &[gone])
            .unwrap();
        let after = scene_now(&show.service, show.main);
        let copied = copied_ids(&before, &after);
        assert_eq!(copied.get(&gone), None);
        let kept = after.item(copied[&left]).unwrap();
        assert_eq!(kept.transform, before.item(left).unwrap().transform);
        show.service.undo().unwrap();
    }
}
