//! The keyboard shortcuts of the Production tab, as the Hotkeys page of
//! Settings lists them. The rows are built from the binding tables of the
//! tab (`actions.rs`), the scenes rail (`scenes/keys.rs`) and the preview
//! stage (`stage/keys.rs`), so the page names the keys this build binds
//! on this system. Tests here and in `stage/keys.rs` hold every binding
//! to a row.
//!
//! They may be changed on that page (ADR-0160, ADR-0345): [`custom`] holds
//! the rules a change meets, [`keymap`] puts the changes of the tab into
//! GPUI's keymap and [`parts`] those of the rail and the preview. Some of
//! the tab's may also work while Open Record is in the background
//! ([`background`], ADR-0248).

mod background;
#[cfg(test)]
mod background_delay_tests;
#[cfg(test)]
mod background_tests;
mod custom;
#[cfg(test)]
mod custom_tests;
mod keymap;
mod parts;
#[cfg(test)]
mod parts_tests;
mod plugins;
#[cfg(test)]
mod plugins_tests;
#[cfg(test)]
mod preset_tests;
#[cfg(test)]
mod shown_tests;
mod sources;

#[cfg(test)]
pub(crate) use self::background::chord as chord_of;
pub use self::background::{
    attach as attach_background_shortcuts, offered as works_in_background, BackgroundShortcuts,
    Standing,
};
pub use self::custom::{captured, Captured, Changeable, Refusal, ShortcutTable};
pub use self::keymap::{
    bind as bind_shortcuts, observe as observe_shortcuts, set as set_shortcuts,
    set_presets as set_preset_shortcuts, set_sources as set_source_shortcuts,
    shown as shown_shortcut, shown_preset, table as shortcut_table,
};
pub(crate) use self::parts::{
    follow as follow_part_shortcuts, is_pressed as is_part_shortcut, named as part_keys,
    named_of as part_keys_of, NamedKeys, Part, DUPLICATE, INSPECT, RENAME,
};
pub use self::plugins::{
    ask as ask_plugin, offered as offered_by_plugins, saved as plugin_shortcuts,
    set as set_plugin_shortcuts, AskPlugin,
};
pub use self::sources::toggle as toggle_source_recording;
pub(crate) use crate::locale::shortcut_label;

use crate::locale::Key;

use super::actions::{
    Shortcut, CANVAS, CHAT, CLOSE, DELAY_DECREASE, DELAY_EMERGENCY, DELAY_INCREASE, DELAY_OFF,
    DELAY_ON, DELAY_PRESET, DELAY_RETURN, HIDE_INPUTS, LIBRARY, MIXER, PERFORMANCE, PREVIEW_ONLY,
    RECORD, SAVE_CLIP, SAVE_CLIP_1, SAVE_CLIP_2, SAVE_CLIP_3, STUDIO_MODE, SWAP, TRANSITION,
};

/// A shortcut and what it does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hotkey {
    /// The keys as the user reads them (`Ctrl+Y`); any one of them works.
    pub keys: Vec<String>,
    /// What they do, without a full stop.
    pub(crate) action: Key,
}

/// The title of `part` on the page, and when its keys work, without a full
/// stop.
pub(crate) fn titles(part: Part) -> (Key, Key) {
    match part {
        Part::Tab => (Key::HotkeysProduction, Key::HotkeysProductionScope),
        Part::Scenes => (Key::HotkeysScenes, Key::HotkeysScenesScope),
        Part::Preview => (Key::HotkeysPreview, Key::HotkeysPreviewScope),
    }
}

/// The keys that hide the inputs from the plugins now.
pub(crate) fn hide_inputs_shortcut(cx: &gpui::App) -> keymap::ShownKeys {
    shown_shortcut(cx, HIDE_INPUTS)
}

/// The rows the list of `part` ends with, which are not changed there.
pub(crate) fn listed(part: Part, table: &ShortcutTable) -> Vec<Hotkey> {
    parts::listed(part, table)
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

/// Every shortcut of the whole tab on its default keys, in the order of
/// its binding table; its keys named in the language of the moment.
pub(crate) fn production() -> Vec<Hotkey> {
    [
        written(CHAT, Key::HotkeysChat),
        written(PERFORMANCE, Key::HotkeysPerformance),
        written(MIXER, Key::HotkeysMixer),
        written(CLOSE, Key::HotkeysClose),
        written(PREVIEW_ONLY, Key::HotkeysPreviewOnly),
        written(RECORD, Key::HotkeysRecord),
        written(SAVE_CLIP, Key::HotkeysSaveClip),
        written(SAVE_CLIP_1, Key::HotkeysSaveClip1),
        written(SAVE_CLIP_2, Key::HotkeysSaveClip2),
        written(SAVE_CLIP_3, Key::HotkeysSaveClip3),
        written(STUDIO_MODE, Key::HotkeysStudioMode),
        written(TRANSITION, Key::HotkeysTransition),
        written(SWAP, Key::HotkeysSwap),
        written(CANVAS, Key::HotkeysCanvas),
        written(LIBRARY, Key::HotkeysLibrary),
    ]
    .into_iter()
    .chain(delay_rows())
    .chain([written(HIDE_INPUTS, Key::HotkeysHideInputs)])
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::locale::say;
    use crate::views::production::actions;

    #[test]
    fn the_production_rows_name_every_binding_of_the_tab() {
        let production = production();
        assert_eq!(production.len(), actions::bindings().len());
        for shortcut in actions::SHORTCUTS {
            let rows = production
                .iter()
                .filter(|row| row.keys == [shortcut.label])
                .count();
            assert_eq!(rows, 1, "{shortcut:?}");
        }
    }

    #[test]
    fn every_row_reads_as_a_short_phrase() {
        let table = ShortcutTable::defaults();
        for part in [Part::Tab, Part::Scenes, Part::Preview] {
            let (_, scope) = titles(part);
            assert!(!say(scope).ends_with('.'), "{part:?}");
            assert_ne!(table.rows_of(part).count(), 0, "{part:?}");
            for (_, row) in table.rows_of(part) {
                assert!(!say(row.action).ends_with('.'), "{row:?}");
            }
            for row in listed(part, &table) {
                assert!(!row.keys.is_empty(), "{row:?}");
                assert!(row.keys.iter().all(|keys| !keys.is_empty()), "{row:?}");
                assert!(!say(row.action).ends_with('.'), "{row:?}");
            }
        }
    }
}
