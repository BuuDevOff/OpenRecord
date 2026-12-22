//! The keyboard shortcuts of the Production tab, as the Hotkeys page of
//! Settings lists them. The rows are built from the binding tables of the
//! tab (`actions.rs`), the scenes rail (`scenes/keys.rs`) and the preview
//! stage (`stage/keys.rs`), so the page names the keys this build binds
//! on this system. Tests here and in `stage/keys.rs` hold every binding
//! to a row.
//!
//! The tab's own shortcuts may be changed on that page (ADR-0160):
//! [`custom`] holds the rules a change meets, [`keymap`] puts the
//! changes into GPUI's keymap. Some may also work while Open Record is in
//! the background ([`background`], ADR-0248).

mod background;
#[cfg(test)]
mod background_delay_tests;
#[cfg(test)]
mod background_tests;
mod custom;
#[cfg(test)]
mod custom_tests;
mod keymap;
#[cfg(test)]
mod preset_tests;
#[cfg(test)]
mod shown_tests;

pub use self::background::{
    attach as attach_background_shortcuts, offered as works_in_background, BackgroundShortcuts,
    Standing,
};
pub use self::custom::{captured, Captured, Changeable, Refusal, ShortcutTable};
pub use self::keymap::{
    bind as bind_shortcuts, observe as observe_shortcuts, set as set_shortcuts,
    set_presets as set_preset_shortcuts, shown as shown_shortcut, shown_preset,
    table as shortcut_table,
};
pub use super::scenes::keys::shortcut_label;

use super::actions::{
    Shortcut, CANVAS, CHAT, CLOSE, DELAY_DECREASE, DELAY_EMERGENCY, DELAY_INCREASE, DELAY_OFF,
    DELAY_ON, DELAY_PRESET, DELAY_RETURN, LIBRARY, MIXER, PERFORMANCE, PREVIEW_ONLY, RECORD,
    STUDIO_MODE, SWAP, TRANSITION,
};
use super::scenes::keys::{
    CANCEL_KEYS, DUPLICATE_KEYS, FIT_KEYS, LOCK_KEYS, MENU_KEYS, MOVE_DOWN_KEYS, MOVE_UP_KEYS,
    REDO_KEYS, REMOVE_KEYS, RENAME_KEYS, RESET_TRANSFORM_KEYS, UNDO_KEYS, VISIBILITY_KEYS,
};

/// A shortcut and what it does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hotkey {
    /// The keys as the user reads them (`Ctrl+Y`); any one of them works.
    pub keys: Vec<String>,
    /// What they do, without a full stop.
    pub action: &'static str,
}

/// The shortcuts of one part of the tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeyGroup {
    /// The part of the tab.
    pub title: &'static str,
    /// When its keys work, without a full stop.
    pub scope: &'static str,
    /// Its shortcuts, in the order of its binding table.
    pub hotkeys: Vec<Hotkey>,
}

/// `keys` (GPUI syntax) as the user reads them.
fn labels(keys: &[&str]) -> Vec<String> {
    keys.iter().map(|keys| shortcut_label(keys)).collect()
}

fn written(shortcut: Shortcut, action: &'static str) -> Hotkey {
    Hotkey {
        keys: vec![shortcut.label.to_owned()],
        action,
    }
}

/// A row for `keys`, which every system binds.
fn listed(keys: &[&str], action: &'static str) -> Hotkey {
    Hotkey {
        keys: labels(keys),
        action,
    }
}

/// A row for `keys`, or none when the action has no key on this system.
fn bound(keys: &[&str], action: &'static str) -> Option<Hotkey> {
    (!keys.is_empty()).then(|| Hotkey {
        keys: labels(keys),
        action,
    })
}

/// The rows of the Instant Delay shortcuts (ADR-0236).
fn delay_rows() -> [Hotkey; 7] {
    [
        written(DELAY_ON, "Turn the last Instant Delay used on"),
        written(DELAY_OFF, "Turn Instant Delay off"),
        written(
            DELAY_INCREASE,
            "Raise the delay to the next built-in preset",
        ),
        written(
            DELAY_DECREASE,
            "Lower the delay to the next built-in preset",
        ),
        written(DELAY_PRESET, "Apply the next of your delay presets"),
        written(
            DELAY_EMERGENCY,
            "Emergency protection: hold back what is captured from now on",
        ),
        written(DELAY_RETURN, "Return to live from Instant Delay"),
    ]
}

