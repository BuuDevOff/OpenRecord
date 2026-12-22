//! Tests of the collections the Programs are composed from in studio
//! mode: an edit made in the Preview stays off the Program until a
//! Transition takes it, on both canvases.

use std::sync::Arc;

use openrecord_domain::ids::SceneId;
use openrecord_domain::scene::SceneCollection;
use openrecord_domain::source::SourceKindTag;
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};

use super::StudioService;
use crate::services::scene::SceneService;

const PC: StudioCanvas = StudioCanvas::Pc;
const MOBILE: StudioCanvas = StudioCanvas::Mobile;

/// Two scenes; Live is active and on air on both canvases.
fn show() -> (Arc<SceneService>, StudioService, SceneId, SceneId) {
    let scenes = Arc::new(SceneService::in_memory());
    let live = scenes.add_scene(Some("Live")).unwrap();
    let next = scenes.add_scene(Some("Next")).unwrap();
    let studio = StudioService::new(Arc::clone(&scenes));
    (scenes, studio, live, next)
}

/// How many items `scene` holds in `collection`.
fn items(collection: &SceneCollection, scene: SceneId) -> usize {
    collection.scene(scene).map_or(0, |scene| scene.items.len())
}

/// How many items the Program of `canvas` composes of `scene`: from its
/// copy in studio mode, from the live collection otherwise.
fn on_air(studio: &StudioService, canvas: StudioCanvas, scene: SceneId) -> usize {
    let collection = studio
        .program_scenes(canvas)
        .unwrap_or_else(|| studio.scenes().snapshot());
    items(&collection, scene)
}

#[test]
fn outside_studio_mode_the_program_is_composed_from_the_live_collection() {
    let (scenes, studio, live, _) = show();
    assert!(studio.program_scenes(PC).is_none());
    scenes
        .add_source(live, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    assert!(studio.program_scenes(PC).is_none());
    assert!(studio.program_scenes(MOBILE).is_none());
    assert_eq!(on_air(&studio, PC, live), 1);
}

#[test]
fn an_edit_of_the_scene_on_air_stays_off_the_program_until_a_transition() {
    let (scenes, studio, live, _) = show();
    assert!(studio.enter());
    // The Preview is the Program's scene: the stage edits what is on air.
    assert_eq!(studio.preview(PC), Some(live));
    scenes
        .add_source(live, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    studio.reconcile();
    for canvas in StudioCanvas::ALL {
        assert_eq!(on_air(&studio, canvas, live), 0, "{canvas}");
    }
    // The Transition sends the same scene: no Program change, but the
    // edit goes on air, and the outputs are told.
    let before = studio.revision();
    let changes = studio.transition(CanvasTarget::Both).unwrap();
    assert_eq!(changes.len(), 0);
    assert!(studio.revision() > before);
    for canvas in StudioCanvas::ALL {
        assert_eq!(on_air(&studio, canvas, live), 1, "{canvas}");
    }
}

#[test]
fn a_transition_of_one_canvas_takes_the_edits_on_that_canvas_only() {
    let (scenes, studio, live, _) = show();
    studio.enter();
    scenes
        .add_source(live, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    studio.transition(CanvasTarget::One(MOBILE)).unwrap();
    assert_eq!(on_air(&studio, PC, live), 0);
    assert_eq!(on_air(&studio, MOBILE, live), 1);
    studio.swap(CanvasTarget::One(PC)).unwrap();
    assert_eq!(on_air(&studio, PC, live), 1);
}

#[test]
fn a_prepared_scene_goes_on_air_with_the_edits_made_in_the_preview() {
    let (scenes, studio, live, next) = show();
    studio.enter();
    studio.set_preview(CanvasTarget::Both, next).unwrap();
    scenes
        .add_source(next, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    scenes
        .add_source(next, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    // The Program still shows Live; Next is not on air yet.
    assert_eq!(studio.program(PC), Some(live));
    let changes = studio.transition(CanvasTarget::Both).unwrap();
    assert_eq!(changes.len(), 2);
    for canvas in StudioCanvas::ALL {
        assert_eq!(studio.program(canvas), Some(next));
        assert_eq!(on_air(&studio, canvas, next), 2, "{canvas}");
    }
}

#[test]
fn leaving_studio_mode_composes_the_program_from_the_live_collection_again() {
    let (scenes, studio, live, _) = show();
    studio.enter();
    scenes
        .add_source(live, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    assert_eq!(on_air(&studio, PC, live), 0);
    let before = studio.revision();
    assert!(studio.leave());
    assert!(studio.revision() > before);
    assert!(studio.program_scenes(PC).is_none());
    assert!(studio.program_scenes(MOBILE).is_none());
    assert_eq!(on_air(&studio, PC, live), 1);
}

#[test]
fn a_removed_program_scene_gives_way_to_the_active_one_from_the_live_collection() {
    let (scenes, studio, live, next) = show();
    studio.enter();
    studio.set_preview(CanvasTarget::Both, next).unwrap();
    studio.transition(CanvasTarget::Both).unwrap();
    scenes.set_active(live).unwrap();
    scenes
        .add_source(live, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    scenes.remove_scene(next).unwrap();
    let changes = studio.reconcile();
    assert_eq!(changes.len(), 2);
    for canvas in StudioCanvas::ALL {
        assert_eq!(studio.program(canvas), Some(live));
        // The repair took the live collection, edit included.
        assert_eq!(on_air(&studio, canvas, live), 1, "{canvas}");
    }
}

#[test]
fn an_edit_alone_raises_no_revision_and_takes_no_copy() {
    let (scenes, studio, live, _) = show();
    studio.enter();
    let copy = studio.program_scenes(PC).unwrap();
    let before = studio.revision();
    scenes
        .add_source(live, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    assert_eq!(studio.reconcile().len(), 0);
    assert_eq!(studio.revision(), before);
    assert!(Arc::ptr_eq(&copy, &studio.program_scenes(PC).unwrap()));
}
