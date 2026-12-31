//! Tests of the scene service.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use futures::executor::block_on;
use futures::FutureExt;
use openrecord_domain::canvas::Size;
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::scene::{
    Affine2, ItemContent, ItemLocation, NameProblem, SceneCollection, SceneError, Transform, Vec2,
};
use openrecord_domain::source::{SourceKind, SourceKindTag};

use super::*;
use crate::errors::ApplicationError;
use crate::in_memory::InMemorySceneRepository;
use crate::ports::scenes::{SceneCollectionRepository, SceneDocument};

mod canvases;
mod copying;
mod effects;
mod files;
mod instances;
mod layers;
mod random;
mod region;
mod scale_filter;
mod transforms;

fn color() -> SourceKind {
    SourceKindTag::Color.default_kind()
}

/// Main places Backdrop (a colour) and Overlay; Overlay places Title (a
/// text); Empty is empty.
struct Show {
    service: SceneService,
    main: SceneId,
    overlay: SceneId,
    empty: SceneId,
    backdrop: SourceId,
    backdrop_item: SceneItemId,
    title: SourceId,
    overlay_in_main: SceneItemId,
}

fn show() -> Show {
    let service = SceneService::in_memory();
    let main = service.add_scene(Some("Main")).unwrap();
    let overlay = service.add_scene(Some("Overlay")).unwrap();
    let empty = service.add_scene(Some("Empty")).unwrap();
    let (backdrop, backdrop_item) = service.add_source(main, color(), Some("Backdrop")).unwrap();
    let (title, _) = service
        .add_source(overlay, SourceKindTag::Text.default_kind(), None)
        .unwrap();
    let overlay_in_main = service.add_nested_scene(main, overlay).unwrap();
    Show {
        service,
        main,
        overlay,
        empty,
        backdrop,
        backdrop_item,
        title,
        overlay_in_main,
    }
}

fn item_ids(service: &SceneService, scene: SceneId) -> Vec<u64> {
    service
        .snapshot()
        .scene(scene)
        .unwrap()
        .walk()
        .map(|item| item.id.get())
        .collect()
}

fn root_ids(service: &SceneService, scene: SceneId) -> Vec<u64> {
    service
        .snapshot()
        .scene(scene)
        .unwrap()
        .items
        .iter()
        .map(|item| item.id.get())
        .collect()
}

/// Run `intent`; it must fail with `error` and change nothing: not the
/// collection, the history, the revision or the allocator.
fn refused(
    service: &SceneService,
    error: &SceneError,
    intent: impl FnOnce() -> Result<(), SceneError>,
) {
    let before = service.document();
    let depth = service.undo_depth();
    let revision = service.revision();
    assert_eq!(intent().as_ref().unwrap_err(), error);
    assert_eq!(service.document(), before);
    assert_eq!(service.undo_depth(), depth);
    assert_eq!(service.revision(), revision);
}

#[test]
fn scenes_get_default_names_and_names_stay_unique() {
    let service = SceneService::in_memory();
    let first = service.add_scene(None).unwrap();
    let second = service.add_scene(None).unwrap();
    let snapshot = service.snapshot();
    assert_eq!(snapshot.scene(first).unwrap().name, "Scene");
    assert_eq!(snapshot.scene(second).unwrap().name, "Scene 2");
    refused(&service, &SceneError::DuplicateSceneName, || {
        service.add_scene(Some(" Scene ")).map(drop)
    });
    refused(&service, &SceneError::DuplicateSceneName, || {
        service.rename_scene(second, "Scene")
    });
    // Renaming a scene to its own name changes nothing and records nothing.
    let depth = service.undo_depth();
    service.rename_scene(first, "Scene").unwrap();
    assert_eq!(service.undo_depth(), depth);
    service.rename_scene(first, "  Intro ").unwrap();
    assert_eq!(service.snapshot().scene(first).unwrap().name, "Intro");
    assert_eq!(service.undo_label(), Some(EditLabel::RenameScene));
}

#[test]
fn a_cycle_is_refused_without_a_trace() {
    let show = show();
    let service = &show.service;
    refused(service, &SceneError::Cycle, || {
        service.add_nested_scene(show.overlay, show.main).map(drop)
    });
    refused(service, &SceneError::Cycle, || {
        service.add_nested_scene(show.main, show.main).map(drop)
    });
    // Empty placed inside a group of Main: Empty cannot place Main.
    let inner = service.add_nested_scene(show.main, show.empty).unwrap();
    let group = service.group_items(show.main, &[inner]).unwrap();
    assert_eq!(
        service.snapshot().scene(show.main).unwrap().locate(inner),
        Some(ItemLocation {
            group: Some(group),
            index: 0
        })
    );
    refused(service, &SceneError::Cycle, || {
        service.add_nested_scene(show.empty, show.main).map(drop)
    });
}

