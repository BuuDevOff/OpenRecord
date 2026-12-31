//! The English table of the settings of plugins (ADR-0468).

use super::Key;

/// The keys of the settings with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SettingValueOf, "Value of {label}"),
    (Key::SettingPartOf, "{label}: {part}"),
    (Key::SettingColorSliders, "Color sliders"),
    (Key::SettingHue, "Hue"),
    (Key::SettingFileNone, "No file chosen"),
    (Key::SettingFileChoose, "Choose…"),
    (Key::SettingFileClear, "Remove"),
    (Key::SettingFilePrompt, "Choose a file: {label}"),
    (Key::SettingSoundMix, "The whole mix"),
    (
        Key::SettingSoundGone,
        "A sound that is no longer in the mixer",
    ),
    (Key::InspectPluginSettings, "Settings of {name}"),
    (Key::PluginSettingsOpen, "Plugin settings…"),
    (
        Key::PluginFileNotThatKind,
        "This plugin does not take this kind of file.",
    ),
];
