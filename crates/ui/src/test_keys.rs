//! The keys the headless tests press, on the system they run on.
//!
//! A shortcut's main modifier is Command on macOS and Ctrl elsewhere:
//! GPUI's `Modifiers::secondary`, which the views read. A test that
//! presses `ctrl-z` sends macOS a key no Mac user undoes with. Tests
//! write `secondary-z` instead, and send it with this module (or with
//! GPUI's `simulate_keystrokes`, which reads `secondary-` too, but sends
//! no key up). `ctrl-` is for what is Control on every system.

use gpui::{KeyDownEvent, KeyUpEvent, Keystroke, VisualTestContext};

/// `keys` in GPUI syntax, `secondary-` being this system's main modifier.
pub(crate) fn keystroke(cx: &mut VisualTestContext, keys: &str) -> Keystroke {
    let os = cx.update(|_, cx| cx.platform_info().os);
    Keystroke::parse_with_os(keys, os).expect("a keystroke")
}

/// Press `keys`; `held` for the repeats of a key kept down.
pub(crate) fn key_down(cx: &mut VisualTestContext, keys: &str, held: bool) {
    let keystroke = keystroke(cx, keys);
    cx.simulate_event(KeyDownEvent {
        keystroke,
        is_held: held,
        prefer_character_input: false,
    });
}

/// Release `keys`.
pub(crate) fn key_up(cx: &mut VisualTestContext, keys: &str) {
    let keystroke = keystroke(cx, keys);
    cx.simulate_event(KeyUpEvent { keystroke });
}

/// Press and release `keys`, as a keyboard does: GPUI turns Enter and
/// Space into a click on the key up.
pub(crate) fn press(cx: &mut VisualTestContext, keys: &str) {
    key_down(cx, keys, false);
    key_up(cx, keys);
}
