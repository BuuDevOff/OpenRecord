//! Editing keys of a text field, per operating system.
//!
//! The field handles key-down events itself instead of registering GPUI
//! key bindings: `KeyBinding::new` panics on keystrokes it cannot parse,
//! and app-wide bindings would have to live in the application setup.
//! Keys that type text (letters, digits, space, AltGr combinations) are
//! never mapped here: they reach the field as character input from the
//! platform, which handles dead keys and input methods. Tab is not mapped
//! either, so it moves focus between fields.
//!
//! The mapping cannot be changed by the user yet.

use gpui::Modifiers;

use super::buffer::{Direction, Motion};

/// The keyboard conventions to follow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Os {
    /// Command-based shortcuts, Option for words.
    MacOs,
    /// Control-based shortcuts, as on Windows and Linux desktops.
    WindowsOrLinux,
}

impl Os {
    /// The conventions of the platform Open Record was built for.
    pub(super) fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::WindowsOrLinux
        }
    }
}

/// What an editing key does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EditCommand {
    /// Move the caret, dropping the selection.
    Move(Motion),
    /// Extend the selection.
    Select(Motion),
    /// Delete the selection, or else from the caret to where the motion
    /// leads.
    Delete(Motion),
    /// Select the whole text.
    SelectAll,
    /// Copy the selection.
    Copy,
    /// Copy the selection, then delete it.
    Cut,
    /// Paste the clipboard text.
    Paste,
    /// Confirm the field (Enter).
    Submit,
    /// Abandon the edit (Escape).
    Cancel,
}

/// The command for `key` pressed with `modifiers` under `os`
/// conventions, or `None` when the key is not an editing key.
pub(super) fn command_for(key: &str, modifiers: Modifiers, os: Os) -> Option<EditCommand> {
    match os {
        Os::WindowsOrLinux => windows_or_linux(key, modifiers),
        Os::MacOs => mac_os(key, modifiers),
    }
}

/// `Move(motion)`, or `Select(motion)` when Shift is held.
fn moving(motion: Motion, shift: bool) -> EditCommand {
    if shift {
        EditCommand::Select(motion)
    } else {
        EditCommand::Move(motion)
    }
}

fn windows_or_linux(key: &str, modifiers: Modifiers) -> Option<EditCommand> {
    let Modifiers {
        control,
        alt,
        shift,
        platform,
        ..
    } = modifiers;
    // Alt and the Windows or Super key belong to the system and to menus.
    // Control with Alt is AltGr on many layouts: it types characters.
    if alt || platform {
        return None;
    }
    let by = |direction| {
        if control {
            Motion::Word(direction)
        } else {
            Motion::Grapheme(direction)
        }
    };
    let letter = |letter: &str| control && !shift && key.eq_ignore_ascii_case(letter);
    let command = match key {
        "left" => moving(by(Direction::Backward), shift),
        "right" => moving(by(Direction::Forward), shift),
        "home" => moving(Motion::LineStart, shift),
        "end" => moving(Motion::LineEnd, shift),
        "backspace" => EditCommand::Delete(by(Direction::Backward)),
        // Shift+Delete and the Insert combinations are the older CUA
        // clipboard keys, still honoured by Windows edit controls.
        "delete" if shift && !control => EditCommand::Cut,
        "delete" => EditCommand::Delete(by(Direction::Forward)),
        "insert" if control && !shift => EditCommand::Copy,
        "insert" if shift && !control => EditCommand::Paste,
        "enter" if !control => EditCommand::Submit,
        "escape" if !control && !shift => EditCommand::Cancel,
        _ if letter("a") => EditCommand::SelectAll,
        _ if letter("c") => EditCommand::Copy,
        _ if letter("x") => EditCommand::Cut,
        _ if letter("v") => EditCommand::Paste,
        _ => return None,
    };
    Some(command)
}

