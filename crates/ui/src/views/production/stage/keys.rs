//! Keyboard shortcuts of the preview stage (ADR-0029, decision 8).
//!
//! The stage sets the key context `PreviewStage`; a press on the PC
//! canvas gives it the focus. The arrow keys move the selected item by
//! one canvas pixel, ten with Shift. Undo and redo use the rail's keys, so
//! they keep working after a click on the canvas. Escape stops a drag and
//! undoes it; with no drag, it reaches Production, which closes a drawer.

use gpui::{actions, Action, App, KeyBinding};

use crate::views::production::scenes::keys::{REDO_KEYS, UNDO_KEYS};

actions!(
    preview_stage,
    [
        /// Move the selected item one pixel left.
        NudgeLeft,
        /// Move the selected item one pixel right.
        NudgeRight,
        /// Move the selected item one pixel up.
        NudgeUp,
        /// Move the selected item one pixel down.
        NudgeDown,
        /// Move the selected item ten pixels left.
        NudgeLeftFar,
        /// Move the selected item ten pixels right.
        NudgeRightFar,
        /// Move the selected item ten pixels up.
        NudgeUpFar,
        /// Move the selected item ten pixels down.
        NudgeDownFar,
        /// Undo the last scene edit.
        Undo,
        /// Redo the last undone scene edit.
        Redo,
        /// Stop the drag in progress and undo it.
        Cancel,
    ]
);

/// Key context set by the stage.
pub const KEY_CONTEXT: &str = "PreviewStage";

/// A nudge of one key press, in canvas pixels.
pub const NUDGE: f64 = 1.0;
/// A nudge with Shift held, in canvas pixels.
pub const NUDGE_FAR: f64 = 10.0;

/// The stage's bindings.
pub fn bindings() -> Vec<KeyBinding> {
    let mut bindings = vec![
        KeyBinding::new("left", NudgeLeft, Some(KEY_CONTEXT)),
        KeyBinding::new("right", NudgeRight, Some(KEY_CONTEXT)),
        KeyBinding::new("up", NudgeUp, Some(KEY_CONTEXT)),
        KeyBinding::new("down", NudgeDown, Some(KEY_CONTEXT)),
        KeyBinding::new("shift-left", NudgeLeftFar, Some(KEY_CONTEXT)),
        KeyBinding::new("shift-right", NudgeRightFar, Some(KEY_CONTEXT)),
        KeyBinding::new("shift-up", NudgeUpFar, Some(KEY_CONTEXT)),
        KeyBinding::new("shift-down", NudgeDownFar, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", Cancel, Some(KEY_CONTEXT)),
    ];
    bind(&mut bindings, UNDO_KEYS, &Undo);
    bind(&mut bindings, REDO_KEYS, &Redo);
    bindings
}

fn bind<A: Action + Clone>(
    bindings: &mut Vec<KeyBinding>,
    keys: &'static [&'static str],
    action: &A,
) {
    for keys in keys {
        bindings.push(KeyBinding::new(keys, action.clone(), Some(KEY_CONTEXT)));
    }
}

/// Register the stage's bindings with the app.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys(bindings());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_binding_is_in_the_stage_context() {
        let bindings = bindings();
        assert!(bindings.len() >= 11);
        for binding in &bindings {
            let context = binding.predicate().map(|predicate| predicate.to_string());
            assert_eq!(context.as_deref(), Some(KEY_CONTEXT));
        }
    }
}
