//! The English table of what the user asks of the plugins, and of the
//! permissions of host API 0.1.4 (ADR-0460, ADR-0462).

use super::Key;

/// The keys with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::PluginsConsentMediaSession,
        "See what this computer plays: the title, the artist, the album and its picture",
    ),
    (
        Key::PluginsConsentHotkeys,
        "Offer actions you can give shortcuts to",
    ),
    (
        Key::NoticePlayingNotTold,
        "{name} is not told what plays",
    ),
    (
        Key::NoticePlayingNotToldBody,
        "This system does not tell Open Record what other programs play. The plugin runs without it.",
    ),
    (Key::HotkeysPlugins, "Plugin actions"),
    (
        Key::HotkeysPluginsHint,
        "What the plugins that run let you do. A shortcut works in every program, as soon as you choose it.",
    ),
    (Key::HotkeysPluginAction, "{name}: {action}"),
    (Key::HotkeysPluginRemove, "Remove"),
    (
        Key::HotkeysPluginRemoveName,
        "Remove the shortcut of {action}",
    ),
    (
        Key::HotkeysPluginIdle,
        "{keys} does nothing here: another shortcut has these keys now. Choose other keys.",
    ),
    (
        Key::HotkeysTakenByPlugin,
        "{keys} is taken by \"{action}\" of the plugin {name}. Choose other keys, or change that shortcut first.",
    ),
    (Key::RailPluginActions, "Actions"),
    (
        Key::RailPluginActionLost,
        "The plugin could not be asked. It may have stopped.",
    ),
];
