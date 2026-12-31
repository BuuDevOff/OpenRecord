//! Keyboard shortcuts of the Production tab.
//!
//! The bindings live in the `"Production"` key context, which the view's
//! root element sets, so they work only while the tab is shown and holds
//! focus. macOS uses Cmd where Windows and Linux use Ctrl. The keystrokes
//! are chosen at compile time because `KeyBinding::new` parses static
//! strings and only `KeyBinding::load` resolves `secondary-`
//! (<https://docs.rs/gpui/0.3.0/gpui/struct.KeyBinding.html>).
//!
//! The labels a user reads and the `aria-keyshortcuts` values are written
//! out as constants too, so drawing a control formats nothing; a test
//! checks each one against its keystroke.

use gpui::{actions, Action, App, KeyBinding};

actions!(
    production,
    [
        /// Open or close the chat drawer.
        ToggleChat,
        /// Open or close the performance panel.
        TogglePerformance,
        /// Open or close the recordings library (`TASK.md` 8.7).
        ToggleLibrary,
        /// Collapse or expand the audio mixer.
        ToggleMixer,
        /// Close the open drawer, or leave preview only.
        CloseDrawer,
        /// Show the preview alone, or the whole workspace again.
        TogglePreviewOnly,
        /// Start recording, or stop the recording that runs.
        ToggleRecord,
        /// Save a clip of the last moments (`TASK.md` 18.1a).
        SaveClip,
        /// Save a clip of the first shorter length (`TASK.md` 18.1c).
        SaveClip1,
        /// Save a clip of the second shorter length.
        SaveClip2,
        /// Save a clip of the third shorter length.
        SaveClip3,
        /// Turn studio mode on or off (TASK.md 5.7a).
        ToggleStudioMode,
        /// Send the Preview to the Program on the chosen canvases.
        StudioTransition,
        /// Swap the Preview and the Program on the chosen canvases.
        StudioSwap,
        /// Choose the canvases the next Transition or Swap acts on: both,
        /// PC, then Mobile.
        StudioCanvas,
        /// Turn the last Instant Delay used on (TASK.md 17.10d).
        DelayOn,
        /// Turn Instant Delay off.
        DelayOff,
        /// Raise the delay to the next built-in preset.
        DelayIncrease,
        /// Lower the delay to the next built-in preset.
        DelayDecrease,
        /// Apply the next of the user's delay presets.
        DelayPresetNext,
        /// Ask for emergency protection.
        DelayEmergency,
        /// Return to live.
        DelayReturnToLive,
        /// Hide the inputs from every plugin, or show them again (ADR-0461).
        HideInputs,
    ]
);

/// Apply a delay: the shortcut the user gave one of their presets on the
/// Instant Delay page (TASK.md 17.10c, ADR-0302). It has no default keys,
/// so it is not one of [`bindings`]; `hotkeys` binds one per preset.
#[derive(Debug, Clone, PartialEq, Eq, Action)]
#[action(namespace = production, no_json)]
pub struct ApplyDelayPreset {
    /// The preset's delay, in whole seconds.
    pub seconds: u32,
}

/// Start or stop a recording of a source: the shortcut the user gave it
/// (ADR-0465), bound by `hotkeys` as [`ApplyDelayPreset`] is.
#[derive(Debug, Clone, PartialEq, Eq, Action)]
#[action(namespace = production, no_json)]
pub struct ToggleSourceRecording {
    /// The recording's identifier.
    pub id: u64,
}

/// Key context set by the Production view's root element.
pub const KEY_CONTEXT: &str = "Production";

/// A shortcut of the tab: its GPUI keystroke, the label the user reads and
/// its `aria-keyshortcuts` value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcut {
    /// The keystroke in GPUI syntax, such as `"ctrl-shift-c"`.
    pub keys: &'static str,
    /// As the user reads it: `"Ctrl+Shift+C"`.
    pub label: &'static str,
    /// As `aria-keyshortcuts` reads it: `"Control+Shift+C"`.
    pub aria: &'static str,
}

