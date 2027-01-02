//! The German texts of `english_library.rs`.

use super::Key;

/// The keys of the recordings library with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::LibraryUnavailable,
        "In dieser Version gibt es keine Mediathek für Aufnahmen.",
    ),
    (Key::LibraryReading, "Aufnahmeordner wird gelesen…"),
    (
        Key::LibraryNoFolder,
        "Kein Aufnahmeordner festgelegt. Wählen Sie einen unter Einstellungen, „Aufnahme“.",
    ),
    (
        Key::LibraryNoFolderYet,
        "Es gibt noch keinen Aufnahmeordner zum Öffnen.",
    ),
    (
        Key::LibraryEmpty,
        "In diesem Ordner sind noch keine Aufnahmen. Klicken Sie auf „Aufnehmen“, und die \
         Datei erscheint hier.",
    ),
    (
        Key::LibraryConvertUnavailable,
        "In dieser Version lassen sich Aufnahmen nicht umwandeln.",
    ),
    (
        Key::LibraryDeleteUnavailable,
        "In dieser Version lassen sich Aufnahmen nicht löschen.",
    ),
    (
        Key::LibraryDeleteRecording,
        "Diese Datei wird gerade aufgenommen.",
    ),
    (
        Key::LibraryBusy,
        "Eine andere Datei wird gerade umgewandelt, exportiert oder gelöscht.",
    ),
    (
        Key::LibraryStemsUnavailable,
        "In dieser Version lassen sich keine Einzelspuren exportieren.",
    ),
    (Key::LibraryDateUnknown, "Datum unbekannt"),
    (Key::LibraryJustNow, "Gerade eben"),
    (Key::LibraryMinutesAgo, "Vor {count}\u{a0}min"),
    (Key::LibraryHoursAgo, "Vor {count}\u{a0}h"),
    (Key::LibraryYesterday, "Gestern"),
    (Key::LibraryDaysAgo, "Vor {count}\u{a0}{count:Tag|Tagen}"),
    (Key::LibraryFragmentedMp4, "Fragmentiertes MP4"),
    (
        Key::LibraryInterrupted,
        "Unterbrochen: Der Rettungsbericht kann die Aufnahme reparieren",
    ),
    (Key::LibraryUnreadable, "Nicht lesbar"),
    (Key::LibraryBeingRecorded, "Wird aufgenommen"),
    (
        Key::LibraryNewerVersion,
        "Von einer neueren Version geschrieben",
    ),
    (Key::LibraryRepairedCopy, "Reparierte Kopie"),
    (Key::LibraryBrought, "Aus anderem Programm"),
    (Key::LibraryRefresh, "Aktualisieren"),
    (Key::LibraryRefreshName, "Aufnahmen aktualisieren"),
    (Key::LibraryRefreshHint, "Liest den Aufnahmeordner neu ein."),
    (Key::LibraryOpenFolder, "Ordner öffnen"),
    (Key::LibraryOpenFolderName, "Aufnahmeordner öffnen"),
    (
        Key::LibraryOpenFolderHint,
        "Öffnet den Aufnahmeordner im Dateimanager.",
    ),
    (Key::LibraryShowInFolder, "Im Ordner anzeigen"),
    (
        Key::LibraryShowInFolderHint,
        "Öffnet den Ordner und markiert die Datei.",
    ),
    (Key::LibraryConvert, "In MP4 umwandeln"),
    (
        Key::LibraryConvertHint,
        "Kopiert die Aufnahme in ein klassisches MP4 daneben; die Aufnahme bleibt.",
    ),
    (Key::LibraryCancel, "Abbrechen"),
    (Key::LibraryCancelName, "Umwandlung abbrechen"),
    (Key::LibraryDelete, "Löschen"),
    (
        Key::LibraryDeleteHint,
        "Fragt nach, bevor die Datei in den Papierkorb kommt.",
    ),
    (Key::LibraryDeleteName, "{name} löschen"),
    (
        Key::LibraryDeleteQuestion,
        "{name} in den Papierkorb verschieben? Sie können die Datei von dort \
         wiederherstellen. Umgewandelte Kopien und exportierte Einzelspuren bleiben.",
    ),
    (Key::LibraryKeep, "Behalten"),
    (Key::LibraryRecordings, "Aufnahmen"),
    (Key::LibraryStems, "Spuren exportieren"),
    (Key::LibraryCopyName, "Namen kopieren"),
    (
        Key::LibraryCopyNameName,
        "Namen des Aufnahmeordners kopieren",
    ),
    (
        Key::LibraryCopyNameHint,
        "Kopiert den Namen des Aufnahmeordners in die Zwischenablage.",
    ),
    (
        Key::LibraryConvertedBody,
        "Die MP4-Kopie liegt neben der Aufnahme, die unverändert bleibt.",
    ),
    (
        Key::LibraryNotConvertedBody,
        "Die Aufnahme bleibt unverändert.",
    ),
    (
        Key::LibraryStemsHint,
        "Schreibt jede Audiospur in AAC oder PCM in eine nach ihr benannte WAV-Datei, in \
         einen Ordner neben der Aufnahme; die Aufnahme bleibt. Spuren in Opus und FLAC \
         werden ausgelassen: Open Record kann sie noch nicht decodieren.",
    ),
    (
        Key::LibraryStemsCancelName,
        "Export der Einzelspuren abbrechen",
    ),
    (
        Key::LibraryStemsProgress,
        "Spuren werden exportiert… {percent}\u{a0}%",
    ),
    (Key::LibraryConverted, "In {name} umgewandelt."),
    (
        Key::LibraryCancelled,
        "Die Umwandlung wurde abgebrochen; es ist nichts zurückgeblieben.",
    ),
    (
        Key::LibraryNotConverted,
        "{name} konnte nicht umgewandelt werden: {reason}",
    ),
    (Key::LibraryDeleted, "{name} in den Papierkorb verschoben."),
    (
        Key::LibraryNotDeleted,
        "{name} konnte nicht gelöscht werden: {reason}",
    ),
    (
        Key::LibraryStemsExportedOne,
        "{count}\u{a0}Einzelspur nach {folder} exportiert.",
    ),
    (
        Key::LibraryStemsExportedMany,
        "{count}\u{a0}Einzelspuren nach {folder} exportiert.",
    ),
    (Key::LibraryStemSkipped, "{track} ausgelassen: {reason}"),
    (
        Key::LibraryStemsCancelled,
        "Der Export wurde abgebrochen; es ist nichts zurückgeblieben.",
    ),
    (
        Key::LibraryStemsNotExported,
        "Die Einzelspuren von {name} konnten nicht exportiert werden: {reason}",
    ),
    (Key::LibraryMissing, "{name} ist nicht mehr im Ordner."),
    (Key::LibraryNoMatch, "Keine Aufnahme hier passt zum Filter."),
    (
        Key::LibraryNoRecordings,
        "Open Record hat noch keine Aufnahme in diesem Ordner gespeichert. Klicken Sie \
         unter „Produktion“ auf „Aufnehmen“, und sie erscheint hier.",
    ),
    (
        Key::LibraryNoReplays,
        "Noch kein Replay in diesem Ordner. Speichern Sie eines unter „Produktion“ mit \
         „Replay“, und es erscheint hier.",
    ),
    (
        Key::LibraryNoScreenshots,
        "Noch kein Screenshot in diesem Ordner. Machen Sie einen unter „Produktion“ mit \
         „Screenshot“, und er erscheint hier.",
    ),
    (Key::LibraryReplays, "Replays"),
    (Key::LibraryScreenshots, "Screenshots"),
    (Key::LibraryKinds, "Was die Mediathek zeigt"),
    (Key::LibraryPlace, "{index} von {count}"),
    (Key::LibraryPrevious, "Zurück"),
    (Key::LibraryNext, "Weiter"),
    (
        Key::LibraryNoResult,
        "Nichts passt zur Suche und zu den Filtern.",
    ),
    (Key::LibrarySearch, "Nach Namen suchen"),
    (Key::LibrarySort, "Sortieren"),
    (Key::LibraryShow, "Anzeigen"),
    (Key::LibraryPeriod, "Datum"),
    (Key::LibraryPeriodAny, "Beliebig"),
    (Key::LibraryPeriodDay, "Letzte 24 Stunden"),
    (Key::LibraryPeriodWeek, "Letzte 7 Tage"),
    (Key::LibraryPeriodMonth, "Letzte 30 Tage"),
    (Key::LibraryShelf, "Spiel"),
    (Key::LibraryShelfEvery, "Alle Spiele"),
    (Key::LibraryShelfFavourites, "Favoriten"),
    (Key::LibraryShelfNoGame, "Kein Spiel"),
    (Key::LibraryMark, "Zu Favoriten"),
    (Key::LibraryUnmark, "Aus Favoriten entfernen"),
    (
        Key::LibraryMarkHint,
        "Ein Favorit wird nie entfernt, um Platz zu schaffen.",
    ),
    (Key::LibraryFavouriteName, "{name}, Favorit"),
    (
        Key::LibraryNotMarked,
        "Die Favoriten für {name} konnten nicht gespeichert werden.",
    ),
    (Key::LibraryTrimStart, "Hier beginnen"),
    (Key::LibraryTrimEnd, "Hier enden"),
    (Key::LibraryTrimPart, "Von {start} bis {end}"),
    (Key::LibraryTrimSave, "Diesen Teil speichern"),
    (
        Key::LibraryTrimSaveHint,
        "Schreibt eine neue Datei und behält diese. Ohne neues Encodieren beginnt sie \
         vielleicht ein paar Sekunden früher.",
    ),
    (
        Key::LibraryTrimNothing,
        "Wählen Sie zuerst, wo der Teil beginnt oder endet.",
    ),
    (
        Key::LibraryTrimBackwards,
        "Das Ende liegt nicht nach dem Anfang.",
    ),
    (Key::LibraryTrimSaved, "Teil als {name} gespeichert."),
    (
        Key::LibraryTrimCancelled,
        "Der Teil wurde nicht gespeichert: abgebrochen.",
    ),
    (
        Key::LibraryTrimNotSaved,
        "Kein Teil von {name} wurde gespeichert. {reason}",
    ),
    (Key::LibraryTrimExact, "Exakten Teil speichern"),
    (
        Key::LibraryTrimExactHint,
        "Schreibt eine neue Datei, die genau auf den gewählten Bildern beginnt und endet. \
         Nur die wenigen Bilder am Schnitt werden neu encodiert.",
    ),
    (
        Key::LibraryEditsUnavailable,
        "Auf diesem System kann Open Record die Bilder eines Videos noch nicht neu \
         encodieren.",
    ),
    (
        Key::LibraryTrimOffer,
        "Der exakte Teil konnte nicht gespeichert werden. Er kann stattdessen etwas früher \
         beginnen, ohne neues Encodieren.",
    ),
    (
        Key::LibraryTrimOfferSave,
        "Mit etwas früherem Anfang speichern",
    ),
    (Key::LibraryTall, "Hochformat"),
    (
        Key::LibraryTallHint,
        "Erstellt eine Kopie in 9:16 fürs Handy. Sie wählen, welchen Bildausschnitt sie \
         zeigt.",
    ),
    (
        Key::LibraryTallNoPicture,
        "Das Video muss zuerst ein Bild zeigen.",
    ),
    (
        Key::LibraryTallAlready,
        "Dieses Video ist schon im Hochformat.",
    ),
    (Key::LibraryTallFrame, "Hochformat-Rahmen"),
    (
        Key::LibraryTallWhere,
        "{percent}\u{a0}% von links nach rechts",
    ),
    (
        Key::LibraryTallMove,
        "Ziehen Sie den Rahmen oder bewegen Sie ihn mit den Pfeiltasten.",
    ),
    (Key::LibraryTallSave, "Hochformat speichern"),
    (
        Key::LibraryTallSaveHint,
        "Schreibt eine neue Datei und behält diese. Jedes Bild wird neu encodiert, ein \
         langes Video braucht also Zeit.",
    ),
    (
        Key::LibraryTallCancelHint,
        "Geht zurück, ohne etwas zu speichern.",
    ),
    (Key::LibraryTallSaved, "Hochformat als {name} gespeichert."),
    (
        Key::LibraryTallCancelled,
        "Das Hochformat wurde nicht gespeichert: abgebrochen.",
    ),
    (
        Key::LibraryTallNotSaved,
        "Von {name} wurde kein Hochformat gespeichert. {reason}",
    ),
    (Key::LibraryTrimSaving, "Wird gespeichert…"),
    (Key::LibraryCloseFile, "Schließen"),
    (
        Key::LibraryPlayLater,
        "Diese Datei wird gerade aufgenommen. Sie lässt sich abspielen, sobald die \
         Aufnahme endet.",
    ),
    (Key::LibraryPlayer, "Videoplayer"),
    (
        Key::LibraryPlayerUnavailable,
        "Auf diesem System kann Open Record noch keine Videos abspielen. Mit „Im Ordner \
         anzeigen“ öffnen Sie es in einem anderen Programm.",
    ),
    (Key::LibraryOpening, "Video wird geöffnet…"),
    (Key::LibraryPlay, "Abspielen"),
    (Key::LibraryPause, "Pause"),
    (Key::LibraryPosition, "Position im Video"),
    (Key::LibraryMute, "Ton des Players aus"),
    (Key::LibraryUnmute, "Ton des Players an"),
    (Key::LibraryVolume, "Lautstärke des Players"),
    (Key::LibraryPhoto, "Screenshot"),
    (
        Key::LibraryPhotoUnavailable,
        "In dieser Version lassen sich keine Bilder anzeigen.",
    ),
    (Key::LibraryZoom, "Zoom"),
    (Key::LibraryZoomFit, "Ganz"),
    (
        Key::LibraryTrashUnavailable,
        "Löschen verschiebt Dateien in den Papierkorb, den Open Record auf diesem System \
         noch nicht erreicht.",
    ),
    (Key::LibraryOrderName, "Sortieren: {order}"),
    (Key::LibraryOrderHint, "Ändert die Reihenfolge der Liste."),
    (Key::LibraryOrderNewest, "Neueste zuerst"),
    (Key::LibraryOrderOldest, "Älteste zuerst"),
    (Key::LibraryOrderByName, "Nach Namen"),
    (Key::LibraryOrderLargest, "Größte zuerst"),
    (Key::LibraryOrderLongest, "Längste zuerst"),
    (Key::LibraryFilterName, "Anzeigen: {filter}"),
    (
        Key::LibraryFilterHint,
        "Ändert, welche Dateien die Liste zeigt.",
    ),
    (Key::LibraryFilterAll, "Alle Dateien"),
    (Key::LibraryFilterFinished, "Fertig"),
    (Key::LibraryFilterRepaired, "Reparierte Kopien"),
    (Key::LibraryFilterAttention, "Zu prüfen"),
    (Key::LibraryFilterInProgress, "In Aufnahme"),
    (
        Key::LibraryFolderMissing,
        "Der Aufnahmeordner fehlt. Die nächste Aufnahme legt ihn an; liegt er auf einem \
         anderen Laufwerk, schließen Sie es an.",
    ),
    (
        Key::LibraryUnreadFolder,
        "{count} Unterordner ließ sich nicht öffnen: Prüfen Sie die Berechtigungen. Die \
         Aufnahmen darin sind nicht aufgelistet.",
    ),
    (
        Key::LibraryUnreadFolders,
        "{count} Unterordner ließen sich nicht öffnen: Prüfen Sie die Berechtigungen. Die \
         Aufnahmen darin sind nicht aufgelistet.",
    ),
    (Key::LibraryConverting, "Wird in MP4 umgewandelt…"),
    (
        Key::LibraryStemsExportedBody,
        "Der Ordner der Einzelspuren liegt neben der Aufnahme, die unverändert bleibt.",
    ),
    (
        Key::ServiceLibraryFolderMissing,
        "Der Aufnahmeordner ist nicht mehr da: Er wurde verschoben, umbenannt oder \
         gelöscht. Wählen Sie ihn unter Einstellungen, „Aufnahme“ neu; sonst legt ihn die \
         nächste Aufnahme leer wieder an.",
    ),
    (
        Key::ServiceLibraryFolderUnreachable,
        "Der Aufnahmeordner ist nicht erreichbar. Schließen Sie das Laufwerk an oder \
         verbinden Sie sich mit dem Netzwerk und klicken Sie dann auf „Aktualisieren“.",
    ),
    (
        Key::ServiceLibraryFolderDenied,
        "Sie haben keine Berechtigung, den Aufnahmeordner zu lesen. Ändern Sie die \
         Berechtigungen oder wählen Sie unter Einstellungen, „Aufnahme“ einen anderen.",
    ),
];
