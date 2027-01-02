//! The Russian texts of `english_setting_controls.rs`.

use super::Key;

/// The keys of the settings with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SettingValueOf, "Значение: {label}"),
    (Key::SettingPartOf, "{label}: {part}"),
    (Key::SettingColorSliders, "Ползунки цвета"),
    (Key::SettingHue, "Оттенок"),
    (Key::SettingFileNone, "Файл не выбран"),
    (Key::SettingFileChoose, "Выбрать…"),
    (Key::SettingFileClear, "Убрать"),
    (Key::SettingFilePrompt, "Выбрать файл: {label}"),
    (Key::SettingSoundMix, "Весь микс"),
    (Key::SettingSoundGone, "Звук, которого больше нет в микшере"),
    (Key::InspectPluginSettings, "Настройки: {name}"),
    (Key::PluginSettingsOpen, "Настройки плагина…"),
    (
        Key::PluginFileNotThatKind,
        "Этот плагин не принимает файлы такого типа.",
    ),
];