/// Every shortcut of the Production tab, by part: the tab, the scenes
/// rail, the preview.
pub fn groups() -> [HotkeyGroup; 3] {
    [
        HotkeyGroup {
            title: "Production",
            scope: "Anywhere in the Production tab",
            hotkeys: [
                written(CHAT, "Open or close the chat"),
                written(PERFORMANCE, "Open or close the performance panel"),
                written(MIXER, "Collapse or expand the mixer"),
                written(CLOSE, "Close the open panel, or leave preview only"),
                written(PREVIEW_ONLY, "Show the preview alone, or the whole tab"),
                written(RECORD, "Start recording, or stop it"),
                written(STUDIO_MODE, "Turn studio mode on or off"),
                written(TRANSITION, "Send the Preview to the Program in studio mode"),
                written(SWAP, "Swap the Preview and the Program in studio mode"),
                written(
                    CANVAS,
                    "Choose the canvases a Transition acts on: both, PC or Mobile",
                ),
                written(LIBRARY, "Open or close the recordings library"),
            ]
            .into_iter()
            .chain(delay_rows())
            .collect(),
        },
        HotkeyGroup {
            title: "Scenes and sources",
            scope: "While the scenes rail has the focus",
            hotkeys: [
                bound(UNDO_KEYS, "Undo the last scene edit"),
                bound(REDO_KEYS, "Redo the edit undone last"),
                bound(RENAME_KEYS, "Rename the focused scene or source"),
                bound(
                    REMOVE_KEYS,
                    "Remove the focused scene or the selected sources, after a question",
                ),
                bound(DUPLICATE_KEYS, "Duplicate the focused scene or source"),
                bound(MENU_KEYS, "Open the menu of the focused row"),
                bound(MOVE_UP_KEYS, "Move the focused scene or source up a row"),
                bound(
                    MOVE_DOWN_KEYS,
                    "Move the focused scene or source down a row",
                ),
                bound(
                    CANCEL_KEYS,
                    "Close the menu, the rename field or the removal question",
                ),
                bound(VISIBILITY_KEYS, "Show or hide the focused source"),
                bound(LOCK_KEYS, "Lock or unlock the focused source"),
                bound(FIT_KEYS, "Fit the focused source to the canvas"),
                bound(
                    RESET_TRANSFORM_KEYS,
                    "Reset the focused source's position, size, rotation and crop",
                ),
            ]
            .into_iter()
            .flatten()
            .collect(),
        },
        HotkeyGroup {
            title: "Preview",
            scope: "After a click on the preview canvas",
            hotkeys: vec![
                Hotkey {
                    keys: vec!["Arrow keys".to_owned()],
                    action: "Move the selected item by one pixel",
                },
                Hotkey {
                    keys: vec!["Shift+Arrow keys".to_owned()],
                    action: "Move the selected item by ten pixels",
                },
                Hotkey {
                    keys: labels(UNDO_KEYS),
                    action: "Undo the last scene edit",
                },
                Hotkey {
                    keys: labels(REDO_KEYS),
                    action: "Redo the edit undone last",
                },
                Hotkey {
                    keys: vec![shortcut_label("escape")],
                    action: "Stop a drag and undo it",
                },
                Hotkey {
                    keys: labels(MENU_KEYS),
                    action: "Open the menu of the selected item, or of the canvas",
                },
                listed(VISIBILITY_KEYS, "Show or hide the selected item"),
                listed(LOCK_KEYS, "Lock or unlock the selected item"),
                listed(FIT_KEYS, "Fit the selected item to the canvas"),
                listed(
                    RESET_TRANSFORM_KEYS,
                    "Reset the selected item's position, size, rotation and crop",
                ),
            ],
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::production::{actions, scenes};

    #[test]
    fn the_production_rows_name_every_binding_of_the_tab() {
        let [production, _, _] = groups();
        assert_eq!(production.hotkeys.len(), actions::bindings().len());
        for shortcut in actions::SHORTCUTS {
            let rows = production
                .hotkeys
                .iter()
                .filter(|row| row.keys == [shortcut.label])
                .count();
            assert_eq!(rows, 1, "{shortcut:?}");
        }
    }

    #[test]
    fn the_scene_rows_name_every_binding_of_the_rail() {
        let [_, rail, _] = groups();
        let tables = [
            UNDO_KEYS,
            REDO_KEYS,
            RENAME_KEYS,
            REMOVE_KEYS,
            DUPLICATE_KEYS,
            MENU_KEYS,
            MOVE_UP_KEYS,
            MOVE_DOWN_KEYS,
            CANCEL_KEYS,
            VISIBILITY_KEYS,
            LOCK_KEYS,
            FIT_KEYS,
            RESET_TRANSFORM_KEYS,
        ];
        let keystrokes: Vec<&str> = tables
            .iter()
            .flat_map(|keys| keys.iter().copied())
            .collect();
        assert_eq!(keystrokes.len(), scenes::keys::bindings().len());
        let with_keys = tables.iter().filter(|keys| !keys.is_empty()).count();
        assert_eq!(rail.hotkeys.len(), with_keys);
        let shown: Vec<&String> = rail.hotkeys.iter().flat_map(|row| &row.keys).collect();
        assert_eq!(shown.len(), keystrokes.len());
        for keys in keystrokes {
            assert!(shown.contains(&&shortcut_label(keys)), "{keys}");
        }
    }

    #[test]
    fn every_row_reads_as_a_short_phrase() {
        for group in groups() {
            assert!(group.scope.starts_with(char::is_uppercase), "{group:?}");
            assert!(!group.scope.ends_with('.'), "{group:?}");
            assert!(!group.hotkeys.is_empty(), "{group:?}");
            for row in group.hotkeys {
                assert!(!row.keys.is_empty(), "{row:?}");
                assert!(row.keys.iter().all(|keys| !keys.is_empty()), "{row:?}");
                assert!(row.action.starts_with(char::is_uppercase), "{row:?}");
                assert!(!row.action.ends_with('.'), "{row:?}");
            }
        }
    }
}
