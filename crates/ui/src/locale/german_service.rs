//! The German texts of `english_service.rs`.

use super::Key;

/// The keys of the sentences the services say through their ports with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::ServiceImportingAndExportingScenesIsNot,
        "In dieser Version lassen sich Szenen nicht importieren oder exportieren.",
    ),
    (
        Key::ServiceTheProgramViewIsNotAvailable,
        "In dieser Version gibt es keine Programmansicht.",
    ),
    (
        Key::ServiceThePreviewIsNotAvailableIn,
        "In dieser Version gibt es keine Vorschau.",
    ),
    (
        Key::ServiceTheVirtualCameraIsNotAvailable,
        "In dieser Version gibt es noch keine virtuelle Kamera.",
    ),
    (
        Key::ServiceTheDisplaysCannotBePicturedIn,
        "Diese Version kann keine Bilder der Bildschirme zeigen.",
    ),
    (
        Key::ServiceRecordingIsNotAvailableInThis,
        "In dieser Version sind Aufnahmen nicht verfügbar.",
    ),
    (
        Key::ServiceStreamingIsNotAvailableInThis,
        "In dieser Version ist Streaming nicht verfügbar.",
    ),
    (
        Key::ServiceRecoveryIsNotAvailableInThis,
        "In dieser Version ist die Rettung nicht verfügbar.",
    ),
    (
        Key::ServiceAudioIsNotAvailableInThis,
        "In dieser Version ist Audio nicht verfügbar.",
    ),
    (
        Key::ServiceProjectorsAreNotAvailableInThis,
        "In dieser Version gibt es keine Projektoren.",
    ),
    (
        Key::ServiceEffectPresetsCannotBeExportedOr,
        "In dieser Version lassen sich Effekt-Presets nicht exportieren oder importieren.",
    ),
    (
        Key::ServiceChoosingARecordingsFolderIsNot,
        "In dieser Version lässt sich kein Aufnahmeordner wählen.",
    ),
    (
        Key::ServiceSettingsAreNotSavedInThis,
        "In dieser Sitzung werden Einstellungen nicht gespeichert und lassen sich daher \
         nicht exportieren, importieren oder zurücksetzen.",
    ),
    (
        Key::ServiceNoStreamRunsSetADelay,
        "Es läuft kein Stream: Stellen Sie vor dem Start ein Delay ein, um ihn von Anfang \
         an zu schützen.",
    ),
    (
        Key::ServiceTheDelayNeedsMoreThanItsLimitOnDisk,
        "Das Delay braucht {needed}\u{a0}GB Speicherplatz, mehr als sein Limit von \
         {most}\u{a0}GB: Wählen Sie ein kürzeres Delay oder erhöhen Sie das Limit in den \
         Einstellungen auf der Seite „Sofort-Delay“.",
    ),
    (
        Key::ServiceTheDelayNeedsMoreThanItsLimitOfMemory,
        "Das Delay braucht {needed}\u{a0}MB Arbeitsspeicher, mehr als sein Limit von \
         {most}\u{a0}MB: Wählen Sie in den Einstellungen auf der Seite „Sofort-Delay“ ein \
         kürzeres Delay, ein höheres Limit oder den Datenträger.",
    ),
    (
        Key::ServiceDisplayCaptureIsNotAvailableOn,
        "Auf diesem System lassen sich Bildschirme noch nicht aufnehmen.",
    ),
    (
        Key::ServiceRecordingIsNotAvailableOnThis,
        "Auf diesem System sind Aufnahmen noch nicht verfügbar.",
    ),
    (
        Key::ServiceThisBuildRecordsThePcCanvas,
        "Diese Version nimmt nur die PC-Leinwand auf.",
    ),
    (
        Key::ServiceThisBuildRecordsEveryAudioTrack,
        "Diese Version nimmt alle Audiospuren auf; wählen Sie auf der Seite „Aufnahme“ \
         „Alle Spuren“.",
    ),
    (
        Key::ServiceThisEncoderRecordsThePcCanvas,
        "Dieser Encoder nimmt nur die PC-Leinwand auf.",
    ),
    (
        Key::ServiceThisEncoderRecordsMp4Only,
        "Dieser Encoder nimmt nur MP4 auf.",
    ),
    (Key::ServiceThisCannotBeDoneHere, "das geht hier nicht"),
    (
        Key::ServiceNotImplementedOnThisPlatform,
        "auf diesem System noch nicht verfügbar: {what}",
    ),
    (
        Key::ServiceStorageFailed,
        "das Speichern ist gescheitert: {error}",
    ),
    (
        Key::ServiceCouldNotReadTheSavedAppearance,
        "Das gespeicherte Aussehen konnte nicht gelesen werden, daher gelten die \
         Standardwerte: {error}.",
    ),
    (
        Key::ServiceOperationCancelled,
        "der Vorgang wurde abgebrochen",
    ),
    (
        Key::ServiceDisplayCaptureNeedsANewerWindows,
        "Die Bildschirmaufnahme braucht ein neueres Windows.",
    ),
    (
        Key::ServiceARecordingThreadFailed,
        "Die Aufnahme wurde durch eine interne Panne unterbrochen.",
    ),
    (
        Key::ServiceTheRecordingHasNotStartedYet,
        "Die Aufnahme hat noch nicht begonnen; versuchen Sie es gleich noch einmal.",
    ),
    (
        Key::ServiceTheRecordingCouldNotResume,
        "Die Aufnahme konnte nicht fortgesetzt werden.",
    ),
    (
        Key::ServiceNoDisplayToRecord,
        "Kein Bildschirm zum Aufnehmen.",
    ),
    (
        Key::ServiceTheCanvasCouldNotBeMade,
        "Die Leinwand konnte nicht erstellt werden.",
    ),
    (
        Key::ServiceTheFolderMayNotBeWritten,
        "Der Ordner ist nicht beschreibbar.",
    ),
    (Key::ServiceTheDiskIsFull, "Der Datenträger ist voll."),
    (
        Key::ServiceTheFileCouldNotBeCreated,
        "Die Datei konnte nicht angelegt werden.",
    ),
    (
        Key::ServiceTheDisplayCaptureFailed,
        "Die Bildschirmaufnahme wurde unterbrochen.",
    ),
    (
        Key::ServiceTheEncoderCouldNotStart,
        "Der Encoder konnte nicht starten.",
    ),
    (
        Key::ServiceOneEncoderMoreCouldNotStart,
        "Der Encoder konnte nicht starten: Schließen Sie andere Apps, die aufnehmen oder \
         streamen, oder schalten Sie eine nicht benötigte Leinwand aus und versuchen Sie \
         es erneut.",
    ),
    (
        Key::ServiceTheEncoderCouldNotOpen,
        "Der Encoder ließ sich nicht öffnen.",
    ),
    (
        Key::ServiceTheFileCouldNotBeWritten,
        "Die Datei konnte nicht geschrieben werden.",
    ),
    (
        Key::ServiceTheThreadsCouldNotStart,
        "Die internen Threads konnten nicht starten.",
    ),
    (
        Key::ServiceTheSettingsAreNotValid,
        "Die Einstellungen stimmen nicht.",
    ),
    (
        Key::ServiceTheNameHasAnotherFileType,
        "Der Name hat einen anderen Dateityp.",
    ),
    (
        Key::ServicePrimaryDisplayAtFps,
        "Hauptbildschirm, {size} mit {fps}\u{a0}FPS, {codec} ({encoder}).",
    ),
    (
        Key::ServiceTheActiveSceneAtFps,
        "Die aktive Szene, {size} mit {fps}\u{a0}FPS, {codec} ({encoder}).",
    ),
    (Key::ServiceSoftware, "Software"),
    (
        Key::ServiceCannotHoldSound,
        "{container} unterstützt keinen Ton in {codec}.",
    ),
    (
        Key::ServiceCannotHoldVideo,
        "{container} unterstützt kein Video in {codec}.",
    ),
    (
        Key::ServiceTheRecordingCouldNotStart,
        "Die Aufnahme konnte nicht starten.",
    ),
    (
        Key::ServicePauseIsNotAvailableWhileLive,
        "Während eines Streams ist keine Pause möglich.",
    ),
    (
        Key::ServiceTheSceneShowsNothingTheRecording,
        "Die Szene zeigt nichts: Die Aufnahme ist schwarz.",
    ),
    (
        Key::ServiceNoSourceOfTheSceneIs,
        "Noch wird keine Quelle der Szene gezeichnet: Die Aufnahme ist schwarz.",
    ),
    (
        Key::ServiceTheVendorsEncoderGaveWayToMicrosofts,
        "Der Encoder der Grafikkarte von {vendor} ließ sich nicht öffnen: Stattdessen \
         läuft der H.264-Software-Encoder.",
    ),
    (
        Key::ServiceTheVendorsEncoderGaveWayToAv1,
        "Der Encoder der Grafikkarte von {vendor} ließ sich nicht öffnen: Stattdessen \
         läuft der AV1-Software-Encoder.",
    ),
    (
        Key::ServiceTheChosenCardIsNotThere,
        "Die in den Einstellungen gewählte Grafikkarte ist nicht da: Stattdessen gilt die \
         automatische Wahl.",
    ),
    (
        Key::ServiceTheCardsEncoderGaveWayToMicrosofts,
        "Der Encoder der Grafikkarte ließ sich nicht öffnen: Stattdessen läuft der \
         H.264-Software-Encoder.",
    ),
    (
        Key::ServiceTheCardsEncoderGaveWayToAv1,
        "Der Encoder der Grafikkarte ließ sich nicht öffnen: Stattdessen läuft der \
         AV1-Software-Encoder.",
    ),
    (
        Key::ServiceMicrosoftsEncoderGaveWayToAv1,
        "Der H.264-Software-Encoder ließ sich nicht öffnen: Stattdessen läuft der \
         AV1-Software-Encoder.",
    ),
    (
        Key::ServiceRecordingOnTheStreamEncoderThe,
        "Aufnahme mit dem Encoder des Streams: Die Datei erhält die gestreamten Pakete.",
    ),
    (
        Key::ServiceRecordingInVp9OnAnEncoder,
        "Aufnahme in VP9 mit eigenem Encoder.",
    ),
    (
        Key::ServiceVp9HasNoWorkingEncoderOn,
        "Für VP9 läuft auf diesem Computer kein Encoder: Aufnahme im üblichen Codec.",
    ),
    (
        Key::ServiceNoVp9EncoderWorksHere,
        "Hier läuft kein VP9-Encoder.",
    ),
    (
        Key::ServiceRecordingInAv1OnAnEncoder,
        "Aufnahme in AV1 mit eigenem Encoder.",
    ),
    (
        Key::ServiceAv1HasNoWorkingEncoderOn,
        "Für AV1 läuft auf diesem Computer kein Encoder: Aufnahme im üblichen Codec.",
    ),
    (
        Key::ServiceNoAv1EncoderWorksHere,
        "Hier läuft kein AV1-Encoder.",
    ),
    (
        Key::ServiceNoSceneIsOnAirOn,
        "Auf dieser Leinwand ist keine Szene auf Sendung: Fügen Sie zuerst eine Szene \
         hinzu.",
    ),
    (
        Key::ServiceTheEncoderRefusesASetting,
        "Der Encoder lehnt eine Einstellung ab.",
    ),
    (
        Key::Service1SourceOfTheSceneIs,
        "1\u{a0}Quelle der Szene wird nicht gezeichnet.",
    ),
    (
        Key::ServiceSourcesOfTheSceneAreNot,
        "{count}\u{a0}Quellen der Szene werden nicht gezeichnet.",
    ),
    (
        Key::ServiceRecordingWithoutSoundNoAudioOn,
        "Aufnahme ohne Ton: Dieses System hat kein Audio.",
    ),
    (
        Key::ServiceRecordingWithoutSoundAudioDidNot,
        "Aufnahme ohne Ton: Audio ist nicht gestartet.",
    ),
    (
        Key::ServiceRecordingWithoutSoundAudioIsStill,
        "Aufnahme ohne Ton: Audio startet noch.",
    ),
    (
        Key::ServiceRecordingWithoutSoundAudioHasStopped,
        "Aufnahme ohne Ton: Audio wurde beendet.",
    ),
    (
        Key::ServiceRecordingWithoutSoundTheRoutingIs,
        "Aufnahme ohne Ton: Das Routing stimmt nicht.",
    ),
    (
        Key::ServiceRecordingWithoutSoundTheTracksFailed,
        "Aufnahme ohne Ton: Die Spuren konnten nicht gemischt werden.",
    ),
    (
        Key::ServiceARecordingIsAlreadyStartingRunning,
        "eine Aufnahme startet, läuft oder endet schon",
    ),
    (
        Key::ServiceNothingIsBeingRecorded,
        "es wird nichts aufgenommen",
    ),
    (Key::ServiceTheFileAlreadyExists, "die Datei gibt es schon"),
    (
        Key::ServiceThisRecordingCannotBePaused,
        "Diese Aufnahme lässt sich nicht pausieren.",
    ),
    (
        Key::ServiceTheRecordingEndedWithAnError,
        "Die Aufnahme wurde vorzeitig beendet; die Datei bleibt erhalten.",
    ),
    (
        Key::ServiceNothingWasRecordedStopped,
        "Nichts aufgenommen: vor dem ersten Bild beendet.",
    ),
    (
        Key::ServiceEveryNameIsTakenTryAgain,
        "Alle Namen sind vergeben; versuchen Sie es erneut.",
    ),
    (
        Key::ServiceTheCanvasIsNotRecorded,
        "Die Leinwand {name} wird nicht aufgenommen: {error}",
    ),
    (
        Key::ServiceCouldNotStartRecording,
        "Die Aufnahme konnte nicht starten: {error}",
    ),
    (
        Key::ServiceCouldNotStopRecording,
        "Die Aufnahme konnte nicht beendet werden: {reason}",
    ),
    (
        Key::ServiceTheRecordingStoppedBecauseItsFile,
        "Die Aufnahme endete, weil ihre Datei nicht geschrieben werden konnte.",
    ),
    (
        Key::ServiceTheRecordingStoppedBecauseItsFileCould,
        "Die Aufnahme endete, weil ihre Datei nicht geschrieben werden konnte; das \
         Aufgenommene bleibt erhalten.",
    ),
    (
        Key::ServiceTheRecordingStoppedBecauseItsDisk,
        "Die Aufnahme endete, weil ihr Datenträger keine Daten mehr annahm, damit der \
         Stream weiterlaufen konnte; das Aufgenommene bleibt erhalten.",
    ),
    (
        Key::ServiceTheRecordingStoppedBecauseTheCapture,
        "Die Aufnahme endete, weil Bildaufnahme oder Encoder ausfiel; das Aufgenommene \
         bleibt erhalten.",
    ),
    (
        Key::ServiceTheRecordingHasNoFrameYet,
        "die Aufnahme hat noch kein Bild",
    ),
    (
        Key::ServiceTheRecordingIsPausedAlready,
        "die Aufnahme ist schon pausiert",
    ),
    (
        Key::ServiceTheRecordingIsNotPaused,
        "die Aufnahme ist nicht pausiert",
    ),
    (
        Key::ServiceTheTimeCannotBePlacedOn,
        "dieser Zeitpunkt fällt auf kein Bild",
    ),
    (
        Key::ServiceTheRecordingFolderIsNotKnown,
        "Der Ordner der Aufnahme ist nicht bekannt.",
    ),
    (
        Key::ServiceTheChannelsCouldNotBeRead,
        "Die Kanäle konnten nicht gelesen werden.",
    ),
    (
        Key::ServiceTheStreamCouldNotStart,
        "Der Stream konnte nicht starten.",
    ),
    (
        Key::ServiceResumeTheRecordingBeforeGoingLive,
        "Setzen Sie die Aufnahme fort, bevor Sie live gehen.",
    ),
    (
        Key::ServiceTheChannelCouldNotBeConnected,
        "Der Kanal konnte nicht neu verbunden werden.",
    ),
    (
        Key::ServiceTheRelaySettingsCouldNotBe,
        "Die Einstellungen des Relays konnten nicht gelesen werden.",
    ),
    (
        Key::ServiceThatChannelIsAlreadyOn,
        "Dieser Kanal ist schon an.",
    ),
    (
        Key::ServiceThatChannelIsNotPartOf,
        "Dieser Kanal gehört nicht zu diesem Stream; er kommt beim nächsten Stream dazu.",
    ),
    (
        Key::ServiceTheChannelCouldNotBeStopped,
        "Der Kanal konnte nicht beendet werden: Beenden Sie den Stream, um ihn zu stoppen.",
    ),
    (
        Key::ServiceTheStreamGoesThroughYourRelay,
        "Der Stream läuft über Ihr Relay: Schalten Sie seine Kanäle dort ein oder aus.",
    ),
    (
        Key::ServiceCouldNotGoLive,
        "Live gehen war nicht möglich: {error}",
    ),
    (
        Key::ServiceAStreamIsAlreadyStartingRunning,
        "ein Stream startet, läuft oder endet schon",
    ),
    (Key::ServiceNoStreamIsRunning, "es läuft kein Stream"),
    (
        Key::ServiceTurnOnAChannelFirst,
        "Schalten Sie zuerst einen Kanal ein.",
    ),
    (
        Key::ServiceAddASceneFirst,
        "Fügen Sie zuerst eine Szene hinzu.",
    ),
    (
        Key::ServiceThatChannelHasNotFailed,
        "Dieser Kanal ist nicht ausgefallen.",
    ),
    (
        Key::ServiceThisStreamCannotStopOrStart,
        "In diesem Stream lässt sich kein einzelner Kanal starten oder beenden.",
    ),
    (
        Key::ServiceTheStreamStoppedBecauseTheCapture,
        "Der Stream endete, weil Bildaufnahme oder Encoder ausfiel.",
    ),
    (
        Key::ServiceTheCanvasCannotStream,
        "Die Leinwand {name} kann nicht streamen: {reason}.",
    ),
    (
        Key::ServiceItsStreamCouldNotStart,
        "ihr Stream konnte nicht starten",
    ),
    (
        Key::ServiceTheChosenCanvasNoLongerExists,
        "die gewählte Leinwand gibt es nicht mehr",
    ),
    (
        Key::ServiceTheChosenCanvasIsTurnedOff,
        "die gewählte Leinwand ist unter Einstellungen > Video ausgeschaltet",
    ),
    (
        Key::ServiceThisBuildComposesOneCanvasOnly,
        "diese Version setzt nur eine Leinwand zusammen",
    ),
    (
        Key::ServiceTheCanvasesCouldNotBeRead,
        "die Leinwände konnten nicht gelesen werden",
    ),
    (Key::ServiceTooManyCanvases, "zu viele Leinwände"),
    (
        Key::ServiceThisEncoderCannotChangeItsBitrate,
        "Dieser Encoder kann seine Bitrate beim Aufnehmen nicht ändern und daher nicht \
         zugleich streamen.",
    ),
    (
        Key::ServiceTheEncoderCouldNotChangeIts,
        "Der Encoder konnte seine Bitrate nicht ändern.",
    ),
    (
        Key::ServiceTheProgramPipelineHasEnded,
        "Das Programm wurde beendet.",
    ),
    (
        Key::ServiceTheProgramPipelineEnded,
        "das Programm wurde beendet",
    ),
    (
        Key::ServiceARecordingIsAlreadyRunning,
        "eine Aufnahme läuft schon",
    ),
    (
        Key::ServiceAStreamIsAlreadyRunning,
        "ein Stream läuft schon",
    ),
    (
        Key::ServiceARecordingCannotPauseWhileLive,
        "eine Aufnahme lässt sich während eines Streams nicht pausieren",
    ),
    (
        Key::ServiceTheRecordingIsPaused,
        "die Aufnahme ist pausiert",
    ),
    (
        Key::ServiceTheDelayIsFixedWhileThe,
        "Das Delay steht fest, solange der Stream läuft: Beenden Sie den Stream, um es zu \
         ändern.",
    ),
    (
        Key::ServiceTheStreamStartedWithoutADelay,
        "Der Stream hat ohne Delay begonnen: Beenden Sie ihn, stellen Sie das Delay ein \
         und gehen Sie erneut live.",
    ),
    (
        Key::ServiceEmergencyProtectionHoldsEveryChannelBack,
        "Der Notfallschutz hält alle Kanäle zurück: Gehen Sie zuerst zurück zu live oder \
         stellen Sie ein Delay für alle ein.",
    ),
    (
        Key::ServiceYourRelayGivesAllItsChannels,
        "Ihr Relay gibt all seinen Kanälen dasselbe Delay: Stellen Sie es für alle ein.",
    ),
    (
        Key::ServiceThisChannelIsFinishingWhatIt,
        "Dieser Kanal sendet noch, was er zurückhält: Sein Delay lässt sich nicht mehr \
         ändern.",
    ),
    (
        Key::ServiceThisChannelIsNoLongerIn,
        "Dieser Kanal ist nicht mehr in Ihrer Liste.",
    ),
    (
        Key::ServiceTooManyChannelsToGiveEach,
        "Zu viele Kanäle, um jedem ein eigenes Delay zu geben.",
    ),
    (
        Key::ServiceTheDelaySettingCouldNotBe,
        "Die Delay-Einstellung konnte nicht gelesen oder gespeichert werden.",
    ),
    (
        Key::ServiceTheStorageSettingsOfTheDelay,
        "Die Einstellungen zur Speicherung des Delays konnten nicht gelesen werden.",
    ),
    (
        Key::ServiceTheStreamEndedBecauseEveryChannel,
        "Der Stream endete, weil alle Kanäle ausgefallen waren.",
    ),
    (
        Key::ServiceThisStreamIsNotDelayed,
        "Dieser Stream hat kein Delay.",
    ),
    (
        Key::ServiceTheStreamIsStartingChangeThe,
        "Der Stream startet: Ändern Sie das Delay, sobald er läuft.",
    ),
    (
        Key::ServiceThisStreamCannotBeDelayedWhile,
        "Dieser Stream lässt sich im Betrieb nicht verzögern: Beenden Sie ihn, stellen Sie \
         das Delay ein und gehen Sie erneut live.",
    ),
    (
        Key::ServiceTheStreamIsFinishingWhatIt,
        "Der Stream sendet noch, was er zurückhält: Das Delay lässt sich nicht mehr \
         ändern.",
    ),
    (
        Key::ServiceTheDelayCouldNotStart,
        "Das Delay konnte nicht starten.",
    ),
    (
        Key::ServiceNoFolderCanHoldTheDelay,
        "Kein Ordner kann das Delay aufnehmen: Wählen Sie in den Einstellungen auf der \
         Seite „Sofort-Delay“ einen.",
    ),
    (
        Key::ServiceTheFolderForTheDelayCould,
        "Der Ordner für das Delay konnte nicht gelesen werden.",
    ),
    (
        Key::ServiceTheDelayNeedsGbOnDisk,
        "Das Delay braucht {needed}\u{a0}GB Speicherplatz, frei sind {available}\u{a0}GB: \
         Wählen Sie in den Einstellungen auf der Seite „Sofort-Delay“ ein kürzeres Delay \
         oder einen anderen Ordner.",
    ),
    (
        Key::ServiceTheDelayIsTooLongFor,
        "Das Delay ist zu lang für seine Datei.",
    ),
    (
        Key::ServiceMarksAreForADelayedStream,
        "Markierungen gibt es nur für einen verzögerten Stream: Gehen Sie mit einem Delay \
         live und markieren Sie dann, was Sie spielen.",
    ),
    (
        Key::ServiceTheReplayBufferIsOff,
        "Der Replay-Puffer ist aus.",
    ),
    (
        Key::ServiceTheReplayBufferHoldsNothingYet,
        "Der Replay-Puffer ist noch leer: Nehmen Sie zuerst auf, gehen Sie live oder \
         halten Sie Clips bereit.",
    ),
    (
        Key::ServiceTheReplayBufferKeepsTheCanvas,
        "Der Replay-Puffer enthält nur die Leinwand {name}: Nehmen Sie diese Leinwand \
         zuerst auf oder streamen Sie sie.",
    ),
    (
        Key::ServiceTheReplayBufferHoldsNothingTo,
        "Der Replay-Puffer enthält noch nichts zum Speichern.",
    ),
    (
        Key::ServiceThereIsNotEnoughFreeDisk,
        "Für das Replay ist nicht genug Speicherplatz frei.",
    ),
    (
        Key::ServiceTooManyReplaysHaveTheSame,
        "Zu viele Replays haben denselben Namen.",
    ),
    (
        Key::ServiceTheDiskFilledUpWhileThe,
        "Der Datenträger wurde beim Speichern des Replays voll, daher wurde es nicht \
         behalten: Schaffen Sie Platz und speichern Sie erneut.",
    ),
    (
        Key::ServiceTheClipSettingsCouldNotBeRead,
        "Die Einstellungen der Clips konnten nicht gelesen werden.",
    ),
    (
        Key::ServiceTheReplayCouldNotBeWritten,
        "Das Replay konnte nicht geschrieben werden.",
    ),
    (
        Key::ServiceThereIsNoProgramPictureTo,
        "Noch gibt es kein Bild des Programms zum Speichern: Es kommt aus der Vorschau der \
         PC-Leinwand. Schalten Sie diese ein und lassen Sie sie sichtbar.",
    ),
    (
        Key::ServiceTheProgramPictureCannotBeSaved,
        "Das Bild des Programms lässt sich nicht speichern.",
    ),
    (
        Key::ServiceThereIsNotEnoughFreeDiskSpace,
        "Für den Screenshot ist nicht genug Speicherplatz frei.",
    ),
    (
        Key::ServiceTheFrameCannotBeSavedAs,
        "Dieses Bild lässt sich nicht als Bilddatei speichern.",
    ),
    (
        Key::ServiceTooManyScreenshotsHaveTheSame,
        "Zu viele Screenshots haben denselben Namen.",
    ),
    (
        Key::ServiceTheImageCouldNotBeWritten,
        "Das Bild konnte nicht geschrieben werden.",
    ),
    (
        Key::ServiceTheFolderOrItsDriveIs,
        "Der Ordner oder sein Laufwerk ist nicht verfügbar.",
    ),
    (
        Key::ServiceTheFolderIsNotAvailable,
        "Der Ordner ist nicht verfügbar.",
    ),
    (
        Key::ServiceNoPermissionForTheFolder,
        "Keine Berechtigung für den Ordner.",
    ),
    (
        Key::ServiceWindowsProtectsThisFolder,
        "Windows schützt diesen Ordner.",
    ),
    (
        Key::ServiceFreeSpaceCouldNotBeRead,
        "Der freie Platz war nicht lesbar.",
    ),
    (
        Key::ServiceTheRecordingsCouldNotBeListed,
        "Die Aufnahmen konnten nicht aufgelistet werden: {reason}.",
    ),
    (
        Key::ServiceThisRecordingIsStillBeingWritten,
        "Diese Aufnahme wird noch geschrieben.",
    ),
    (
        Key::ServiceThisRecordingCannotBeConvertedTo,
        "Diese Aufnahme lässt sich nicht in dieses Format umwandeln.",
    ),
    (
        Key::ServiceThisRecordingFormatCannotBeConverted,
        "Das Format dieser Aufnahme lässt sich nicht umwandeln.",
    ),
    (
        Key::ServiceTheRecordingIsNotCompleteRepair,
        "Die Aufnahme ist unvollständig; reparieren Sie sie zuerst.",
    ),
    (
        Key::ServiceTheRecordingHasAGapAnd,
        "Die Aufnahme hat eine Lücke und lässt sich nicht umwandeln.",
    ),
    (
        Key::ServiceTheRecordingCouldNotBeRead,
        "Die Aufnahme konnte nicht gelesen werden.",
    ),
    (
        Key::ServiceTooManyConvertedCopiesHaveThe,
        "Zu viele umgewandelte Kopien haben denselben Namen.",
    ),
    (
        Key::ServiceTheConversionWasCancelled,
        "Die Umwandlung wurde abgebrochen.",
    ),
    (
        Key::ServiceTheRecordingChangedTryAgain,
        "Die Aufnahme hat sich geändert; versuchen Sie es erneut.",
    ),
    (
        Key::ServiceTheConvertedFileCouldNotBe,
        "Die umgewandelte Datei konnte nicht geschrieben werden.",
    ),
    (
        Key::ServiceEditOtherSettings,
        "Dieses Video wurde mit anderen Einstellungen als den jetzigen encodiert.",
    ),
    (
        Key::ServiceEditNotHere,
        "Auf diesem System lassen sich Bilder noch nicht neu encodieren.",
    ),
    (
        Key::ServiceEditNoEncoder,
        "Der Encoder konnte die Bilder nicht neu encodieren.",
    ),
    (
        Key::ServiceEditHdr,
        "Ein HDR-Video lässt sich nur an einem Keyframe schneiden.",
    ),
    (
        Key::ServiceEditAlreadyTall,
        "Dieses Video ist schon im Hochformat.",
    ),
    (
        Key::ServiceEditOtherPictures,
        "Die Bilder dieses Videos konnten nicht einzeln gelesen werden.",
    ),
    (
        Key::ServiceThereIsNotEnoughFreeDiskSpaceTo,
        "Zum Umwandeln der Aufnahme ist nicht genug Speicherplatz frei.",
    ),
    (
        Key::ServiceFreeSpaceFellUnderTheStop,
        "Der freie Platz fiel unter die Stopp-Schwelle. Die Umwandlung wurde daher beendet \
         und ihre unfertige Kopie entfernt; die Aufnahme ist unverändert.",
    ),
    (
        Key::ServiceThereIsNotEnoughFreeDiskSpaceToExport,
        "Zum Exportieren der Einzelspuren ist nicht genug Speicherplatz frei.",
    ),
    (
        Key::ServiceFreeSpaceFellUnderTheStopLevel,
        "Der freie Platz fiel unter die Stopp-Schwelle. Der Export wurde daher beendet und \
         seine unfertigen Dateien entfernt; die Aufnahme ist unverändert.",
    ),
    (
        Key::ServiceOpenRecordCannotDecodeTracksYet,
        "Open Record kann Spuren in {codec} noch nicht decodieren.",
    ),
    (
        Key::ServiceThisTrackCannotBeDecoded,
        "Diese Spur in {codec} lässt sich nicht decodieren: {what}.",
    ),
    (
        Key::ServiceThisRecordingFormatCannotBeRead,
        "Das Format dieser Aufnahme lässt sich nicht für den Export lesen.",
    ),
    (
        Key::ServiceTheRecordingHasNoAudioTrack,
        "Die Aufnahme hat keine Audiospur.",
    ),
    (
        Key::ServiceNoAudioTrackCanBeExported,
        "Keine Audiospur lässt sich exportieren: {reason}",
    ),
    (
        Key::ServiceTooManyStemFoldersHaveThe,
        "Zu viele Ordner mit Einzelspuren haben denselben Namen.",
    ),
    (
        Key::ServiceTheExportWasCancelled,
        "Der Export wurde abgebrochen.",
    ),
    (
        Key::ServiceATrackCouldNotBeDecoded,
        "Eine Spur konnte nicht decodiert werden.",
    ),
    (
        Key::ServiceTheStemsCouldNotBeWritten,
        "Die Einzelspuren konnten nicht geschrieben werden.",
    ),
    (
        Key::ServiceMovingFilesToTheTrashIs,
        "Auf {system} lassen sich Dateien noch nicht in den Papierkorb verschieben.",
    ),
    (
        Key::ServiceTheFileIsNoLongerThere,
        "Die Datei ist nicht mehr da.",
    ),
    (Key::ServiceTheFileWasKept, "Die Datei wurde behalten."),
    (
        Key::ServiceThisDriveHasNoRecycleBin,
        "Dieses Laufwerk hat keinen Papierkorb, daher löscht Open Record die Datei nicht. \
         Löschen Sie sie selbst, wenn sie weg soll.",
    ),
    (
        Key::ServiceTheRecycleBinOfThisDrive,
        "Der Papierkorb dieses Laufwerks entfernt Dateien sofort, daher löscht Open Record \
         die Datei nicht. Löschen Sie sie selbst, wenn sie weg soll.",
    ),
    (
        Key::ServiceTheFileIsLargerThanThe,
        "Die Datei ist zu groß für den Papierkorb dieses Laufwerks, daher löscht Open \
         Record sie nicht. Löschen Sie sie selbst, wenn sie weg soll.",
    ),
    (
        Key::ServiceThisFileCannotGoToThe,
        "Diese Datei kann nicht in den Papierkorb, daher löscht Open Record sie nicht. \
         Löschen Sie sie selbst, wenn sie weg soll.",
    ),
    (
        Key::ServiceTheSystemRemovedTheFileFor,
        "Das System hat die Datei endgültig gelöscht, statt sie in den Papierkorb zu \
         verschieben.",
    ),
    (
        Key::ServiceTheSystemDidNotMoveThe,
        "Das System hat die Datei nicht verschoben. Vielleicht hat ein anderes Programm \
         sie geöffnet.",
    ),
    (
        Key::ServiceAnotherRecoveryStepIsStillRunning,
        "ein anderer Rettungsschritt läuft noch",
    ),
    (
        Key::ServiceTheRecordingFileIsMissing,
        "die Datei der Aufnahme fehlt",
    ),
    (
        Key::ServiceTheRecordingFileCouldNotBe,
        "die Datei der Aufnahme konnte nicht gelesen werden",
    ),
    (Key::ServiceTheFileIsEmpty, "die Datei ist leer"),
    (
        Key::ServiceTheFileEndsBeforeItsHeader,
        "die Datei endet, bevor ihr Kopf vollständig geschrieben war",
    ),
    (
        Key::ServiceTheFileHeaderIsDamaged,
        "der Kopf der Datei ist beschädigt",
    ),
    (
        Key::ServiceTheFileIsNotAFragmented,
        "die Datei ist keine fragmentierte Aufnahme",
    ),
    (
        Key::ServiceTheFileIsAClassicMp4,
        "die Datei ist ein klassisches MP4 oder MOV, dessen Index erst am Schluss \
         geschrieben wird, und dieser Index wurde nie geschrieben",
    ),
    (
        Key::ServiceNoFragmentWasCompletelyWritten,
        "kein Fragment wurde vollständig geschrieben",
    ),
    (
        Key::ServiceTheRecordingUsesAFormatRecovery,
        "die Aufnahme nutzt ein Format, das die Rettung nicht beherrscht",
    ),
    (
        Key::ServiceItIsCompleteAndWasStopped,
        "sie ist vollständig und wurde sauber beendet",
    ),
    (
        Key::ServiceItIsNotAnOpenRecord,
        "das ist keine Aufnahme von Open Record",
    ),
    (
        Key::ServiceItDoesNotReadAsComplete,
        "sie ist nicht mehr als vollständig lesbar",
    ),
    (
        Key::ServiceNotEnoughFreeSpace,
        "nicht genug Speicherplatz frei",
    ),
    (
        Key::ServiceTheCopyDoesNotMatchThe,
        "die Kopie „{copy}“ stimmt nicht mit der Aufnahme überein",
    ),
    (
        Key::ServiceTheCopyCouldNotBeChecked,
        "die Kopie „{copy}“ konnte nicht geprüft werden: {error}",
    ),
    (
        Key::ServiceTheCopyWasNotChecked,
        "die Kopie „{copy}“ wurde nicht geprüft",
    ),
    (
        Key::ServiceTheFolderCouldNotBeRead,
        "der Ordner „{folder}“ konnte nicht gelesen werden ({error})",
    ),
    (
        Key::ServiceTheFolderCouldNotBeReadNamed,
        "der Ordner konnte nicht gelesen werden",
    ),
    (Key::ServicePermissionDenied, "Zugriff verweigert"),
    (
        Key::ServiceThisRecordingIsNoLongerListed,
        "diese Aufnahme ist nicht mehr aufgelistet; prüfen Sie die Liste erneut",
    ),
    (
        Key::ServiceThisRecordingCannotBeRepaired,
        "diese Aufnahme lässt sich nicht reparieren",
    ),
    (
        Key::ServiceThisRecordingWasAlreadyRepaired,
        "diese Aufnahme wurde schon repariert",
    ),
    (
        Key::ServiceTheOriginalCanOnlyBeRemoved,
        "das Original lässt sich erst nach einer geprüften Reparatur entfernen",
    ),
    (
        Key::ServiceTheQuestionNoLongerMatchesThe,
        "die Rückfrage passt nicht mehr zur Kopie; bestätigen Sie erneut",
    ),
    (Key::ServiceItIsBeingRecorded, "sie wird gerade aufgenommen"),
    (
        Key::ServiceOnlyACompleteRecordingCanBe,
        "nur eine vollständige Aufnahme lässt sich unverändert behalten",
    ),
    (
        Key::ServiceThisRecordingWasAlreadyKeptAs,
        "diese Aufnahme wurde schon unverändert behalten",
    ),
    (
        Key::ServiceOnlyARecordingNothingCanBe,
        "nur eine Aufnahme, aus der nichts zu retten ist, lässt sich aussortieren",
    ),
    (
        Key::ServiceNoShorterPartOfItIs,
        "kein kürzerer Teil davon ist als gespeichert bestätigt",
    ),
    (Key::ServiceCanBeKept, "Lässt sich retten: {content}."),
    (
        Key::ServiceConfirmedAsSavedToDisk,
        "Sicher gespeichert: {duration}.",
    ),
    (
        Key::ServiceRepairedCopiesMadeEarlier,
        "Früher erstellte reparierte Kopien: {names}.",
    ),
    (
        Key::ServiceInFragments,
        "{duration} in {count}\u{a0}{count:Fragment|Fragmenten}, {size}",
    ),
    (
        Key::ServiceIn1Fragment,
        "{duration} in 1\u{a0}Fragment, {size}",
    ),
    (Key::ServiceBytes, "{count}\u{a0}Byte"),
    (Key::ServiceKb, "{count}\u{a0}KB"),
    (Key::ServiceMb, "{count}\u{a0}MB"),
    (Key::ServiceGb, "{count}\u{a0}GB"),
    (Key::ServiceTb, "{count}\u{a0}TB"),
    (
        Key::ServiceLostAtLeastFramesStillBeing,
        "Verloren: mindestens {duration}. Bilder, die beim Absturz noch encodiert wurden, \
         kamen nie in der Datei an.",
    ),
    (
        Key::ServiceLostAtLeastInTheLast,
        "Verloren: mindestens {duration}, in den letzten {size} der Datei. Bilder, die \
         beim Absturz noch encodiert wurden, kamen nie in der Datei an.",
    ),
    (
        Key::ServiceLostTheLastOfTheFile,
        "Verloren: die letzten {size} der Datei; wie lange sie dauerten, ist unbekannt. \
         Bilder, die beim Absturz noch encodiert wurden, kamen nie in der Datei an.",
    ),
    (
        Key::ServiceTheLastWereWrittenButNot,
        "Die letzten {duration} wurden geschrieben, aber nicht als gespeichert bestätigt; \
         nach einem Stromausfall können sie beschädigt sein.",
    ),
    (
        Key::ServiceTheFileLastsButItsJournal,
        "Die Datei dauert {found}, ihr Journal verzeichnet aber {expected}.",
    ),
    (
        Key::ServiceAnEarlierRepairWasInterruptedAnd,
        "Eine frühere Reparatur wurde unterbrochen und hinterließ 1\u{a0}unfertige Datei; \
         die nächste Reparatur entfernt sie.",
    ),
    (
        Key::ServiceAnEarlierRepairWasInterruptedAndLeft,
        "Eine frühere Reparatur wurde unterbrochen und hinterließ \
         {count}\u{a0}{count:unfertige Datei|unfertige Dateien}; die nächste Reparatur \
         entfernt sie.",
    ),
    (
        Key::ServiceTheFileCouldNotBeRead,
        "Die Datei konnte nicht gelesen werden ({cause}).",
    ),
    (
        Key::ServiceTheRecoveryJournalIsDamagedAnd,
        "Das Rettungsjournal ist beschädigt und wurde ignoriert; die Datei wurde für sich \
         geprüft.",
    ),
    (
        Key::ServiceTheRecoveryJournalCouldNotBe,
        "Das Rettungsjournal war nicht lesbar und wurde ignoriert; die Datei wurde für \
         sich geprüft.",
    ),
    (
        Key::ServicePartOfTheRecoveryJournalIs,
        "Ein Teil des Rettungsjournals ist beschädigt; nur die Einträge vor dem Schaden \
         wurden genutzt.",
    ),
    (
        Key::ServiceTheRecoveryJournalNamesADifferent,
        "Das Rettungsjournal nennt eine andere Datei und wurde ignoriert; die Datei wurde \
         für sich geprüft.",
    ),
    (
        Key::ServiceTheRecoveryJournalSaysMoreWas,
        "Laut Rettungsjournal wurde mehr gespeichert, als die Datei jetzt enthält; \
         vielleicht hat der Datenträger Daten verloren.",
    ),
    (
        Key::ServiceTheRecoveryJournalDoesNotMatch,
        "Das Rettungsjournal passt nicht zur Datei; die Datei wurde für sich geprüft.",
    ),
    (
        Key::ServiceTheRecordingWasStoppedCleanlyBut,
        "Die Aufnahme wurde sauber beendet, aber die Datei entspricht nicht mehr dem \
         Geschriebenen; vielleicht wurde sie seitdem gekürzt oder geändert.",
    ),
    (
        Key::ServiceThisFileChangedAFewSeconds,
        "Diese Datei hat sich vor wenigen Sekunden geändert; vielleicht läuft die Aufnahme \
         noch.",
    ),
    (
        Key::ServiceItWasDismissedEarlierButIt,
        "Sie wurde früher aussortiert, hat sich seitdem aber geändert oder lässt sich \
         jetzt retten und ist daher wieder aufgelistet.",
    ),
    (
        Key::ServiceANoteThatItWasDismissed,
        "Ein Vermerk, dass sie früher aussortiert wurde, war nicht lesbar, daher ist sie \
         wieder aufgelistet.",
    ),
    (
        Key::ServiceTheFileEndsInTheMiddle,
        "Die Datei endet mitten in einem Fragment: Die letzten {size} waren unvollständig.",
    ),
    (
        Key::ServiceTheFragmentIndexAtTheEnd,
        "Der Index der Fragmente am Ende der Datei ist beschädigt; seine {size} werden \
         nicht genutzt. Alle Fragmente davor sind vollständig.",
    ),
    (
        Key::ServiceThisRecordingShowsTheDisplay,
        "Diese Aufnahme zeigt den Bildschirm, nicht die Szene: Beenden Sie sie und nehmen \
         Sie erneut auf.",
    ),
    (
        Key::ServiceRecoveryNotRepairable,
        "„{name}“ lässt sich nicht reparieren oder prüfen: {reason}",
    ),
    (
        Key::ServiceRecoveryNothingConfirmed,
        "nichts in „{name}“ ist als gespeichert bestätigt; reparieren Sie stattdessen alle \
         vollständigen Fragmente",
    ),
    (
        Key::ServiceRecoveryChangedSinceScan,
        "„{name}“ hat sich seit der Prüfung geändert; prüfen Sie den Ordner erneut",
    ),
    (
        Key::ServiceRecoveryNoSpace,
        "nicht genug Platz: Die Kopie braucht mit Reserve {size}, frei sind {free}",
    ),
    (
        Key::ServiceRecoveryFreeSpaceUnknown,
        "der freie Platz des Ordners „{name}“ war nicht lesbar ({reason})",
    ),
    (
        Key::ServiceRecoveryNoCopyName,
        "alle Namen für eine reparierte Kopie von „{name}“ sind vergeben",
    ),
    (
        Key::ServiceRecoveryCancelled,
        "der Vorgang wurde abgebrochen",
    ),
    (
        Key::ServiceRecoveryNotACopy,
        "„{name}“ ist keine reparierte Kopie dieser Aufnahme",
    ),
    (
        Key::ServiceRecoveryCopyRemoved,
        "die Kopie „{name}“ war nach dem Schreiben nicht in Ordnung und wurde entfernt",
    ),
    (
        Key::ServiceRecoveryNotValidated,
        "„{name}“ wurde in dieser Sitzung nicht erfolgreich geprüft; prüfen Sie die Datei \
         zuerst",
    ),
    (
        Key::ServiceRecoveryChangedSinceCheck,
        "„{name}“ hat sich seit der Prüfung geändert; prüfen Sie die Datei erneut",
    ),
    (
        Key::ServiceRecoveryMayStillRecord,
        "„{name}“ hat sich vor wenigen Sekunden geändert und wird vielleicht noch \
         aufgenommen; es wurde nichts entfernt",
    ),
    (
        Key::ServiceRecoveryNotDismissable,
        "„{name}“ lässt sich nicht aussortieren: {reason}",
    ),
    (
        Key::ServiceRecoveryDismissUnsupported,
        "Aufnahmen lassen sich hier nicht aussortieren",
    ),
    (
        Key::ServiceRecoveryFileFailed,
        "„{name}“ konnte nicht gelesen, geschrieben oder entfernt werden ({reason})",
    ),
    (
        Key::ServiceRecoveryFileHeld,
        "„{name}“ ist in einem anderen Programm geöffnet; schließen Sie die Datei dort und \
         versuchen Sie es erneut",
    ),
    (
        Key::ServiceRecoveryFileGone,
        "„{name}“ ist nicht mehr da; prüfen Sie den Ordner erneut",
    ),
    (
        Key::ServiceRecoveryNoRoomFor,
        "auf dem Datenträger ist kein Platz mehr für „{name}“; schaffen Sie Platz und \
         versuchen Sie es erneut",
    ),
    (
        Key::ServiceRecoveryAnotherProgram,
        "Ein anderes Programm hat diese Datei geöffnet.",
    ),
    (
        Key::ServiceRecoveryFolderGone,
        "der gewählte Aufnahmeordner wurde nicht gefunden; schließen Sie sein Laufwerk an \
         und prüfen Sie erneut",
    ),
    (
        Key::ServiceRecoveryIsWhole,
        "sie ist vollständig, wurde aber nicht sauber beendet",
    ),
    (
        Key::ServiceRecoveryIsPart,
        "ein Teil davon lässt sich retten",
    ),
    (
        Key::ServiceRecoveryIsLost,
        "es lässt sich nichts retten: {reason}",
    ),
    (
        Key::ServiceRecoveryIsNewer,
        "sie wurde mit einer neueren Version von Open Record aufgenommen (Journalversion \
         {version})",
    ),
    (
        Key::ServiceRecoveryDamaged,
        "Fragment {fragment} ist beschädigt ({reason}); es und alles danach, {size}, ist \
         nicht nutzbar.",
    ),
    (
        Key::ServiceRecoveryBlank,
        "Die Datei ist leer, wo das nächste Fragment beginnen sollte; die letzten {size} \
         sind nicht nutzbar.",
    ),
    (
        Key::ServiceRecoveryTrackSkips,
        "Spur {track} überspringt {duration} bei Fragment {fragment}.",
    ),
    (
        Key::ServiceRecoveryTrackGoesBack,
        "Spur {track} geht bei Fragment {fragment} um {duration} zurück.",
    ),
    (
        Key::ServiceRecoveryMoreJumps,
        "Die Zeitachse springt noch {count}-mal.",
    ),
    (
        Key::ServiceRecoveryBoxSize,
        "ein Block hat eine unmögliche Größe",
    ),
    (
        Key::ServiceRecoveryUnexpectedBox,
        "es enthält einen Block, der dort nicht hingehört",
    ),
    (
        Key::ServiceRecoveryHeaderTooLarge,
        "sein Kopf ist viel größer, als eine Aufnahme ihn schreibt",
    ),
    (
        Key::ServiceRecoveryOutOfSequence,
        "seine Nummer folgt nicht auf das vorige Fragment",
    ),
    (
        Key::ServiceRecoveryUnknownTrack,
        "es nennt eine Spur, die die Datei nicht angibt",
    ),
    (
        Key::ServiceRecoveryMalformedHeader,
        "sein Kopf ist falsch aufgebaut",
    ),
    (
        Key::ServiceRecoveryDataLayout,
        "seine Daten passen nicht zu seinem Kopf",
    ),
    (
        Key::ServiceRecoveryChecksum,
        "sein Inhalt passt nicht zur Prüfsumme aus dem Journal",
    ),
    (
        Key::ServiceTheGraphicsDeviceWasResetThe,
        "Das Grafikgerät wurde zurückgesetzt; die Bildaufnahme wird neu geöffnet.",
    ),
    (
        Key::ServiceThePreviewCouldNotStart,
        "Die Vorschau konnte nicht starten.",
    ),
    (
        Key::ServiceThePreviewCouldNotBeDrawn,
        "Die Vorschau konnte nicht gezeichnet werden.",
    ),
    (
        Key::ServiceTheSceneCouldNotBeLaid,
        "Die Szene konnte nicht angeordnet werden.",
    ),
    (
        Key::ServiceTheTransitionCouldNotBeDrawn,
        "Der Übergang konnte nicht gezeichnet werden.",
    ),
    (
        Key::ServiceTheFiltersCouldNotBeDrawn,
        "Die Filter konnten nicht gezeichnet werden.",
    ),
    (
        Key::ServiceTheMaskImageCouldNotBe,
        "Das Maskenbild konnte nicht gelesen werden.",
    ),
    (
        Key::ServiceThisSourceHasNotSentA,
        "Diese Quelle hat noch kein Bild gesendet.",
    ),
    (
        Key::ServiceChooseACameraOrCaptureCard,
        "Wählen Sie eine Kamera oder Capture-Karte.",
    ),
    (Key::ServiceChooseAnImageFile, "Wählen Sie eine Bilddatei."),
    (Key::ServiceChooseADisplay, "Wählen Sie einen Bildschirm."),
    (Key::ServiceChooseAWindow, "Wählen Sie ein Fenster."),
    (
        Key::ServiceTextIsNotDrawnYet,
        "Text wird noch nicht gezeichnet.",
    ),
    (
        Key::ServiceTheChatWidgetIsNotDrawn,
        "Das Chat-Widget wird noch nicht auf der Leinwand gezeichnet.",
    ),
    (
        Key::ServiceTheAlertWidgetIsNotDrawn,
        "Das Alert-Widget wird noch nicht auf der Leinwand gezeichnet.",
    ),
    (
        Key::ServiceTheSourceStoppedBeforeItWas,
        "Die Quelle endete, bevor sie bereit war.",
    ),
    (
        Key::ServiceTheCaptureDeliveredFramesThePreview,
        "Die Bildaufnahme lieferte Bilder, die die Vorschau nicht zeichnen kann.",
    ),
    (
        Key::ServiceTheSourceCouldNotBeOpened,
        "Die Quelle ließ sich nicht öffnen.",
    ),
    (
        Key::ServiceTheDisplaysCouldNotBeListed,
        "Die Bildschirme konnten nicht aufgelistet werden.",
    ),
    (
        Key::ServiceThisDisplayIsNotConnected,
        "Dieser Bildschirm ist nicht angeschlossen.",
    ),
    (
        Key::ServiceTheDisplayCouldNotBeCaptured,
        "Der Bildschirm konnte nicht aufgenommen werden.",
    ),
    (Key::ServicePortalChooseAScreen, "Bildschirm wählen…"),
    (Key::ServicePortalChooseAWindow, "Fenster wählen…"),
    (Key::ServiceChosenScreen, "Gewählter Bildschirm {count}"),
    (Key::ServiceChosenWindow, "Gewähltes Fenster {count}"),
    (
        Key::ServiceNoDesktopSession,
        "Der Bildschirm lässt sich nicht aufnehmen: Open Record läuft nicht in einer \
         Desktop-Sitzung.",
    ),
    (
        Key::ServiceNoCapturePortal,
        "Der Bildschirm lässt sich nicht aufnehmen: Dieser Wayland-Desktop hat kein Portal \
         zur Bildschirmaufnahme. Installieren Sie xdg-desktop-portal und das Portal für \
         diesen Desktop.",
    ),
    (
        Key::ServiceNoPipeWire,
        "Der Bildschirm lässt sich nicht aufnehmen: PipeWire ist nicht installiert.",
    ),
    (
        Key::ServiceNoXServer,
        "Der Bildschirm lässt sich nicht aufnehmen: Der X-Server antwortet nicht.",
    ),
    (
        Key::ServiceXDesktopColours,
        "Der Bildschirm lässt sich nicht aufnehmen: Dieser X11-Desktop nutzt keine \
         24-Bit-Farben.",
    ),
    (
        Key::ServiceMacosKeepsFromRecordingTheScreen,
        "Open Record darf den Bildschirm noch nicht aufnehmen. Erlauben Sie es in den \
         Systemeinstellungen unter „Datenschutz & Sicherheit“ und öffnen Sie es dann neu.",
    ),
    (
        Key::ServiceTheSystemDoesNotAllowDisplays,
        "Das System erlaubt keine Aufnahme von Bildschirmen.",
    ),
    (
        Key::ServiceTheDisplayIsNoLongerAvailable,
        "Der Bildschirm ist nicht mehr verfügbar.",
    ),
    (
        Key::ServiceTheWindowsCouldNotBeListed,
        "Die Fenster konnten nicht aufgelistet werden.",
    ),
    (
        Key::ServiceThisWindowIsNotOpen,
        "Dieses Fenster ist nicht geöffnet.",
    ),
    (
        Key::ServiceTheWindowCouldNotBeCaptured,
        "Das Fenster konnte nicht aufgenommen werden.",
    ),
    (
        Key::ServiceTheSystemDoesNotAllowWindows,
        "Das System erlaubt keine Aufnahme von Fenstern.",
    ),
    (
        Key::ServiceThisVersionOfWindowsDoesNot,
        "Dieses System erlaubt die Aufnahme dieses Fensters nicht.",
    ),
    (
        Key::ServiceTheWindowWasClosed,
        "Das Fenster wurde geschlossen.",
    ),
    (
        Key::ServiceThisBuildCannotCapturePartOf,
        "Diese Version kann keinen Teil eines Bildschirms aufnehmen.",
    ),
    (
        Key::ServiceTheChosenPartDoesNotFit,
        "Der gewählte Teil passt nicht in den Bildschirm.",
    ),
    (
        Key::ServiceWaitingForTheFirstFrame,
        "Warten auf das erste Bild.",
    ),
    (
        Key::ServiceSkewedItemsAreNotDrawnYet,
        "Schräg verzerrte Elemente werden noch nicht gezeichnet.",
    ),
    (
        Key::ServiceItemsCutByANestedScene,
        "Elemente, die der Rand einer verschachtelten Szene abschneidet, werden noch nicht \
         gezeichnet.",
    ),
    (
        Key::ServiceThePictureOfTheDisplayCould,
        "Das Bild des Bildschirms konnte nicht gezeigt werden.",
    ),
    (
        Key::ServiceTheDisplaysCouldNotBePlaced,
        "Die Bildschirme konnten nicht angeordnet werden.",
    ),
    (
        Key::ServiceNoPictureOfTheDisplayCould,
        "Vom Bildschirm ließ sich kein Bild machen.",
    ),
    (
        Key::ServiceTheDisplayIsNotConnected,
        "Der Bildschirm ist nicht angeschlossen.",
    ),
    (
        Key::ServiceScreenCaptureIsNotAllowedFor,
        "Open Record darf den Bildschirm nicht aufnehmen.",
    ),
    (
        Key::ServiceTheSlideshowFolderCouldNotBe,
        "Der Ordner der Diashow ließ sich nicht öffnen.",
    ),
    (
        Key::ServiceChooseTheSlideshowFolderNotA,
        "Wählen Sie den Ordner der Diashow, keine Datei.",
    ),
    (
        Key::ServiceTheSlideshowFolderCouldNotBeRead,
        "Der Ordner der Diashow konnte nicht gelesen werden.",
    ),
    (
        Key::ServiceTheSlideshowFolderHoldsNoPng,
        "Der Ordner der Diashow enthält kein Bild in PNG, JPEG, BMP, GIF oder WebP.",
    ),
    (
        Key::ServiceTheSlideshowFolderHoldsImagesAt,
        "Der Ordner der Diashow enthält {count} Bilder; höchstens {most} werden gezeigt.",
    ),
    (
        Key::ServiceTheImageIsTooLargeAt,
        "Das Bild ist zu groß: höchstens {side}\u{a0}Pixel pro Seite und \
         {area}\u{a0}Megapixel.",
    ),
    (
        Key::ServiceTheImageFileCouldNotBe,
        "Die Bilddatei ließ sich nicht öffnen.",
    ),
    (
        Key::ServiceChooseAFileNotAFolder,
        "Wählen Sie eine Datei, keinen Ordner.",
    ),
    (
        Key::ServiceTheImageFileIsLargerThan,
        "Die Bilddatei ist größer als {size}\u{a0}MiB.",
    ),
    (
        Key::ServiceChooseAPngJpegBmpGif,
        "Wählen Sie ein Bild in PNG, JPEG, BMP, GIF oder WebP.",
    ),
    (Key::ServiceTheImageIsTooLarge, "Das Bild ist zu groß."),
    (
        Key::ServiceTheImageFileCouldNotBeRead,
        "Die Bilddatei konnte nicht gelesen werden.",
    ),
    (
        Key::ServiceTheImageFileIsDamagedOr,
        "Die Bilddatei ist beschädigt oder kein Bild.",
    ),
    (Key::ServiceTheVideoFileIsMissing, "Die Videodatei fehlt."),
    (
        Key::ServiceThisIsAFolderNotA,
        "Das ist ein Ordner, keine Videodatei.",
    ),
    (
        Key::ServiceTheVideoCouldNotBeOpened,
        "Das Video ließ sich nicht öffnen.",
    ),
    (
        Key::ServiceMediaFoundationIsNotAvailableOn,
        "Media Foundation ist auf diesem System nicht verfügbar.",
    ),
    (
        Key::ServiceTheVideoFileCannotBeRead,
        "Die Videodatei ist nicht lesbar: Der Zugriff wurde verweigert.",
    ),
    (
        Key::ServiceTheVideoFileIsInUse,
        "Ein anderes Programm nutzt die Videodatei.",
    ),
    (
        Key::ServiceWindowsCannotReadThisKindOf,
        "Dieses System kann diese Art von Datei nicht lesen.",
    ),
    (
        Key::ServiceThisComputerCannotReadThisKindOf,
        "Dieser Computer kann diese Art von Datei nicht lesen.",
    ),
    (
        Key::ServiceTheVideoFileCouldNotBe,
        "Die Videodatei ließ sich nicht öffnen.",
    ),
    (
        Key::ServiceWindowsHasNoDecoderForThis,
        "Dieses System hat keinen Decoder für das Format dieses Videos ({name}).",
    ),
    (
        Key::ServiceThisComputerHasNoDecoderForThis,
        "Dieser Computer hat keinen Decoder für das Format dieses Videos ({name}).",
    ),
    (
        Key::ServiceWindowsHasNoDecoderForThisVideo,
        "Dieses System hat keinen Decoder für das Format dieses Videos.",
    ),
    (
        Key::ServiceThisComputerHasNoDecoderForThisVideo,
        "Dieser Computer hat keinen Decoder für das Format dieses Videos.",
    ),
    (
        Key::ServiceThisFileHasNoVideo,
        "Diese Datei enthält kein Video.",
    ),
    (
        Key::ServiceTheVideoFileCouldNotBeRead,
        "Die Videodatei konnte nicht gelesen werden.",
    ),
    (
        Key::ServiceTheVideoFileCannotBeReadFrom,
        "Von dort lässt sich die Videodatei nicht lesen.",
    ),
    (
        Key::ServiceAPictureOfTheVideoCould,
        "Ein Bild des Videos konnte nicht gelesen werden.",
    ),
    (
        Key::ServiceThatDisplayIsNotConnected,
        "Dieser Bildschirm ist nicht angeschlossen.",
    ),
    (
        Key::ServiceThatCanvasNoLongerExists,
        "Diese Leinwand gibt es nicht mehr.",
    ),
    (
        Key::ServiceThatCanvasIsTurnedOff,
        "Diese Leinwand ist ausgeschaltet.",
    ),
    (
        Key::ServiceThatSceneNoLongerExists,
        "Diese Szene gibt es nicht mehr.",
    ),
    (Key::ServiceStudioModeIsOff, "der Studiomodus ist aus"),
    (
        Key::ServiceInStudioModeTheProgramChanges,
        "im Studiomodus ändert sich das Programm nur durch einen Übergang",
    ),
    (
        Key::ServiceSceneDoesNotExist,
        "die Szene {id} gibt es nicht",
    ),
    (
        Key::ServiceTheRequestedSizeIsEmpty,
        "Die verlangte Größe ist leer.",
    ),
    (
        Key::ServiceTheRequestedFrameRateIsNot,
        "Die verlangte Bildrate stimmt nicht.",
    ),
    (
        Key::ServiceTheDeviceListsNoVideoModes,
        "Das Gerät nennt keine Videomodi.",
    ),
    (
        Key::ServiceTheDeviceOnlyOffersFormatsOpen,
        "Das Gerät bietet nur Formate, die Open Record nicht lesen kann.",
    ),
    (
        Key::ServiceTheDeviceDoesNotOfferThe,
        "Das Gerät bietet das Format {format} nicht.",
    ),
    (
        Key::ServiceTheDeviceDoesNotOffer,
        "Das Gerät bietet {size} nicht.",
    ),
    (
        Key::ServiceTheDeviceOffersNoModeAt,
        "Das Gerät bietet keinen passenden Modus mit {rate} Bildern pro Sekunde.",
    ),
    (Key::ServiceEnterAName, "Geben Sie einen Namen ein."),
    (
        Key::ServiceUseAtMost64Characters,
        "Höchstens 64\u{a0}Zeichen.",
    ),
    (
        Key::ServiceRemoveControlCharacters,
        "Entfernen Sie die Steuerzeichen.",
    ),
    (
        Key::ServiceWindowsDidNotGetPermissionSo,
        "Windows hat keine Erlaubnis erhalten, daher hat sich nichts geändert.",
    ),
    (
        Key::ServiceThisBuildOfOpenRecordHas,
        "Diese Version von Open Record enthält keine Kamerakomponente.",
    ),
    (
        Key::ServiceAnAppIsUsingTheCamera,
        "Eine App nutzt die Kamera. Schließen Sie Kamera-Apps und versuchen Sie es erneut.",
    ),
    (
        Key::ServiceCouldNotSaveTheName,
        "Der Name konnte nicht gespeichert werden: {error}",
    ),
    (Key::ServiceVirtualCamera, "virtuelle Kamera: {reason}"),
    (
        Key::ServiceVirtualCameraFeed,
        "Bilder für die virtuelle Kamera: {reason}",
    ),
    (
        Key::ServiceTheProgramStoppedSendingPicturesTo,
        "Das Programm sendet der Kamera keine Bilder mehr.",
    ),
    (
        Key::ServiceTheCameraAskedForAPicture,
        "Die Kamera hat ein Bild ohne Größe oder Bildrate verlangt.",
    ),
    (
        Key::ServiceTheProgramHasNoPictureFor,
        "Das Programm hat kein Bild für die Kamera.",
    ),
    (
        Key::ServiceCannotStoreTheAudioRouting,
        "das Audio-Routing konnte nicht gespeichert werden: {error}",
    ),
    (
        Key::ServiceTheAudioEngineRefusedTheRouting,
        "die Audio-Engine hat das Routing abgelehnt: {error}",
    ),
    (Key::ServiceDoesNotExist, "{node} gibt es nicht"),
    (
        Key::ServiceAtMostPresetsAreAllowed,
        "höchstens {max}\u{a0}Presets sind erlaubt",
    ),
    (
        Key::ServiceInvalidPresetName,
        "Name des Presets: 1 bis 64\u{a0}Zeichen, ohne Steuerzeichen",
    ),
    (
        Key::ServiceCannotReadThePreset,
        "das Preset konnte nicht gelesen werden: {error}",
    ),
    (
        Key::ServiceThePresetIsNotAValid,
        "das Preset ist kein brauchbares Routing ({count} {count:Problem|Probleme})",
    ),
    (
        Key::ServiceTheEffectPresetHasNoEffect,
        "das Effekt-Preset hat keinen Effekt, zu viele oder einen nicht erlaubten Wert",
    ),
    (
        Key::ServiceAChainHoldsAtMostEffects,
        "eine Kette enthält höchstens {max} {max:Effekt|Effekte}",
    ),
    (
        Key::ServiceThereIsNoEffectTheChain,
        "es gibt keinen Effekt {number} (die Kette enthält {count})",
    ),
    (
        Key::ServiceAtMostNodesMayCarryEffects,
        "höchstens {max}\u{a0}Knoten dürfen Effekte haben",
    ),
    (
        Key::ServiceCannotBeMonitored,
        "{name} lässt sich nicht mithören: {reason}",
    ),
    (Key::ServiceThereIsNothingToPaste, "nichts zum Einfügen da"),
    (
        Key::ServiceANodeCannotFeedItself,
        "ein Knoten kann sich nicht selbst speisen",
    ),
    (
        Key::ServiceAnInputDoesNotReceiveSignal,
        "ein Eingang empfängt kein Signal",
    ),
    (
        Key::ServiceAlreadyJoinsTheseNodes,
        "{link} verbindet diese Knoten schon; duplizieren Sie die Verbindung, um die \
         Quelle an einem anderen Punkt abzugreifen",
    ),
    (
        Key::ServiceAlreadyReadsThatPoint,
        "{link} greift die Quelle schon an diesem Punkt ab",
    ),
    (
        Key::ServiceEveryPointIsRead,
        "die Verbindungen zwischen diesen Knoten greifen die Quelle schon an jedem Punkt \
         ab",
    ),
    (
        Key::ServiceThisLinkWouldMakeAFeedback,
        "diese Verbindung ergäbe eine Rückkopplung",
    ),
    (
        Key::ServiceARecordingTakesTracksOnly,
        "eine Aufnahme nimmt nur Spuren: Senden Sie diesen Ton zuerst auf eine Spur",
    ),
    (
        Key::ServiceAChannelTakesATrackOrABus,
        "ein Kanal nimmt eine Spur oder einen Bus: Senden Sie diesen Ton zuerst auf eine \
         Spur",
    ),
    (
        Key::ServiceAChannelCannotCarryAMonitoring,
        "ein Kanal kann keinen Mithörbus und keine Geräteausgabe übertragen",
    ),
    (
        Key::ServiceAChannelCarriesTwoAudioChannels,
        "ein Kanal überträgt höchstens zwei Audiokanäle",
    ),
    (
        Key::ServiceTheseTwoAreAlreadyWired,
        "diese beiden sind schon verbunden",
    ),
    (
        Key::ServiceTheseTwoAreNotWired,
        "diese beiden sind nicht verbunden",
    ),
    (
        Key::ServiceARecordingKeepsAtLeastOneTrack,
        "eine Aufnahme behält mindestens eine Spur",
    ),
    (
        Key::ServiceAChannelAlwaysCarriesOneSound,
        "ein Kanal überträgt immer einen Ton: Verbinden Sie eine andere Spur damit, um \
         diesen zu ersetzen",
    ),
    (
        Key::ServiceAtMostChannelsCarryTheirOwn,
        "höchstens {limit} {limit:Kanal überträgt|Kanäle übertragen} einen eigenen Ton",
    ),
    (
        Key::ServiceTheGainMustBeFromSilence,
        "der Gain muss zwischen Stille und +24\u{a0}dB liegen",
    ),
    (Key::ServiceAlwaysHasAColour, "{node} hat immer eine Farbe"),
    (
        Key::ServiceHasNoFaderToMute,
        "{node} hat keinen Fader zum Stummschalten",
    ),
    (Key::ServiceNothingIsSelected, "nichts ist ausgewählt"),
    (Key::ServiceIsNotAnAuxBus, "{bus} ist kein Aux-Bus"),
    (Key::ServiceIsNotASend, "{link} ist kein Send"),
    (
        Key::ServiceAudioDevicesAreNotSupported,
        "Audiogeräte werden nicht unterstützt: {what}",
    ),
    (
        Key::ServiceAudioEndpointNotFound,
        "das Audiogerät wurde nicht gefunden",
    ),
    (
        Key::ServiceSeveralAudioEndpointsShareTheRemembered,
        "mehrere Audiogeräte tragen den gemerkten Namen",
    ),
    (
        Key::ServiceUnsupportedAudioFormat,
        "dieses Audioformat wird nicht unterstützt: {format}",
    ),
    (Key::ServiceAudioDeviceLost, "das Audiogerät ging verloren"),
    (
        Key::ServiceAudioEngineStopped,
        "die Audio-Engine wurde beendet",
    ),
    (
        Key::ServiceTheMonitorWouldFeedBack,
        "das Mithören gäbe eine Rückkopplung: {reason}",
    ),
    (
        Key::ServiceThisDeviceDoesNotReportThe,
        "dieses Gerät meldet nicht, welche Puffergrößen es annimmt; seine Standardgröße \
         wird genutzt",
    ),
    (
        Key::ServiceThisDeviceReportsBufferSizesThat,
        "dieses Gerät meldet Puffergrößen, die nicht nutzbar sind",
    ),
    (
        Key::ServiceThisInputIsNoLongerIn,
        "dieser Eingang ist nicht mehr im Audio-Routing",
    ),
    (
        Key::ServiceSafeModeTheSavedAudioRouting,
        "Abgesicherter Modus: Das gespeicherte Audio-Routing wird in dieser Sitzung nicht \
         geöffnet.",
    ),
    (
        Key::ServiceTheAudioRoutingCouldNotBe,
        "Das Audio-Routing konnte nicht geladen oder gespeichert werden: siehe Protokoll.",
    ),
    (
        Key::ServiceTheLowestStreamBitrateMustBe,
        "Die niedrigste Stream-Bitrate muss zwischen 25 und 100\u{a0}% liegen.",
    ),
    (
        Key::ServiceTheSignInConfigurationIsInvalid,
        "die Konfiguration der Anmeldung stimmt nicht: {what}",
    ),
    (
        Key::ServiceTheSignInListenerCouldNot,
        "der Empfänger für die Anmeldung ließ sich auf diesem Computer nicht öffnen",
    ),
    (
        Key::ServiceTheSignInTimedOut,
        "die Anmeldung hat zu lange gedauert",
    ),
    (
        Key::ServiceTheSignInWasCancelled,
        "die Anmeldung wurde abgebrochen",
    ),
    (
        Key::ServiceTheSignInReplyCouldNot,
        "die Antwort auf die Anmeldung ließ sich nicht bestätigen",
    ),
    (
        Key::ServiceTheSignInReplyCarriedNo,
        "die Antwort auf die Anmeldung enthielt keinen Autorisierungscode",
    ),
    (
        Key::ServiceThePlatformRefusedTheSignIn,
        "die Plattform hat die Anmeldung abgelehnt ({code})",
    ),
    (
        Key::ServiceThePlatformRefusedTheRequest,
        "die Plattform hat die Anfrage abgelehnt ({code})",
    ),
    (
        Key::ServiceThePlatformAnsweredWithHttpStatus,
        "die Plattform hat mit dem HTTP-Status {status} geantwortet",
    ),
    (
        Key::ServiceThePlatformAnswerCouldNotBe,
        "die Antwort der Plattform war nicht lesbar",
    ),
    (
        Key::ServiceThePlatformCouldNotBeReached,
        "die Plattform war nicht erreichbar",
    ),
    (
        Key::ServiceSigningInToThisPlatformIs,
        "die Anmeldung bei dieser Plattform ist gerade nicht verfügbar; versuchen Sie es \
         später erneut",
    ),
    (
        Key::ServiceNoAccountIsLinkedToThis,
        "mit diesem Ziel ist kein Konto verknüpft",
    ),
    (
        Key::ServiceTheSignInHasExpiredOr,
        "die Anmeldung ist abgelaufen oder wurde widerrufen; melden Sie sich neu an",
    ),
    (
        Key::ServiceThePlatformGaveNoWayTo,
        "die Plattform bietet keinen Weg, diese Anmeldung zu erneuern; sie gilt, bis sie \
         abläuft",
    ),
    (
        Key::ServiceSecureCredentialStorageFailed,
        "der Anmeldespeicher des Systems hat nicht geantwortet",
    ),
    (
        Key::ServiceNoSecretService,
        "der Anmeldespeicher ist nicht verfügbar: Kein Secret Service wie GNOME Keyring \
         oder KWallet antwortet in dieser Sitzung",
    ),
    (
        Key::ServiceTheSystemRandomSourceFailed,
        "die Zufallsquelle des Systems hat nicht geantwortet",
    ),
    (
        Key::ServiceARecordingIsRunningStopIt,
        "eine Aufnahme läuft. Beenden Sie sie und aktualisieren Sie dann",
    ),
    (
        Key::ServiceAStreamIsRunningEndIt,
        "ein Stream läuft. Beenden Sie ihn und aktualisieren Sie dann",
    ),
    (
        Key::ServiceCannotListTheReleasesOnGithub,
        "die Versionen auf GitHub ließen sich nicht auflisten: {reason}",
    ),
    (
        Key::ServiceCannotStartTheInstaller,
        "das Installationsprogramm konnte nicht starten: {reason}",
    ),
    (
        Key::ServiceThePackageIsNotSignedBy,
        "Das Paket ist mit keinem vertrauenswürdigen Schlüssel signiert.",
    ),
    (
        Key::ServiceThePackageIsDamagedOrWas,
        "Das Paket ist beschädigt oder wurde verändert.",
    ),
    (
        Key::ServiceThePackageIsNotAValid,
        "Das Paket ist kein gültiges Plugin für Open Record.",
    ),
    (
        Key::ServiceThisPluginNeedsADifferentVersion,
        "Dieses Plugin braucht eine andere Version von Open Record.",
    ),
    (
        Key::ServiceThisPluginDoesNotRunOn,
        "Dieses Plugin läuft nicht auf diesem System.",
    ),
    (
        Key::ServiceThePluginNeedsPermissionsThatWere,
        "Das Plugin braucht Berechtigungen, die nicht erteilt wurden.",
    ),
    (
        Key::ServiceNoSuchPluginIsInstalled,
        "Dieses Plugin ist nicht installiert.",
    ),
    (
        Key::ServicePluginsCouldNotBeReadOr,
        "Plugins konnten nicht gelesen oder geschrieben werden.",
    ),
    (
        Key::ServiceTooLittleFreeSpaceToRecord,
        "Zu wenig Platz zum Aufnehmen: Schaffen Sie Platz, wählen Sie einen anderen Ordner \
         oder senken Sie in den Einstellungen die Stopp-Schwelle.",
    ),
    (
        Key::ServiceDiskSpaceIsLowTheRecording,
        "Wenig Speicherplatz: Die Aufnahme endet, bevor der Datenträger voll ist.",
    ),
    (
        Key::ServiceFreeSpaceFellUnderTheStopLevelSo,
        "Der freie Platz fiel unter die Stopp-Schwelle, daher endete die Aufnahme; die \
         Datei bleibt erhalten.",
    ),
    (
        Key::ServiceNoMobileCanvasIsOnTurn,
        "Keine Mobil-Leinwand ist an: Schalten Sie unter Einstellungen > Video eine ein \
         oder nehmen Sie eine andere Leinwand auf.",
    ),
    (
        Key::ServiceNoPcCanvasIsOnTurn,
        "Keine PC-Leinwand ist an: Schalten Sie unter Einstellungen > Video eine ein oder \
         nehmen Sie eine andere Leinwand auf.",
    ),
    (
        Key::ServiceDoesNotTakeSoundChooseMp4,
        "{container} unterstützt keinen Ton in {codec}: Wählen Sie {formats}, einen \
         anderen Codec unter Einstellungen > Audio oder keine Spur.",
    ),
    (Key::ServiceMp4OrMkv, "MP4 oder MKV"),
    (Key::ServiceMp4MkvOrWebm, "MP4, MKV oder WebM"),
    (
        Key::ServiceThereIsNotEnoughFreeSpace,
        "Für die Notreserve ist nicht genug Platz frei.",
    ),
    (
        Key::ServiceTheEmergencyReserveCouldNotBe,
        "Die Notreserve konnte nicht geschrieben oder entfernt werden.",
    ),
    (
        Key::ServiceChoosingAFolderForTheDelay,
        "In dieser Version lässt sich kein Ordner für das Delay wählen.",
    ),
    (
        Key::ServiceThisPermissionCannotBeAskedFor,
        "Diese Berechtigung lässt sich hier nicht anfordern.",
    ),
    (
        Key::ServiceThePermissionRequestFailed,
        "Die Anfrage nach der Berechtigung blieb ohne Ergebnis.",
    ),
    (
        Key::ServiceTooManyAlertsAreWaitingTo,
        "Zu viele Alerts warten auf die Anzeige.",
    ),
    (
        Key::ServiceThisAlertWidgetIsNotIn,
        "Dieses Alert-Widget ist nicht in den Szenen.",
    ),
    (Key::ServiceTheCouldNotBeListed, "Nicht auflistbar: {what}."),
    (
        Key::ServiceTheChatWidgetCouldNotBe,
        "Das Chat-Widget konnte nicht gezeichnet werden.",
    ),
    (
        Key::ServiceThisBuildCannotCaptureCamerasOr,
        "Diese Version kann keine Kameras oder Capture-Karten aufnehmen.",
    ),
    (
        Key::ServiceAddVideosToThePlaylist,
        "Fügen Sie der Playlist Videos hinzu.",
    ),
    (
        Key::ServiceVideoFilesAreNotPlayedIn,
        "In dieser Version werden keine Videodateien abgespielt.",
    ),
    (
        Key::ServiceThePlaylistCouldNotBeOpened,
        "Die Playlist ließ sich nicht öffnen.",
    ),
    (
        Key::ServiceThisVideoHasNoPicture,
        "Dieses Video hat kein Bild.",
    ),
    (
        Key::ServiceThisVideoIsLargerThan3840,
        "Dieses Video ist größer als 3840 × 2160.",
    ),
    (
        Key::ServiceConnectingToTheAddress,
        "Verbindung zur Adresse wird hergestellt.",
    ),
    (
        Key::ServiceTheAddressCouldNotBeOpened,
        "Die Adresse ließ sich nicht öffnen.",
    ),
    (Key::ServiceTheStreamEnded, "Der Stream ist zu Ende."),
    (
        Key::ServiceTypeTheAddressOfTheStream,
        "Geben Sie die Adresse des Streams ein.",
    ),
    (
        Key::ServiceNetworkStreamsAreNotPlayedIn,
        "In dieser Version werden keine Netzwerkstreams abgespielt.",
    ),
    (
        Key::ServiceWindowsCannotReadWhatThis,
        "Dieses System kann nicht lesen, was diese Adresse sendet.",
    ),
    (
        Key::ServiceThisComputerCannotReadWhatThisAddress,
        "Dieser Computer kann nicht lesen, was diese Adresse sendet.",
    ),
    (
        Key::ServiceChooseTheSlideshowImages,
        "Wählen Sie die Bilder der Diashow.",
    ),
    (
        Key::ServiceSlideshowFoldersAreNotReadIn,
        "In dieser Version werden keine Ordner für Diashows gelesen.",
    ),
    (
        Key::ServiceTheSlideshowFolderHoldsNoImage,
        "Der Ordner der Diashow enthält kein Bild.",
    ),
    (
        Key::ServiceTheImageCouldNotBeDecoded,
        "Das Bild konnte nicht decodiert werden.",
    ),
    (
        Key::ServiceTheImageWasNotDecodedInto,
        "Das Bild wurde nicht in den Arbeitsspeicher decodiert.",
    ),
    (
        Key::ServiceTheImageWasDecodedIntoA,
        "Das Bild wurde in ein Format decodiert, das Diashows nicht zeigen können.",
    ),
    (
        Key::ServiceTheDecodedImageIsIncomplete,
        "Das decodierte Bild ist unvollständig.",
    ),
    (Key::ServiceTheImageIsEmpty, "Das Bild ist leer."),
    (Key::ServiceChooseAVideoFile, "Wählen Sie eine Videodatei."),
    (
        Key::ServiceTheCameraOrCaptureCardIs,
        "Die Kamera oder Capture-Karte ist nicht angeschlossen.",
    ),
    (
        Key::ServiceAnotherApplicationIsUsingTheCamera,
        "Eine andere Anwendung nutzt die Kamera oder Capture-Karte.",
    ),
    (
        Key::ServiceCameraAccessIsTurnedOffIn,
        "Der Kamerazugriff ist in den Datenschutzeinstellungen des Systems ausgeschaltet.",
    ),
    (
        Key::ServiceTheDeviceOffersNoFormatThe,
        "Das Gerät bietet kein Format, das die Quelle nutzen kann.",
    ),
    (
        Key::ServiceTheDeviceCouldNotBeOpened,
        "Das Gerät ließ sich auch nach mehreren Versuchen nicht öffnen.",
    ),
    (
        Key::ServiceTheCameraOrCaptureCardStopped,
        "Die Kamera oder Capture-Karte hat angehalten; sie wird neu geöffnet.",
    ),
    (
        Key::ServiceTheCameraOrCaptureCardCould,
        "Die Kamera oder Capture-Karte ließ sich nicht öffnen.",
    ),
    (
        Key::ServiceTheStingerFolderCouldNotBe,
        "Der Ordner des Stingers ließ sich nicht öffnen.",
    ),
    (
        Key::ServiceChooseTheFolderOfTheStinger,
        "Wählen Sie den Ordner mit den Bildern des Stingers, keine Datei.",
    ),
    (
        Key::ServiceTheStingerFolderCouldNotBeRead,
        "Der Ordner des Stingers konnte nicht gelesen werden.",
    ),
    (
        Key::ServiceTheStingerFolderHoldsNoPng,
        "Der Ordner des Stingers enthält kein Bild in PNG, JPEG, BMP, GIF oder WebP.",
    ),
    (
        Key::ServiceTheStingerHasFramesAtMost,
        "Der Stinger hat {count} Bilder; höchstens {most} werden abgespielt.",
    ),
    (
        Key::ServiceStingerFrameIsXPixelsAnd,
        "Bild {number} des Stingers hat {width} x {height} Pixel, das erste {first}: Alle \
         Bilder müssen gleich groß sein.",
    ),
    (
        Key::ServiceTheStingerFramesOfPixelsWould,
        "Die {count} Bilder des Stingers mit {size} Pixeln bräuchten {memory}\u{a0}MiB \
         Arbeitsspeicher; höchstens {most}\u{a0}MiB.",
    ),
    (
        Key::ServiceChooseTheFolderOfTheStingerFrames,
        "wählen Sie den Ordner mit den Bildern des Stingers",
    ),
    (
        Key::ServiceThisOperatingSystemHasNoSupported,
        "Dieses Betriebssystem hat keine unterstützte virtuelle Kamera.",
    ),
    (
        Key::ServiceOnLinuxTheCameraIsA,
        "Unter Linux ist die Kamera ein v4l2loopback-Gerät, das außerhalb von Open Record \
         geladen wird.",
    ),
    (
        Key::ServiceV4l2loopbackIsNotLoaded,
        "Das Modul v4l2loopback ist nicht geladen. Installieren Sie v4l2loopback und laden \
         Sie es dann mit: sudo modprobe v4l2loopback exclusive_caps=1 card_label=\"Open \
         Record\"",
    ),
    (
        Key::ServiceV4l2loopbackHasNoDevice,
        "Das Modul v4l2loopback ist geladen, hat aber kein Gerät. Entladen Sie es mit: \
         sudo modprobe -r v4l2loopback und laden Sie es dann mit: sudo modprobe \
         v4l2loopback exclusive_caps=1 card_label=\"Open Record\"",
    ),
    (
        Key::ServiceThisAccountMayNotWriteTo,
        "dieses Konto darf nicht in {name} schreiben: Der Administrator dieses Computers \
         kann es erlauben",
    ),
    (
        Key::ServiceMacosTakesASignedCamera,
        "Open Record hat unter macOS keine virtuelle Kamera: macOS nimmt nur eine aus \
         einer App, die mit einem kostenpflichtigen Apple-Entwicklerkonto signiert ist, \
         und das hat Open Record nicht.",
    ),
    (
        Key::ServiceTheStoreCopyHasNoCamera,
        "Die Version aus dem Microsoft Store hat keine virtuelle Kamera: Windows nimmt \
         eine nur aus einem Installationsprogramm an. Die Version von openrecord.studio \
         hat sie.",
    ),
    (
        Key::ServiceTheVirtualCameraNeedsWindows11,
        "Die virtuelle Kamera braucht Windows 11, Build 22000 oder neuer.",
    ),
    (
        Key::ServiceTheCameraIsNotInstalledYet,
        "Die Kamera ist noch nicht installiert.",
    ),
    (
        Key::ServiceTheCameraComponentIsMissingInstall,
        "Die Kamerakomponente fehlt. Installieren Sie sie neu.",
    ),
    (
        Key::ServiceThisWindowsAccountIsNotSet,
        "Dieses Windows-Konto ist noch nicht für die Kamera eingerichtet.",
    ),
    (
        Key::ServiceThisWindowsAccountCannotBeIdentified,
        "Dieses Windows-Konto lässt sich nicht erkennen.",
    ),
    (
        Key::ServiceMediaFoundationVirtualCamerasAreNot,
        "Virtuelle Kameras von Media Foundation sind in dieser Windows-Edition nicht \
         verfügbar ({detail}). N-Editionen von Windows brauchen das Media Feature Pack.",
    ),
    (
        Key::ServiceWindowsDeniedCameraAccessTurnOn,
        "Windows hat den Kamerazugriff verweigert. Schalten Sie „Zulassen, dass \
         Desktop-Apps auf Ihre Kamera zugreifen“ unter Einstellungen > Datenschutz und \
         Sicherheit > Kamera ein.",
    ),
    (
        Key::ServiceTheVirtualCameraNeeds64Bit,
        "Die virtuelle Kamera braucht Windows 11 mit 64\u{a0}Bit.",
    ),
    (
        Key::ServiceOpenRecordCouldNotAskWindows,
        "Open Record konnte Windows nicht um Erlaubnis bitten.",
    ),
    (
        Key::ServiceTheCameraComponentOfThisBuild,
        "Die Kamerakomponente dieser Version funktioniert auf diesem PC nicht.",
    ),
    (
        Key::ServiceThisWindowsAccountCannotBeGiven,
        "Dieses Windows-Konto kann die Kamera nicht erhalten.",
    ),
    (
        Key::ServiceTheListeningDeviceDidNotStart,
        "Das Gerät zum Mithören ist nicht gestartet.",
    ),
    (
        Key::ServiceNoListeningDeviceWasFound,
        "Es wurde kein Gerät zum Mithören gefunden.",
    ),
    (
        Key::ServiceTheListeningDeviceCouldNotBeOpened,
        "Das Gerät zum Mithören ließ sich nicht öffnen.",
    ),
    (
        Key::ServiceTheSoundOfThisVideoStopped,
        "Der Ton dieses Videos ist weg.",
    ),
    (
        Key::ServiceOpenRecordCannotPlaySoundOn,
        "Auf diesem System kann Open Record noch keinen Ton abspielen.",
    ),
    (
        Key::ServiceAPictureOfThisVideoCould,
        "Ein Bild dieses Videos konnte nicht gelesen werden.",
    ),
    (
        Key::ServiceThisPictureCouldNotBeRead,
        "Dieses Bild konnte nicht gelesen werden.",
    ),
    (
        Key::ServiceOpenRecordCannotPlayVideosOn,
        "Auf diesem System kann Open Record noch keine Videos abspielen.",
    ),
    (
        Key::ServiceClipsNeedMobile,
        "Für Clips der Mobil-Leinwand muss sie unter Einstellungen > Video an sein.",
    ),
    (
        Key::ServiceClipOneCanvas,
        "Nur eine der beiden Leinwände wurde gespeichert. {reason}",
    ),
    (
        Key::ServiceClipsNoDisk,
        "Clips lassen sich hier nicht auf dem Datenträger halten: Sie bleiben im \
         Arbeitsspeicher.",
    ),
    (
        Key::ServiceClipsDiskFailed,
        "Die Datei der Clips konnte nicht angelegt werden: Sie bleiben im Arbeitsspeicher.",
    ),
    (
        Key::ServiceClipsDiskFull,
        "Der Datenträger ist voll: Clips bleiben im Arbeitsspeicher.",
    ),
    (
        Key::ServiceClipsNoFolder,
        "Der Ordner des Sofort-Delays ist nicht nutzbar: Clips bleiben im Arbeitsspeicher. \
         Wählen Sie in den Einstellungen auf der Seite „Sofort-Delay“ einen anderen.",
    ),
    (
        Key::ServiceClipsNeedGbOnDisk,
        "Clips brauchen {needed}\u{a0}GB Speicherplatz, frei sind {available}\u{a0}GB: Sie \
         bleiben im Arbeitsspeicher.",
    ),
    (
        Key::ServiceClipsNeedAnEncoder,
        "Clips ohne Aufnahme brauchen einen H.264-Encoder auf der Grafikkarte.",
    ),
    (
        Key::ServiceClipsCouldNotStart,
        "Clips konnten nicht starten.",
    ),
];
