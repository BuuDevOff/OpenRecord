//! Save a replay from the keyboard, in the whole Production tab and, once
//! switched on, while Open Record is in the background (ADR-0248): the
//! moment worth keeping happens in a game, which has the focus.
//!
//! It does what the Replay button does: a press while a replay is being
//! written does nothing, and how the save ended is said in the window and,
//! when another one is in front, by the system. It has no keys until the
//! user gives it some on the Hotkeys page: any default could be keys the
//! user already gave another shortcut.
//!
//! A screenshot has none: it is taken from the preview, which is not drawn
//! behind a full-screen game.

use gpui::{actions, Action, Context, Div, InteractiveElement as _};

use super::controls::Capture;
use super::ProductionView;
use crate::locale::Key;

actions!(
    production,
    [
        /// Save the replay.
        SaveReplay
    ]
);

/// The identifier of the shortcut and what it does.
pub(super) fn all() -> [(&'static str, Key); 1] {
    [(SaveReplay::name_for_type(), Key::HotkeysReplay)]
}

/// Whether `id` is the shortcut.
pub(super) fn is(id: &str) -> bool {
    id == SaveReplay::name_for_type()
}

/// The action the shortcut `id` runs, for the keymap.
pub(super) fn action(id: &str) -> Option<Box<dyn Action>> {
    is(id).then(|| Box::new(SaveReplay) as Box<dyn Action>)
}

/// `root` with the handler of the shortcut.
pub(super) fn on_actions(root: Div, cx: &mut Context<'_, ProductionView>) -> Div {
    root.on_action(cx.listener(|view, _: &SaveReplay, _, cx| {
        view.run_capture(Capture::Replay, cx);
    }))
}

#[cfg(test)]
#[path = "capture_shortcuts_tests.rs"]
mod tests;
