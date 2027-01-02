//! The German texts of `english_keys.rs`.

use super::Key;

/// The keys of the names of keys in a shortcut with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::KeyNameCtrl,
        if cfg!(target_os = "macos") {
            "Ctrl"
        } else {
            "Strg"
        },
    ),
    (Key::KeyNameCmd, "Cmd"),
    (Key::KeyNameCommand, "Befehl"),
    (Key::KeyNameShift, "Umschalt"),
    (Key::KeyNameAlt, "Alt"),
    (Key::KeyNameOption, "Wahl"),
    (Key::KeyNameEsc, "Esc"),
    (Key::KeyNameEnter, "Eingabe"),
    (Key::KeyNameReturn, "Return"),
    (Key::KeyNameBackspace, "Rücktaste"),
    (Key::KeyNameDel, "Entf"),
    (Key::KeyNameDelete, "Löschen"),
    (Key::KeyNameForwardDelete, "Vorwärts löschen"),
    (Key::KeyNameUp, "Auf"),
    (Key::KeyNameDown, "Ab"),
    (Key::KeyNameLeft, "Links"),
    (Key::KeyNameRight, "Rechts"),
    (Key::KeyNameMenu, "Menü"),
];
