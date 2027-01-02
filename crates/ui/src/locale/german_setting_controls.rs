//! The German texts of `english_setting_controls.rs`.

use super::Key;

/// The keys of the settings with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SettingValueOf, "Wert von {label}"),
    (Key::SettingPartOf, "{label}: {part}"),
    (Key::SettingColorSliders, "Farbregler"),
    (Key::SettingHue, "Farbton"),
    (Key::SettingFileNone, "Keine Datei gewählt"),
    (Key::SettingFileChoose, "Auswählen…"),
    (Key::SettingFileClear, "Entfernen"),
    (Key::SettingFilePrompt, "Datei wählen: {label}"),
    (Key::SettingSoundMix, "Der ganze Mix"),
    (
        Key::SettingSoundGone,
        "Ein Ton, der nicht mehr im Audiomixer ist",
    ),
    (Key::InspectPluginSettings, "Einstellungen von {name}"),
    (Key::PluginSettingsOpen, "Plugin-Einstellungen…"),
    (
        Key::PluginFileNotThatKind,
        "Dieses Plugin nimmt diese Art von Datei nicht.",
    ),
];
