//! The program follows the Program of the studio canvas its first
//! enabled canvas has the mode of: a Mobile canvas the Mobile Program.

use std::sync::Arc;

use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::services::program_canvas::FollowedProgram;
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::studio::StudioService;
use openrecord_domain::canvas::CanvasSet;
use openrecord_domain::ids::CanvasId;
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};

use super::studio_canvas::{composed, followed_on};

/// The standard set (PC then Mobile) with the PC canvas turned off when
/// `mobile_only`.
fn store(mobile_only: bool) -> InMemoryPreferencesStore {
    let mut set = CanvasSet::standard();
    if mobile_only {
        set.set_enabled(CanvasId::from_raw(1), false).unwrap();
    }
    let store = InMemoryPreferencesStore::default();
    store.save_canvas_set(Some(&set)).unwrap();
    store
}

#[test]
fn the_first_enabled_canvas_names_the_program_composed() {
    assert_eq!(composed(None), StudioCanvas::Pc);
    // Nothing saved: the standard set, whose first canvas is the PC one.
    let unsaved = InMemoryPreferencesStore::default();
    assert_eq!(composed(Some(&unsaved)), StudioCanvas::Pc);
    assert_eq!(composed(Some(&store(false))), StudioCanvas::Pc);
    assert_eq!(composed(Some(&store(true))), StudioCanvas::Mobile);
}

#[test]
fn a_mobile_canvas_composes_the_mobile_program() {
    let scenes = Arc::new(SceneService::in_memory());
    let pc = scenes.add_scene(Some("Wide")).unwrap();
    let tall = scenes.add_scene(Some("Tall")).unwrap();
    let studio = Arc::new(StudioService::new(Arc::clone(&scenes)));
    studio
        .set_program(CanvasTarget::One(StudioCanvas::Mobile), tall)
        .unwrap();
    let program = FollowedProgram::new(Arc::clone(&studio), StudioCanvas::Pc);
    assert!(followed_on(None, Some(&store(true))).is_none());
    let wide = followed_on(Some(&program), Some(&store(false))).unwrap();
    assert_eq!(wide.scene(), Some(pc));
    let mobile = followed_on(Some(&program), Some(&store(true))).unwrap();
    assert_eq!(mobile.canvas(), StudioCanvas::Mobile);
    assert_eq!(mobile.scene(), Some(tall));
}
