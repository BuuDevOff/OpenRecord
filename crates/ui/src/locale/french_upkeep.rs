//! The French table of the folder of repaired copies and the emergency
//! reserve on Settings > Recovery, and of the crash logs and how long
//! files are kept on Settings > Privacy (ADR-0344).

use super::Key;

/// The keys of these sections with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::CopiesSection, "Dossier des copies réparées"),
    (Key::CopiesHelp, "Les réparations y écrivent leur copie. L’original n’est jamais modifié."),
    (Key::CopiesReading, "Lecture du dossier."),
    (Key::CopiesBeside, "Les copies vont à côté de leur enregistrement."),
    (Key::CopiesGone, "Dossier inaccessible\u{a0}: les copies vont à côté de leur enregistrement."),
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
    (Key::ReserveSection, "Réserve de secours"),
    (Key::ReserveLabel, "Taille, en Mio"),
    (Key::ReserveHelp, "De {min} à {max}. Espace gardé libre pendant un enregistrement, pour pouvoir finir le fichier si le disque est plein."),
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
    (Key::CrashHelp, "Conservés sur cet ordinateur. Vous pouvez les lire ou les supprimer."),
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
    (Key::KeepWhat, "Supprime les anciens journaux de plantage et installateurs de mise à jour. Vos enregistrements, clips et réglages restent."),
    (Key::KeepOff, "Désactivé\u{a0}: rien n’est supprimé avec le temps."),
    (Key::KeepOn, "Activé\u{a0}: supprimés à la fermeture d’Open Record, au bout de {days} jours."),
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
