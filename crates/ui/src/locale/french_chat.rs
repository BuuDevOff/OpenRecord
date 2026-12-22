//! The French table of the chat panel and the chat widget (ADR-0232).

use super::Key;

/// The keys of the chat panel and the chat widget whose French text is
/// the English one.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[Key::ChatTimeUtc];

/// The keys of the chat panel and the chat widget with their French
/// text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // The panel's title: every provider, or exactly one.
    (Key::ChatTitleGlobal, "Chat global"),
    (Key::ChatTitleProvider, "Chat {provider}"),
    // The header's buttons.
    (Key::ChatHide, "Masquer le chat"),
    (Key::ChatPin, "Épingler le chat"),
    (Key::ChatUnpin, "Désépingler le chat"),
    (
        Key::ChatPinned,
        "Épinglé\u{a0}: le chat reste ouvert quand un autre panneau s’ouvre.",
    ),
    // What the list says when it has nothing to show.
    (Key::ChatNotConnected, "Aucun chat n’est connecté"),
    (
        Key::ChatNotConnectedBody,
        "Les messages des chats de vos chaînes apparaissent ici dès qu’Open Record les \
         rejoint.",
    ),
    (Key::ChatNoMessages, "Aucun message pour l’instant"),
    (
        Key::ChatNoMessagesBody,
        "Les nouveaux messages apparaissent en bas.",
    ),
    (Key::ChatNoMatch, "Aucun message ne correspond aux filtres."),
    (Key::ChatRemoved, "Message supprimé."),
    (
        Key::ChatShowingLast,
        "Affichage des {count} derniers messages.",
    ),
    (
        Key::ChatChannelsJoined,
        "{joined} chats connectés sur {total}.",
    ),
    // The filters.
    (Key::ChatAllPlatforms, "Toutes les plateformes"),
    (Key::ChatSearch, "Rechercher dans les messages"),
    (Key::ChatUser, "Filtrer par utilisateur"),
    (Key::ChatLinksAny, "Tous les messages"),
    (Key::ChatLinksOnly, "Avec liens"),
    (Key::ChatLinksNone, "Sans liens"),
    // Writing.
    (Key::ChatSendTo, "Envoyer à\u{a0}:"),
    (
        Key::ChatNoTargets,
        "Ajoutez une destination dans les paramètres pour écrire dans son chat.",
    ),
    (Key::ChatReadOnly, "Lecture seule"),
    (Key::ChatMessage, "Écrire un message"),
    (Key::ChatSend, "Envoyer"),
    (Key::ChatSent, "Envoyé à toutes les chaînes choisies."),
    (Key::ChatWriteFirst, "Écrivez d’abord un message."),
    (Key::ChatTooLong, "Le message dépasse {max} caractères."),
    (
        Key::ChatChooseTarget,
        "Choisissez une chaîne où envoyer le message.",
    ),
    (Key::ChatOutcome, "{channel}\u{a0}: {reason}"),
    // Why one channel did not take a message.
    (Key::ChatReasonNotJoined, "Ce chat n’est pas connecté."),
    (
        Key::ChatReasonReadOnly,
        "On peut lire ce chat mais pas y écrire.",
    ),
    (
        Key::ChatReasonNotSignedIn,
        "Connectez-vous à cette plateforme pour écrire dans son chat.",
    ),
    (
        Key::ChatReasonTooLong,
        "Cette plateforme accepte au plus {max} caractères.",
    ),
    (
        Key::ChatReasonRateLimited,
        "Trop de messages\u{a0}: attendez {seconds}\u{a0}s.",
    ),
    (
        Key::ChatReasonNetwork,
        "Le serveur du chat est injoignable.",
    ),
    (
        Key::ChatReasonTls,
        "La connexion sécurisée au serveur du chat n’a pas pu s’établir.",
    ),
    (
        Key::ChatReasonCertificate,
        "Le certificat du serveur du chat n’est pas reconnu.",
    ),
    (
        Key::ChatReasonRefused,
        "Le serveur du chat a refusé la connexion.",
    ),
    (
        Key::ChatReasonProtocol,
        "Le serveur du chat a répondu de façon inattendue.",
    ),
    (Key::ChatReasonClosed, "La connexion au chat est fermée."),
    (
        Key::ChatReasonInvalidChannel,
        "Ce nom de chaîne ne convient pas à cette plateforme.",
    ),
    // A message's time and what a screen reader says of it.
    (Key::ChatTimeUtc, "{time} UTC"),
    (
        Key::ChatMessageLabel,
        "{author} sur {platform} à {time}\u{a0}: {text}",
    ),
    // The chat widget source.
    (Key::SourceKindChatWidget, "Widget de chat"),
    (
        Key::ChatWidgetSettingsSaved,
        "Sa police, ses couleurs, son opacité, ses espacements, ses badges, la durée des \
         messages et ses filtres sont enregistrés avec la scène. Leur modification arrive \
         dans une prochaine version.",
    ),
];
