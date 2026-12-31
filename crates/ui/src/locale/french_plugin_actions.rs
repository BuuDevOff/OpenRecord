//! The French table of what the user asks of the plugins, and of the
//! permissions of host API 0.1.4 (ADR-0460, ADR-0462).

use super::Key;

/// The keys whose French text is the English one.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[Key::RailPluginActions];

/// The keys with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::PluginsConsentMediaSession,
        "Voir ce que joue cet ordinateur\u{a0}: le titre, l’artiste, l’album et son image",
    ),
    (
        Key::PluginsConsentHotkeys,
        "Proposer des actions auxquelles vous pouvez donner un raccourci",
    ),
    (
        Key::NoticePlayingNotTold,
        "{name} ne sait pas ce qui est joué",
    ),
    (
        Key::NoticePlayingNotToldBody,
        "Ce système ne dit pas à Open Record ce que jouent les autres programmes. L’extension fonctionne sans.",
    ),
    (Key::HotkeysPlugins, "Actions des extensions"),
    (
        Key::HotkeysPluginsHint,
        "Ce que les extensions en marche vous permettent de faire. Un raccourci agit dans tous les programmes, dès que vous le choisissez.",
    ),
    (Key::HotkeysPluginAction, "{name}\u{a0}: {action}"),
    (Key::HotkeysPluginRemove, "Retirer"),
    (
        Key::HotkeysPluginRemoveName,
        "Retirer le raccourci de «\u{a0}{action}\u{a0}»",
    ),
    (
        Key::HotkeysPluginIdle,
        "{keys} ne fait rien ici\u{a0}: un autre raccourci a maintenant ces touches. Choisissez d’autres touches.",
    ),
    (
        Key::HotkeysTakenByPlugin,
        "{keys} est pris par «\u{a0}{action}\u{a0}» de l’extension {name}. Choisissez d’autres touches, ou changez d’abord ce raccourci.",
    ),
    (Key::RailPluginActions, "Actions"),
    (
        Key::RailPluginActionLost,
        "La demande n’est pas arrivée à l’extension. Elle s’est peut-être arrêtée.",
    ),
];