fn mac_os(key: &str, modifiers: Modifiers) -> Option<EditCommand> {
    let Modifiers {
        control,
        alt: option,
        shift,
        platform: cmd,
        ..
    } = modifiers;
    // Control combinations (the Emacs-style keys of Cocoa text fields) are
    // not supported yet.
    if control {
        return None;
    }
    let by = |direction, line_end| {
        if cmd {
            line_end
        } else if option {
            Motion::Word(direction)
        } else {
            Motion::Grapheme(direction)
        }
    };
    let letter = |letter: &str| cmd && !option && !shift && key.eq_ignore_ascii_case(letter);
    let result = match key {
        "left" => moving(by(Direction::Backward, Motion::LineStart), shift),
        "right" => moving(by(Direction::Forward, Motion::LineEnd), shift),
        "up" | "home" => moving(Motion::LineStart, shift),
        "down" | "end" => moving(Motion::LineEnd, shift),
        "backspace" => EditCommand::Delete(by(Direction::Backward, Motion::LineStart)),
        "delete" => EditCommand::Delete(by(Direction::Forward, Motion::LineEnd)),
        "enter" if !cmd && !option => EditCommand::Submit,
        "escape" if !cmd && !option => EditCommand::Cancel,
        _ if letter("a") => EditCommand::SelectAll,
        _ if letter("c") => EditCommand::Copy,
        _ if letter("x") => EditCommand::Cut,
        _ if letter("v") => EditCommand::Paste,
        _ => return None,
    };
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BACK: Direction = Direction::Backward;
    const FORTH: Direction = Direction::Forward;

    const NONE: Held = (false, false, false, false);
    const CTRL: Held = (true, false, false, false);
    const SHIFT: Held = (false, false, true, false);
    const CTRL_SHIFT: Held = (true, false, true, false);
    const ALT: Held = (false, true, false, false);
    const ALT_SHIFT: Held = (false, true, true, false);
    const CMD: Held = (false, false, false, true);
    const CMD_SHIFT: Held = (false, false, true, true);
    const CTRL_ALT: Held = (true, true, false, false);

    /// Control, Alt (Option), Shift, and the Windows, Super or Command key.
    type Held = (bool, bool, bool, bool);

    fn on(os: Os, key: &str, (control, alt, shift, platform): Held) -> Option<EditCommand> {
        let modifiers = Modifiers {
            control,
            alt,
            shift,
            platform,
            function: false,
        };
        command_for(key, modifiers, os)
    }

    #[test]
    fn windows_and_linux_editing_keys() {
        use EditCommand::{Cancel, Copy, Cut, Delete, Move, Paste, Select, SelectAll, Submit};
        let os = Os::WindowsOrLinux;
        let table = [
            ("left", NONE, Move(Motion::Grapheme(BACK))),
            ("right", NONE, Move(Motion::Grapheme(FORTH))),
            ("left", SHIFT, Select(Motion::Grapheme(BACK))),
            ("right", CTRL, Move(Motion::Word(FORTH))),
            ("left", CTRL_SHIFT, Select(Motion::Word(BACK))),
            ("home", NONE, Move(Motion::LineStart)),
            ("end", SHIFT, Select(Motion::LineEnd)),
            ("home", CTRL, Move(Motion::LineStart)),
            ("backspace", NONE, Delete(Motion::Grapheme(BACK))),
            ("backspace", SHIFT, Delete(Motion::Grapheme(BACK))),
            ("backspace", CTRL, Delete(Motion::Word(BACK))),
            ("delete", NONE, Delete(Motion::Grapheme(FORTH))),
            ("delete", CTRL, Delete(Motion::Word(FORTH))),
            ("delete", SHIFT, Cut),
            ("insert", CTRL, Copy),
            ("insert", SHIFT, Paste),
            ("a", CTRL, SelectAll),
            ("c", CTRL, Copy),
            ("x", CTRL, Cut),
            ("v", CTRL, Paste),
            ("V", CTRL, Paste),
            ("enter", NONE, Submit),
            ("enter", SHIFT, Submit),
            ("escape", NONE, Cancel),
        ];
        for (key, modifiers, expected) in table {
            assert_eq!(
                on(os, key, modifiers),
                Some(expected),
                "{key} {modifiers:?}"
            );
        }
    }

    #[test]
    fn mac_os_editing_keys() {
        use EditCommand::{Cancel, Copy, Cut, Delete, Move, Paste, Select, SelectAll, Submit};
        let os = Os::MacOs;
        let table = [
            ("left", NONE, Move(Motion::Grapheme(BACK))),
            ("left", ALT, Move(Motion::Word(BACK))),
            ("right", ALT_SHIFT, Select(Motion::Word(FORTH))),
            ("left", CMD, Move(Motion::LineStart)),
            ("right", CMD_SHIFT, Select(Motion::LineEnd)),
            ("up", NONE, Move(Motion::LineStart)),
            ("down", SHIFT, Select(Motion::LineEnd)),
            ("home", NONE, Move(Motion::LineStart)),
            ("end", NONE, Move(Motion::LineEnd)),
            ("backspace", NONE, Delete(Motion::Grapheme(BACK))),
            ("backspace", ALT, Delete(Motion::Word(BACK))),
            ("backspace", CMD, Delete(Motion::LineStart)),
            ("delete", NONE, Delete(Motion::Grapheme(FORTH))),
            ("delete", ALT, Delete(Motion::Word(FORTH))),
            ("a", CMD, SelectAll),
            ("c", CMD, Copy),
            ("x", CMD, Cut),
            ("v", CMD, Paste),
            ("enter", NONE, Submit),
            ("escape", NONE, Cancel),
        ];
        for (key, modifiers, expected) in table {
            assert_eq!(
                on(os, key, modifiers),
                Some(expected),
                "{key} {modifiers:?}"
            );
        }
    }

    #[test]
    fn typing_keys_are_left_to_character_input() {
        for os in [Os::WindowsOrLinux, Os::MacOs] {
            for key in ["a", "z", "A", "0", "9", "space", "-", "@"] {
                for modifiers in [NONE, SHIFT] {
                    assert_eq!(on(os, key, modifiers), None, "{os:?} {key} {modifiers:?}");
                }
            }
            // Option and AltGr type accented letters and symbols.
            for key in ["e", "q", "2", "7"] {
                assert_eq!(on(os, key, ALT), None, "{os:?} {key}");
                assert_eq!(on(os, key, CTRL_ALT), None, "{os:?} {key}");
            }
        }
        // AltGr never reaches the clipboard or selection shortcuts.
        for key in ["a", "c", "v", "x", "left", "backspace"] {
            assert_eq!(on(Os::WindowsOrLinux, key, CTRL_ALT), None, "{key}");
        }
    }

    #[test]
    fn tab_and_system_combinations_pass_through() {
        for os in [Os::WindowsOrLinux, Os::MacOs] {
            for modifiers in [NONE, SHIFT, CTRL] {
                assert_eq!(on(os, "tab", modifiers), None, "{os:?} {modifiers:?}");
            }
        }
        // Windows or Super key combinations belong to the desktop.
        assert_eq!(on(Os::WindowsOrLinux, "left", CMD), None);
        assert_eq!(on(Os::WindowsOrLinux, "v", CMD), None);
        // Alt+Left is "back" in many applications.
        assert_eq!(on(Os::WindowsOrLinux, "left", ALT), None);
        // Up and Down are not single-line editing keys on Windows or Linux.
        assert_eq!(on(Os::WindowsOrLinux, "up", NONE), None);
        // Control is not a macOS editing modifier here.
        assert_eq!(on(Os::MacOs, "a", CTRL), None);
        // Shifted shortcuts are other commands.
        assert_eq!(on(Os::WindowsOrLinux, "v", CTRL_SHIFT), None);
        assert_eq!(on(Os::MacOs, "v", CMD_SHIFT), None);
    }

    #[test]
    fn the_build_platform_picks_its_conventions() {
        let expected = if cfg!(target_os = "macos") {
            Os::MacOs
        } else {
            Os::WindowsOrLinux
        };
        assert_eq!(Os::current(), expected);
    }
}