#[test]
fn grouping_contiguous_items_then_ungrouping_restores_them() {
    let show = show();
    let service = &show.service;
    let (_, second) = service.add_source(show.main, color(), None).unwrap();
    let before = service.snapshot();
    let order = root_ids(service, show.main);
    // Backdrop, Overlay, Color: group the last two.
    let group = service
        .group_items(show.main, &[second, show.overlay_in_main])
        .unwrap();
    let grouped = service.snapshot();
    let main = grouped.scene(show.main).unwrap();
    assert_eq!(
        root_ids(service, show.main),
        [show.backdrop_item.get(), group.get()]
    );
    assert_eq!(
        main.item(group)
            .unwrap()
            .members()
            .iter()
            .map(|m| m.id)
            .collect::<Vec<_>>(),
        [show.overlay_in_main, second]
    );
    assert_eq!(main.item(group).unwrap().name.as_deref(), Some("Group"));
    assert_eq!(service.undo_label(), Some(EditLabel::Group));
    service.ungroup(show.main, group).unwrap();
    assert_eq!(root_ids(service, show.main), order);
    assert_eq!(*service.snapshot(), *before);
    // Both steps undo exactly.
    service.undo().unwrap();
    assert_eq!(*service.snapshot(), *grouped);
    service.undo().unwrap();
    assert_eq!(*service.snapshot(), *before);
}

#[test]
fn grouping_scattered_items_places_the_group_at_the_front_most() {
    let show = show();
    let service = &show.service;
    let (_, third) = service.add_source(show.main, color(), None).unwrap();
    // Backdrop, Overlay, Color: group Backdrop and Color.
    let group = service
        .group_items(show.main, &[third, show.backdrop_item])
        .unwrap();
    assert_eq!(
        root_ids(service, show.main),
        [show.overlay_in_main.get(), group.get()]
    );
    assert_eq!(
        item_ids(service, show.main),
        [
            show.overlay_in_main.get(),
            group.get(),
            show.backdrop_item.get(),
            third.get()
        ]
    );
    // A second group gets a free name; groups and members cannot be
    // grouped again.
    let other = service
        .group_items(show.main, &[show.overlay_in_main])
        .unwrap();
    let snapshot = service.snapshot();
    let name = snapshot.item(show.main, other).unwrap().name.as_deref();
    assert_eq!(name, Some("Group 2"));
    refused(service, &SceneError::GroupInGroup, || {
        service.group_items(show.main, &[group]).map(drop)
    });
    refused(service, &SceneError::GroupInGroup, || {
        service.group_items(show.main, &[third]).map(drop)
    });
    refused(service, &SceneError::NothingSelected, || {
        service.group_items(show.main, &[]).map(drop)
    });
    refused(service, &SceneError::NotAGroup, || {
        service.ungroup(show.main, show.backdrop_item)
    });
}

#[allow(clippy::unnecessary_wraps)] // the resolver's signature
fn sizes(_: SourceId) -> Option<Size> {
    Some(Size::new(320, 180))
}

/// Canvas transform of every layer, keyed by the last item of its path.
fn drawn(service: &SceneService, scene: SceneId) -> Vec<(SceneItemId, Affine2)> {
    let mut layers: Vec<_> = service
        .render_list(scene, Size::new(1920, 1080), &sizes)
        .unwrap()
        .layers
        .into_iter()
        .map(|layer| (*layer.path.last().unwrap(), layer.transform))
        .collect();
    layers.sort_by_key(|(id, _)| *id);
    layers
}

#[test]
fn ungrouping_keeps_every_item_in_place() {
    let show = show();
    let service = &show.service;
    let (_, tilted) = service.add_source(show.main, color(), None).unwrap();
    service
        .set_item_transform(
            show.main,
            tilted,
            Transform {
                position: Vec2::new(100.0, 40.0),
                rotation_deg: 30.0,
                scale: Vec2::new(-0.5, 0.75),
                ..Transform::IDENTITY
            },
            None,
        )
        .unwrap();
    let group = service
        .group_items(show.main, &[show.backdrop_item, tilted])
        .unwrap();
    service
        .set_item_transform(
            show.main,
            group,
            Transform {
                position: Vec2::new(960.0, 540.0),
                rotation_deg: 90.0,
                scale: Vec2::new(-2.0, 2.0),
                ..Transform::IDENTITY
            },
            None,
        )
        .unwrap();
    let before = drawn(service, show.main);
    service.ungroup(show.main, group).unwrap();
    let after = drawn(service, show.main);
    assert_eq!(before.len(), after.len());
    for ((id, inside), (same, outside)) in before.iter().zip(&after) {
        assert_eq!(id, same);
        assert!(
            inside.approx_eq(*outside, 1e-3),
            "{inside:?} != {outside:?}"
        );
    }
}

