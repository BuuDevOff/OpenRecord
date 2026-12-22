//! The French table of system notifications (ADR-0247).

use super::Key;

/// The keys of system notifications with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SystemNoticeReplaySaved, "Replay enregistré"),
    (
        Key::SystemNoticeReplaySavedBody,
        "Il est dans le dossier des enregistrements.",
    ),
    (Key::SystemNoticeRemuxDone, "Enregistrement converti"),
    (
        Key::SystemNoticeRemuxDoneBody,
        "La copie convertie est dans la bibliothèque des enregistrements.",
    ),
    (Key::SystemNoticeRemuxFailed, "Enregistrement non converti"),
    (
        Key::SystemNoticeRemuxFailedBody,
        "L’enregistrement est gardé tel quel. Convertissez-le dans la bibliothèque pour savoir pourquoi.",
    ),
    (
        Key::SystemNoticeChannelDropped,
        "Une chaîne en direct a décroché",
    ),
    (
        Key::SystemNoticeChannelDroppedBody,
        "Open Record la reconnecte ou l’a arrêtée. Sa notification dit pourquoi.",
    ),
    (
        Key::SystemNoticeLowSpace,
        "Enregistrement arrêté\u{a0}: le disque est presque plein",
    ),
    (
        Key::SystemNoticeLowSpaceBody,
        "Libérez de l’espace disque avant d’enregistrer à nouveau.",
    ),
    (
        Key::HotkeyOpensNotifications,
        "{keys} ouvre et ferme les notifications. Choisissez d’autres touches.",
    ),
    (Key::GeneralNotifications, "Notifications"),
    (
        Key::GeneralSystemNotices,
        "Afficher les notifications du système",
    ),
    (
        Key::GeneralSystemNoticesName,
        "Afficher les notifications du système quand Open Record n’est pas au premier plan",
    ),
    (
        Key::GeneralSystemNoticesHelp,
        "Quand Open Record n’est pas au premier plan, le système vous dit qu’un replay a été \
         enregistré, qu’un enregistrement a été converti, qu’une chaîne en direct a décroché ou \
         qu’un enregistrement s’est arrêté faute d’espace disque.",
    ),
    (
        Key::GeneralSystemNoticesUnavailable,
        "Cette copie ne peut pas afficher les notifications du système\u{a0}: elle n’a pas été \
         installée avec l’installateur d’Open Record, ou les notifications sont désactivées dans \
         les paramètres du système. Elles s’affichent dans la fenêtre seulement.",
    ),
    (
        Key::GeneralSystemNoticesNotSaved,
        "Impossible d’enregistrer le réglage des notifications\u{a0}: {reason}",
    ),
];

/// The keys spelled as in English.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[Key::GeneralNotifications];
