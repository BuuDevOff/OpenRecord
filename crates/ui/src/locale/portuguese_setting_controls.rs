//! The Portuguese texts of `english_setting_controls.rs`.

use super::Key;

/// The keys of the settings with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SettingValueOf, "Valor de {label}"),
    (Key::SettingPartOf, "{label}: {part}"),
    (Key::SettingColorSliders, "Controles deslizantes de cor"),
    (Key::SettingHue, "Matiz"),
    (Key::SettingFileNone, "Nenhum arquivo escolhido"),
    (Key::SettingFileChoose, "Escolher…"),
    (Key::SettingFileClear, "Remover"),
    (Key::SettingFilePrompt, "Escolha um arquivo: {label}"),
    (Key::SettingSoundMix, "A mixagem inteira"),
    (Key::SettingSoundGone, "Um som que não está mais no mixer"),
    (Key::InspectPluginSettings, "Configurações de {name}"),
    (Key::PluginSettingsOpen, "Configurações do plugin…"),
    (
        Key::PluginFileNotThatKind,
        "Este plugin não aceita este tipo de arquivo.",
    ),
];
