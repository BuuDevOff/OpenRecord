//! Keyboard shortcuts of the scenes rail (ADR-0026, "Keyboard
//! shortcuts").
//!
//! The rail sets the key context `SceneRail`. Editing shortcuts are bound
//! in `SceneRail && !TextInput && !SceneMenu && !SceneConfirm`, so they are
//! off while the rename field, a menu or a removal question has focus:
//! keys then reach the field (`TextInput::on_key_down`) or the menu's own
//! handler. GPUI 0.3's `!` predicate looks at the whole context stack
//! (`keymap/context.rs`, `KeyBindingContextPredicate::Not`), and bindings
//! are dispatched before key-down listeners (`window.rs`,
//! `dispatch_key_event`).
//!
//! Escape is bound in `SceneRail` alone. A deeper context sorts first, so
//! it wins over Production's `CloseDrawer`; the rail cancels the innermost
//! thing open (menu, rename, removal question) and otherwise propagates,
//! so an open drawer still closes.
//!
//! The keys follow each platform's guidance where it was found:
//! Microsoft's keyboard accelerators and Windows shortcuts (Undo Ctrl+Z,
//! Redo Ctrl+Y, Rename F2, Delete, Shift+F10), Apple's Finder shortcuts
//! (Cmd+D duplicate, Cmd+Delete, Shift-Cmd-Z redo) and the GNOME HIG
//! (Redo Shift+Ctrl+Z, Duplicate Ctrl+U). Return to rename on macOS, F2
//! and Delete on Linux, and Alt+Up/Down to reorder are conventions that
//! were not found in those pages. Group and ungroup have no shortcut:
//! Cmd+G and Ctrl+G mean Find Next on macOS and GNOME.
//! See the references of ADR-0026.

use gpui::{actions, Action, App, KeyBinding};

actions!(
    scene_rail,
    [
        /// Undo the last scene edit.
        Undo,
        /// Redo the last undone scene edit.
        Redo,
        /// Rename the focused scene or item.
        Rename,
        /// Ask to remove the focused scene or the selected items.
        Remove,
        /// Duplicate the focused scene or item.
        Duplicate,
        /// Open the context menu of the focused row.
        OpenMenu,
        /// Move the focused scene or item one row up.
        MoveUp,
        /// Move the focused scene or item one row down.
        MoveDown,
        /// Close the menu, the rename field or the removal question.
        Cancel,
    ]
);

/// Key context set by the rail.
pub const KEY_CONTEXT: &str = "SceneRail";
/// Key context set by an open menu.
pub const MENU_CONTEXT: &str = "SceneMenu";
/// Key context set by a removal question.
pub const CONFIRM_CONTEXT: &str = "SceneConfirm";
/// Where the editing shortcuts apply.
pub const EDIT_PREDICATE: &str = "SceneRail && !TextInput && !SceneMenu && !SceneConfirm";

/// Undo.
#[cfg(target_os = "macos")]
pub const UNDO_KEYS: &[&str] = &["cmd-z"];
/// Undo.
#[cfg(not(target_os = "macos"))]
pub const UNDO_KEYS: &[&str] = &["ctrl-z"];

/// Redo.
#[cfg(target_os = "macos")]
pub const REDO_KEYS: &[&str] = &["cmd-shift-z"];
/// Redo.
#[cfg(windows)]
pub const REDO_KEYS: &[&str] = &["ctrl-y", "ctrl-shift-z"];
/// Redo.
#[cfg(not(any(windows, target_os = "macos")))]
pub const REDO_KEYS: &[&str] = &["ctrl-shift-z", "ctrl-y"];

/// Rename.
#[cfg(target_os = "macos")]
pub const RENAME_KEYS: &[&str] = &["enter"];
/// Rename.
#[cfg(not(target_os = "macos"))]
pub const RENAME_KEYS: &[&str] = &["f2"];

