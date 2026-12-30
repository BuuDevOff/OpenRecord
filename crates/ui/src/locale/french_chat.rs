//! The French table of the chat panel and the chat widget (ADR-0232).

use super::Key;

/// The keys of the chat panel and the chat widget whose French text is
/// the English one.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[
    Key::ChatTimeUtc,
    Key::ChatBadgeVip,
    Key::ChatCount,
    Key::ChatEmojiSmileys,
];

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
        "Activez une destination Twitch, YouTube ou Kick dans les paramètres, puis rouvrez le \
         chat.",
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
    (
        Key::ChatFailed,
        "{channel}\u{a0}: {reason} Appuyez sur Réessayer.",
    ),
    (
        Key::ChatBadChannel,
        "{channel}\u{a0}: ce nom de chaîne ne convient pas à cette plateforme. Corrigez-le dans Paramètres > Destinations, puis appuyez sur Réessayer.",
    ),
    (
        Key::ChatSignedOut,
        "{channel}\u{a0}: la connexion de ce compte ne fonctionne plus\u{a0}: vous pouvez lire ce chat, mais pas y écrire. Reconnectez-vous dans Paramètres > Comptes, puis appuyez sur Réessayer.",
    ),
    (Key::ChatTryAgain, "Réessayer"),
    (
        Key::ChatReconnecting,
        "{channel}\u{a0}: pas connecté, Open Record continue d’essayer. {reason}",
    ),
    (
        Key::ChatSignInToUse,
        "{channel}\u{a0}: connectez-vous dans Paramètres > Comptes pour utiliser ce chat, puis appuyez sur Réessayer.",
    ),
    (
        Key::ChatNotSent,
        "{channel}\u{a0}: votre dernier message n’a pas été envoyé. {reason}",
    ),
    (
        Key::ChatWriteOnly,
        "{channel}\u{a0}: Open Record peut écrire dans ce chat, mais la plateforme ne le laisse pas le lire.",
    ),
    (
        Key::ChatNotLive,
        "{channel}\u{a0}: ce chat s’ouvre avec le direct.",
    ),
    (Key::ChatNewMessages, "Nouveaux messages\u{a0}: {count}"),
    // An author's badges.
    (Key::ChatBadgeBroadcaster, "Streamer"),
    (Key::ChatBadgeModerator, "Modérateur"),
    (Key::ChatBadgeVip, "VIP"),
    (Key::ChatBadgeSubscriber, "Abonné"),
    (Key::ChatBadgeVerified, "Vérifié"),
    // The filters.
    (Key::ChatAllPlatforms, "Toutes les plateformes"),
    (Key::ChatSearch, "Rechercher dans les messages"),
    (Key::ChatUser, "Filtrer par utilisateur"),
    (Key::ChatLinksAny, "Tous les messages"),
    (Key::ChatLinksOnly, "Avec liens"),
    (Key::ChatLinksNone, "Sans liens"),
    // The pictures' switches (ADR-0280).
    (Key::ChatEmotePictures, "Images des emotes"),
    (Key::ChatAvatars, "Photos de profil"),
    (
        Key::ChatPicturesNote,
        "Une fois activées, les images sont chargées depuis les serveurs de la plateforme.",
    ),
    // Writing.
    // Search, options and the emoji picker (ADR-0444).
    (Key::ChatAll, "Tout"),
    (Key::ChatSearchOpen, "Rechercher et filtrer"),
    (Key::ChatSearchActive, "Rechercher et filtrer\u{a0}: un filtre est actif"),
    (Key::ChatOptions, "Images"),
    (Key::ChatLinks, "Liens"),
    (Key::ChatClearFilters, "Effacer les filtres"),
    (Key::ChatOpenDestinations, "Ouvrir les destinations"),
    (Key::ChatCount, "{count} / {max}"),
    (Key::ChatEmoji, "Emojis"),
    (Key::ChatEmojiSearch, "Rechercher un emoji"),
    (Key::ChatEmojiNone, "Aucun emoji trouvé."),
    (Key::ChatEmojiFound, "Résultats"),
    (Key::ChatEmojiRecent, "Récents"),
    (Key::ChatEmojiEmotes, "Emotes vues dans ce chat"),
    (Key::ChatEmojiSmileys, "Smileys"),
    (Key::ChatEmojiGestures, "Gestes et cœurs"),
    (Key::ChatEmojiGaming, "Jeux et fêtes"),
    (Key::ChatEmojiNature, "Animaux et nature"),
    (Key::ChatEmojiFood, "Nourriture et boissons"),
    (Key::ChatEmojiObjects, "Objets et voyages"),
    (Key::ChatEmojiSymbols, "Symboles"),
    (Key::ChatSendTo, "Envoyer à\u{a0}:"),
    (
        Key::ChatNoTargets,
        "Ajoutez une destination dans les paramètres pour écrire dans son chat.",
    ),
    (Key::ChatReadOnly, "Lecture seule"),
    (Key::ChatMessage, "Écrire un message"),
    (Key::ChatSend, "Envoyer"),
    (Key::ChatSent, "Envoyé à toutes les chaînes choisies."),
    (
        Key::ChatSentToOthers,
        "Envoyé aux autres chaînes choisies.",
    ),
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
    (
        Key::ChatReasonQuotaUsed,
        "La limite quotidienne de la plateforme pour ce chat est atteinte.",
    ),
    (Key::ChatReasonMessageRefused, "La plateforme l’a refusé."),
    // A message's time and what a screen reader says of it.
    (Key::ChatTimeUtc, "{time} UTC"),
    (
        Key::ChatMessageLabel,
        "{author} sur {platform} à {time}\u{a0}: {text}",
    ),
    // The chat widget source.
    (Key::SourceKindChatWidget, "Widget de chat"),
];
