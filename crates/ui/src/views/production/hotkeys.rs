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
pub(crate) use crate::locale::shortcut_label;

use crate::locale::{say, Key};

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
    pub(crate) action: Key,
}

/// The shortcuts of one part of the tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeyGroup {
    /// The part of the tab.
    pub(crate) title: Key,
    /// When its keys work, without a full stop.
    pub(crate) scope: Key,
    /// Its shortcuts, in the order of its binding table.
    pub hotkeys: Vec<Hotkey>,
}

/// `keys` (GPUI syntax) as the user reads them.
fn labels(keys: &[&str]) -> Vec<String> {
    keys.iter().map(|keys| shortcut_label(keys)).collect()
}

fn written(shortcut: Shortcut, action: Key) -> Hotkey {
    Hotkey {
        keys: labels(&[shortcut.keys]),
        action,
    }
}

/// A row for `keys`, which every system binds.
fn listed(keys: &[&str], action: Key) -> Hotkey {
    Hotkey {
        keys: labels(keys),
        action,
    }
}

/// A row for `keys`, or none when the action has no key on this system.
fn bound(keys: &[&str], action: Key) -> Option<Hotkey> {
    (!keys.is_empty()).then(|| Hotkey {
        keys: labels(keys),
        action,
    })
}

/// The rows of the Instant Delay shortcuts (ADR-0236).
fn delay_rows() -> [Hotkey; 7] {
    [
        written(DELAY_ON, Key::HotkeysDelayOn),
        written(DELAY_OFF, Key::HotkeysDelayOff),
        written(DELAY_INCREASE, Key::HotkeysDelayIncrease),
        written(DELAY_DECREASE, Key::HotkeysDelayDecrease),
        written(DELAY_PRESET, Key::HotkeysDelayPreset),
        written(DELAY_EMERGENCY, Key::HotkeysDelayEmergency),
        written(DELAY_RETURN, Key::HotkeysDelayReturn),
    ]
}

/// Every shortcut of the Production tab, by part: the tab, the scenes
/// rail, the preview; its keys named in the language of the moment.
pub fn groups() -> [HotkeyGroup; 3] {
    [
        HotkeyGroup {
            title: Key::HotkeysProduction,
            scope: Key::HotkeysProductionScope,
            hotkeys: [
                written(CHAT, Key::HotkeysChat),
                written(PERFORMANCE, Key::HotkeysPerformance),
                written(MIXER, Key::HotkeysMixer),
                written(CLOSE, Key::HotkeysClose),
                written(PREVIEW_ONLY, Key::HotkeysPreviewOnly),
                written(RECORD, Key::HotkeysRecord),
                written(STUDIO_MODE, Key::HotkeysStudioMode),
                written(TRANSITION, Key::HotkeysTransition),
                written(SWAP, Key::HotkeysSwap),
                written(CANVAS, Key::HotkeysCanvas),
                written(LIBRARY, Key::HotkeysLibrary),
            ]
            .into_iter()
            .chain(delay_rows())
            .collect(),
        },
        HotkeyGroup {
            title: Key::HotkeysScenes,
            scope: Key::HotkeysScenesScope,
            hotkeys: [
                bound(UNDO_KEYS, Key::HotkeysUndo),
                bound(REDO_KEYS, Key::HotkeysRedo),
                bound(RENAME_KEYS, Key::HotkeysRename),
                bound(REMOVE_KEYS, Key::HotkeysRemove),
                bound(DUPLICATE_KEYS, Key::HotkeysDuplicate),
                bound(MENU_KEYS, Key::HotkeysRowMenu),
                bound(MOVE_UP_KEYS, Key::HotkeysMoveUp),
                bound(MOVE_DOWN_KEYS, Key::HotkeysMoveDown),
                bound(CANCEL_KEYS, Key::HotkeysCancel),
                bound(VISIBILITY_KEYS, Key::HotkeysVisibility),
                bound(LOCK_KEYS, Key::HotkeysLock),
                bound(FIT_KEYS, Key::HotkeysFit),
                bound(RESET_TRANSFORM_KEYS, Key::HotkeysResetTransform),
            ]
            .into_iter()
            .flatten()
            .collect(),
        },
        HotkeyGroup {
            title: Key::HotkeysPreview,
            scope: Key::HotkeysPreviewScope,
            hotkeys: vec![
                Hotkey {
                    keys: vec![say(Key::HotkeysArrows).to_owned()],
                    action: Key::HotkeysNudge,
                },
                Hotkey {
                    keys: vec![say(Key::HotkeysShiftArrows).to_owned()],
                    action: Key::HotkeysNudgeFar,
                },
                Hotkey {
                    keys: labels(UNDO_KEYS),
                    action: Key::HotkeysUndo,
                },
                Hotkey {
                    keys: labels(REDO_KEYS),
                    action: Key::HotkeysRedo,
                },
                Hotkey {
                    keys: vec![shortcut_label("escape")],
                    action: Key::HotkeysStopDrag,
                },
                Hotkey {
                    keys: labels(MENU_KEYS),
                    action: Key::HotkeysItemMenu,
                },
                listed(VISIBILITY_KEYS, Key::HotkeysItemVisibility),
                listed(LOCK_KEYS, Key::HotkeysItemLock),
                listed(FIT_KEYS, Key::HotkeysItemFit),
                listed(RESET_TRANSFORM_KEYS, Key::HotkeysItemReset),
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
            assert!(!say(group.scope).ends_with('.'), "{group:?}");
            assert!(!group.hotkeys.is_empty(), "{group:?}");
            for row in group.hotkeys {
                assert!(!row.keys.is_empty(), "{row:?}");
                assert!(row.keys.iter().all(|keys| !keys.is_empty()), "{row:?}");
                assert!(!say(row.action).ends_with('.'), "{row:?}");
            }
        }
    }
}