#[test]
fn an_unevenly_scaled_group_cannot_be_ungrouped() {
    let show = show();
    let service = &show.service;
    let group = service
        .group_items(show.main, &[show.backdrop_item])
        .unwrap();
    service
        .set_item_transform(
            show.main,
            group,
            Transform {
                scale: Vec2::new(2.0, 1.0),
                ..Transform::IDENTITY
            },
            None,
        )
        .unwrap();
    refused(service, &SceneError::GroupNotUniform, || {
        service.ungroup(show.main, group)
    });
    refused(service, &SceneError::GroupNotUniform, || {
        service.move_item(
            show.main,
            show.backdrop_item,
            ItemLocation {
                group: None,
                index: 0,
            },
            None,
        )
    });
}

#[test]
fn moving_into_and_out_of_a_group_keeps_the_place() {
    let show = show();
    let service = &show.service;
    let (_, loose) = service.add_source(show.main, color(), None).unwrap();
    let group = service
        .group_items(show.main, &[show.backdrop_item])
        .unwrap();
    service
        .set_item_transform(
            show.main,
            group,
            Transform {
                position: Vec2::new(50.0, 0.0),
                scale: Vec2::new(0.5, 0.5),
                ..Transform::IDENTITY
            },
            None,
        )
        .unwrap();
    let before = drawn(service, show.main);
    service
        .move_item(
            show.main,
            loose,
            ItemLocation {
                group: Some(group),
                index: 1,
            },
            None,
        )
        .unwrap();
    let inside = drawn(service, show.main);
    for ((_, a), (_, b)) in before.iter().zip(&inside) {
        assert!(a.approx_eq(*b, 1e-3));
    }
    let snapshot = service.snapshot();
    let moved = snapshot.item(show.main, loose).unwrap();
    assert_eq!(moved.transform.position, Vec2::new(-100.0, 0.0));
    assert_eq!(moved.transform.scale, Vec2::new(2.0, 2.0));
    // A group never enters a group, and indexes must exist.
    let other = service
        .group_items(show.main, &[show.overlay_in_main])
        .unwrap();
    refused(service, &SceneError::GroupInGroup, || {
        service.move_item(
            show.main,
            other,
            ItemLocation {
                group: Some(group),
                index: 0,
            },
            None,
        )
    });
    refused(service, &SceneError::IndexOutOfRange, || {
        service.move_item(
            show.main,
            loose,
            ItemLocation {
                group: None,
                index: 9,
            },
            None,
        )
    });
}

#[test]
fn removing_a_scene_nested_twice_and_undoing_restores_both_places() {
    let show = show();
    let service = &show.service;
    // Overlay is in Main at the root, and in Empty inside a group.
    let in_empty = service.add_nested_scene(show.empty, show.overlay).unwrap();
    service.group_items(show.empty, &[in_empty]).unwrap();
    let before = service.snapshot();
    service.remove_scene(show.overlay).unwrap();
    let after = service.snapshot();
    assert!(after.scene(show.overlay).is_none());
    assert_eq!(after.references_to_scene(show.overlay), []);
    // Title was only placed by Overlay, so it went with it.
    assert!(after.source(show.title).is_none());
    assert_eq!(service.undo_label(), Some(EditLabel::RemoveScene));
    service.undo().unwrap();
    assert_eq!(*service.snapshot(), *before);
    assert_eq!(
        service.snapshot().references_to_scene(show.overlay).len(),
        2
    );
}

#[test]
fn removing_the_active_scene_points_at_its_neighbour() {
    let show = show();
    let service = &show.service;
    assert_eq!(service.active(), Some(show.main));
    service.set_active(show.overlay).unwrap();
    service.remove_scene(show.overlay).unwrap();
    // Overlay was second: Empty is second now.
    assert_eq!(service.active(), Some(show.empty));
    service.remove_scene(show.empty).unwrap();
    assert_eq!(service.active(), Some(show.main));
    service.remove_scene(show.main).unwrap();
    assert_eq!(service.active(), None);
    service.undo().unwrap();
    assert_eq!(service.active(), Some(show.main));
}

