//! Instances of a source (ADR-0458): placed again, each with a look of its
//! own, told apart on the two canvases, and the source kept until the last
//! one goes.

use openrecord_domain::scene::{ColorCorrection, EffectProblem, Scene, SceneItem, SourceFilter};
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};

use super::*;

const PC: StudioCanvas = StudioCanvas::Pc;
const MOBILE: StudioCanvas = StudioCanvas::Mobile;

fn scene_now(service: &SceneService, scene: SceneId) -> Scene {
    service.snapshot().scene(scene).unwrap().clone()
}

fn shown(service: &SceneService, scene: SceneId, canvas: StudioCanvas) -> Vec<SceneItem> {
    scene_now(service, scene).items_on(canvas).to_vec()
}

/// [`show`] whose Empty scene places Backdrop twice on the PC canvas and
/// nothing on a Mobile canvas of its own. Returns the two items.
fn twice() -> (Show, [SceneItemId; 2]) {
    let show = show();
    let items = [0, 1].map(|_| {
        show.service
            .place_source_to(show.empty, PC.into(), show.backdrop)
            .unwrap()
            .pc
            .unwrap()
    });
    (show, items)
}

#[test]
fn a_source_placed_again_is_the_same_source_in_one_entry() {
    let show = show();
    let service = &show.service;
    let before = service.snapshot();
    let item = service.place_source(show.empty, show.backdrop).unwrap();
    assert_eq!(service.undo_label(), Some(EditLabel::PlaceSource));
    let after = service.snapshot();
    assert_eq!(after.sources(), before.sources());
    assert_eq!(after.source_instances()[&show.backdrop], 2);
    let placed = after.item(show.empty, item).unwrap();
    assert_eq!(placed.content, ItemContent::Source(show.backdrop));
    // The Mobile canvas goes on following.
    assert!(!after.scene(show.empty).unwrap().has_own_mobile_items());
    service.undo().unwrap();
    assert_eq!(*service.snapshot(), *before);

    let gone = SourceId::from_raw(999);
    refused(service, &SceneError::UnknownSource(gone), || {
        service.place_source(show.empty, gone).map(drop)
    });
    refused(service, &SceneError::UnknownSource(gone), || {
        service
            .place_source_to(show.empty, CanvasTarget::Both, gone)
            .map(drop)
    });
    let no_scene = SceneId::from_raw(999);
    refused(service, &SceneError::UnknownScene(no_scene), || {
        service.place_source(no_scene, show.backdrop).map(drop)
    });
}

#[test]
fn placed_on_both_canvases_it_is_one_instance_seen_twice() {
    let show = show();
    let service = &show.service;
    let placed = service
        .place_source_to(show.main, CanvasTarget::Both, show.backdrop)
        .unwrap();
    let main = scene_now(service, show.main);
    let on = |id: Option<SceneItemId>| main.item(id.unwrap()).unwrap();
    assert_eq!(main.paired(on(placed.pc)), placed.mobile);
    // The one there before has its own copy.
    let copy = main.items_on(MOBILE)[0].id;
    assert_eq!(main.paired(on(Some(show.backdrop_item))), Some(copy));
    assert_eq!(service.snapshot().source_instances()[&show.backdrop], 2);
}

#[test]
fn of_two_instances_the_one_put_on_mobile_is_the_one_there() {
    for picked in [0, 1] {
        let (show, items) = twice();
        let service = &show.service;
        let (one, other) = (items[picked], items[1 - picked]);
        let put = service.put_items_on(show.empty, &[one], MOBILE).unwrap();
        let scene = scene_now(service, show.empty);
        let on = |id| scene.item(id).unwrap();
        assert!(scene.is_shown_on(MOBILE, on(one)));
        assert!(!scene.is_shown_on(MOBILE, on(other)));
        assert_eq!(scene.counterparts(MOBILE, on(one)), put);
        assert_eq!(scene.counterparts(MOBILE, on(other)), []);

        // Again: nothing changes. The other one goes there apart.
        let revision = service.revision();
        let again = service.put_items_on(show.empty, &[one], MOBILE);
        assert_eq!(again.as_ref(), Ok(&put));
        assert_eq!(service.revision(), revision);
        let second = service.put_items_on(show.empty, &[other], MOBILE).unwrap();
        assert_ne!(second, put);
        let scene = scene_now(service, show.empty);
        assert_eq!(scene.items_on(MOBILE).len(), 2);
        assert_eq!(scene.counterparts(MOBILE, scene.item(one).unwrap()), put);
    }
}