/// A Ctrl+Shift shortcut (Cmd+Shift on macOS) on `letter`, written out
/// for each platform.
macro_rules! secondary_shift {
    ($lower:literal, $upper:literal) => {
        if cfg!(target_os = "macos") {
            Shortcut {
                keys: concat!("cmd-shift-", $lower),
                label: concat!("Cmd+Shift+", $upper),
                aria: concat!("Meta+Shift+", $upper),
            }
        } else {
            Shortcut {
                keys: concat!("ctrl-shift-", $lower),
                label: concat!("Ctrl+Shift+", $upper),
                aria: concat!("Control+Shift+", $upper),
            }
        }
    };
}

/// Opens or closes the chat drawer.
pub const CHAT: Shortcut = secondary_shift!("c", "C");
/// Opens or closes the performance panel.
pub const PERFORMANCE: Shortcut = secondary_shift!("p", "P");
/// Collapses or expands the mixer.
pub const MIXER: Shortcut = secondary_shift!("m", "M");
/// Shows the preview alone, or the whole workspace again.
pub const PREVIEW_ONLY: Shortcut = secondary_shift!("f", "F");
/// Starts recording, or stops the recording that runs. R is free in the
/// tab: C, P, M and F are taken above.
pub const RECORD: Shortcut = secondary_shift!("r", "R");
/// Turns studio mode on or off. S for studio.
pub const STUDIO_MODE: Shortcut = secondary_shift!("s", "S");
/// Sends the Preview to the Program. T for transition.
pub const TRANSITION: Shortcut = secondary_shift!("t", "T");
/// Swaps the Preview and the Program. X for exchange: S is studio mode.
pub const SWAP: Shortcut = secondary_shift!("x", "X");
/// Chooses the canvases the next Transition or Swap acts on. K for
/// canvas: C is the chat.
pub const CANVAS: Shortcut = secondary_shift!("k", "K");
/// Opens or closes the recordings library. L for library.
pub const LIBRARY: Shortcut = secondary_shift!("l", "L");
/// Turns the last Instant Delay used on. D for delay.
pub const DELAY_ON: Shortcut = secondary_shift!("d", "D");
/// Turns Instant Delay off. O for off.
pub const DELAY_OFF: Shortcut = secondary_shift!("o", "O");
/// Raises the delay to the next built-in preset. I for increase.
pub const DELAY_INCREASE: Shortcut = secondary_shift!("i", "I");
/// Lowers the delay to the next built-in preset. J, the letter after I:
/// N opens the notifications anywhere in the window (ADR-0314).
pub const DELAY_DECREASE: Shortcut = secondary_shift!("j", "J");
/// Applies the next of the user's delay presets. A for apply.
pub const DELAY_PRESET: Shortcut = secondary_shift!("a", "A");
/// Asks for emergency protection. E for emergency.
pub const DELAY_EMERGENCY: Shortcut = secondary_shift!("e", "E");
/// Returns to live. G for go live again: L is the library, V pastes
/// plain text in fields.
pub const DELAY_RETURN: Shortcut = secondary_shift!("g", "G");
/// Hides the inputs from every plugin, or shows them again: a function key,
/// which few programs use with both modifiers, as it works in all of them.
pub const HIDE_INPUTS: Shortcut = secondary_shift!("f9", "F9");
/// Saves a clip of the last moments. A function key alone, pressed with
/// one finger in a game.
pub const SAVE_CLIP: Shortcut = Shortcut {
    keys: "f8",
    label: "F8",
    aria: "F8",
};
/// Saves a clip of the first shorter length: F8 with a modifier, as the
/// three below.
pub const SAVE_CLIP_1: Shortcut = Shortcut {
    keys: "shift-f8",
    label: "Shift+F8",
    aria: "Shift+F8",
};
/// Saves a clip of the second shorter length.
pub const SAVE_CLIP_2: Shortcut = if cfg!(target_os = "macos") {
    Shortcut {
        keys: "cmd-f8",
        label: "Cmd+F8",
        aria: "Meta+F8",
    }
} else {
    Shortcut {
        keys: "ctrl-f8",
        label: "Ctrl+F8",
        aria: "Control+F8",
    }
};
/// Saves a clip of the third shorter length.
pub const SAVE_CLIP_3: Shortcut = Shortcut {
    keys: "alt-f8",
    label: if cfg!(target_os = "macos") {
        "Option+F8"
    } else {
        "Alt+F8"
    },
    aria: "Alt+F8",
};
/// Closes the open drawer, and leaves preview only.
pub const CLOSE: Shortcut = Shortcut {
    keys: "escape",
    label: "Esc",
    aria: "Escape",
};