#[test]
fn the_active_scene_is_saved_but_not_undone() {
    let show = show();
    let service = &show.service;
    let depth = service.undo_depth();
    let revision = service.revision();
    service.set_active(show.empty).unwrap();
    assert_eq!(service.undo_depth(), depth);
    assert!(service.revision() > revision);
    assert_eq!(service.document().active, Some(show.empty));
    assert_eq!(
        service.set_active(SceneId::from_raw(999)),
        Err(SceneError::UnknownScene(SceneId::from_raw(999)))
    );
}

#[test]
fn a_shared_source_lives_until_its_last_item_goes() {
    let show = show();
    let service = &show.service;
    let copy = service
        .duplicate_item(show.main, show.backdrop_item)
        .unwrap();
    let source_index = service.snapshot().source_index(show.backdrop).unwrap();
    service
        .remove_items(show.main, &[show.backdrop_item])
        .unwrap();
    assert!(service.snapshot().source(show.backdrop).is_some());
    let before_last = service.snapshot();
    service.remove_items(show.main, &[copy]).unwrap();
    assert!(service.snapshot().source(show.backdrop).is_none());
    service.undo().unwrap();
    assert_eq!(*service.snapshot(), *before_last);
    assert_eq!(
        service.snapshot().source_index(show.backdrop),
        Some(source_index)
    );
    // A source placed in another scene survives too.
    let elsewhere = service.duplicate_scene(show.main).unwrap();
    service.remove_items(show.main, &[copy]).unwrap();
    assert!(service.snapshot().source(show.backdrop).is_some());
    let snapshot = service.snapshot();
    assert_eq!(snapshot.references_to_source(show.backdrop).len(), 1);
    assert_eq!(
        snapshot.references_to_source(show.backdrop)[0].scene,
        elsewhere
    );
    refused(service, &SceneError::NothingSelected, || {
        service.remove_items(show.main, &[])
    });
    refused(
        service,
        &SceneError::UnknownItem(SceneItemId::from_raw(999)),
        || service.remove_items(show.main, &[SceneItemId::from_raw(999)]),
    );
}

#[test]
fn duplicating_a_scene_shares_its_sources_under_new_ids() {
    let show = show();
    let service = &show.service;
    let group = service
        .group_items(show.main, &[show.backdrop_item])
        .unwrap();
    let max_before = service.snapshot().max_id();
    let copy = service.duplicate_scene(show.main).unwrap();
    let snapshot = service.snapshot();
    let original = snapshot.scene(show.main).unwrap();
    let duplicate = snapshot.scene(copy).unwrap();
    assert_eq!(duplicate.name, "Main 2");
    assert_eq!(snapshot.scene_index(copy), Some(1));
    assert!(copy.get() > max_before);
    let pairs: Vec<_> = original.walk().zip(duplicate.walk()).collect();
    assert_eq!(pairs.len(), original.item_count());
    for (old, new) in pairs {
        assert!(new.id.get() > max_before);
        assert_eq!(old.transform, new.transform);
        match (&old.content, &new.content) {
            (ItemContent::Source(a), ItemContent::Source(b)) => assert_eq!(a, b),
            (ItemContent::Scene(a), ItemContent::Scene(b)) => assert_eq!(a, b),
            (ItemContent::Group(_), ItemContent::Group(_)) => assert_eq!(old.id, group),
            other => panic!("content differs: {other:?}"),
        }
    }
    assert_eq!(snapshot.sources().len(), 2);
    // The next copy takes the next free number.
    let third = service.duplicate_scene(show.main).unwrap();
    assert_eq!(service.snapshot().scene(third).unwrap().name, "Main 3");
}

#[test]
fn duplicating_an_item_places_the_copy_in_front_of_it() {
    let show = show();
    let service = &show.service;
    let copy = service
        .duplicate_item(show.main, show.backdrop_item)
        .unwrap();
    assert_eq!(
        root_ids(service, show.main),
        [
            show.backdrop_item.get(),
            copy.get(),
            show.overlay_in_main.get()
        ]
    );
    let snapshot = service.snapshot();
    assert_eq!(
        snapshot.item(show.main, copy).unwrap().content,
        ItemContent::Source(show.backdrop)
    );
    let group = service.group_items(show.main, &[copy]).unwrap();
    let group_copy = service.duplicate_item(show.main, group).unwrap();
    let snapshot = service.snapshot();
    let members = snapshot.item(show.main, group_copy).unwrap().members();
    assert_eq!(members.len(), 1);
    assert_ne!(members[0].id, copy);
    assert_eq!(members[0].content, ItemContent::Source(show.backdrop));
}