#[test]
fn both_instances_put_there_together_are_two_there() {
    let (show, items) = twice();
    let put = show
        .service
        .put_items_on(show.empty, &items, MOBILE)
        .unwrap();
    assert_eq!(put.len(), 2);
    let scene = scene_now(&show.service, show.empty);
    for (item, copy) in items.iter().zip(&put) {
        assert_eq!(scene.paired(scene.item(*item).unwrap()), Some(*copy));
    }
    // Another order on one canvas changes no pair.
    let to = ItemLocation {
        group: None,
        index: 1,
    };
    show.service
        .move_item_on(show.empty, MOBILE, put[0], to, None)
        .unwrap();
    let scene = scene_now(&show.service, show.empty);
    assert_eq!(scene.paired(scene.item(items[0]).unwrap()), Some(put[0]));
}

#[test]
fn a_copy_is_an_instance_of_its_own_on_its_canvas() {
    let show = show();
    let service = &show.service;
    let copy = service
        .duplicate_item_on(show.main, MOBILE, show.backdrop_item)
        .unwrap();
    let main = scene_now(service, show.main);
    let copy = main.item(copy).unwrap();
    assert_eq!(copy.stands_for, None);
    assert!(!main.is_shown_on(PC, copy), "on Mobile only");
    let backdrop = main.item(show.backdrop_item).unwrap();
    assert_eq!(main.counterparts(MOBILE, backdrop).len(), 1);
}

#[test]
fn a_scene_copied_or_imported_keeps_which_item_stands_for_which() {
    let (show, items) = twice();
    let service = &show.service;
    service
        .put_items_on(show.empty, &[items[1]], MOBILE)
        .unwrap();
    let copied = service.duplicate_scene(show.empty).unwrap();
    let imported = service.import(&service.document()).unwrap();
    let index = service.snapshot().scene_index(show.empty).unwrap();
    for scene in [copied, imported[index]] {
        let scene = scene_now(service, scene);
        let pairs = scene.items.iter().map(|item| scene.paired(item));
        let there = scene.items_on(MOBILE)[0].id;
        assert_eq!(pairs.collect::<Vec<_>>(), [None, Some(there)]);
        let link = scene.items_on(MOBILE)[0].stands_for;
        assert_eq!(link, Some(scene.items[1].id));
    }
}

#[test]
fn a_renamed_instance_renames_the_one_that_stands_for_it() {
    let (show, items) = twice();
    let service = &show.service;
    let put = service
        .put_items_on(show.empty, &[items[1]], MOBILE)
        .unwrap()[0];
    let name = |item| {
        let snapshot = service.snapshot();
        snapshot.item(show.empty, item).unwrap().name.clone()
    };
    service
        .rename_item(show.empty, items[0], Some("Wide"))
        .unwrap();
    assert_eq!(name(put), None);
    service
        .rename_item(show.empty, items[1], Some("Face"))
        .unwrap();
    assert_eq!(name(put).as_deref(), Some("Face"));
}

