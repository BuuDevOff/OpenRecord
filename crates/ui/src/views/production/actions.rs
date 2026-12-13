//! Keyboard shortcuts of the Production tab.
//!
//! The bindings live in the `"Production"` key context, which the view's
//! root element sets, so they work only while the tab is shown and holds
//! focus. macOS uses Cmd where Windows and Linux use Ctrl. The keystrokes
//! are chosen at compile time because `KeyBinding::new` parses static
//! strings and only `KeyBinding::load` resolves `secondary-`
//! (<https://docs.rs/gpui/0.3.0/gpui/struct.KeyBinding.html>).

use gpui::{actions, App, KeyBinding};

actions!(
    production,
    [
        /// Open or close the chat drawer.
        ToggleChat,
        /// Open or close the performance panel.
        TogglePerformance,
        /// Collapse or expand the audio mixer.
        ToggleMixer,
        /// Close the open drawer, or leave preview only.
        CloseDrawer,
        /// Show the preview alone, or the whole workspace again.
        TogglePreviewOnly,
    ]
);

/// Key context set by the Production view's root element.
pub const KEY_CONTEXT: &str = "Production";

/// Opens or closes the chat drawer.
#[cfg(target_os = "macos")]
pub const CHAT_KEYS: &str = "cmd-shift-c";
/// Opens or closes the chat drawer.
#[cfg(not(target_os = "macos"))]
pub const CHAT_KEYS: &str = "ctrl-shift-c";

/// Opens or closes the performance panel.
#[cfg(target_os = "macos")]
pub const PERFORMANCE_KEYS: &str = "cmd-shift-p";
/// Opens or closes the performance panel.
#[cfg(not(target_os = "macos"))]
pub const PERFORMANCE_KEYS: &str = "ctrl-shift-p";

/// Collapses or expands the mixer.
#[cfg(target_os = "macos")]
pub const MIXER_KEYS: &str = "cmd-shift-m";
/// Collapses or expands the mixer.
#[cfg(not(target_os = "macos"))]
pub const MIXER_KEYS: &str = "ctrl-shift-m";

/// Shows the preview alone, or the whole workspace again.
#[cfg(target_os = "macos")]
pub const PREVIEW_ONLY_KEYS: &str = "cmd-shift-f";
/// Shows the preview alone, or the whole workspace again.
#[cfg(not(target_os = "macos"))]
pub const PREVIEW_ONLY_KEYS: &str = "ctrl-shift-f";
/// [`PREVIEW_ONLY_KEYS`] as `aria-keyshortcuts` reads it, written out so
/// that drawing the button formats nothing.
#[cfg(target_os = "macos")]
pub const PREVIEW_ONLY_ARIA: &str = "Meta+Shift+F";
/// [`PREVIEW_ONLY_KEYS`] as `aria-keyshortcuts` reads it.
#[cfg(not(target_os = "macos"))]
pub const PREVIEW_ONLY_ARIA: &str = "Control+Shift+F";

/// Closes the open drawer, and leaves preview only.
pub const CLOSE_KEYS: &str = "escape";

/// The five bindings of the Production tab.
pub fn bindings() -> [KeyBinding; 5] {
    let context = Some(KEY_CONTEXT);
    [
        KeyBinding::new(CHAT_KEYS, ToggleChat, context),
        KeyBinding::new(PERFORMANCE_KEYS, TogglePerformance, context),
        KeyBinding::new(MIXER_KEYS, ToggleMixer, context),
        KeyBinding::new(CLOSE_KEYS, CloseDrawer, context),
        KeyBinding::new(PREVIEW_ONLY_KEYS, TogglePreviewOnly, context),
    ]
}

/// Register the Production bindings with the app.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys(bindings());
}

/// `keys` (GPUI syntax, such as `"ctrl-shift-c"`) as the user reads it:
/// `"Ctrl+Shift+C"`.
pub fn shortcut_label(keys: &str) -> String {
    join_keys(keys, |part| match part {
        "ctrl" => "Ctrl".to_owned(),
        "cmd" => "Cmd".to_owned(),
        "shift" => "Shift".to_owned(),
        "alt" => "Alt".to_owned(),
        "escape" => "Esc".to_owned(),
        other => other.to_uppercase(),
    })
}

/// `keys` (GPUI syntax) in the form of the ARIA `aria-keyshortcuts`
/// property: `"Control+Shift+C"`.
pub fn aria_shortcut(keys: &str) -> String {
    join_keys(keys, |part| match part {
        "ctrl" => "Control".to_owned(),
        "cmd" => "Meta".to_owned(),
        "shift" => "Shift".to_owned(),
        "alt" => "Alt".to_owned(),
        "escape" => "Escape".to_owned(),
        other => other.to_uppercase(),
    })
}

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
        assert_eq!(bindings().len(), 5);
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
        assert_eq!(shortcut_label(CHAT_KEYS), expected);
        assert!(shortcut_label(PERFORMANCE_KEYS).ends_with("+Shift+P"));
        assert!(shortcut_label(MIXER_KEYS).ends_with("+Shift+M"));
        assert!(shortcut_label(PREVIEW_ONLY_KEYS).ends_with("+Shift+F"));
        assert_eq!(aria_shortcut(PREVIEW_ONLY_KEYS), PREVIEW_ONLY_ARIA);
    }
}