/// A collection from another file: Main (placing Lower third), Lower
/// third (placing a colour inside a group), and Intro.
fn other_file() -> SceneDocument {
    let other = SceneService::in_memory();
    let main = other.add_scene(Some("Main")).unwrap();
    let lower = other.add_scene(Some("Lower third")).unwrap();
    other.add_scene(Some("Intro")).unwrap();
    let (_, bar) = other.add_source(lower, color(), Some("Bar")).unwrap();
    other.group_items(lower, &[bar]).unwrap();
    other.add_nested_scene(main, lower).unwrap();
    other.document()
}

#[test]
fn import_remaps_every_id_renames_clashes_and_undoes_at_once() {
    let show = show();
    let service = &show.service;
    let before = service.snapshot();
    let max_before = before.max_id();
    let depth = service.undo_depth();
    let file = other_file();
    let created = service.import(&file).unwrap();
    assert_eq!(service.undo_depth(), depth + 1);
    assert_eq!(service.undo_label(), Some(EditLabel::Import));
    let snapshot = service.snapshot();
    let names: Vec<&str> = created
        .iter()
        .map(|id| snapshot.scene(*id).unwrap().name.as_str())
        .collect();
    assert_eq!(names, ["Main 2", "Lower third", "Intro"]);
    // Every imported identifier is new, and references follow.
    for id in &created {
        let scene = snapshot.scene(*id).unwrap();
        assert!(scene.id.get() > max_before);
        for item in scene.walk() {
            assert!(item.id.get() > max_before);
        }
    }
    let imported_main = snapshot.scene(created[0]).unwrap();
    assert_eq!(
        imported_main.items[0].content,
        ItemContent::Scene(created[1])
    );
    assert_eq!(snapshot.sources().len(), before.sources().len() + 1);
    assert!(snapshot.sources().last().unwrap().id.get() > max_before);
    service.undo().unwrap();
    assert_eq!(*service.snapshot(), *before);
    service.redo().unwrap();
    assert_eq!(*service.snapshot(), *snapshot);
}

#[test]
fn an_import_past_the_limits_changes_nothing() {
    let show = show();
    let service = &show.service;
    let big = SceneService::in_memory();
    let scene = big.add_scene(Some("Big")).unwrap();
    let (_, first) = big.add_source(scene, color(), None).unwrap();
    for _ in 0..999 {
        big.duplicate_item(scene, first).unwrap();
    }
    let file = big.document();
    // The show has 3 items: nineteen copies of 1000 fit in the 20000
    // items allowed, the twentieth does not.
    for _ in 0..19 {
        service.import(&file).unwrap();
    }
    refused(
        service,
        &SceneError::TooMany(openrecord_domain::scene::Limit::Items),
        || service.import(&file).map(drop),
    );
}

#[test]
fn a_gesture_merges_into_one_entry() {
    let show = show();
    let service = &show.service;
    let before = service.snapshot();
    let depth = service.undo_depth();
    let gesture = service.begin_gesture();
    for x in [10.0, 20.0, 30.0] {
        service
            .set_item_transform(
                show.main,
                show.backdrop_item,
                Transform {
                    position: Vec2::new(x, 0.0),
                    ..Transform::IDENTITY
                },
                Some(gesture),
            )
            .unwrap();
    }
    assert_eq!(service.undo_depth(), depth + 1);
    service.undo().unwrap();
    assert_eq!(*service.snapshot(), *before);
    service.redo().unwrap();
    let position = |service: &SceneService| {
        service
            .snapshot()
            .item(show.main, show.backdrop_item)
            .unwrap()
            .transform
            .position
    };
    assert_eq!(position(service), Vec2::new(30.0, 0.0));
    // After a redo, the same gesture starts a new entry.
    let move_to = |x: f32, gesture| {
        service
            .set_item_transform(
                show.main,
                show.backdrop_item,
                Transform {
                    position: Vec2::new(x, 0.0),
                    ..Transform::IDENTITY
                },
                gesture,
            )
            .unwrap();
    };
    move_to(40.0, Some(gesture));
    assert_eq!(service.undo_depth(), depth + 2);
    move_to(50.0, Some(gesture));
    assert_eq!(service.undo_depth(), depth + 2);
    // Another gesture, no gesture, or the end of the gesture split.
    let other = service.begin_gesture();
    move_to(60.0, Some(other));
    assert_eq!(service.undo_depth(), depth + 3);
    move_to(70.0, None);
    move_to(80.0, None);
    assert_eq!(service.undo_depth(), depth + 5);
    move_to(90.0, Some(other));
    service.end_gesture(other);
    move_to(100.0, Some(other));
    assert_eq!(service.undo_depth(), depth + 7);
    // A different target with the same gesture splits too.
    service.move_scene(show.empty, 0, Some(other)).unwrap();
    assert_eq!(service.undo_depth(), depth + 8);
}

