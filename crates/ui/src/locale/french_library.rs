//! The French table of the recordings library (ADR-0207).

use super::Key;

/// The keys of the recordings library with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // Why the list or a button waits.
    (
        Key::LibraryUnavailable,
        "La bibliothèque des enregistrements n’est pas disponible dans cette version.",
    ),
    (
        Key::LibraryReading,
        "Lecture du dossier des enregistrements…",
    ),
    (
        Key::LibraryNoFolder,
        "Aucun dossier d’enregistrement n’est défini. Choisissez-en un dans Paramètres, \
         Enregistrement.",
    ),
    (
        Key::LibraryNoFolderYet,
        "Il n’y a pas encore de dossier d’enregistrement à ouvrir.",
    ),
    (
        Key::LibraryEmpty,
        "Aucun enregistrement dans ce dossier pour l’instant. Appuyez sur Enregistrer et \
         le fichier apparaît ici.",
    ),
    (
        Key::LibraryConvertUnavailable,
        "La conversion des enregistrements n’est pas disponible dans cette version.",
    ),
    (
        Key::LibraryDeleteUnavailable,
        "La suppression des enregistrements n’est pas disponible dans cette version.",
    ),
    (
        Key::LibraryDeleteRecording,
        "Ce fichier est en cours d’enregistrement.",
    ),
    (
        Key::LibraryBusy,
        "Un autre fichier est en cours de conversion, d’export ou de suppression.",
    ),
    (
        Key::LibraryStemsUnavailable,
        "L’export des pistes n’est pas disponible dans cette version.",
    ),
    // A row.
    (Key::LibraryDateUnknown, "Date inconnue"),
    (Key::LibraryJustNow, "À l’instant"),
    (Key::LibraryMinutesAgo, "Il y a {count}\u{a0}min"),
    (Key::LibraryHoursAgo, "Il y a {count}\u{a0}h"),
    (Key::LibraryYesterday, "Hier"),
    (Key::LibraryDaysAgo, "Il y a {count}\u{a0}jours"),
    (Key::LibraryFragmentedMp4, "MP4 fragmenté"),
    (
        Key::LibraryInterrupted,
        "Interrompu\u{a0}: le rapport de récupération peut le réparer",
    ),
    (Key::LibraryUnreadable, "Illisible"),
    (Key::LibraryBeingRecorded, "En cours d’enregistrement"),
    (
        Key::LibraryNewerVersion,
        "Écrit par une version plus récente",
    ),
    (Key::LibraryRepairedCopy, "Copie réparée"),
    (Key::LibraryBrought, "D’un autre logiciel"),
    // The buttons.
    (Key::LibraryRefresh, "Actualiser"),
    (Key::LibraryRefreshName, "Actualiser les enregistrements"),
    (
        Key::LibraryRefreshHint,
        "Relit le dossier des enregistrements.",
    ),
    (Key::LibraryOpenFolder, "Ouvrir le dossier"),
    (
        Key::LibraryOpenFolderName,
        "Ouvrir le dossier des enregistrements",
    ),
    (
        Key::LibraryOpenFolderHint,
        "Ouvre le dossier des enregistrements dans le gestionnaire de fichiers.",
    ),
    (Key::LibraryShowInFolder, "Afficher dans le dossier"),
    (
        Key::LibraryShowInFolderHint,
        "Ouvre le dossier du fichier, le fichier sélectionné.",
    ),
    (Key::LibraryConvert, "Convertir en MP4"),
    (
        Key::LibraryConvertHint,
        "Copie l’enregistrement dans un MP4 classique à côté de lui\u{a0}; l’enregistrement \
         reste.",
    ),
    (Key::LibraryCancel, "Annuler"),
    (Key::LibraryCancelName, "Annuler la conversion"),
    (Key::LibraryDelete, "Supprimer"),
    (
        Key::LibraryDeleteHint,
        "Demande avant de mettre le fichier dans la Corbeille.",
    ),
    (Key::LibraryDeleteName, "Supprimer {name}"),
    (
        Key::LibraryDeleteQuestion,
        "Mettre {name} dans la Corbeille\u{a0}? Vous pourrez l’en restaurer. Ses copies converties \
         et ses pistes exportées restent.",
    ),
    (Key::LibraryKeep, "Conserver"),
    (Key::LibraryRecordings, "Enregistrements"),
    (Key::LibraryStems, "Exporter les pistes"),
    (Key::LibraryCopyName, "Copier le nom"),
    (
        Key::LibraryCopyNameName,
        "Copier le nom du dossier des enregistrements",
    ),
    (
        Key::LibraryCopyNameHint,
        "Place le nom du dossier des enregistrements dans le presse-papiers.",
    ),
    (
        Key::LibraryConvertedBody,
        "La copie MP4 est à côté de l’enregistrement, qui reste tel quel.",
    ),
    (
        Key::LibraryNotConvertedBody,
        "L’enregistrement reste tel quel.",
    ),
    (
        Key::LibraryStemsHint,
        "Écrit chaque piste audio AAC ou PCM dans un fichier WAV portant son nom, dans un \
         dossier à côté de l’enregistrement\u{a0}; l’enregistrement reste. Les pistes Opus et \
         FLAC sont laissées de côté\u{a0}: Open Record ne sait pas encore les décoder.",
    ),
    (Key::LibraryStemsCancelName, "Annuler l’export des pistes"),
    (
        Key::LibraryStemsProgress,
        "Export des pistes… {percent}\u{a0}%",
    ),
    // How a step ended.
    (Key::LibraryConverted, "Converti en {name}."),
    (
        Key::LibraryCancelled,
        "La conversion a été annulée\u{a0}; rien n’a été laissé.",
    ),
    (
        Key::LibraryNotConverted,
        "Impossible de convertir {name}\u{a0}: {reason}",
    ),
    (Key::LibraryDeleted, "{name} mis dans la Corbeille."),
    (
        Key::LibraryNotDeleted,
        "Impossible de supprimer {name}\u{a0}: {reason}",
    ),
    (
        Key::LibraryStemsExportedOne,
        "{count}\u{a0}piste exportée dans {folder}.",
    ),
    (
        Key::LibraryStemsExportedMany,
        "{count}\u{a0}pistes exportées dans {folder}.",
    ),
    (Key::LibraryStemSkipped, "{track} ignorée\u{a0}: {reason}"),
    (
        Key::LibraryStemsCancelled,
        "L’export a été annulé\u{a0}; rien n’a été laissé.",
    ),
    (
        Key::LibraryStemsNotExported,
        "Impossible d’exporter les pistes de {name}\u{a0}: {reason}",
    ),
    (Key::LibraryMissing, "{name} n’est plus dans son dossier."),
    // L’ordre et le filtre de la liste.
    (
        Key::LibraryNoMatch,
        "Aucun enregistrement ici ne correspond au filtre.",
    ),
    // L’onglet Bibliothèque.
    (Key::LibraryNoRecordings, "Open Record n’a encore enregistré aucune vidéo dans ce dossier. Appuyez sur Enregistrer dans Production et elle apparaît ici."),
    (Key::LibraryNoReplays, "Aucun replay dans ce dossier pour l’instant. Enregistrez-en un avec Replay dans Production et il apparaît ici."),
    (Key::LibraryNoScreenshots, "Aucune capture d’écran dans ce dossier pour l’instant. Prenez-en une avec Capture d’écran dans Production et elle apparaît ici."),
    (Key::LibraryReplays, "Replays"),
    (Key::LibraryScreenshots, "Captures d’écran"),
    (Key::LibraryKinds, "Ce que montre la bibliothèque"),
    (Key::LibraryPlace, "{index} sur {count}"),
    (Key::LibraryPrevious, "Précédent"),
    (Key::LibraryNext, "Suivant"),
    (Key::LibraryNoResult, "Aucun fichier ne correspond à la recherche et aux filtres."),
    (Key::LibrarySearch, "Rechercher par nom"),
    (Key::LibrarySort, "Tri"),
    (Key::LibraryShow, "Afficher"),
    (Key::LibraryPeriod, "Date"),
    (Key::LibraryPeriodAny, "Toutes les dates"),
    (Key::LibraryPeriodDay, "Dernières 24 heures"),
    (Key::LibraryPeriodWeek, "7 derniers jours"),
    (Key::LibraryPeriodMonth, "30 derniers jours"),
    (
        Key::LibraryShelf,
        "Jeu",
    ),
    (
        Key::LibraryShelfEvery,
        "Tous les jeux",
    ),
    (
        Key::LibraryShelfFavourites,
        "Favoris",
    ),
    (
        Key::LibraryShelfNoGame,
        "Sans jeu",
    ),
    (
        Key::LibraryMark,
        "Mettre en favori",
    ),
    (
        Key::LibraryUnmark,
        "Retirer des favoris",
    ),
    (
        Key::LibraryMarkHint,
        "Un favori n’est jamais retiré pour faire de la place.",
    ),
    (
        Key::LibraryFavouriteName,
        "{name}, favori",
    ),
    (
        Key::LibraryNotMarked,
        "Impossible d’enregistrer les favoris pour {name}.",
    ),
    (
        Key::LibraryTrimStart,
        "Début ici",
    ),
    (
        Key::LibraryTrimEnd,
        "Fin ici",
    ),
    (
        Key::LibraryTrimPart,
        "De {start} à {end}",
    ),
    (
        Key::LibraryTrimSave,
        "Enregistrer cette partie",
    ),
    (
        Key::LibraryTrimSaveHint,
        "Écrit un nouveau fichier et garde celui-ci. Sans réencodage, il peut commencer quelques secondes plus tôt.",
    ),
    (
        Key::LibraryTrimNothing,
        "Choisissez d’abord où la partie commence ou finit.",
    ),
    (
        Key::LibraryTrimBackwards,
        "La fin n’est pas après le début.",
    ),
    (
        Key::LibraryTrimSaved,
        "Partie enregistrée dans {name}.",
    ),
    (
        Key::LibraryTrimCancelled,
        "La partie n’a pas été enregistrée\u{a0}: annulé.",
    ),
    (
        Key::LibraryTrimNotSaved,
        "Aucune partie de {name} n’a été enregistrée. {reason}",
    ),
    (
        Key::LibraryTrimExact,
        "Enregistrer la partie exacte",
    ),
    (
        Key::LibraryTrimExactHint,
        "Écrit un nouveau fichier qui commence et finit aux images exactes. Seules les quelques images nécessaires à la coupe sont réencodées.",
    ),
    (
        Key::LibraryEditsUnavailable,
        "Open Record ne peut pas encore réencoder les images d’une vidéo sur ce système.",
    ),
    (
        Key::LibraryTrimOffer,
        "La partie exacte n’a pas pu être enregistrée. Elle peut commencer un peu plus tôt, sans réencodage.",
    ),
    (
        Key::LibraryTrimOfferSave,
        "L’enregistrer d’un peu plus tôt",
    ),
    (
        Key::LibraryTall,
        "Version verticale",
    ),
    (
        Key::LibraryTallHint,
        "Crée une copie 9:16 pour les téléphones. Vous choisissez la zone de l’image qu’elle montre.",
    ),
    (
        Key::LibraryTallNoPicture,
        "La vidéo doit d’abord afficher une image.",
    ),
    (
        Key::LibraryTallAlready,
        "Cette vidéo est déjà verticale.",
    ),
    (
        Key::LibraryTallFrame,
        "Cadre vertical",
    ),
    (
        Key::LibraryTallWhere,
        "{percent}\u{a0}% de gauche à droite",
    ),
    (
        Key::LibraryTallMove,
        "Faites glisser le cadre, ou déplacez-le avec les flèches.",
    ),
    (
        Key::LibraryTallSave,
        "Enregistrer la version verticale",
    ),
    (
        Key::LibraryTallSaveHint,
        "Écrit un nouveau fichier et garde celui-ci. Chaque image est réencodée\u{a0}: une longue vidéo prend du temps.",
    ),
    (
        Key::LibraryTallCancelHint,
        "Revient en arrière sans rien enregistrer.",
    ),
    (
        Key::LibraryTallSaved,
        "Version verticale enregistrée dans {name}.",
    ),
    (
        Key::LibraryTallCancelled,
        "La version verticale n’a pas été enregistrée\u{a0}: annulé.",
    ),
    (
        Key::LibraryTallNotSaved,
        "Aucune version verticale de {name} n’a été enregistrée. {reason}",
    ),
    (
        Key::LibraryTrimSaving,
        "Enregistrement…",
    ),
    (Key::LibraryCloseFile, "Fermer"),
    (Key::LibraryPlayLater, "Ce fichier est en cours d’enregistrement. Il pourra être lu une fois l’enregistrement terminé."),
    (Key::LibraryPlayer, "Lecteur vidéo"),
    (Key::LibraryPlayerUnavailable, "Open Record ne sait pas encore lire les vidéos sur ce système. Afficher dans le dossier permet de l’ouvrir avec un autre programme."),
    (Key::LibraryOpening, "Ouverture de la vidéo…"),
    (Key::LibraryPlay, "Lire"),
    (Key::LibraryPause, "Mettre en pause"),
    (Key::LibraryPosition, "Position dans la vidéo"),
    (Key::LibraryMute, "Couper le son du lecteur"),
    (Key::LibraryUnmute, "Rétablir le son du lecteur"),
    (Key::LibraryVolume, "Volume du lecteur"),
    (Key::LibraryPhoto, "Capture d’écran"),
    (Key::LibraryPhotoUnavailable, "Les images ne peuvent pas être affichées dans cette version."),
    (Key::LibraryZoom, "Zoom"),
    (Key::LibraryZoomFit, "Entière"),
    (
        Key::LibraryTrashUnavailable,
        "La suppression met les fichiers à la corbeille, qu’Open Record n’atteint pas encore sur ce système.",
    ),
    (Key::LibraryOrderName, "Trier\u{a0}: {order}"),
    (Key::LibraryOrderHint, "Change l’ordre de la liste."),
    (Key::LibraryOrderNewest, "Plus récents d’abord"),
    (Key::LibraryOrderOldest, "Plus anciens d’abord"),
    (Key::LibraryOrderByName, "Par nom"),
    (Key::LibraryOrderLargest, "Plus lourds d’abord"),
    (Key::LibraryOrderLongest, "Plus longs d’abord"),
    (Key::LibraryFilterName, "Afficher\u{a0}: {filter}"),
    (Key::LibraryFilterHint, "Change les fichiers que la liste affiche."),
    (Key::LibraryFilterAll, "Tous les fichiers"),
    (Key::LibraryFilterFinished, "Terminés"),
    (Key::LibraryFilterRepaired, "Copies réparées"),
    (Key::LibraryFilterAttention, "À vérifier"),
    (Key::LibraryFilterInProgress, "En cours d’enregistrement"),
    // The folder and what it does not list.
    (
        Key::LibraryFolderMissing,
        "Le dossier des enregistrements n’est pas là. Le prochain enregistrement le crée\u{a0}; \
         s’il est sur un autre disque, branchez ce disque.",
    ),
    (
        Key::LibraryUnreadFolder,
        "{count} sous-dossier n’a pas pu être ouvert\u{a0}: vérifiez ses autorisations. Ses \
         enregistrements ne sont pas listés.",
    ),
    (
        Key::LibraryUnreadFolders,
        "{count} sous-dossiers n’ont pas pu être ouverts\u{a0}: vérifiez leurs autorisations. Leurs \
         enregistrements ne sont pas listés.",
    ),
    (Key::LibraryConverting, "Conversion en MP4…"),
    (
        Key::LibraryStemsExportedBody,
        "Le dossier des pistes est à côté de l’enregistrement, qui reste tel quel.",
    ),
    (
        Key::ServiceLibraryFolderMissing,
        "Le dossier des enregistrements n’est plus là\u{a0}: il a été déplacé, renommé ou supprimé. \
         Choisissez-le de nouveau dans Paramètres, Enregistrement\u{a0}; sinon, le prochain \
         enregistrement le recrée, vide.",
    ),
    (
        Key::ServiceLibraryFolderUnreachable,
        "Le dossier des enregistrements est inaccessible. Branchez son disque ou connectez-vous \
         à son réseau, puis appuyez sur Actualiser.",
    ),
    (
        Key::ServiceLibraryFolderDenied,
        "Vous n’avez pas l’autorisation de lire le dossier des enregistrements. Modifiez ses \
         autorisations, ou choisissez-en un autre dans Paramètres, Enregistrement.",
    ),
];

/// Words French spells as English does.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[Key::LibraryReplays, Key::LibraryZoom];
