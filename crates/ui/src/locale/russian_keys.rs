//! The Russian texts of `english_keys.rs`.

use super::Key;

/// The keys of the names of keys in a shortcut with their Russian text.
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
    (Key::KeyNameUp, "Вверх"),
    (Key::KeyNameDown, "Вниз"),
    (Key::KeyNameLeft, "Влево"),
    (Key::KeyNameRight, "Вправо"),
    (Key::KeyNameMenu, "Меню"),
];