/// Every shortcut of the tab, in the order of [`bindings`].
#[cfg(test)]
pub const SHORTCUTS: [Shortcut; 23] = [
    CHAT,
    PERFORMANCE,
    MIXER,
    CLOSE,
    PREVIEW_ONLY,
    RECORD,
    SAVE_CLIP,
    SAVE_CLIP_1,
    SAVE_CLIP_2,
    SAVE_CLIP_3,
    STUDIO_MODE,
    TRANSITION,
    SWAP,
    CANVAS,
    LIBRARY,
    DELAY_ON,
    DELAY_OFF,
    DELAY_INCREASE,
    DELAY_DECREASE,
    DELAY_PRESET,
    DELAY_EMERGENCY,
    DELAY_RETURN,
    HIDE_INPUTS,
];

/// The bindings of the Production tab.
pub fn bindings() -> [KeyBinding; 23] {
    let context = Some(KEY_CONTEXT);
    [
        KeyBinding::new(CHAT.keys, ToggleChat, context),
        KeyBinding::new(PERFORMANCE.keys, TogglePerformance, context),
        KeyBinding::new(MIXER.keys, ToggleMixer, context),
        KeyBinding::new(CLOSE.keys, CloseDrawer, context),
        KeyBinding::new(PREVIEW_ONLY.keys, TogglePreviewOnly, context),
        KeyBinding::new(RECORD.keys, ToggleRecord, context),
        KeyBinding::new(SAVE_CLIP.keys, SaveClip, context),
        KeyBinding::new(SAVE_CLIP_1.keys, SaveClip1, context),
        KeyBinding::new(SAVE_CLIP_2.keys, SaveClip2, context),
        KeyBinding::new(SAVE_CLIP_3.keys, SaveClip3, context),
        KeyBinding::new(STUDIO_MODE.keys, ToggleStudioMode, context),
        KeyBinding::new(TRANSITION.keys, StudioTransition, context),
        KeyBinding::new(SWAP.keys, StudioSwap, context),
        KeyBinding::new(CANVAS.keys, StudioCanvas, context),
        KeyBinding::new(LIBRARY.keys, ToggleLibrary, context),
        KeyBinding::new(DELAY_ON.keys, DelayOn, context),
        KeyBinding::new(DELAY_OFF.keys, DelayOff, context),
        KeyBinding::new(DELAY_INCREASE.keys, DelayIncrease, context),
        KeyBinding::new(DELAY_DECREASE.keys, DelayDecrease, context),
        KeyBinding::new(DELAY_PRESET.keys, DelayPresetNext, context),
        KeyBinding::new(DELAY_EMERGENCY.keys, DelayEmergency, context),
        KeyBinding::new(DELAY_RETURN.keys, DelayReturnToLive, context),
        KeyBinding::new(HIDE_INPUTS.keys, HideInputs, context),
    ]
}

/// Register the Production bindings with the app, with the keys the user
/// chose on the Hotkeys page over the defaults (ADR-0160).
pub fn bind_keys(cx: &mut App) {
    super::hotkeys::bind_shortcuts(cx);
}