/// Remove, after a question. macOS calls Backspace "Delete".
#[cfg(target_os = "macos")]
pub const REMOVE_KEYS: &[&str] = &["backspace", "cmd-backspace", "delete"];
/// Remove, after a question.
#[cfg(not(target_os = "macos"))]
pub const REMOVE_KEYS: &[&str] = &["delete"];

/// Duplicate.
#[cfg(target_os = "macos")]
pub const DUPLICATE_KEYS: &[&str] = &["cmd-d"];
/// Duplicate: none on Windows, where Microsoft lists Ctrl+D as delete.
#[cfg(windows)]
pub const DUPLICATE_KEYS: &[&str] = &[];
/// Duplicate (GNOME HIG).
#[cfg(not(any(windows, target_os = "macos")))]
pub const DUPLICATE_KEYS: &[&str] = &["ctrl-u"];

/// Open the context menu of the focused row.
pub const MENU_KEYS: &[&str] = &["shift-f10", "menu"];
/// Move up one row.
pub const MOVE_UP_KEYS: &[&str] = &["alt-up"];
/// Move down one row.
pub const MOVE_DOWN_KEYS: &[&str] = &["alt-down"];
/// Close what is open.
pub const CANCEL_KEYS: &[&str] = &["escape"];

/// Every binding of the rail.
pub fn bindings() -> Vec<KeyBinding> {
    let mut bindings = Vec::new();
    bind(&mut bindings, UNDO_KEYS, &Undo, EDIT_PREDICATE);
    bind(&mut bindings, REDO_KEYS, &Redo, EDIT_PREDICATE);
    bind(&mut bindings, RENAME_KEYS, &Rename, EDIT_PREDICATE);
    bind(&mut bindings, REMOVE_KEYS, &Remove, EDIT_PREDICATE);
    bind(&mut bindings, DUPLICATE_KEYS, &Duplicate, EDIT_PREDICATE);
    bind(&mut bindings, MENU_KEYS, &OpenMenu, EDIT_PREDICATE);
    bind(&mut bindings, MOVE_UP_KEYS, &MoveUp, EDIT_PREDICATE);
    bind(&mut bindings, MOVE_DOWN_KEYS, &MoveDown, EDIT_PREDICATE);
    bind(&mut bindings, CANCEL_KEYS, &Cancel, KEY_CONTEXT);
    bindings
}

fn bind<A: Action + Clone>(
    bindings: &mut Vec<KeyBinding>,
    keys: &'static [&'static str],
    action: &A,
    context: &'static str,
) {
    for keys in keys {
        bindings.push(KeyBinding::new(keys, action.clone(), Some(context)));
    }
}

/// Register the rail's bindings with the app.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys(bindings());
}

/// The first of `keys` as the user reads it (`Ctrl+Z`, `F2`), or `None`
/// when the action has no key on this platform.
pub fn label(keys: &[&str]) -> Option<String> {
    keys.first().map(|keys| shortcut_label(keys))
}

/// Every one of `keys` in the form of the ARIA `aria-keyshortcuts`
/// property, separated by spaces.
pub fn aria(keys: &[&str]) -> Option<String> {
    (!keys.is_empty()).then(|| {
        keys.iter()
            .map(|keys| aria_shortcut(keys))
            .collect::<Vec<_>>()
            .join(" ")
    })
}

/// `keys` (GPUI syntax, such as `"ctrl-shift-z"`) as the user reads it.
pub fn shortcut_label(keys: &str) -> String {
    join(keys, |part| {
        match part {
            "ctrl" => "Ctrl",
            "cmd" => "Cmd",
            "shift" => "Shift",
            "alt" => {
                if cfg!(target_os = "macos") {
                    "Option"
                } else {
                    "Alt"
                }
            }
            "escape" => "Esc",
            "enter" => {
                if cfg!(target_os = "macos") {
                    "Return"
                } else {
                    "Enter"
                }
            }
            "backspace" => {
                if cfg!(target_os = "macos") {
                    "Delete"
                } else {
                    "Backspace"
                }
            }
            "delete" => {
                if cfg!(target_os = "macos") {
                    "Forward Delete"
                } else {
                    "Del"
                }
            }
            "up" => "Up",
            "down" => "Down",
            "menu" => "Menu",
            other => return other.to_uppercase(),
        }
        .to_owned()
    })
}

