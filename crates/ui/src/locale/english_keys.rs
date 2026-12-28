//! The English table of the names of keys in a shortcut (ADR-0294).

use super::Key;

/// The keys of the names of keys in a shortcut with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::KeyNameCtrl, "Ctrl"),
    (Key::KeyNameCmd, "Cmd"),
    (Key::KeyNameCommand, "Command"),
    (Key::KeyNameShift, "Shift"),
    (Key::KeyNameAlt, "Alt"),
    (Key::KeyNameOption, "Option"),
    (Key::KeyNameEsc, "Esc"),
    (Key::KeyNameEnter, "Enter"),
    (Key::KeyNameReturn, "Return"),
    (Key::KeyNameBackspace, "Backspace"),
    (Key::KeyNameDel, "Del"),
    (Key::KeyNameDelete, "Delete"),
    (Key::KeyNameForwardDelete, "Forward Delete"),
    (Key::KeyNameUp, "Up"),
    (Key::KeyNameDown, "Down"),
    (Key::KeyNameLeft, "Left"),
    (Key::KeyNameRight, "Right"),
    (Key::KeyNameMenu, "Menu"),
];
