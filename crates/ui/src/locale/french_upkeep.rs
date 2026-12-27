//! The French table of the folder of repaired copies and the emergency
//! reserve on Settings > Recovery, and of the crash logs and how long
//! files are kept on Settings > Privacy (ADR-0344).

use super::Key;

/// The keys of these sections with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::CopiesSection, "Dossier des copies réparées"),
    (
        Key::CopiesHelp,
        "La prochaine réparation y écrit sa copie. Une copie ne remplace jamais un \
         fichier, et l’original reste à sa place jusqu’à ce que vous le \
         supprimiez. Si le dossier est alors absent ou plein, la copie va à côté \
         de son enregistrement et le rapport le dit.",
    ),
    (Key::CopiesReading, "Lecture du dossier."),
    (
        Key::CopiesBeside,
        "Aucun dossier n’est choisi\u{a0}: une copie va à côté de son \
         enregistrement.",
    ),
    (
        Key::CopiesGone,
        "Ce dossier est inaccessible pour l’instant\u{a0}: les copies vont à côté \
         de leur enregistrement en attendant.",
    ),
    (Key::CopiesChoose, "Choisir un dossier"),
    (Key::CopiesReset, "À côté de chaque enregistrement"),
    (
        Key::CopiesNotSaved,
        "Le choix n’a pas pu être enregistré\u{a0}: {reason}.",
    ),
    (
        Key::CopiesNotRead,
        "Le dossier n’a pas pu être lu\u{a0}: {reason}.",
    ),
    (
        Key::CopiesUnavailable,
        "Le choix d’un dossier pour les copies réparées n’est pas disponible dans \
         cette version.",
    ),
    (
        Key::CopiesPlaceChosen,
        "Une copie réparée est écrite dans le dossier que vous avez choisi, avec \
         recovered ajouté à son nom, comme dans clip.recovered.mp4.",
    ),
    (Key::ReserveSection, "Réserve de secours"),
    (Key::ReserveLabel, "Taille, en Mio"),
    (
        Key::ReserveHelp,
        "De {min} à {max}. Cet espace est retenu sur le disque pendant un \
         enregistrement, et rendu quand le disque est plein pour que le fichier \
         puisse être terminé. S’il ne tient pas au-dessus du seuil d’arrêt, \
         l’enregistrement démarre sans lui.",
    ),
    (
        Key::ReserveSaved,
        "Enregistré. Le prochain enregistrement l’utilise.",
    ),
    (
        Key::ReserveNotSaved,
        "La taille n’a pas pu être enregistrée\u{a0}: {reason}.",
    ),
    (Key::NumberWhole, "Saisissez un nombre entier."),
    (Key::NumberBounds, "Choisissez un nombre de {min} à {max}."),
    (Key::CrashSection, "Journaux de plantage"),
    (
        Key::CrashHelp,
        "Les journaux de plantage restent sur cet ordinateur. Open Record ne les \
         envoie jamais nulle part\u{a0}; vous pouvez les lire, ou les supprimer.",
    ),
    (Key::CrashNone, "Aucun journal de plantage n’est conservé."),
    (
        Key::CrashCount,
        "Journaux de plantage conservés\u{a0}: {count} ({size}).",
    ),
    (Key::CrashOpen, "Ouvrir le dossier"),
    (Key::CrashDelete, "Supprimer…"),
    (
        Key::CrashQuestion,
        "Supprimer tous les journaux de plantage\u{a0}? Ils ne pourront pas être \
         récupérés.",
    ),
    (Key::CrashConfirm, "Supprimer les journaux"),
    (
        Key::CrashDeleted,
        "Journaux de plantage supprimés\u{a0}: {count}.",
    ),
    (Key::KeepSection, "Durée de conservation des fichiers"),
    (
        Key::KeepWhat,
        "Open Record peut supprimer les vieux fichiers écrits pour son propre \
         usage\u{a0}: ses journaux de plantage et les programmes de mise à jour \
         téléchargés. Il ne supprime jamais un enregistrement, un replay, une \
         capture d’écran, une copie réparée ni un réglage.",
    ),
    (
        Key::KeepOthers,
        "Quel que soit votre choix, le fichier d’une diffusion retardée est \
         supprimé à l’arrêt du délai, ou au démarrage suivant après un plantage. \
         Les vignettes de la bibliothèque ne sont jamais écrites sur le disque.",
    ),
    (
        Key::KeepOff,
        "Désactivé\u{a0}: aucun fichier n’est supprimé à cause de son âge.",
    ),
    (
        Key::KeepOn,
        "Activé\u{a0}: ces fichiers sont supprimés à la fermeture d’Open Record, \
         passé ce nombre de jours\u{a0}: {days}.",
    ),
    (Key::KeepLabel, "Jours de conservation"),
    (Key::KeepHelp, "De {min} à {max}."),
    (Key::KeepTurnOn, "Activer…"),
    (Key::KeepChange, "Modifier…"),
    (Key::KeepTurnOff, "Désactiver"),
    (
        Key::KeepQuestion,
        "Supprimer les fichiers de plus de {days} jours, maintenant puis à chaque \
         fermeture d’Open Record\u{a0}?",
    ),
    (
        Key::KeepCrashNow,
        "Journaux de plantage supprimés maintenant\u{a0}: {count} ({size}).",
    ),
    (
        Key::KeepInstallersNow,
        "Programmes de mise à jour supprimés maintenant\u{a0}: {count} ({size}).",
    ),
    (
        Key::KeepNever,
        "Aucun enregistrement n’est jamais supprimé.",
    ),
    (Key::KeepConfirm, "Supprimer les vieux fichiers"),
    (
        Key::KeepSaved,
        "Enregistré. Fichiers supprimés\u{a0}: {count}.",
    ),
    (
        Key::KeepStopped,
        "Désactivé. Les fichiers restent jusqu’à ce que vous les supprimiez.",
    ),
    (Key::OwnFilesCancel, "Annuler"),
    (
        Key::OwnFilesNotRead,
        "Les fichiers n’ont pas pu être lus\u{a0}: {reason}.",
    ),
    (
        Key::OwnFilesNotDeleted,
        "Fichiers qui n’ont pas pu être supprimés, peut-être ouverts dans un autre \
         programme\u{a0}: {count}.",
    ),
    (
        Key::OwnFilesNotSaved,
        "Le choix n’a pas pu être enregistré\u{a0}: {reason}.",
    ),
    (
        Key::RecoveryCopyChosen,
        "Elle est dans le dossier des copies réparées.",
    ),
    (
        Key::RecoveryCopyMissing,
        "Le dossier des copies réparées est introuvable\u{a0}; elle est donc à \
         côté de l’enregistrement.",
    ),
    (
        Key::RecoveryCopyFull,
        "Le dossier des copies réparées n’a pas assez de place\u{a0}; elle est \
         donc à côté de l’enregistrement.",
    ),
    (
        Key::RecoveryCopyUnusable,
        "Impossible d’écrire dans le dossier des copies réparées\u{a0}; elle est \
         donc à côté de l’enregistrement.",
    ),
    (
        Key::SearchWordsCopies,
        "Réparation, copie, récupération, emplacement",
    ),
    (Key::SearchWordsReserve, "Disque plein, espace, sécurité"),
    (
        Key::SearchWordsCrash,
        "Rapports de plantage, fichiers journaux",
    ),
    (
        Key::SearchWordsKeep,
        "Rétention, nettoyage, vieux fichiers, jours",
    ),
];
