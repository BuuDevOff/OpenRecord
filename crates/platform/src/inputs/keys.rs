//! Keys by their place: the scan codes of Windows as the `code` of the web
//! (<https://www.w3.org/TR/uievents-code/>).

use openrecord_application::ports::input_watch::InputEvent;

/// `RI_KEY_BREAK`, `RI_KEY_E0` and `RI_KEY_E1`.
const UP: u16 = 1;
const E0: u16 = 2;
const E1: u16 = 4;

/// The virtual key Raw Input gives the parts of a longer sequence.
const PART_OF_A_KEY: u16 = 0xFF;

/// What Raw Input says of a key.
#[derive(Clone, Copy)]
pub(super) struct RawKey {
    pub(super) scan: u16,
    pub(super) flags: u16,
    pub(super) virtual_key: u16,
    /// It comes from a device, not from a program.
    pub(super) from_a_device: bool,
}

/// The key as it is told. Nothing for one that a program made up: a password
/// manager types that way, and such a key has no place on the keyboard.
pub(super) fn event(key: RawKey) -> Option<InputEvent> {
    if !key.from_a_device || key.virtual_key == PART_OF_A_KEY && key.flags & E1 == 0 {
        return None;
    }
    let code = if key.flags & E1 != 0 {
        // Pause alone starts that way.
        (key.scan == 0x1D).then_some("Pause")
    } else if key.flags & E0 != 0 {
        extended(key.scan)
    } else {
        plain(key.scan)
    }?;
    Some(InputEvent::Key {
        code,
        down: key.flags & UP == 0,
    })
}

/// The keys whose scan code is alone, from 0.
const FIRST: [&str; 89] = [
    "",
    "Escape",
    "Digit1",
    "Digit2",
    "Digit3",
    "Digit4",
    "Digit5",
    "Digit6",
    "Digit7",
    "Digit8",
    "Digit9",
    "Digit0",
    "Minus",
    "Equal",
    "Backspace",
    "Tab",
    "KeyQ",
    "KeyW",
    "KeyE",
    "KeyR",
    "KeyT",
    "KeyY",
    "KeyU",
    "KeyI",
    "KeyO",
    "KeyP",
    "BracketLeft",
    "BracketRight",
    "Enter",
    "ControlLeft",
    "KeyA",
    "KeyS",
    "KeyD",
    "KeyF",
    "KeyG",
    "KeyH",
    "KeyJ",
    "KeyK",
    "KeyL",
    "Semicolon",
    "Quote",
    "Backquote",
    "ShiftLeft",
    "Backslash",
    "KeyZ",
    "KeyX",
    "KeyC",
    "KeyV",
    "KeyB",
    "KeyN",
    "KeyM",
    "Comma",
    "Period",
    "Slash",
    "ShiftRight",
    "NumpadMultiply",
    "AltLeft",
    "Space",
    "CapsLock",
    "F1",
    "F2",
    "F3",
    "F4",
    "F5",
    "F6",
    "F7",
    "F8",
    "F9",
    "F10",
    "NumLock",
    "ScrollLock",
    "Numpad7",
    "Numpad8",
    "Numpad9",
    "NumpadSubtract",
    "Numpad4",
    "Numpad5",
    "Numpad6",
    "NumpadAdd",
    "Numpad1",
    "Numpad2",
    "Numpad3",
    "Numpad0",
    "NumpadDecimal",
    // Print Screen with Alt.
    "PrintScreen",
    "",
    "IntlBackslash",
    "F11",
    "F12",
];

fn plain(scan: u16) -> Option<&'static str> {
    if let Some(code) = FIRST.get(usize::from(scan)) {
        return Some(*code).filter(|code| !code.is_empty());
    }
    Some(match scan {
        0x59 => "NumpadEqual",
        0x64 => "F13",
        0x65 => "F14",
        0x66 => "F15",
        0x67 => "F16",
        0x68 => "F17",
        0x69 => "F18",
        0x6A => "F19",
        0x6B => "F20",
        0x6C => "F21",
        0x6D => "F22",
        0x6E => "F23",
        0x70 => "KanaMode",
        0x73 => "IntlRo",
        0x76 => "F24",
        0x79 => "Convert",
        0x7B => "NonConvert",
        0x7D => "IntlYen",
        0x7E => "NumpadComma",
        _ => return None,
    })
}

