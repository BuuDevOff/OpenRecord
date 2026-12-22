//! The French table of the panels in windows of their own (ADR-0315).

use super::Key;

/// The keys whose French text is the English one: a word both have, and a
/// title made of names.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[Key::PanelsChat, Key::PanelsWindowTitle];

/// The keys of the panels' windows with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::PanelsScenes, "Scènes et sources"),
    (Key::PanelsChannels, "Chaînes"),
    (Key::PanelsChat, "Chat"),
    (Key::PanelsPerformance, "Performances"),
    (Key::PanelsRecordings, "Enregistrements"),
    (Key::PanelsWindowTitle, "{panel} - Open Record"),
    (Key::PanelsDetach, "Ouvrir dans sa propre fenêtre"),
    (
        Key::PanelsDetachName,
        "{panel}\u{a0}: ouvrir dans sa propre fenêtre",
    ),
    (Key::PanelsReturn, "Ramener dans la fenêtre principale"),
    (
        Key::PanelsChannelsAway,
        "Les chaînes sont dans leur propre fenêtre. Fermez-la pour les ramener ici.",
    ),
    (
        Key::PanelsChatWaits,
        "Les chats ne sont pas encore rejoints\u{a0}: Open Record ne contacte aucun serveur à son démarrage.",
    ),
    (Key::PanelsChatJoin, "Rejoindre les chats"),
    (
        Key::PanelsNotOpened,
        "La fenêtre du panneau {panel} n’a pas pu s’ouvrir. Le panneau reste dans la fenêtre principale.",
    ),
    (
        Key::PanelsNotSaved,
        "L’emplacement des fenêtres des panneaux n’a pas pu être enregistré\u{a0}: {reason}. Le prochain changement réessaiera.",
    ),
];
