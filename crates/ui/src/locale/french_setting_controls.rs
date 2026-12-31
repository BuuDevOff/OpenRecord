//! The French table of the settings of plugins (ADR-0468).

use super::Key;

/// The keys of the settings with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SettingValueOf, "Valeur de {label}"),
    (Key::SettingPartOf, "{label}\u{a0}: {part}"),
    (Key::SettingColorSliders, "Curseurs de la couleur"),
    (Key::SettingHue, "Teinte"),
    (Key::SettingFileNone, "Aucun fichier choisi"),
    (Key::SettingFileChoose, "Choisir…"),
    (Key::SettingFileClear, "Retirer"),
    (Key::SettingFilePrompt, "Choisir un fichier\u{a0}: {label}"),
    (Key::SettingSoundMix, "Tout le mixage"),
    (
        Key::SettingSoundGone,
        "Un son qui n’est plus dans le mélangeur",
    ),
    (Key::InspectPluginSettings, "Réglages de {name}"),
    (Key::PluginSettingsOpen, "Réglages du plugin…"),
    (
        Key::PluginFileNotThatKind,
        "Ce plugin ne prend pas ce type de fichier.",
    ),
];
