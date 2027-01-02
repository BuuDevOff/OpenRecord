//! The French table of system notifications (ADR-0247).

use super::Key;

/// The keys of system notifications with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // The notification centre (ADR-0206).
    (Key::NoticeCentre, "Notifications"),
    (Key::NoticeCentreOneNew, "Notifications, 1 nouvelle"),
    (Key::NoticeCentreManyNew, "Notifications, {count} nouvelles"),
    (Key::NoticeCentreOpens, "Ouvre les notifications des événements en arrière-plan. {keys}."),
    (Key::NoticeHide, "Masquer"),
    (Key::NoticeDismiss, "Retirer"),
    (Key::NoticeCopyDetails, "Copier les détails"),
    (Key::NoticeCopied, "Copié"),
    (Key::NoticeClearAll, "Tout retirer"),
    (Key::NoticeCentreClose, "Fermer les notifications"),
    (Key::NoticeCentreEmpty, "Rien de nouveau. Ce qui se passe en arrière-plan s’affiche ici."),
    (Key::SystemNoticeReplaySaved, "Replay enregistré"),
    (
        Key::SystemNoticeReplaySavedBody,
        "Il est dans le dossier des enregistrements.",
    ),
    (Key::SystemNoticeReplayFailed, "Replay non enregistré"),
    (
        Key::SystemNoticeReplayFailedBody,
        "Open Record dit pourquoi dans sa fenêtre.",
    ),
    (Key::SystemNoticeRemuxDone, "Enregistrement converti"),
    (
        Key::SystemNoticeRemuxDoneBody,
        "La copie convertie est dans la bibliothèque des enregistrements.",
    ),
    (Key::SystemNoticeRemuxFailed, "Enregistrement non converti"),
    (
        Key::SystemNoticeRemuxFailedBody,
        "L’enregistrement est gardé tel quel. Convertissez-le dans la Bibliothèque pour savoir pourquoi.",
    ),
    (Key::SystemNoticeTitleNotSet, "Titre du direct non défini"),
    (
        Key::SystemNoticeTitleNotSetBody,
        "Le direct continue. Reconnectez le compte dans Paramètres > Comptes, ou \
         définissez le titre sur la plateforme.",
    ),
    (
        Key::SystemNoticeTitleNoBroadcastBody,
        "Le direct continue. Le compte n’a pas une seule diffusion ouverte\u{a0}: \
         titre à définir sur la plateforme.",
    ),
    (
        Key::NotifyBroadcastNotOpened,
        "Aucune diffusion ouverte\u{a0}: {channel} ({platform})",
    ),
    (
        Key::NotifyBroadcastNotOpenedOn,
        "Aucune diffusion ouverte sur {platform}",
    ),
    (
        Key::SystemNoticeBroadcastNotOpened,
        "Aucune diffusion ouverte",
    ),
    (
        Key::SystemNoticeBroadcastNotOpenedBody,
        "Le direct est envoyé, mais peut-être pas visible\u{a0}: ouvrez une diffusion sur la \
         plateforme.",
    ),
    (
        Key::SystemNoticeTitleRefusedBody,
        "Le direct continue. La plateforme refuse le titre ou la catégorie\u{a0}: \
         vérifiez-les dans Paramètres.",
    ),
    (
        Key::SystemNoticeTitleUnreachableBody,
        "Le direct continue. La plateforme n’a pas répondu\u{a0}: définissez-y le titre.",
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
        Key::SystemNoticeRecordingEnded,
        "L’enregistrement s’est arrêté tout seul",
    ),
    (
        Key::SystemNoticeRecordingWriteBody,
        "Impossible d’écrire son fichier. Vérifiez le dossier et le disque, puis relancez-le.",
    ),
    (
        Key::SystemNoticeRecordingStalledBody,
        "Son disque ne suivait plus. Le direct continue. Enregistrez sur un disque plus rapide.",
    ),
    (
        Key::SystemNoticeRecordingPipelineBody,
        "La capture ou l’encodeur s’est arrêté. Ce qui était enregistré est gardé. Relancez-le.",
    ),
    (Key::SystemNoticeSettingsAside, "Impossible de lire vos paramètres"),
    (
        Key::SystemNoticeSettingsAsideBody,
        "Ceux par défaut s’appliquent. Rechoisissez le dossier des enregistrements. L’ancien fichier est gardé.",
    ),
    (Key::SystemNoticeChannelsAside, "Impossible de lire vos chaînes"),
    (
        Key::SystemNoticeChannelsAsideBody,
        "La liste est vide. Ajoutez-les dans Paramètres, Destinations. L’ancien fichier est gardé.",
    ),
    (Key::SystemNoticeInputMissing, "Un périphérique audio manque"),
    (
        Key::SystemNoticeInputMissingBody,
        "L’enregistrement ou le direct continue sans lui. Rebranchez-le, ou voyez Paramètres, Audio.",
    ),
    (Key::SystemNoticeInputBack, "Un périphérique audio est revenu"),
    (
        Key::SystemNoticeInputBackBody,
        "Il est de nouveau enregistré ou diffusé. Ce qui manquait reste muet.",
    ),
    (Key::SystemNoticeNoSound, "Enregistrement ou direct sans son"),
    (
        Key::SystemNoticeNoSoundBody,
        "Seule l’image continue. Arrêtez, voyez Paramètres, Audio, puis relancez.",
    ),
    (Key::SystemNoticeNothingHeard, "Aucun son pour l’instant"),
    (
        Key::SystemNoticeNothingHeardBody,
        "Rien ne s’entend jusqu’ici dans l’enregistrement ou le direct. Voyez Paramètres, Audio.",
    ),
    (Key::NotifyInputMissing, "Aucun son de l’entrée {input}"),
    (Key::NotifyInputBack, "Le son de l’entrée {input} est revenu"),
    (Key::SystemNoticeAudioAside, "Impossible de lire vos réglages audio"),
    (
        Key::SystemNoticeAudioAsideBody,
        "Ceux par défaut s’appliquent. Refaites-les dans Paramètres, Audio. L’ancien fichier est gardé.",
    ),
    // What became of the settings at a start.
    (
        Key::SettingsNewsNewer,
        "Vos paramètres viennent d’une version plus récente",
    ),
    (
        Key::SettingsNewsNewerBody,
        "Vos changements seront perdus à la fermeture. Mettez Open Record à jour pour les retrouver.",
    ),
    (
        Key::SettingsNewsNotOpened,
        "Impossible d’ouvrir vos paramètres",
    ),
    (
        Key::SettingsNewsNotOpenedBody,
        "Vos changements seront perdus à la fermeture. Quittez Open Record, puis relancez-le.",
    ),
    (
        Key::SettingsNewsScenes,
        "Impossible d’ouvrir vos scènes",
    ),
    (
        Key::SettingsNewsScenesBody,
        "Elles sont gardées. Si une version plus récente les a enregistrées, mettez Open Record à jour.",
    ),
    (
        Key::SettingsNewsImported,
        "Paramètres importés",
    ),
    (
        Key::SettingsNewsImportedBody,
        "Vérifiez les dossiers, les périphériques et les clés de stream. Les anciens fichiers sont gardés.",
    ),
    (
        Key::SettingsNewsReset,
        "Paramètres réinitialisés",
    ),
    (
        Key::SettingsNewsResetBody,
        "Ceux par défaut s’appliquent. Les anciens fichiers sont gardés.",
    ),
    (
        Key::SettingsNewsKeysLeftBody,
        "Des clés de stream n’ont pas pu être supprimées. Supprimez-les du coffre d’identifiants.",
    ),
    (
        Key::SettingsNewsUnchanged,
        "Vos paramètres n’ont pas changé",
    ),
    (
        Key::SettingsNewsUnreadableBody,
        "L’import ou la réinitialisation prévus sont endommagés. Refaites-les dans Paramètres, Avancé.",
    ),
    (
        Key::SettingsNewsPreparedNewerBody,
        "Une version plus récente a préparé ce changement. Mettez Open Record à jour pour l’appliquer.",
    ),
    (
        Key::SettingsNewsWaitsBody,
        "Le changement prévu n’a pas pu être appliqué. Open Record réessaie au prochain démarrage.",
    ),
    (
        Key::HotkeyOpensNotifications,
        "{keys} ouvre et ferme les notifications. Choisissez d’autres touches.",
    ),
    (Key::SystemNoticeDelayClip, "Contenu non vu enregistré"),
    (
        Key::SystemNoticeDelayClipBody,
        "Ce que les spectateurs n’ont pas vu du direct est dans le dossier des enregistrements.",
    ),
    (
        Key::SystemNoticeDelayClipFailed,
        "Contenu non vu non enregistré",
    ),
    (
        Key::SystemNoticeDelayClipFailedBody,
        "Il n’a pas pu être écrit. Vérifiez le dossier des enregistrements et l’espace disque.",
    ),
    (
        Key::SystemNoticeClipsNear,
        "Les clips approchent de leur limite",
    ),
    (
        Key::SystemNoticeClipsNearBody,
        "Les prochains mettront les plus anciens dans la Corbeille, sauf les favoris. La limite est dans Paramètres.",
    ),
    (
        Key::SystemNoticeClipsRemoved,
        "Anciens clips déplacés",
    ),
    (
        Key::SystemNoticeClipsRemovedBody,
        "Les clips dépassaient leur limite. Les plus anciens sont dans la Corbeille.",
    ),
    (
        Key::SystemNoticeClipsNotRemoved,
        "Les clips dépassent leur limite",
    ),
    (
        Key::SystemNoticeClipsNotRemovedBody,
        "Aucun n’a pu être mis dans la Corbeille. Supprimez-en dans la Bibliothèque, ou changez la limite.",
    ),
    (
        Key::NotifyTitleNotSet,
        "Titre non défini\u{a0}: {channel} ({platform})",
    ),
    (Key::NotifyTitleNotSetOn, "Titre non défini sur {platform}"),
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
        "Un replay enregistré, une chaîne qui décroche, un périphérique manquant ou un enregistrement arrêté, quand Open Record est en arrière-plan.",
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
    (
        Key::GeneralSystemNoticesRefused,
        "Les notifications d’Open Record sont désactivées dans les paramètres du système\u{a0}: \
         elles s’affichent dans la fenêtre seulement.",
    ),
    (
        Key::GeneralSystemNoticesOpen,
        "Ouvrir les paramètres du système",
    ),
];

/// The keys spelled as in English.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[Key::NoticeCentre, Key::GeneralNotifications];
