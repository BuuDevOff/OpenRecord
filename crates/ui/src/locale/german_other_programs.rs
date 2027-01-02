//! The German texts of `english_other_programs.rs`.

use super::Key;

/// The keys with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::OtherTitle, "Aus einem anderen Programm"),
    (
        Key::OtherIntro,
        "Open Record liest die Dateien der anderen Programme nur. Streamschlüssel werden \
         nie gelesen.",
    ),
    (Key::OtherLooking, "Suche nach Dateien anderer Programme…"),
    (
        Key::OtherNothing,
        "Auf diesem Computer wurde keine Szenensammlung und kein Profil von OBS Studio \
         gefunden.",
    ),
    (
        Key::OtherMore,
        "{count} weitere {count:ist|sind} hier nicht aufgelistet. „Sammlung importieren“ \
         im Szenen-Panel öffnet jede Datei.",
    ),
    (
        Key::OtherCollectionAbout,
        "Szenensammlung von {program}. Sie wird als neue Sammlung hinzugefügt.",
    ),
    (
        Key::OtherCollectionAdded,
        "Die Sammlung wurde hinzugefügt und ist jetzt geöffnet.",
    ),
    (
        Key::OtherNoLibrary,
        "In dieser Sitzung gibt es keine Szenensammlungen.",
    ),
    (
        Key::OtherProfileAbout,
        "Aufnahme- und Videoeinstellungen eines Profils von OBS Studio. Sie sehen zuerst \
         die Änderungen.",
    ),
    (Key::OtherImport, "Importieren"),
    (Key::OtherImporting, "Wird importiert…"),
    (Key::OtherSee, "Änderungen ansehen"),
    (Key::OtherReading, "Wird gelesen…"),
    (Key::OtherChange, "{setting}: {before} → {after}"),
    (Key::OtherContainer, "Aufnahmeformat"),
    (Key::OtherBitrate, "Video-Bitrate"),
    (Key::OtherSize, "Größe der PC-Leinwand"),
    (Key::OtherRate, "Bildrate der PC-Leinwand"),
    (Key::OtherClips, "Länge der Clips"),
    (Key::OtherDelay, "Sofort-Delay"),
    (Key::OtherKbps, "{count}\u{a0}kbit/s"),
    (Key::OtherFps, "{rate}\u{a0}FPS"),
    (Key::OtherSeconds, "{count}\u{a0}s"),
    (
        Key::OtherProfileQuestion,
        "Diese Einstellungen durch die des Profils „{name}“ ersetzen?",
    ),
    (Key::OtherApply, "Einstellungen ändern"),
    (Key::OtherCancel, "Abbrechen"),
    (Key::OtherProfileDone, "Die Einstellungen wurden geändert."),
    (
        Key::OtherProfileSame,
        "Nichts zu ändern: Was Open Record von den Einstellungen dieses Profils kennt, ist \
         hier gleich oder steht nicht im Profil.",
    ),
    (
        Key::OtherProfileFailed,
        "Nicht alle Einstellungen wurden geändert ({saved} von {count}): {reason}",
    ),
    (Key::OtherLeftOut, "Nicht importiert: {names}."),
    (Key::OtherLeftContainer, "Aufnahmeformat"),
    (Key::OtherLeftQuality, "Aufnahmequalität"),
    (Key::OtherLeftBitrate, "Video-Bitrate"),
    (Key::OtherLeftSize, "Bildgröße"),
    (Key::OtherLeftRate, "Bildrate"),
    (Key::OtherLeftClips, "Länge des Replays"),
    (Key::OtherLeftDelay, "Stream-Delay"),
    (Key::OtherLeftSound, "Audio-Bitrate"),
    (Key::OtherLeftSplit, "Aufteilen der Dateien"),
    (Key::OtherLeftReconnect, "Neuverbindung"),
    (
        Key::OtherWhyProfileUnreadable,
        "Die Einstellungen dieses Profils waren nicht lesbar.",
    ),
    (
        Key::OtherWhyProfileLarge,
        "Die Einstellungsdatei dieses Profils ist zu groß.",
    ),
    (
        Key::OtherWhyProfileNone,
        "Diese Datei enthält keine Profileinstellungen.",
    ),
    (Key::OtherMedal, "Clips aus Medal"),
    (
        Key::OtherMedalFound,
        "Der Ordner von Medal wurde auf diesem Computer gefunden. Die Clips werden \
         kopiert, nie verschoben.",
    ),
    (
        Key::OtherMedalChoose,
        "Wählen Sie den Ordner, in dem Medal seine Clips hat. Sie werden kopiert, nie \
         verschoben.",
    ),
    (Key::OtherMedalLook, "Clips suchen"),
    (Key::OtherMedalPick, "Ordner wählen"),
    (
        Key::OtherMedalQuestionOne,
        "1 Clip ({size}) in Ihren Aufnahmeordner kopieren?",
    ),
    (
        Key::OtherMedalQuestion,
        "{count} {count:Clip|Clips} ({size}) in Ihren Aufnahmeordner kopieren?",
    ),
    (Key::OtherMedalAlready, "Schon kopiert: {count}."),
    (
        Key::OtherMedalMore,
        "Dieser Ordner enthält mehr Clips, als ein Import aufnimmt. Importieren Sie \
         erneut, um die übrigen zu holen.",
    ),
    (Key::OtherMedalCopy, "Clips kopieren"),
    (
        Key::OtherMedalCopying,
        "Clips werden kopiert: {percent}\u{a0}%",
    ),
    (Key::OtherMedalNone, "In diesem Ordner ist kein Clip."),
    (
        Key::OtherMedalNoNew,
        "Alle Clips dieses Ordners wurden schon kopiert.",
    ),
    (
        Key::OtherMedalDone,
        "Kopierte Clips: {count}. Sie sind in der Mediathek unter „Clips“.",
    ),
    (
        Key::OtherMedalFailed,
        "Clips, die sich nicht kopieren ließen: {count}. Importieren Sie erneut, um es \
         noch einmal zu versuchen.",
    ),
    (
        Key::OtherNoDialog,
        "Das Auswahlfenster ließ sich nicht öffnen.",
    ),
    (Key::OtherWhyFolder, "Dieser Ordner war nicht lesbar."),
    (
        Key::OtherWhyOwnFolder,
        "Open Record hat seine eigenen Clips in diesem Ordner oder darin. Wählen Sie den \
         von Medal.",
    ),
    (
        Key::OtherWhyNoRecordings,
        "Der Aufnahmeordner ist nicht nutzbar. Prüfen Sie ihn unter Einstellungen, \
         „Aufnahme“.",
    ),
    (
        Key::OtherWhyNoSpace,
        "Auf dem Datenträger des Aufnahmeordners ist nicht genug Platz frei.",
    ),
    (Key::OtherWhyCancelled, "Das Kopieren wurde abgebrochen."),
    (Key::OtherWhyClip, "Ein Clip war nicht lesbar."),
    (
        Key::OtherWhyWrite,
        "Eine Kopie konnte nicht geschrieben werden.",
    ),
];