#[test]
fn removing_an_instance_keeps_the_others_and_the_last_takes_the_source() {
    let (show, items) = twice();
    let service = &show.service;
    service
        .remove_items(show.main, &[show.backdrop_item])
        .unwrap();
    for (item, left) in [(items[0], 1), (items[1], 0)] {
        assert!(service.snapshot().source(show.backdrop).is_some());
        service.remove_items(show.empty, &[item]).unwrap();
        let counted = service.snapshot().source_instances();
        assert_eq!(counted.get(&show.backdrop).copied().unwrap_or(0), left);
    }
    assert!(service.snapshot().source(show.backdrop).is_none());
    service.undo().unwrap();
    assert!(service.snapshot().source(show.backdrop).is_some());
}

#[test]
fn each_instance_has_a_look_of_its_own() {
    let (show, [one, other]) = twice();
    let service = &show.service;
    let before = shown(service, show.empty, PC);
    let correction = SourceFilter::ColorCorrection(ColorCorrection::default());
    service
        .add_item_filter(show.empty, one, correction)
        .unwrap();
    service
        .set_item_opacity_on(show.empty, PC, one, 0.5, None)
        .unwrap();
    let after = shown(service, show.empty, PC);
    assert_eq!(after[1], before[1]);
    assert_eq!(after[1].id, other);
    assert!((after[0].opacity - 0.5).abs() < f32::EPSILON);
    assert_eq!(after[0].filters.len(), 1);
}

#[test]
fn an_opacity_drag_is_one_entry_on_either_canvas() {
    for canvas in [PC, MOBILE] {
        let show = show();
        let service = &show.service;
        let before = service.snapshot();
        let depth = service.undo_depth();
        let gesture = Some(service.begin_gesture());
        let mut item = show.backdrop_item;
        // The first value is the one it has: nothing is made yet.
        for value in [1.0, 0.75, 0.5, 0.25] {
            item = service
                .set_item_opacity_on(show.main, canvas, item, value, gesture)
                .unwrap();
        }
        assert_eq!(service.undo_depth(), depth + 1, "{canvas:?}");
        assert_eq!(service.undo_label(), Some(EditLabel::OpacityItem));
        let main = scene_now(service, show.main);
        assert!((main.item(item).unwrap().opacity - 0.25).abs() < f32::EPSILON);
        // Changed on Mobile, the PC canvas keeps its own.
        assert_eq!(main.has_own_mobile_items(), canvas == MOBILE);
        let pc = main.items_on(PC)[0].opacity;
        assert!((pc - if canvas == PC { 0.25 } else { 1.0 }).abs() < f32::EPSILON);
        service.undo().unwrap();
        assert_eq!(*service.snapshot(), *before);
    }
}

#[test]
fn an_opacity_out_of_range_or_of_a_nested_scene_is_refused() {
    let show = show();
    let service = &show.service;
    for (item, value, problem) in [
        (show.backdrop_item, 1.5, EffectProblem::Opacity),
        (show.backdrop_item, f32::NAN, EffectProblem::NotFinite),
        (show.overlay_in_main, 0.5, EffectProblem::NotASource),
    ] {
        for canvas in [PC, MOBILE] {
            refused(service, &SceneError::InvalidEffect(problem), || {
                service
                    .set_item_opacity_on(show.main, canvas, item, value, None)
                    .map(drop)
            });
        }
    }
}

/// Every way an instance of a scene can come into a scene refuses a loop.
#[test]
fn a_scene_cannot_come_to_contain_itself_by_an_instance() {
    let show = show();
    let service = &show.service;
    let nested = [show.overlay_in_main];
    refused(service, &SceneError::Cycle, || {
        service
            .copy_items(show.main, &nested, show.overlay)
            .map(drop)
    });
    for target in [CanvasTarget::Both, MOBILE.into()] {
        for host in [show.main, show.overlay] {
            refused(service, &SceneError::Cycle, || {
                service
                    .add_nested_scene_to(host, target, show.main)
                    .map(drop)
            });
        }
    }
    // A second instance of a scene beside the first is no loop.
    service
        .duplicate_item(show.main, show.overlay_in_main)
        .unwrap();
}
