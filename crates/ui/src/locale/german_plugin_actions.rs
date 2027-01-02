//! The German texts of `english_plugin_actions.rs`.

use super::Key;

/// The keys with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::PluginsConsentMediaSession,
        "Sehen, was dieser Computer abspielt: Titel, Interpret, Album und Cover",
    ),
    (
        Key::PluginsConsentHotkeys,
        "Aktionen anbieten, denen Sie Hotkeys geben können",
    ),
    (Key::NoticePlayingNotTold, "{name} erfährt nicht, was läuft"),
    (
        Key::NoticePlayingNotToldBody,
        "Dieses System sagt Open Record nicht, was andere Programme abspielen. Das Plugin \
         läuft ohne diese Angabe.",
    ),
    (Key::HotkeysPlugins, "Plugin-Aktionen"),
    (
        Key::HotkeysPluginsHint,
        "Was die laufenden Plugins Ihnen anbieten. Ein Tastenkürzel wirkt in jedem \
         Programm, sobald Sie es festlegen.",
    ),
    (Key::HotkeysPluginAction, "{name}: {action}"),
    (Key::HotkeysPluginRemove, "Entfernen"),
    (
        Key::HotkeysPluginRemoveName,
        "Tastenkürzel von „{action}“ entfernen",
    ),
    (
        Key::HotkeysPluginIdle,
        "{keys} tut hier nichts: Ein anderes Tastenkürzel nutzt jetzt diese Tasten. Wählen \
         Sie andere.",
    ),
    (
        Key::HotkeysTakenByPlugin,
        "{keys} gehört zu „{action}“ des Plugins {name}. Wählen Sie andere Tasten oder \
         ändern Sie zuerst dieses Tastenkürzel.",
    ),
    (Key::RailPluginActions, "Aktionen"),
    (
        Key::RailPluginActionLost,
        "Das Plugin war nicht erreichbar. Vielleicht wurde es beendet.",
    ),
];
