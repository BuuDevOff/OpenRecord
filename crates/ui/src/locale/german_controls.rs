//! The German texts of `english_controls.rs`.

use super::Key;

/// The keys of Production's panels, transport bar, studio mode and layouts with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::PanelIdleNone,
        "Replay und Screenshots sind noch nicht verfügbar.",
    ),
    (
        Key::PanelIdleBoth,
        "Replays und Screenshots kommen in den Aufnahmeordner.",
    ),
    (
        Key::PanelIdleReplay,
        "Replays kommen in den Aufnahmeordner.",
    ),
    (
        Key::PanelIdleScreenshot,
        "Screenshots kommen in den Aufnahmeordner.",
    ),
    (
        Key::PanelReadoutHint,
        "Ressourcen. Klicken für Einzelheiten ({shortcut}).",
    ),
    (
        Key::PanelChatHint,
        "Chat ein- oder ausblenden ({shortcut}).",
    ),
    (
        Key::PanelLibraryHint,
        "Aufnahmen ein- oder ausblenden ({shortcut}).",
    ),
    (
        Key::PanelReplayUnwired,
        "Das Replay braucht den Replay-Puffer, der noch fehlt.",
    ),
    (
        Key::PanelScreenshotUnwired,
        "Screenshots lassen sich noch nicht speichern.",
    ),
    (
        Key::PanelReplayReady,
        "Den Replay-Puffer im Aufnahmeordner speichern.",
    ),
    (
        Key::PanelReplayHint,
        "Clip speichern ({shortcut}). Rechtsklick: Länge.",
    ),
    (Key::PanelClips, "Clips"),
    (Key::PanelClipsName, "Clips bereithalten"),
    (
        Key::PanelClipsTurnOn,
        "Letzte Momente für Clips bereithalten, ohne Aufnahme.",
    ),
    (
        Key::PanelClipsTurnOff,
        "Clips sind an. Ausschalten beendet das Mitschneiden.",
    ),
    (
        Key::PanelClipsNotSaved,
        "Der Clip-Schalter konnte nicht gespeichert werden.",
    ),
    (Key::PanelClipsAreOn, "Ein"),
    (Key::PanelClipsAreOff, "Aus"),
    (Key::AreaOpen, "Open Record öffnen"),
    (Key::AreaSaveClip, "Clip speichern"),
    (Key::AreaKeepClips, "Clips an"),
    (Key::AreaQuit, "Beenden"),
    (Key::QuitAskTitle, "Open Record schließen?"),
    (
        Key::QuitAskBody,
        "Eine Aufnahme oder ein Stream läuft. Beim Schließen von Open Record wird das beendet.",
    ),
    (Key::QuitAskKeep, "Weiterlaufen lassen"),
    (Key::QuitAskEnd, "Beenden und schließen"),
    (Key::PanelClipLength, "Länge der Clips"),
    (Key::PanelClipSeconds, "{n}\u{a0}s"),
    (Key::PanelClipMinutes, "{n}\u{a0}min"),
    (Key::PanelClipMemory, "Bis zu {size}\u{a0}MB"),
    (Key::PanelClipMore, "Mehr Einstellungen"),
    (
        Key::PanelClipLengthKept,
        "Clips dauern jetzt bis zu {length}.",
    ),
    (
        Key::PanelClipLengthNotKept,
        "Die Cliplänge konnte nicht gespeichert werden.",
    ),
    (Key::PanelClipSaved, "Clip gespeichert"),
    (Key::PanelClipNotSaved, "Clip nicht gespeichert"),
    (
        Key::PanelClipsOnHint,
        "Clips an: {shortcut} speichert. Rechtsklick: Länge.",
    ),
    (Key::PanelClipsOn, "Clips sind an"),
    (
        Key::PanelClipsWaiting,
        "Clips werden nicht bereitgehalten: {reason}",
    ),
    (
        Key::PanelScreenshotReady,
        "Das Bild des Programms im Aufnahmeordner speichern.",
    ),
    (Key::PanelReplaySaving, "Das Replay wird gespeichert…"),
    (
        Key::PanelScreenshotSaving,
        "Der Screenshot wird gespeichert…",
    ),
    (
        Key::PanelCameraStart,
        "Eine Webcam für andere Apps starten.",
    ),
    (
        Key::PanelCameraInstalling,
        "Die virtuelle Kamera wird installiert…",
    ),
    (Key::PanelShowInFolder, "Im Ordner anzeigen"),
    (Key::PanelSettings, "Einstellungen"),
    (
        Key::PanelShowRecording,
        "Öffnet den Ordner der Aufnahme und markiert die Datei.",
    ),
    (
        Key::PanelShowSaved,
        "Öffnet den Ordner und markiert die gespeicherte Datei.",
    ),
    (
        Key::PanelOpenSettings,
        "Öffnet die Aufnahmeeinstellungen für einen anderen Ordner.",
    ),
    (
        Key::PanelSavedMissing,
        "Die gespeicherte Datei wurde verschoben oder gelöscht.",
    ),
    (Key::PanelReplaySaved, "Replay als {file} gespeichert."),
    (
        Key::PanelScreenshotSaved,
        "Screenshot als {file} gespeichert.",
    ),
    (
        Key::PanelReplayFailed,
        "Das Replay konnte nicht gespeichert werden: {reason}.",
    ),
    (
        Key::PanelScreenshotFailed,
        "Der Screenshot konnte nicht gespeichert werden: {reason}.",
    ),
    (Key::PanelStarting, "Startet…"),
    (Key::PanelCameraStarting, "Die virtuelle Kamera startet…"),
    (Key::PanelStopping, "Endet…"),
    (
        Key::PanelCameraStopping,
        "Die virtuelle Kamera wird beendet…",
    ),
    (Key::PanelInstalling, "Installation…"),
    (Key::PanelCamera, "Virtuelle Kamera"),
    (
        Key::PanelCameraChecking,
        "Die virtuelle Kamera wird geprüft…",
    ),
    (Key::PanelCameraOn, "Virtuelle Kamera an"),
    (Key::PanelCameraStop, "Die virtuelle Kamera beenden."),
    (Key::PanelReplayBody, "Es liegt im Aufnahmeordner."),
    (
        Key::PanelCameraNotStarted,
        "Die virtuelle Kamera ließ sich nicht starten: {error}",
    ),
    (
        Key::PanelCameraNotStopped,
        "Die virtuelle Kamera ließ sich nicht beenden: {error}",
    ),
    (
        Key::PanelCameraNoPicture,
        "Die virtuelle Kamera zeigt kein Bild: {error}",
    ),
    (Key::PanelRetryAll, "Ausgefallene Kanäle neu verbinden"),
    (Key::PanelReplay, "Replay"),
    (Key::PanelScreenshot, "Screenshot"),
    (Key::PanelLibraryName, "Mediathek der Aufnahmen"),
    (Key::PanelLibrary, "Mediathek"),
    (Key::PanelChat, "Chat"),
    (Key::PanelSetupTitle, "Virtuelle Kamera einrichten"),
    (
        Key::PanelSetupPermission,
        "Windows fragt einmal um Erlaubnis.",
    ),
    (
        Key::PanelSetupNoComponent,
        "Diese Version enthält keine Kamerakomponente.",
    ),
    (
        Key::PanelSetupNameHelp,
        "Unter diesem Namen sehen andere Apps die Kamera.",
    ),
    (Key::PanelSetupName, "Name der Kamera"),
    (Key::PanelInstall, "Installieren"),
    (Key::PanelCancel, "Abbrechen"),
    (Key::PanelRetry, "Wiederholen"),
    (Key::PanelRetrying, "Verbindet neu…"),
    (
        Key::PanelChannelsUnread,
        "Die Kanäle konnten nicht geladen werden: {error}",
    ),
    (
        Key::PanelSwitchNotSaved,
        "Der Schalter des Kanals wurde nicht gespeichert: {error}. Er steht wieder wie \
         zuvor.",
    ),
    (
        Key::PanelNotRetried,
        "Der neue Versuch hat den Kanal nicht verbunden. {error}",
    ),
    (
        Key::DestRemovedNotFollowed,
        "Das Ziel ist entfernt. {error}",
    ),
    (
        Key::DestEditedOnAir,
        "Das Ziel ist gespeichert. Der Stream erreicht es noch mit dem früheren Schlüssel \
         und Server: Schalten Sie es aus und wieder ein, um die neuen zu nutzen. Leinwand \
         und Qualität ändern sich beim nächsten Stream.",
    ),
    (
        Key::DestJoinsNextStream,
        "Das Ziel ist gespeichert. Es kommt beim nächsten Stream dazu: Der laufende hat \
         ohne es begonnen.",
    ),
    (
        Key::PanelSwitchNotFollowed,
        "Der Schalter des Kanals ist gespeichert. {error}",
    ),
    (Key::PanelChannelsOn, "{on} von {count} an"),
    (Key::PanelChannels, "Kanäle"),
    (
        Key::PanelManageName,
        "Kanäle in den Einstellungen verwalten",
    ),
    (Key::PanelManage, "Verwalten"),
    (Key::PanelLoadingChannels, "Kanäle werden geladen…"),
    (
        Key::PanelChannelsNote,
        "Eingeschaltete Kanäle gehen mit dem Stream live.",
    ),
    (Key::PanelNoChannels, "Noch keine Kanäle"),
    (
        Key::PanelNoChannelsBody,
        "Jedes Ziel, das Sie in den Einstellungen hinzufügen, erscheint hier als Kanal.",
    ),
    (
        Key::PanelAddDestination,
        "Ziel in den Einstellungen hinzufügen",
    ),
    (Key::PanelSaving, "Wird gespeichert…"),
    (Key::PanelRecordings, "Aufnahmen"),
    (Key::PanelCloseRecordings, "Aufnahmen schließen"),
    (Key::PanelGpu, "GPU, aktivste Einheit"),
    (Key::PanelGpuDrawing, "GPU, Zeichnen"),
    (Key::PanelGpuCopy, "GPU, Kopieren"),
    (Key::PanelGpuEncoder, "GPU, Video-Encoder"),
    (Key::PanelGpuDecoder, "GPU, Video-Decoder"),
    (Key::PanelMemoryReserved, "Reservierter RAM"),
    (Key::PanelVideoMemory, "Videospeicher"),
    (Key::PanelSystem, "System"),
    (Key::PanelMemoryInUse, "Belegter RAM"),
    (
        Key::PanelUpdated,
        "Jede Sekunde aktualisiert. Ein Strich heißt: nicht gemessen.",
    ),
    (Key::PanelPerformance, "Leistung"),
    (Key::PanelClosePerformance, "Leistung schließen"),
    (Key::PanelUnderMib, "< 1\u{a0}MiB"),
    (Key::PanelMib, "{count}\u{a0}MiB"),
    (Key::PanelGibTenths, "{whole},{tenth}\u{a0}GiB"),
    (Key::PanelGib, "{count}\u{a0}GiB"),
    (Key::PanelMemoryOf, "{used} von {total}"),
    (
        Key::PanelReadoutName,
        "Open Record nutzt CPU {cpu}, GPU {gpu}, Arbeitsspeicher {memory}, Videospeicher \
         {vram}. Zeigt Einzelheiten.",
    ),
    (Key::PanelPreview, "Vorschau"),
    (Key::PanelNotDrawnOne, "{source}: {reason}"),
    (
        Key::PanelNotDrawnMany,
        "{count}\u{a0}Quellen werden nicht gezeigt",
    ),
    (Key::PanelPcCanvas, "PC · 16:9"),
    (Key::PanelMobileCanvas, "Mobil · 9:16"),
    (Key::PanelBothCanvases, "Beide Leinwände"),
    (
        Key::PanelHintPick,
        "Klicken Sie auf eine Quelle, auf PC oder Mobil.",
    ),
    (Key::PanelHintPickShort, "Auf eine Quelle klicken."),
    (
        Key::PanelHintOne,
        "{name} auf {canvas}: zum Verschieben ziehen, Ecke für die Größe, Alt an einer \
         Seite zum Zuschneiden.",
    ),
    (
        Key::PanelHintGroup,
        "{name} auf {canvas}: zum Verschieben ziehen, Ecke für die Größe.",
    ),
    (Key::PanelHintLocked, "{name} ist auf {canvas} gesperrt."),
    (
        Key::PanelHintSeveral,
        "{count} auf {canvas} gewählt: zum gemeinsamen Verschieben ziehen.",
    ),
    (Key::PanelHintSeveralShort, "{count} auf {canvas} gewählt"),
    (Key::PanelNoScene, "keine"),
    (
        Key::PanelCanvasLine,
        "{canvas}: Vorschau {preview}, Programm {program}",
    ),
    (Key::PanelStudioMode, "Studiomodus"),
    (
        Key::PanelStudioCanvases,
        "Leinwände, auf die ein Übergang wirkt",
    ),
    (Key::PanelSwap, "Tauschen"),
    (Key::PanelTransition, "Übergang"),
    (Key::PanelNotDrawn, "1\u{a0}Quelle wird nicht gezeigt"),
    (Key::PanelProgram, "Programm"),
    (Key::PanelProgramPc, "Programm, PC-Leinwand"),
    (Key::PanelLayoutLeft, "Panel für Szenen und Quellen"),
    (Key::PanelLayoutRight, "Kanal-Panel"),
    (Key::PanelPreviewOnly, "Nur Vorschau"),
    (Key::PanelLayout, "Anordnung"),
    (Key::PanelLayoutsSaved, "Gespeicherte Anordnungen"),
    (Key::PanelLayoutDeleteAsk, "„{name}“ löschen?"),
    (Key::PanelLayoutReset, "Anordnung zurücksetzen"),
    (Key::PanelLayoutSave, "Anordnung speichern"),
    (Key::PanelLayoutReplaces, "Ersetzt die älteste"),
    (Key::PanelHideScenes, "Szenen-Panel ausblenden"),
    (Key::PanelShowScenes, "Szenen-Panel anzeigen"),
    (Key::PanelHideChannels, "Kanal-Panel ausblenden"),
    (Key::PanelShowChannels, "Kanal-Panel anzeigen"),
    (Key::PanelDockRight, "Audiomixer rechts andocken"),
    (
        Key::PanelDockBottom,
        "Audiomixer unter der Vorschau andocken",
    ),
    (Key::PanelDelete, "Löschen"),
    (Key::PanelDeleteName, "{name} löschen"),
    (Key::PanelKeep, "Behalten"),
    (Key::PanelKeepName, "{name} behalten"),
    (Key::PanelRename, "Umbenennen"),
    (Key::PanelRenameName, "{name} umbenennen"),
    (Key::PanelName, "Name"),
    (Key::PanelLayoutName, "Name der Anordnung"),
    (
        Key::PanelResizeLeft,
        "Größe des Panels für Szenen und Quellen ändern",
    ),
    (Key::PanelResizeRight, "Größe des Kanal-Panels ändern"),
    (Key::PanelResizeMixer, "Größe des Audiomixers ändern"),
    (Key::PanelNameBlank, "Namen eingeben."),
    (Key::PanelNameTooLong, "Höchstens 64\u{a0}Zeichen."),
    (
        Key::PanelNameControl,
        "Entfernen Sie den Tabulator oder Zeilenumbruch.",
    ),
    (
        Key::PanelNameTaken,
        "Eine andere gespeicherte Anordnung hat diesen Namen.",
    ),
    (
        Key::PanelNameGone,
        "Diese Anordnung ist nicht mehr gespeichert.",
    ),
    (Key::PanelLayoutNumber, "Anordnung {number}"),
];
