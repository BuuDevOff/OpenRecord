//! The French table of the names of keys in a shortcut (ADR-0294).

use super::Key;

/// The keys whose French text is the English one.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[
    Key::KeyNameCtrl,
    Key::KeyNameCmd,
    Key::KeyNameAlt,
    Key::KeyNameOption,
    Key::KeyNameMenu,
];

/// The keys of the names of keys in a shortcut with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::KeyNameCtrl, "Ctrl"),
    (Key::KeyNameCmd, "Cmd"),
    (Key::KeyNameCommand, "Commande"),
    (Key::KeyNameShift, "Maj"),
    (Key::KeyNameAlt, "Alt"),
    (Key::KeyNameOption, "Option"),
    (Key::KeyNameEsc, "Échap"),
    (Key::KeyNameEnter, "Entrée"),
    (Key::KeyNameReturn, "Retour"),
    (Key::KeyNameBackspace, "Retour arrière"),
    (Key::KeyNameDel, "Suppr"),
    (Key::KeyNameDelete, "Supprimer"),
    (Key::KeyNameForwardDelete, "Suppression avant"),
    (Key::KeyNameUp, "Haut"),
    (Key::KeyNameDown, "Bas"),
    (Key::KeyNameLeft, "Gauche"),
    (Key::KeyNameRight, "Droite"),
    (Key::KeyNameMenu, "Menu"),
];