#[test]
fn the_history_keeps_the_last_hundred_entries() {
    let service = SceneService::in_memory();
    let scene = service.add_scene(Some("Name 0")).unwrap();
    for n in 1..=HISTORY_CAPACITY + 5 {
        service.rename_scene(scene, &format!("Name {n}")).unwrap();
    }
    assert_eq!(service.undo_depth(), HISTORY_CAPACITY);
    while service.undo().unwrap().is_some() {}
    // The add and the first five renames were dropped.
    assert_eq!(service.snapshot().scene(scene).unwrap().name, "Name 5");
    assert_eq!(service.redo_depth(), HISTORY_CAPACITY);
}

#[test]
fn a_locked_item_refuses_transforms_but_undo_still_moves_it() {
    let show = show();
    let service = &show.service;
    let group = service
        .group_items(show.main, &[show.backdrop_item])
        .unwrap();
    service
        .set_item_transform(
            show.main,
            group,
            Transform {
                position: Vec2::new(100.0, 0.0),
                ..Transform::IDENTITY
            },
            None,
        )
        .unwrap();
    service
        .set_item_locked(show.main, show.backdrop_item, true)
        .unwrap();
    assert_eq!(service.undo_label(), Some(EditLabel::LockItem));
    refused(service, &SceneError::Locked, || {
        service.set_item_transform(show.main, show.backdrop_item, Transform::IDENTITY, None)
    });
    // Leaving the group rewrites the locked item's transform, and undoing
    // that writes the old one back while the item stays locked.
    let inside = service.snapshot();
    service
        .move_item(
            show.main,
            show.backdrop_item,
            ItemLocation {
                group: None,
                index: 0,
            },
            None,
        )
        .unwrap();
    let moved = service.snapshot();
    let item = moved.item(show.main, show.backdrop_item).unwrap();
    assert!(item.locked);
    assert_eq!(item.transform.position, Vec2::new(100.0, 0.0));
    service.undo().unwrap();
    assert_eq!(*service.snapshot(), *inside);
}

#[test]
fn hidden_and_renamed_items_undo() {
    let show = show();
    let service = &show.service;
    let before = service.snapshot();
    service
        .set_item_visible(show.main, show.overlay_in_main, false)
        .unwrap();
    assert_eq!(service.undo_label(), Some(EditLabel::HideItem));
    service
        .rename_item(show.main, show.overlay_in_main, Some("  Top bar "))
        .unwrap();
    let snapshot = service.snapshot();
    let item = snapshot.item(show.main, show.overlay_in_main).unwrap();
    assert_eq!(item.name.as_deref(), Some("Top bar"));
    assert!(!item.visible);
    service
        .rename_item(show.main, show.overlay_in_main, Some("   "))
        .unwrap();
    assert_eq!(
        service
            .snapshot()
            .item(show.main, show.overlay_in_main)
            .unwrap()
            .name,
        None
    );
    service.rename_source(show.backdrop, "Wall").unwrap();
    service
        .set_source_kind(
            show.backdrop,
            SourceKind::Color {
                rgba: 0xFF00_00FF,
                size: Size::new(640, 360),
            },
            None,
        )
        .unwrap();
    refused(service, &SceneError::KindChanged, || {
        service.set_source_kind(show.backdrop, SourceKindTag::Image.default_kind(), None)
    });
    while service.undo_depth() > 0 && *service.snapshot() != *before {
        service.undo().unwrap();
    }
    assert_eq!(*service.snapshot(), *before);
}

#[test]
fn identifiers_are_never_reused_after_undo() {
    let service = SceneService::in_memory();
    let first = service.add_scene(None).unwrap();
    service.undo().unwrap();
    let second = service.add_scene(None).unwrap();
    assert!(second.get() > first.get());
    assert!(service.document().next_id > second.get());
}