/// Those that come after `E0`. The shifts Windows adds around some of them
/// are left out.
fn extended(scan: u16) -> Option<&'static str> {
    Some(match scan {
        0x10 => "MediaTrackPrevious",
        0x19 => "MediaTrackNext",
        0x1C => "NumpadEnter",
        0x1D => "ControlRight",
        0x20 => "AudioVolumeMute",
        0x21 => "LaunchApp2",
        0x22 => "MediaPlayPause",
        0x24 => "MediaStop",
        0x2E => "AudioVolumeDown",
        0x30 => "AudioVolumeUp",
        0x32 => "BrowserHome",
        0x35 => "NumpadDivide",
        0x37 => "PrintScreen",
        0x38 => "AltRight",
        0x45 => "NumLock",
        // Pause with Ctrl.
        0x46 => "Pause",
        0x47 => "Home",
        0x48 => "ArrowUp",
        0x49 => "PageUp",
        0x4B => "ArrowLeft",
        0x4D => "ArrowRight",
        0x4F => "End",
        0x50 => "ArrowDown",
        0x51 => "PageDown",
        0x52 => "Insert",
        0x53 => "Delete",
        0x5B => "MetaLeft",
        0x5C => "MetaRight",
        0x5D => "ContextMenu",
        0x5E => "Power",
        0x5F => "Sleep",
        0x63 => "WakeUp",
        0x65 => "BrowserSearch",
        0x66 => "BrowserFavorites",
        0x67 => "BrowserRefresh",
        0x68 => "BrowserStop",
        0x69 => "BrowserForward",
        0x6A => "BrowserBack",
        0x6B => "LaunchApp1",
        0x6C => "LaunchMail",
        0x6D => "MediaSelect",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(scan: u16, flags: u16) -> Option<(&'static str, bool)> {
        let raw = RawKey {
            scan,
            flags,
            virtual_key: 1,
            from_a_device: true,
        };
        match event(raw) {
            Some(InputEvent::Key { code, down }) => Some((code, down)),
            _ => None,
        }
    }

    #[test]
    fn a_key_is_named_by_its_place() {
        for (scan, code) in [
            (0x01, "Escape"),
            (0x0B, "Digit0"),
            (0x10, "KeyQ"),
            (0x1E, "KeyA"),
            (0x2C, "KeyZ"),
            (0x32, "KeyM"),
            (0x39, "Space"),
            (0x44, "F10"),
            (0x45, "NumLock"),
            (0x47, "Numpad7"),
            (0x53, "NumpadDecimal"),
            (0x56, "IntlBackslash"),
            (0x57, "F11"),
            (0x58, "F12"),
        ] {
            assert_eq!(key(scan, 0), Some((code, true)));
            assert_eq!(key(scan, UP), Some((code, false)));
        }
    }

    #[test]
    fn the_two_sides_of_the_keyboard_are_told_apart() {
        assert_eq!(key(0x1D, 0), Some(("ControlLeft", true)));
        assert_eq!(key(0x1D, E0), Some(("ControlRight", true)));
        assert_eq!(key(0x1C, 0), Some(("Enter", true)));
        assert_eq!(key(0x1C, E0 | UP), Some(("NumpadEnter", false)));
        assert_eq!(key(0x48, 0), Some(("Numpad8", true)));
        assert_eq!(key(0x48, E0), Some(("ArrowUp", true)));
    }

    #[test]
    fn a_key_of_several_codes_is_told_once() {
        assert_eq!(key(0x1D, E1), Some(("Pause", true)));
        let second = RawKey {
            scan: 0x45,
            flags: 0,
            virtual_key: PART_OF_A_KEY,
            from_a_device: true,
        };
        assert!(event(second).is_none());
        // The shift Windows adds before Print Screen.
        assert_eq!(key(0x2A, E0), None);
        assert_eq!(key(0x37, E0), Some(("PrintScreen", true)));
    }

    #[test]
    fn what_a_program_types_and_what_has_no_place_is_not_told() {
        let typed = RawKey {
            scan: 0x1E,
            flags: 0,
            virtual_key: 0x41,
            from_a_device: false,
        };
        assert!(event(typed).is_none());
        for scan in [0, 0x55, 0x5A, 0xFF, 0x1_00, u16::MAX] {
            assert_eq!(key(scan, 0), None);
        }
    }

    #[test]
    fn no_place_has_two_scan_codes_by_mistake() {
        let mut seen = std::collections::HashMap::new();
        for scan in 0..0x100 {
            for code in [plain(scan), extended(scan)].into_iter().flatten() {
                *seen.entry(code).or_insert(0) += 1;
            }
        }
        // Those two have, and are the same key.
        for (code, times) in seen {
            let twice = matches!(code, "PrintScreen" | "NumLock");
            assert_eq!(times, if twice { 2 } else { 1 }, "{code}");
        }
    }
}
