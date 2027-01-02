//! The Portuguese texts of `english_keys.rs`.

use super::Key;

/// The keys of the names of keys in a shortcut with their Portuguese text.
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
    (Key::KeyNameUp, "Seta para cima"),
    (Key::KeyNameDown, "Seta para baixo"),
    (Key::KeyNameLeft, "Seta para a esquerda"),
    (Key::KeyNameRight, "Seta para a direita"),
    (Key::KeyNameMenu, "Menu"),
];