#[test]
fn labels_follow_undo_and_redo() {
    let show = show();
    let service = &show.service;
    service.rename_scene(show.empty, "Spare").unwrap();
    assert_eq!(service.undo(), Ok(Some(EditLabel::RenameScene)));
    assert_eq!(service.redo_label(), Some(EditLabel::RenameScene));
    assert_eq!(service.redo(), Ok(Some(EditLabel::RenameScene)));
    assert_eq!(service.redo(), Ok(None));
    assert_eq!(service.redo_label(), None);
}

#[test]
fn renaming_the_collection_is_one_undo_entry() {
    let show = show();
    let service = &show.service;
    let before = service.document();
    service.rename_collection("  Evening show ").unwrap();
    assert_eq!(service.snapshot().name(), "Evening show");
    assert_eq!(service.undo_label(), Some(EditLabel::RenameCollection));
    assert_eq!(service.undo(), Ok(Some(EditLabel::RenameCollection)));
    assert_eq!(service.document(), before);
    assert_eq!(service.redo(), Ok(Some(EditLabel::RenameCollection)));
    assert_eq!(service.snapshot().name(), "Evening show");

    // The same name records nothing; a blank or overlong one is refused.
    let depth = service.undo_depth();
    service.rename_collection("Evening show").unwrap();
    assert_eq!(service.undo_depth(), depth);
    refused(
        service,
        &SceneError::InvalidName(NameProblem::Empty),
        || service.rename_collection("   "),
    );
    refused(
        service,
        &SceneError::InvalidName(NameProblem::TooLong),
        || service.rename_collection(&"x".repeat(101)),
    );
}

#[test]
fn subscribers_wake_once_per_burst_with_the_latest_revision() {
    let show = show();
    let service = &show.service;
    let mut subscription = service.subscribe();
    assert_eq!(subscription.changed().now_or_never(), None);
    service.rename_scene(show.empty, "One").unwrap();
    service.rename_scene(show.empty, "Two").unwrap();
    service.set_active(show.empty).unwrap();
    let event = block_on(subscription.changed()).unwrap();
    assert_eq!(event.revision, service.revision());
    assert_eq!(subscription.changed().now_or_never(), None);
    // A refused intent and a no-op do not wake anyone.
    let _ = service.rename_scene(show.empty, "Main");
    service.rename_scene(show.empty, "Two").unwrap();
    assert_eq!(subscription.changed().now_or_never(), None);
    service.undo().unwrap();
    assert!(block_on(subscription.changed()).is_some());
    drop(show);
    assert_eq!(block_on(subscription.changed()), None);
}

#[test]
fn the_render_list_is_available_through_the_service() {
    let show = show();
    let service = &show.service;
    let list = service
        .render_list(show.main, Size::new(1920, 1080), &|_| None)
        .unwrap();
    // The colour has a size of its own; the text has none yet.
    assert_eq!(list.layers.len(), 1);
    assert_eq!(list.layers[0].source, show.backdrop);
    assert_eq!(list.unsized_sources, [show.title]);
    assert_eq!(
        service.render_list(SceneId::from_raw(999), Size::new(1, 1), &|_| None),
        Err(SceneError::UnknownScene(SceneId::from_raw(999)))
    );
}

/// A repository that counts saves and fails on demand.
#[derive(Default)]
struct FlakyRepository {
    fail: AtomicBool,
    saves: AtomicUsize,
    saved: Mutex<Option<SceneDocument>>,
}

impl SceneCollectionRepository for FlakyRepository {
    fn load(&self) -> Result<Option<SceneDocument>, ApplicationError> {
        Ok(self.saved.lock().unwrap().clone())
    }

    fn save(&self, document: &SceneDocument) -> Result<(), ApplicationError> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(ApplicationError::Adapter("the disk is full".into()));
        }
        self.saves.fetch_add(1, Ordering::SeqCst);
        *self.saved.lock().unwrap() = Some(document.clone());
        Ok(())
    }
}

