//! The German texts of `english_source_recordings.rs`.

use super::Key;

/// The keys of the recordings of sources with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SourceRecTitle, "Aufnahmen von Quellen"),
    (
        Key::SourceRecHelp,
        "Jede nimmt eine Quelle, eine Gruppe, eine Szene oder eine Leinwand in eine eigene \
         Datei auf, neben der Hauptaufnahme.",
    ),
    (
        Key::SourceRecNone,
        "Noch keine. Fügen Sie eine hinzu, um eine Quelle einzeln aufzunehmen.",
    ),
    (
        Key::SourceRecNothingToRecord,
        "Zuerst einer Szene eine Quelle hinzufügen.",
    ),
    (Key::SourceRecAdd, "Aufnahme hinzufügen"),
    (Key::SourceRecStartAll, "Alle starten"),
    (Key::SourceRecStopAll, "Alle beenden"),
    (Key::SourceRecStart, "Starten"),
    (Key::SourceRecStartName, "{name} starten"),
    (Key::SourceRecStop, "Beenden"),
    (Key::SourceRecStopName, "{name} beenden"),
    (Key::SourceRecEdit, "Einstellungen"),
    (Key::SourceRecEditName, "Einstellungen von {name}"),
    (Key::SourceRecRemove, "Entfernen"),
    (
        Key::SourceRecRemoveName,
        "{name} entfernen, die Dateien bleiben",
    ),
    (Key::SourceRecReady, "Bereit"),
    (Key::SourceRecStarting, "Startet…"),
    (Key::SourceRecRunning, "{time}, {size}"),
    (Key::SourceRecStopping, "Datei wird fertiggestellt…"),
    (Key::SourceRecLast, "Letzte Datei: {file}, {time}"),
    (Key::SourceRecName, "Name"),
    (
        Key::SourceRecNameWrong,
        "Geben Sie einen Namen mit 1 bis 100\u{a0}Zeichen ein.",
    ),
    (Key::SourceRecTarget, "Was sie aufnimmt"),
    (
        Key::SourceRecTargetGone,
        "Was sie aufnahm, ist nicht in diesen Szenen",
    ),
    (Key::SourceRecTargetCanvas, "Leinwand: {name}"),
    (Key::SourceRecTargetScene, "Szene: {name}"),
    (Key::SourceRecTargetGroup, "Gruppe: {name}, aus {scene}"),
    (Key::SourceRecTargetGroupUnnamed, "Eine Gruppe aus {scene}"),
    (Key::SourceRecTargetSource, "Quelle: {name}"),
    (
        Key::SourceRecTargetFiltered,
        "Quelle: {name}, mit ihren Filtern in {scene}",
    ),
    (
        Key::SourceRecTargetHelp,
        "Ein Bildschirm, ein Fenster, ein Spiel oder eine Kamera wird aufgenommen, sobald \
         sie Quelle einer Szene sind, auf Sendung oder nicht.",
    ),
    (Key::SourceRecSize, "Größe"),
    (Key::SourceRecFrameRate, "Bilder pro Sekunde"),
    (Key::SourceRecCodec, "Codec"),
    (Key::SourceRecEncoder, "Encoder"),
    (Key::SourceRecEncoderAutomatic, "Automatisch"),
    (Key::SourceRecEncoderProcessor, "Prozessor"),
    (
        Key::SourceRecEncoderHelp,
        "Der Prozessor lässt die Encoder der Grafikkarte den anderen Ausgaben. HEVC \
         braucht die Grafikkarte, und AV1 auf dem Prozessor wird kleiner aufgenommen.",
    ),
    (Key::SourceRecBitrate, "Bitrate"),
    (Key::SourceRecBitrateQuality, "Nach Qualität"),
    (Key::SourceRecBitrateMbps, "{count}\u{a0}Mbit/s"),
    (Key::SourceRecContainer, "Format"),
    (Key::SourceRecSound, "Ton"),
    (Key::SourceRecSoundAll, "Alle Spuren"),
    (Key::SourceRecSoundNone, "Keiner"),
    (Key::SourceRecSoundSome, "Einige Spuren"),
    (Key::SourceRecFolder, "Ordner"),
    (Key::SourceRecFolderMain, "Der Aufnahmeordner"),
    (Key::SourceRecFolderReset, "Aufnahmeordner nutzen"),
    (Key::SourceRecFileName, "Dateiname"),
    (
        Key::SourceRecFileNameHelp,
        "{date}, {time}, {scene} und {counter} werden beim Anlegen der Datei ausgefüllt.",
    ),
    (Key::SourceRecShortcut, "Hotkey"),
    (Key::SourceRecShortcutNone, "Keiner"),
    (Key::SourceRecShortcutSet, "Tasten wählen"),
    (Key::SourceRecShortcutPress, "Tasten drücken…"),
    (Key::SourceRecShortcutClear, "Kein Hotkey"),
    (
        Key::SourceRecKeysHeld,
        "{keys} startet und beendet schon Ihre Aufnahme {name}.",
    ),
    (
        Key::SourceRecShortcutHelp,
        "Startet und beendet diese Aufnahme, auch mit Open Record im Hintergrund, wenn die \
         Tasten es erlauben.",
    ),
    (
        Key::SourceRecWithMain,
        "Mit der Hauptaufnahme starten und beenden",
    ),
    (Key::SourceRecCancel, "Abbrechen"),
    (
        Key::ServiceThisRecordingWasRemoved,
        "Diese Aufnahme wurde entfernt.",
    ),
    (
        Key::ServiceStopThisRecordingFirst,
        "Beenden Sie zuerst diese Aufnahme.",
    ),
    (
        Key::ServiceThereAreAlreadyRecordingsOfSources,
        "Es gibt schon {count} {count:Aufnahme|Aufnahmen} von Quellen.",
    ),
    (
        Key::ServiceTheseSettingsDoNotGoTogether,
        "Diese Einstellungen passen nicht zusammen.",
    ),
    (
        Key::ServiceRecordingsOfSourcesNotSaved,
        "Die Aufnahmen von Quellen konnten nicht gespeichert werden: {reason}",
    ),
    (
        Key::ServiceOpenRecordIsClosing,
        "Open Record wird geschlossen.",
    ),
    (
        Key::ServiceCannotComposeASource,
        "Dieser Computer kann das Bild einer Quelle nicht zusammensetzen.",
    ),
    (
        Key::ServiceWhatItRecordsIsGone,
        "Was sie aufnimmt, ist nicht mehr in den Szenen.",
    ),
    (
        Key::ServiceItsCanvasIsOff,
        "Die Leinwand ist ausgeschaltet oder wurde entfernt.",
    ),
    (
        Key::ServiceNoSceneOnItsCanvas,
        "Auf der Leinwand ist keine Szene auf Sendung.",
    ),
    (
        Key::ServiceCardOpenedNoEncoder,
        "Die Grafikkarte hat dafür keinen Encoder geöffnet: Beenden Sie eine andere \
         Ausgabe oder lassen Sie den Prozessor encodieren.",
    ),
    (
        Key::ServiceProcessorOpenedNoEncoder,
        "Der Encoder des Prozessors ließ sich nicht öffnen.",
    ),
    (
        Key::ServiceNoEncoderForItsCodec,
        "Dieser Computer hat keinen Encoder für ihren Codec: Wählen Sie einen anderen.",
    ),
    (
        Key::ServiceAv1OnTheProcessorIsSmaller,
        "AV1 auf dem Prozessor wird kleiner aufgenommen, mit höchstens 30 Bildern pro \
         Sekunde.",
    ),
    (
        Key::ServiceOpenItsSceneCollection,
        "Öffnen Sie die Szenensammlung, in der sie eingerichtet wurde.",
    ),
    (
        Key::ServiceItsDiskStoppedTakingData,
        "Der Datenträger nahm keine Daten mehr an, daher endete diese Aufnahme, damit die \
         anderen weiterlaufen; das Aufgenommene bleibt erhalten.",
    ),
];
