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
        "Aucun dossier d’enregistrement n’a encore été lu.",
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
        "Demande avant de retirer le fichier du disque.",
    ),
    (Key::LibraryDeleteName, "Supprimer {name}"),
    (
        Key::LibraryDeleteQuestion,
        "Supprimer {name}\u{a0}? Le fichier est retiré du disque et ne peut pas être restauré.",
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
        "Écrit chaque piste audio dans un fichier WAV portant son nom, dans un dossier à côté \
         de l’enregistrement\u{a0}; l’enregistrement reste.",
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
    (Key::LibraryDeleted, "{name} supprimé."),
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
];
