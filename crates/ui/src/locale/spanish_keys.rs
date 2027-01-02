//! The Spanish texts of `english_keys.rs`.

use super::Key;

/// The keys of the names of keys in a shortcut with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::KeyNameCtrl, "Ctrl"),
    (Key::KeyNameCmd, "Cmd"),
    (Key::KeyNameCommand, "Comando"),
    (Key::KeyNameShift, "Mayús"),
    (Key::KeyNameAlt, "Alt"),
    (Key::KeyNameOption, "Opción"),
    (Key::KeyNameEsc, "Esc"),
    (Key::KeyNameEnter, "Entrar"),
    (Key::KeyNameReturn, "Retorno"),
    (Key::KeyNameBackspace, "Retroceso"),
    (Key::KeyNameDel, "Supr"),
    (Key::KeyNameDelete, "Eliminar"),
    (Key::KeyNameForwardDelete, "Supr hacia delante"),
    (Key::KeyNameUp, "Arriba"),
    (Key::KeyNameDown, "Abajo"),
    (Key::KeyNameLeft, "Izquierda"),
    (Key::KeyNameRight, "Derecha"),
    (Key::KeyNameMenu, "Menú"),
];
