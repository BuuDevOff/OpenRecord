//! The French table of the panels in windows of their own (ADR-0315).

use super::Key;

/// The keys whose French text is the English one: a title made of names.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[Key::PanelWindowTitle];

/// The keys of the panels' windows with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::PanelWindowScenes, "Scènes et sources"),
    (Key::PanelWindowTitle, "{panel} - Open Record"),
    (Key::PanelWindowOpen, "Ouvrir dans sa propre fenêtre"),
    (
        Key::PanelWindowOpenName,
        "{panel}\u{a0}: ouvrir dans sa propre fenêtre",
    ),
    (Key::PanelWindowReturn, "Ramener dans la fenêtre principale"),
    (
        Key::PanelWindowChannelsAway,
        "Les chaînes sont dans leur propre fenêtre. Fermez-la pour les ramener ici.",
    ),
    (
        Key::PanelWindowChatWaits,
        "Les chats ne sont pas encore rejoints\u{a0}: Open Record ne contacte aucun serveur à son démarrage.",
    ),
    (Key::PanelWindowChatJoin, "Rejoindre les chats"),
    (
        Key::PanelWindowNotOpened,
        "La fenêtre du panneau {panel} n’a pas pu s’ouvrir. Le panneau reste dans la fenêtre principale.",
    ),
    (
        Key::PanelWindowNotSaved,
        "L’emplacement des fenêtres des panneaux n’a pas pu être enregistré\u{a0}: {reason}. Le prochain changement réessaiera.",
    ),
];