#[test]
fn flush_saves_only_changes_and_retries_after_a_failure() {
    let repository = Arc::new(FlakyRepository::default());
    let service = SceneService::new(repository.clone()).unwrap();
    assert_eq!(service.save_state(), SaveState::Saved);
    service.flush().unwrap();
    assert_eq!(repository.saves.load(Ordering::SeqCst), 0);

    let scene = service.add_scene(Some("Main")).unwrap();
    assert_eq!(service.save_state(), SaveState::Pending);
    repository.fail.store(true, Ordering::SeqCst);
    assert!(service.flush().is_err());
    assert_eq!(
        service.save_state(),
        SaveState::Failed("adapter failure: the disk is full".into())
    );
    // The edit stays applied and undoable.
    assert!(service.snapshot().scene(scene).is_some());
    assert_eq!(service.undo_depth(), 1);

    repository.fail.store(false, Ordering::SeqCst);
    service.flush().unwrap();
    assert_eq!(service.save_state(), SaveState::Saved);
    assert_eq!(repository.saves.load(Ordering::SeqCst), 1);
    service.flush().unwrap();
    assert_eq!(repository.saves.load(Ordering::SeqCst), 1);
    let saved = repository.saved.lock().unwrap().clone().unwrap();
    assert_eq!(saved, service.document());
    assert_eq!(saved.active, Some(scene));

    // A reopened service starts from the saved document.
    let reopened = SceneService::new(repository.clone()).unwrap();
    assert_eq!(reopened.document(), saved);
    assert_eq!(reopened.undo_depth(), 0);
}

/// A repository whose `save` says it started, then waits until the test
/// lets it finish.
struct GatedRepository {
    entered: Mutex<mpsc::Sender<()>>,
    release: Mutex<mpsc::Receiver<()>>,
}

impl SceneCollectionRepository for GatedRepository {
    fn load(&self) -> Result<Option<SceneDocument>, ApplicationError> {
        Ok(None)
    }

    fn save(&self, _: &SceneDocument) -> Result<(), ApplicationError> {
        self.entered.lock().unwrap().send(()).unwrap();
        self.release.lock().unwrap().recv().unwrap();
        Ok(())
    }
}

#[test]
fn edits_and_the_save_state_never_wait_for_a_flush_in_progress() {
    // Long enough for a loaded machine; a call that waits for the
    // repository never returns before the test releases it.
    const LIMIT: Duration = Duration::from_secs(10);
    let (entered, started) = mpsc::channel();
    let (release, gate) = mpsc::channel();
    let service = Arc::new(
        SceneService::new(Arc::new(GatedRepository {
            entered: Mutex::new(entered),
            release: Mutex::new(gate),
        }))
        .unwrap(),
    );
    service.add_scene(Some("Main")).unwrap();
    let flushing = {
        let service = Arc::clone(&service);
        std::thread::spawn(move || service.flush())
    };
    started
        .recv_timeout(LIMIT)
        .expect("the flush reached the repository");

    // The repository is writing: the UI thread reads the save state and
    // edits, as the rail does on every change.
    let (report, outcome) = mpsc::channel();
    let probe = {
        let service = Arc::clone(&service);
        std::thread::spawn(move || {
            let during = service.save_state();
            let added = service.add_scene(Some("Intro")).is_ok();
            report.send((during, added, service.save_state())).unwrap();
        })
    };
    let seen = outcome.recv_timeout(LIMIT);
    release.send(()).unwrap();
    flushing.join().unwrap().unwrap();
    probe.join().unwrap();
    let (during, added, after_edit) =
        seen.expect("save_state and an edit returned while the flush was writing");
    assert_eq!(during, SaveState::Pending);
    assert!(added);
    assert_eq!(after_edit, SaveState::Pending);

    // The flush saved what it read; the edit made during it is saved by
    // the next one.
    assert_eq!(service.save_state(), SaveState::Pending);
    release.send(()).unwrap();
    service.flush().unwrap();
    started.recv_timeout(LIMIT).unwrap();
    assert_eq!(service.save_state(), SaveState::Saved);
}

#[test]
fn a_repaired_document_is_saved_again() {
    let mut collection = SceneCollection::empty("Show").unwrap();
    collection
        .insert_scene(
            0,
            openrecord_domain::scene::Scene::new(SceneId::from_raw(7), "Main"),
        )
        .unwrap();
    let repository = Arc::new(InMemorySceneRepository::with(SceneDocument {
        collection,
        active: Some(SceneId::from_raw(3)),
        next_id: 2,
    }));
    let service = SceneService::new(repository.clone()).unwrap();
    assert_eq!(service.active(), Some(SceneId::from_raw(7)));
    assert_eq!(service.document().next_id, 8);
    assert_eq!(service.save_state(), SaveState::Pending);
    service.flush().unwrap();
    assert_eq!(repository.saved().unwrap().unwrap().next_id, 8);
    let fresh = SceneService::new(Arc::new(InMemorySceneRepository::default())).unwrap();
    assert_eq!(fresh.document(), SceneDocument::empty());
    assert_eq!(fresh.save_state(), SaveState::Saved);
}
