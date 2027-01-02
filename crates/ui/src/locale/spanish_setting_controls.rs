//! The Spanish texts of `english_setting_controls.rs`.

use super::Key;

/// The keys of the settings with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SettingValueOf, "Valor de {label}"),
    (Key::SettingPartOf, "{label}: {part}"),
    (Key::SettingColorSliders, "Controles deslizantes de color"),
    (Key::SettingHue, "Tono"),
    (Key::SettingFileNone, "Ningún archivo elegido"),
    (Key::SettingFileChoose, "Elegir…"),
    (Key::SettingFileClear, "Quitar"),
    (Key::SettingFilePrompt, "Elegir un archivo: {label}"),
    (Key::SettingSoundMix, "Toda la mezcla"),
    (
        Key::SettingSoundGone,
        "Un sonido que ya no está en el mezclador",
    ),
    (Key::InspectPluginSettings, "Ajustes de {name}"),
    (Key::PluginSettingsOpen, "Ajustes del plugin…"),
    (
        Key::PluginFileNotThatKind,
        "Este plugin no admite este tipo de archivo.",
    ),
];