/// `keys` (GPUI syntax) in the form of `aria-keyshortcuts`, which names
/// keys by their `KeyboardEvent.key` value.
pub fn aria_shortcut(keys: &str) -> String {
    join(keys, |part| {
        match part {
            "ctrl" => "Control",
            "cmd" => "Meta",
            "shift" => "Shift",
            "alt" => "Alt",
            "escape" => "Escape",
            "enter" => "Enter",
            "backspace" => "Backspace",
            "delete" => "Delete",
            "up" => "ArrowUp",
            "down" => "ArrowDown",
            "menu" => "ContextMenu",
            other => return other.to_uppercase(),
        }
        .to_owned()
    })
}

fn join(keys: &str, name: impl Fn(&str) -> String) -> String {
    keys.split('-').map(name).collect::<Vec<_>>().join("+")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_binding_parses_on_this_platform() {
        // `KeyBinding::new` panics on a keystroke it cannot parse.
        let count = [
            UNDO_KEYS,
            REDO_KEYS,
            RENAME_KEYS,
            REMOVE_KEYS,
            DUPLICATE_KEYS,
            MENU_KEYS,
            MOVE_UP_KEYS,
            MOVE_DOWN_KEYS,
            CANCEL_KEYS,
        ]
        .iter()
        .map(|keys| keys.len())
        .sum::<usize>();
        assert_eq!(bindings().len(), count);
    }

    #[test]
    fn editing_keys_are_off_in_fields_menus_and_questions() {
        for context in ["TextInput", MENU_CONTEXT, CONFIRM_CONTEXT] {
            assert!(EDIT_PREDICATE.contains(&format!("!{context}")), "{context}");
        }
        assert!(EDIT_PREDICATE.starts_with(KEY_CONTEXT));
    }

    #[test]
    fn this_platform_uses_its_own_keys() {
        if cfg!(target_os = "macos") {
            assert_eq!(label(UNDO_KEYS).as_deref(), Some("Cmd+Z"));
            assert_eq!(label(REDO_KEYS).as_deref(), Some("Cmd+Shift+Z"));
            assert_eq!(label(RENAME_KEYS).as_deref(), Some("Return"));
            assert_eq!(label(REMOVE_KEYS).as_deref(), Some("Delete"));
            assert_eq!(label(DUPLICATE_KEYS).as_deref(), Some("Cmd+D"));
        } else if cfg!(windows) {
            assert_eq!(label(UNDO_KEYS).as_deref(), Some("Ctrl+Z"));
            assert_eq!(label(REDO_KEYS).as_deref(), Some("Ctrl+Y"));
            assert_eq!(label(RENAME_KEYS).as_deref(), Some("F2"));
            assert_eq!(label(REMOVE_KEYS).as_deref(), Some("Del"));
            assert_eq!(label(DUPLICATE_KEYS), None);
        } else {
            assert_eq!(label(REDO_KEYS).as_deref(), Some("Ctrl+Shift+Z"));
            assert_eq!(label(DUPLICATE_KEYS).as_deref(), Some("Ctrl+U"));
        }
        assert_eq!(label(MENU_KEYS).as_deref(), Some("Shift+F10"));
    }

    #[test]
    fn aria_names_every_key_by_its_web_name() {
        assert_eq!(aria_shortcut("ctrl-shift-z"), "Control+Shift+Z");
        assert_eq!(aria_shortcut("cmd-backspace"), "Meta+Backspace");
        assert_eq!(aria_shortcut("alt-up"), "Alt+ArrowUp");
        assert_eq!(aria_shortcut("menu"), "ContextMenu");
        assert_eq!(aria(MENU_KEYS).as_deref(), Some("Shift+F10 ContextMenu"));
        assert_eq!(aria(&[]), None);
    }
}
