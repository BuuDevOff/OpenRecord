//! Show a scene from the keyboard: one shortcut for each of the first
//! nine scenes of the rail, from the top.
//!
//! They work in the whole Production tab and, once switched on, while
//! Open Record is in the background (ADR-0248), so a scene can be changed
//! from a game being recorded. Each does what a click on the scene does:
//! the scene goes on air, or into the Preview in studio mode.
//!
//! None has keys until the user gives it some on the Hotkeys page: any
//! default could be keys the user already gave another shortcut. A
//! shortcut goes by the place in the rail, not by the scene, for the
//! collection may be switched. A place without a scene does nothing.

use gpui::{actions, Action, App, Div, Entity, InteractiveElement as _};

use super::scenes::ScenesRail;
use crate::locale::Key;
use crate::services::UiServices;

actions!(
    production,
    [
        /// Show the first scene of the rail.
        ShowScene1,
        /// Show the second scene of the rail.
        ShowScene2,
        /// Show the third scene of the rail.
        ShowScene3,
        /// Show the fourth scene of the rail.
        ShowScene4,
        /// Show the fifth scene of the rail.
        ShowScene5,
        /// Show the sixth scene of the rail.
        ShowScene6,
        /// Show the seventh scene of the rail.
        ShowScene7,
        /// Show the eighth scene of the rail.
        ShowScene8,
        /// Show the ninth scene of the rail.
        ShowScene9,
    ]
);

/// The identifier of each shortcut and what it does, in the rail's order.
pub(super) fn all() -> [(&'static str, Key); 9] {
    [
        (ShowScene1::name_for_type(), Key::HotkeysScene1),
        (ShowScene2::name_for_type(), Key::HotkeysScene2),
        (ShowScene3::name_for_type(), Key::HotkeysScene3),
        (ShowScene4::name_for_type(), Key::HotkeysScene4),
        (ShowScene5::name_for_type(), Key::HotkeysScene5),
        (ShowScene6::name_for_type(), Key::HotkeysScene6),
        (ShowScene7::name_for_type(), Key::HotkeysScene7),
        (ShowScene8::name_for_type(), Key::HotkeysScene8),
        (ShowScene9::name_for_type(), Key::HotkeysScene9),
    ]
}

/// The place in the rail, from 0, whose scene the shortcut `id` shows.
pub(super) fn place(id: &str) -> Option<usize> {
    all().iter().position(|(name, _)| *name == id)
}

/// The action the shortcut `id` runs, for the keymap.
pub(super) fn action(id: &str) -> Option<Box<dyn Action>> {
    let actions: [Box<dyn Action>; 9] = [
        Box::new(ShowScene1),
        Box::new(ShowScene2),
        Box::new(ShowScene3),
        Box::new(ShowScene4),
        Box::new(ShowScene5),
        Box::new(ShowScene6),
        Box::new(ShowScene7),
        Box::new(ShowScene8),
        Box::new(ShowScene9),
    ];
    actions.into_iter().find(|action| action.name() == id)
}

/// Pick the scene at `place` in `rail`, as a click on it does; nothing
/// when the collection has no scene there.
pub(super) fn show(rail: &Entity<ScenesRail>, place: usize, cx: &mut App) {
    let scenes = cx.global::<UiServices>().scenes.service.snapshot();
    if let Some(scene) = scenes.scenes().get(place).map(|scene| scene.id) {
        rail.update(cx, |rail, cx| rail.select_scene(scene, cx));
    }
}

/// `root` with the handlers of the shortcuts.
pub(super) fn on_actions(root: Div, rail: &Entity<ScenesRail>) -> Div {
    fn at<A: Action>(root: Div, rail: &Entity<ScenesRail>, place: usize) -> Div {
        let rail = rail.clone();
        root.on_action(move |_: &A, _, cx| show(&rail, place, cx))
    }
    let root = at::<ShowScene1>(root, rail, 0);
    let root = at::<ShowScene2>(root, rail, 1);
    let root = at::<ShowScene3>(root, rail, 2);
    let root = at::<ShowScene4>(root, rail, 3);
    let root = at::<ShowScene5>(root, rail, 4);
    let root = at::<ShowScene6>(root, rail, 5);
    let root = at::<ShowScene7>(root, rail, 6);
    let root = at::<ShowScene8>(root, rail, 7);
    at::<ShowScene9>(root, rail, 8)
}
