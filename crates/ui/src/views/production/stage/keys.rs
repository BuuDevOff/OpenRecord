//! Keyboard shortcuts of the preview stage (ADR-0029, decision 8).
//!
//! The stage sets the key context `PreviewStage`; a press on a
//! canvas gives it the focus. The arrow keys move the selected item by
//! one canvas pixel, ten with Shift. Undo and redo use the rail's keys, so
//! they keep working after a click on the canvas. Escape stops a drag and
//! undoes it; with no drag, it reaches Production, which closes a drawer.
//! The rail's menu keys open the menu of the selected item, or the
//! canvas's own menu when none is (ADR-0119). The rail's item keys show
//! or hide, lock or unlock, fit or reset the one selected item
//! (ADR-0168), and its Remove key takes the selected items off their
//! canvas, after its question. The keys act on the canvas the selection is
//! on, PC or Mobile (ADR-0419).

use gpui::{actions, Action, App, KeyBinding};

use crate::views::production::hotkeys::follow_part_shortcuts;
use crate::views::production::scenes::keys::{
    FitToCanvas, Remove, ResetTransform, ToggleLocked, ToggleVisible, FIT_KEYS, LOCK_KEYS,
    MENU_KEYS, REDO_KEYS, REMOVE_KEYS, RESET_TRANSFORM_KEYS, UNDO_KEYS, VISIBILITY_KEYS,
};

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
        /// Open the menu of the selected item, or of the canvas.
        OpenMenu,
    ]
);

/// Key context set by the stage.
pub const KEY_CONTEXT: &str = "PreviewStage";

/// A nudge of one key press, in canvas pixels.
pub const NUDGE: f64 = 1.0;
/// A nudge with Shift held, in canvas pixels.
pub const NUDGE_FAR: f64 = 10.0;

/// The keys of a nudge left, right, up and down.
pub const NUDGE_KEYS: [&[&str]; 4] = [&["left"], &["right"], &["up"], &["down"]];
/// The keys of a far nudge left, right, up and down.
pub const NUDGE_FAR_KEYS: [&[&str]; 4] = [
    &["shift-left"],
    &["shift-right"],
    &["shift-up"],
    &["shift-down"],
];

/// The stage's bindings.
pub fn bindings() -> Vec<KeyBinding> {
    let mut bindings = vec![KeyBinding::new("escape", Cancel, Some(KEY_CONTEXT))];
    let [left, right, up, down] = NUDGE_KEYS;
    bind(&mut bindings, left, &NudgeLeft);
    bind(&mut bindings, right, &NudgeRight);
    bind(&mut bindings, up, &NudgeUp);
    bind(&mut bindings, down, &NudgeDown);
    let [left, right, up, down] = NUDGE_FAR_KEYS;
    bind(&mut bindings, left, &NudgeLeftFar);
    bind(&mut bindings, right, &NudgeRightFar);
    bind(&mut bindings, up, &NudgeUpFar);
    bind(&mut bindings, down, &NudgeDownFar);
    bind(&mut bindings, UNDO_KEYS, &Undo);
    bind(&mut bindings, REDO_KEYS, &Redo);
    bind(&mut bindings, MENU_KEYS, &OpenMenu);
    bind(&mut bindings, VISIBILITY_KEYS, &ToggleVisible);
    bind(&mut bindings, LOCK_KEYS, &ToggleLocked);
    bind(&mut bindings, FIT_KEYS, &FitToCanvas);
    bind(&mut bindings, RESET_TRANSFORM_KEYS, &ResetTransform);
    bind(&mut bindings, REMOVE_KEYS, &Remove);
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

/// Register the stage's bindings with the app, with the keys the user
/// chose on the Hotkeys page over the defaults (ADR-0345).
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys(bindings());
    follow_part_shortcuts(cx);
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

    #[test]
    fn arrows_nudge_and_shift_arrows_nudge_far() {
        let bindings = bindings();
        let bound = |keys: &'static str| {
            let typed = gpui::Keystroke::parse(keys).unwrap();
            let found = bindings
                .iter()
                .filter(|binding| {
                    binding.match_keystrokes(std::slice::from_ref(&typed)) == Some(false)
                })
                .map(KeyBinding::action)
                .collect::<Vec<_>>();
            assert_eq!(found.len(), 1, "{keys}");
            found[0].boxed_clone()
        };
        let expected: [(&'static str, Box<dyn Action>); 8] = [
            ("left", Box::new(NudgeLeft)),
            ("right", Box::new(NudgeRight)),
            ("up", Box::new(NudgeUp)),
            ("down", Box::new(NudgeDown)),
            ("shift-left", Box::new(NudgeLeftFar)),
            ("shift-right", Box::new(NudgeRightFar)),
            ("shift-up", Box::new(NudgeUpFar)),
            ("shift-down", Box::new(NudgeDownFar)),
        ];
        for (keys, action) in expected {
            assert!(bound(keys).partial_eq(action.as_ref()), "{keys}");
        }
        assert!((NUDGE - 1.0).abs() < f64::EPSILON);
        assert!((NUDGE_FAR - 10.0).abs() < f64::EPSILON);
    }
}