/// `keys` (GPUI syntax, such as `"ctrl-shift-c"`) as the user reads it:
/// `"Ctrl+Shift+C"`. Tests hold the written-out labels to it.
#[cfg(test)]
fn shortcut_label(keys: &str) -> String {
    join_keys(keys, |part| match part {
        "ctrl" => "Ctrl".to_owned(),
        "cmd" => "Cmd".to_owned(),
        "shift" => "Shift".to_owned(),
        "alt" if cfg!(target_os = "macos") => "Option".to_owned(),
        "alt" => "Alt".to_owned(),
        "escape" => "Esc".to_owned(),
        other => other.to_uppercase(),
    })
}

/// `keys` (GPUI syntax) in the form of the ARIA `aria-keyshortcuts`
/// property: `"Control+Shift+C"`.
#[cfg(test)]
fn aria_shortcut(keys: &str) -> String {
    join_keys(keys, |part| match part {
        "ctrl" => "Control".to_owned(),
        "cmd" => "Meta".to_owned(),
        "shift" => "Shift".to_owned(),
        "alt" => "Alt".to_owned(),
        "escape" => "Escape".to_owned(),
        other => other.to_uppercase(),
    })
}

#[cfg(test)]
fn join_keys(keys: &str, name: impl Fn(&str) -> String) -> String {
    keys.split('-').map(name).collect::<Vec<_>>().join("+")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_binding_parses() {
        // `KeyBinding::new` panics on a malformed keystroke; building them
        // here catches that before the app starts.
        assert_eq!(bindings().len(), SHORTCUTS.len());
    }

    #[test]
    fn written_out_labels_match_their_keystrokes() {
        for shortcut in SHORTCUTS {
            assert_eq!(
                shortcut.label,
                shortcut_label(shortcut.keys),
                "{shortcut:?}"
            );
            assert_eq!(shortcut.aria, aria_shortcut(shortcut.keys), "{shortcut:?}");
        }
    }

    #[test]
    fn no_two_shortcuts_share_a_keystroke() {
        for (index, shortcut) in SHORTCUTS.iter().enumerate() {
            assert!(
                SHORTCUTS[index + 1..]
                    .iter()
                    .all(|other| other.keys != shortcut.keys),
                "{shortcut:?}"
            );
        }
    }

    #[test]
    fn labels_read_as_the_user_types_them() {
        assert_eq!(shortcut_label("ctrl-shift-c"), "Ctrl+Shift+C");
        assert_eq!(shortcut_label("cmd-shift-p"), "Cmd+Shift+P");
        assert_eq!(shortcut_label("escape"), "Esc");
        assert_eq!(aria_shortcut("ctrl-shift-m"), "Control+Shift+M");
        assert_eq!(aria_shortcut("cmd-shift-c"), "Meta+Shift+C");
        assert_eq!(aria_shortcut("escape"), "Escape");
    }

    #[test]
    fn this_platform_uses_its_own_modifier() {
        let expected = if cfg!(target_os = "macos") {
            "Cmd+Shift+C"
        } else {
            "Ctrl+Shift+C"
        };
        assert_eq!(shortcut_label(CHAT.keys), expected);
        assert!(shortcut_label(PERFORMANCE.keys).ends_with("+Shift+P"));
        assert!(shortcut_label(MIXER.keys).ends_with("+Shift+M"));
        assert!(shortcut_label(PREVIEW_ONLY.keys).ends_with("+Shift+F"));
        assert!(RECORD.label.ends_with("+Shift+R"));
        assert!(STUDIO_MODE.label.ends_with("+Shift+S"));
        assert!(TRANSITION.label.ends_with("+Shift+T"));
        assert!(SWAP.label.ends_with("+Shift+X"));
        assert!(CANVAS.label.ends_with("+Shift+K"));
        assert!(LIBRARY.label.ends_with("+Shift+L"));
        assert!(DELAY_ON.label.ends_with("+Shift+D"));
        assert!(DELAY_RETURN.label.ends_with("+Shift+G"));
    }
}
