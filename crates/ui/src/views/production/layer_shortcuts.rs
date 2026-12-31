//! Switch a layer over all scenes on or off from the keyboard (ADR-0464):
//! one shortcut for each of the first nine layers of the scenes rail, from
//! the top.
//!
//! As the shortcuts of the scenes (`scene_shortcuts.rs`), they work in the
//! whole Production tab and, once switched on, while Open Record is in the
//! background. None has keys until the user gives it some on the Hotkeys
//! page, and each goes by the place in the list. A place without a layer does
//! nothing. The layer comes or goes on air at once, in studio mode too.

use gpui::{actions, Action, App, Div, InteractiveElement as _};

use crate::locale::Key;
use crate::services::UiServices;

actions!(
    production,
    [
        /// Switch the first layer of the list on or off.
        ToggleLayer1,
        /// Switch the second layer of the list on or off.
        ToggleLayer2,
        /// Switch the third layer of the list on or off.
        ToggleLayer3,
        /// Switch the fourth layer of the list on or off.
        ToggleLayer4,
        /// Switch the fifth layer of the list on or off.
        ToggleLayer5,
        /// Switch the sixth layer of the list on or off.
        ToggleLayer6,
        /// Switch the seventh layer of the list on or off.
        ToggleLayer7,
        /// Switch the eighth layer of the list on or off.
        ToggleLayer8,
        /// Switch the ninth layer of the list on or off.
        ToggleLayer9,
    ]
);

/// The identifier of each shortcut and what it does, in the list's order.
pub(super) fn all() -> [(&'static str, Key); 9] {
    [
        (ToggleLayer1::name_for_type(), Key::HotkeysLayer1),
        (ToggleLayer2::name_for_type(), Key::HotkeysLayer2),
        (ToggleLayer3::name_for_type(), Key::HotkeysLayer3),
        (ToggleLayer4::name_for_type(), Key::HotkeysLayer4),
        (ToggleLayer5::name_for_type(), Key::HotkeysLayer5),
        (ToggleLayer6::name_for_type(), Key::HotkeysLayer6),
        (ToggleLayer7::name_for_type(), Key::HotkeysLayer7),
        (ToggleLayer8::name_for_type(), Key::HotkeysLayer8),
        (ToggleLayer9::name_for_type(), Key::HotkeysLayer9),
    ]
}

/// The place in the list, from 0, whose layer the shortcut `id` switches.
pub(super) fn place(id: &str) -> Option<usize> {
    all().iter().position(|(name, _)| *name == id)
}

/// The action the shortcut `id` runs, for the keymap.
pub(super) fn action(id: &str) -> Option<Box<dyn Action>> {
    let actions: [Box<dyn Action>; 9] = [
        Box::new(ToggleLayer1),
        Box::new(ToggleLayer2),
        Box::new(ToggleLayer3),
        Box::new(ToggleLayer4),
        Box::new(ToggleLayer5),
        Box::new(ToggleLayer6),
        Box::new(ToggleLayer7),
        Box::new(ToggleLayer8),
        Box::new(ToggleLayer9),
    ];
    actions.into_iter().find(|action| action.name() == id)
}

/// Switch the layer at `place` of the list, the front one first, as its
/// button does; nothing when there is none.
pub(super) fn toggle(place: usize, cx: &App) {
    let service = &cx.global::<UiServices>().scenes.service;
    let scenes = service.snapshot();
    if let Some(layer) = scenes.layers().iter().rev().nth(place) {
        // Refused only when the layer is gone since it was read.
        let _ = service.set_layer_visible(layer.scene, !layer.visible);
    }
}

/// `root` with the handlers of the shortcuts.
pub(super) fn on_actions(root: Div) -> Div {
    fn at<A: Action>(root: Div, place: usize) -> Div {
        root.on_action(move |_: &A, _, cx| toggle(place, cx))
    }
    let root = at::<ToggleLayer1>(root, 0);
    let root = at::<ToggleLayer2>(root, 1);
    let root = at::<ToggleLayer3>(root, 2);
    let root = at::<ToggleLayer4>(root, 3);
    let root = at::<ToggleLayer5>(root, 4);
    let root = at::<ToggleLayer6>(root, 5);
    let root = at::<ToggleLayer7>(root, 6);
    let root = at::<ToggleLayer8>(root, 7);
    at::<ToggleLayer9>(root, 8)
}
