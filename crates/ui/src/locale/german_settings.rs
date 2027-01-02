//! The German texts of `english_settings.rs`.

use super::Key;

/// The keys of the other Settings pages with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SettingsRail, "Bereiche der Einstellungen"),
    (Key::CategoryGeneral, "Allgemein"),
    (
        Key::CategoryGeneralSummary,
        "Sprache, Start und Benachrichtigungen.",
    ),
    (Key::CategoryAppearance, "Aussehen"),
    (
        Key::CategoryAppearanceSummary,
        "Design, Glas und Vorschau-Leinwände.",
    ),
    (Key::CategoryAccounts, "Konten"),
    (
        Key::CategoryAccountsSummary,
        "Plattformkonten, bei denen Sie sich anmelden.",
    ),
    (Key::CategoryDestinations, "Ziele"),
    (
        Key::CategoryDestinationsSummary,
        "Wohin Sie streamen, mit Servern und Schlüsseln.",
    ),
    (Key::CategoryOutput, "Ausgabe"),
    (
        Key::CategoryOutputSummary,
        "Encoder, Bitrate und Keyframes.",
    ),
    (
        Key::CategoryRecordingSummary,
        "Formate, Dateinamen, Ordner und Aufteilung.",
    ),
    (Key::CategoryRecovery, "Rettung"),
    (
        Key::CategoryRecoverySummary,
        "Unfertige Aufnahmen und wie Aufnahmen geschützt werden.",
    ),
    (Key::CategoryVideo, "Video"),
    (
        Key::CategoryVideoSummary,
        "Leinwände, Auflösungen und Bildraten.",
    ),
    (Key::CategoryAudio, "Audio"),
    (
        Key::CategoryAudioSummary,
        "Geräte, Mithören, Spuren und Routing.",
    ),
    (Key::CategoryVirtualCamera, "Virtuelle Kamera"),
    (
        Key::CategoryVirtualCameraSummary,
        "Die Webcam für andere Apps und ihr Name.",
    ),
    (Key::CategoryHotkeys, "Hotkeys"),
    (
        Key::CategoryHotkeysSummary,
        "Tastenkürzel, global und in der App.",
    ),
    (Key::CategoryAdvanced, "Erweitert"),
    (
        Key::CategoryAdvancedSummary,
        "Dieser Computer, Sicherung der Einstellungen und adaptive Ressourcen.",
    ),
    (Key::CategoryPrivacy, "Datenschutz"),
    (
        Key::CategoryPrivacySummary,
        "Berichte, Statistiken und Absturzprotokolle.",
    ),
    (Key::CategoryUpdates, "Updates"),
    (
        Key::CategoryUpdatesSummary,
        "Suche nach einer neueren Version von Open Record.",
    ),
    (Key::PageThisComputer, "Dieser Computer"),
    (Key::PageVersion, "Open Record {version}"),
    (Key::GeneralAtStartup, "Beim Start"),
    (
        Key::PrivacyNoLogFile,
        "Protokolle gehen nur an die Standardausgabe: Open Record schreibt keine \
         Protokolldatei.",
    ),
    (
        Key::UpdatesNeverChecks,
        "Diese Version sucht nicht nach Updates: Es ist eine Entwicklungsversion oder \
         keine veröffentlichte Version.",
    ),
    (
        Key::UpdatesNotSaved,
        "Die Update-Einstellung konnte nicht gespeichert werden: {reason}.",
    ),
    (
        Key::UpdatesAtStartup,
        "Beim Start von Open Record nach Updates suchen",
    ),
    (
        Key::UpdatesAtStartupName,
        "Beim Start von Open Record nach einer neueren Version suchen",
    ),
    (
        Key::UpdatesAtStartupHelp,
        "Open Record fragt, bevor es etwas installiert.",
    ),
    (Key::UpdatesCheckNow, "Jetzt suchen"),
    (
        Key::UpdatesCheckNowName,
        "Jetzt nach einer neueren Version suchen",
    ),
    (Key::UpdatesUpdate, "Aktualisieren"),
    (Key::UpdatesDownload, "Herunterladen"),
    (
        Key::UpdatesUpdateName,
        "Auf Open Record {version} aktualisieren",
    ),
    (
        Key::UpdatesDownloadName,
        "Open Record {version} herunterladen",
    ),
    (Key::AccountsPlatforms, "Plattformen mit Anmeldung"),
    (
        Key::AccountsNone,
        "Noch bietet keine Plattform eine Anmeldung an.",
    ),
    (
        Key::AccountsUnavailable,
        "Die Anmeldung ist noch nicht verfügbar.",
    ),
    (
        Key::AccountsNoneSetUp,
        "Für keine Plattform ist eine Anmeldung eingerichtet: Dafür brauchen Sie eine \
         eigene Anwendung bei der Plattform, eingetragen in oauth-providers.json in Ihrem \
         Einstellungsordner.",
    ),
    (Key::AccountsConnect, "Verbinden"),
    (Key::AccountsConnectName, "{platform} verbinden"),
    (Key::AccountsConnected, "Verbunden"),
    (Key::AccountsConnectedName, "{platform} verbunden"),
    (Key::AccountsNotYet, "Anmeldung noch nicht verfügbar"),
    (Key::AccountsUseKeyButton, "Streamschlüssel nutzen"),
    (
        Key::AccountsUseKeyName,
        "{platform} mit einem Streamschlüssel hinzufügen",
    ),
    (Key::AccountsSignInOnly, "Nur Anmeldung"),
    (Key::AccountsKind, "{category} · {auth}"),
    (
        Key::AccountsBrowserNote,
        "Sie melden sich in Ihrem Browser an. Die Anmeldung liegt im Anmeldespeicher des \
         Systems.",
    ),
    (
        Key::AccountsNotSetUp,
        "Für diese Plattform ist keine Anmeldung eingerichtet",
    ),
    (
        Key::AccountsNoDestination,
        "Fügen Sie ein Ziel auf dieser Plattform hinzu, um ein Konto damit zu verbinden.",
    ),
    (Key::AccountsWorking, "Wird geprüft…"),
    (
        Key::AccountsReadFailed,
        "Die Ziele konnten nicht gelesen werden: {error}",
    ),
    (Key::AccountsLinked, "Konto verbunden"),
    (
        Key::AccountsLinkedScope,
        "Konto verbunden, mit Zugriff auf {scope}",
    ),
    (Key::AccountsNotLinked, "Kein Konto verbunden"),
    (
        Key::AccountsWaiting,
        "Warten auf den Browser: Schließen Sie die Anmeldung dort ab.",
    ),
    (Key::AccountsCancelSignIn, "Abbrechen"),
    (Key::AccountsCancelName, "Anmeldung von {channel} abbrechen"),
    (
        Key::AccountsConnectChannel,
        "Ein Konto mit {channel} auf {platform} verbinden",
    ),
    (Key::AccountsRefresh, "Erneuern"),
    (Key::AccountsRefreshName, "Anmeldung von {channel} erneuern"),
    (Key::AccountsDisconnect, "Trennen"),
    (
        Key::AccountsDisconnectName,
        "Konto von {channel} auf {platform} trennen",
    ),
    (
        Key::AccountsRefreshed,
        "Die Plattform akzeptiert diese Anmeldung weiterhin.",
    ),
    (
        Key::AccountsNotRenewable,
        "Die Plattform bietet keinen Weg, diese Anmeldung zu erneuern: Das Konto bleibt \
         verbunden, bis sie abläuft oder Open Record geschlossen wird.",
    ),
    (
        Key::AccountsRelink,
        "Die Anmeldung ist abgelaufen oder wurde widerrufen: Verbinden Sie das Konto \
         erneut.",
    ),
    (
        Key::AccountsRevoked,
        "Getrennt: Die Plattform hat Open Record den Zugriff entzogen.",
    ),
    (
        Key::AccountsForgottenHere,
        "Hier getrennt. Entfernen Sie den Zugriff von Open Record auch auf der Seite von \
         {platform}.",
    ),
    (
        Key::AccountsSignInFailed,
        "Die Anmeldung wurde nicht abgeschlossen: {error}",
    ),
    (
        Key::AccountsRefreshFailed,
        "Die Anmeldung konnte nicht erneuert werden: {error}",
    ),
    (
        Key::AccountsDisconnectFailed,
        "Trennen nicht möglich: {error}",
    ),
    (
        Key::AccountsReadLinkFailed,
        "Das Konto konnte nicht gelesen werden: {error}",
    ),
    (
        Key::AccountsChannelAdded,
        "{channel} ist bereit: Der Kanal geht mit Ihrem nächsten Stream live.",
    ),
    (
        Key::AccountsChannelUpdated,
        "{channel} war schon da: Der Streamschlüssel ist aktuell.",
    ),
    (
        Key::AccountsCannotStream,
        "{platform} lässt dieses Konto noch nicht live gehen. Richten Sie das \
         Livestreaming auf {platform} fertig ein und verbinden Sie es dann erneut.",
    ),
    (
        Key::AccountsNoChannel,
        "Dieses Konto hat keinen Kanal auf {platform}. Legen Sie dort einen an und \
         verbinden Sie es dann erneut.",
    ),
    (
        Key::AccountsKeyPages,
        "Plattformen mit Schlüssel zum Kopieren",
    ),
    (Key::AccountsOpenKeyPage, "Schlüssel holen"),
    (
        Key::AccountsOpenKeyPageName,
        "Streamschlüssel von {platform} im Browser holen",
    ),
    (
        Key::AccountsTikTokKey,
        "TikTok gibt anderen Apps keinen Schlüssel. Kopieren Sie Server und Schlüssel aus \
         dem LIVE Center, wenn Ihr Konto Streaming-Software nutzen darf.",
    ),
    (
        Key::AccountsInstagramKey,
        "Instagram gibt für jeden Livestream einen neuen Schlüssel: Wählen Sie auf \
         instagram.com „Erstellen“, dann „Live-Video“.",
    ),
    (Key::PlatformGaming, "Gaming"),
    (Key::PlatformSocial, "Soziale Netzwerke"),
    (Key::PlatformVideo, "Video"),
    (Key::PlatformRegional, "Regional"),
    (Key::PlatformProfessional, "Beruflich"),
    (Key::PlatformSelfHosted, "Selbst gehostet"),
    (Key::AuthKeyOnly, "Streamschlüssel"),
    (Key::AuthEither, "Anmeldung oder Schlüssel"),
    (Key::AuthOAuth, "Nur Anmeldung: noch nicht verfügbar"),
    (
        Key::StatusNotWired,
        "Open Record wurde ohne seine Dienste gestartet, daher lässt sich nichts lesen.",
    ),
    (Key::StatusChosen, "Für diesen Computer gewählt: {setup}"),
    (
        Key::StatusRecordingRuns,
        "Eine Aufnahme läuft; was sie nutzt, erscheint hier, wenn sie endet.",
    ),
    (
        Key::StatusShared,
        "Stream und Aufnahme teilen sich eine Bildaufnahme und einen Video-Encoder pro \
         Leinwand.",
    ),
    (
        Key::StatusSeparate,
        "Stream und Aufnahme haben je eine eigene Bildaufnahme und einen eigenen \
         Video-Encoder.",
    ),
    (
        Key::StatusSilent,
        "Still, bis es ihre Art der Aufnahme gibt: {names}.",
    ),
    (Key::StatusReadingRouting, "Audio-Routing wird gelesen."),
    (
        Key::StatusReadingSetup,
        "Es wird gelesen, womit dieser Computer aufnehmen kann.",
    ),
    (
        Key::StatusNotScanned,
        "Open Record hat noch nicht nach unfertigen Aufnahmen gesucht.",
    ),
    (Key::StatusScanning, "Suche nach unfertigen Aufnahmen."),
    (
        Key::StatusScanFailed,
        "Die letzte Suche nach unfertigen Aufnahmen ist gescheitert: {reason}.",
    ),
    (
        Key::StatusNoneFound,
        "Keine Aufnahme braucht Aufmerksamkeit.",
    ),
    (
        Key::StatusOneFound,
        "Eine Aufnahme braucht Aufmerksamkeit; der Hinweis oben im Fenster öffnet den \
         Bericht, sofern Sie ihn nicht ausgeblendet haben.",
    ),
    (
        Key::StatusManyFound,
        "Aufnahmen, die Aufmerksamkeit brauchen: {count}; der Hinweis oben im Fenster \
         öffnet den Bericht, sofern Sie ihn nicht ausgeblendet haben.",
    ),
    (Key::RecoverySettingsScanSection, "Unfertige Aufnahmen"),
    (Key::RecoverySettingsScanNow, "Jetzt suchen"),
    (
        Key::RecoverySettingsScanNowName,
        "Jetzt nach unfertigen Aufnahmen suchen",
    ),
    (Key::RecoverySettingsLookedNow, "Gerade erneut gesucht."),
    (
        Key::RecoverySettingsScanRefused,
        "Die Suche ist jetzt nicht möglich: {reason}.",
    ),
    (
        Key::RecoverySettingsAtStartup,
        "Beim Start nach unfertigen Aufnahmen suchen",
    ),
    (
        Key::RecoverySettingsAtStartupHelp,
        "Gilt ab dem nächsten Start.",
    ),
    (
        Key::RecoverySettingsNotSaved,
        "Die Einstellung zur Rettung konnte nicht gespeichert werden: {reason}.",
    ),
    (Key::AudioSeveralTracks, "Mehrere Audiospuren"),
    (
        Key::AudioSeveralTracksCaption,
        "Aus: Eine Spur enthält den gesamten Ton. Ein: Jede Spur wird hier aufgenommen \
         oder ausgelassen; fügen Sie Spuren in der Patchbay hinzu und verbinden Sie sie \
         mit „Aufnahme“.",
    ),
    (
        Key::AudioSeveralTracksKept,
        "Dieses Routing hat mehrere Spuren: Die Regler bleiben sichtbar.",
    ),
    (
        Key::AudioOutputsRun,
        "Diese Einstellungen lassen sich während einer Aufnahme oder eines Streams nicht \
         ändern: Beide behalten die Spuren und den Mix, mit denen sie begonnen haben.",
    ),
    (
        Key::AudioTracksCaption,
        "MP4 und MOV nehmen AAC, MP4 und WebM nehmen Opus, MKV nimmt alle vier Codecs.",
    ),
    (
        Key::AudioStreamCaption,
        "Was Streams übertragen, sofern ein Kanal keinen eigenen Mix hat. Gilt ab dem \
         nächsten Stream.",
    ),
    (
        Key::AudioDefaultCaption,
        "Die Spur, die ein Player beim Öffnen einer Aufnahme zuerst wählt.",
    ),
    (Key::AudioNoStreamMix, "Für Streams ist kein Mix gewählt."),
    (Key::AudioMono, "Mono"),
    (Key::AudioStereo, "Stereo"),
    (
        Key::AudioCannotStart,
        "{layout}. Wird aufgenommen, aber keine Aufnahme kann starten: {codec} unterstützt \
         diese Kanäle nicht. Wählen Sie einen anderen Codec oder andere Kanäle.",
    ),
    (
        Key::AudioRateRefused,
        "{layout}, aufgenommen mit {kbps}\u{a0}kbit/s, was {codec} nicht unterstützt: \
         Wählen Sie vor der Aufnahme eine Bitrate.",
    ),
    (
        Key::AudioLastTrack,
        "{layout}, wird aufgenommen. Aufnahmen enthalten mindestens eine Spur.",
    ),
    (Key::AudioRecorded, "{layout}, wird aufgenommen."),
    (Key::AudioNotRecorded, "{layout}, wird nicht aufgenommen."),
    (
        Key::AudioPending,
        "Noch nicht angewendet: Im Audio-Routing ist eine andere Änderung nicht in Ordnung \
         ({issue}). Beheben Sie das im Audiomixer unter „Produktion“.",
    ),
    (
        Key::AudioPendingBare,
        "Noch nicht angewendet: Das Audio-Routing ist nicht in Ordnung.",
    ),
    (
        Key::AudioEditFailed,
        "Das Audio-Routing konnte nicht geändert werden: {reason}.",
    ),
    (Key::AudioRecordedTracks, "Aufgenommene Spuren"),
    (Key::AudioDefaultTrack, "Standardspur"),
    (Key::AudioKbps, "{kbps}\u{a0}kbit/s"),
    (Key::AudioUseKbps, "{kbps}\u{a0}kbit/s nutzen"),
    (
        Key::AudioUseKbpsName,
        "{kbps}\u{a0}kbit/s für {track} nutzen",
    ),
    (Key::AudioRecordName, "{track} aufnehmen"),
    (Key::AudioBitrateName, "Bitrate von {track}"),
    (Key::AudioCodecName, "Codec von {track}"),
    (
        Key::RecordingOpusNote,
        "In Opus aufgenommen: {tracks}. MOV unterstützt das nicht, und manche \
         Schnittprogramme und Player lesen es nicht in MP4.",
    ),
    (Key::AudioLayoutName, "Kanäle von {track}"),
    (Key::AudioStreamMix, "Stream-Mix"),
    (Key::AudioStreamsCarry, "Streams übertragen {mix}."),
    (Key::AudioStreamName, "{mix} streamen"),
    (Key::AudioRoutingTitle, "Routing"),
    (
        Key::AudioMonitorFeedsTrack,
        "Der Mithörbus {bus} speist sie: Solo und der Mithör-Fader würden ändern, was sie \
         aufnimmt.",
    ),
    (
        Key::AudioMonitorFeedsStream,
        "Der Mithörbus {bus} speist den Stream-Mix: Solo und der Mithör-Fader würden \
         ändern, was Streams übertragen.",
    ),
    (
        Key::AudioMonitorFeedsVod,
        "Der Mithörbus {bus} speist die VOD-Spur: Solo und der Mithör-Fader würden ändern, \
         was sie überträgt.",
    ),
    (
        Key::AudioMonitorFeedsChannel,
        "Der Mithörbus {bus} speist den eigenen Mix eines Kanals: Solo und der \
         Mithör-Fader würden ändern, was dieser Kanal überträgt.",
    ),
    (
        Key::AudioMonitorFeedsNamedTrack,
        "Der Mithörbus {bus} speist {track}: Solo und der Mithör-Fader würden ändern, was \
         die Spur aufnimmt.",
    ),
    (Key::MatrixMute, "Ton aus"),
    (Key::MatrixUnmute, "Ton an"),
    (Key::MatrixMuteName, "Kreuzungspunkt stummschalten"),
    (Key::MatrixUnmuteName, "Ton am Kreuzungspunkt an"),
    (Key::MatrixMuteHint, "M schaltet den Ton aus oder an."),
    (Key::UpdateAvailable, "Open Record {version} ist verfügbar."),
    (
        Key::UpdateInstalling,
        "Open Record {version} wird heruntergeladen und geprüft. Open Record schließt, \
         wenn das Installationsprogramm startet.",
    ),
    (
        Key::UpdateDidNotStart,
        "Das Update ist nicht gestartet: {reason}",
    ),
    (
        Key::UpdateWhileRecording,
        "eine Aufnahme läuft. Beenden Sie sie und aktualisieren Sie dann.",
    ),
    (
        Key::UpdateWhileLive,
        "ein Stream läuft. Beenden Sie ihn und aktualisieren Sie dann.",
    ),
    (
        Key::UpdateEndedEarly,
        "das Installationsprogramm endete, ohne Open Record zu ersetzen. Vielleicht wurde \
         die Windows-Abfrage abgelehnt.",
    ),
    (
        Key::UpdateUnchecked,
        "Seit dem Start von Open Record nicht gesucht.",
    ),
    (Key::UpdateChecking, "Suche nach einer neueren Version."),
    (Key::UpdateUpToDate, "Open Record ist aktuell."),
    (
        Key::UpdateDownloading,
        "Open Record {version} wird heruntergeladen und geprüft.",
    ),
    (
        Key::UpdateCheckFailed,
        "Die Suche ist gescheitert: {reason}",
    ),
    (
        Key::UpdateInstallName,
        if cfg!(target_os = "macos") {
            "Disk-Image herunterladen und prüfen, dann öffnen"
        } else {
            "Installationsprogramm herunterladen und prüfen; Open Record schließt und öffnet \
             sich wieder"
        },
    ),
    (
        Key::UpdatePageName,
        "Seite der Version öffnen, um das Update herunterzuladen",
    ),
    (Key::UpdateNotesName, "Versionshinweise öffnen"),
    (Key::UpdateWhatsNew, "Neuheiten"),
    (
        Key::UpdateHideName,
        "Bis zum nächsten Start von Open Record ausblenden",
    ),
    (Key::UpdateHide, "Ausblenden"),
    (Key::UpdateAskTitle, "Open Record {version} ist verfügbar"),
    (
        Key::UpdateAskInstall,
        "Jetzt installieren? Open Record schließt und öffnet sich dann von selbst wieder.",
    ),
    (
        Key::UpdateAskDiskImage,
        "Jetzt herunterladen? Open Record schließt und öffnet sein Disk-Image: Ziehen Sie \
         die neue Version in „Programme“, über die alte.",
    ),
    (
        Key::UpdateAskDownload,
        "Diese Kopie kann sich nicht selbst ersetzen: „Ja“ öffnet die Seite zum \
         Herunterladen der neuen Version.",
    ),
    (Key::UpdateYesInstall, "Ja, installieren"),
    (Key::UpdateYesDownload, "Ja, Seite öffnen"),
    (Key::UpdateNo, "Nein"),
    (Key::UpdateStepDownload, "Herunterladen"),
    (
        Key::UpdateDownloadTitle,
        "Open Record {version} wird heruntergeladen",
    ),
    (
        Key::UpdateDownloadHelp,
        "Danach schließt Open Record und öffnet sich von selbst wieder.",
    ),
    (
        Key::UpdateDownloadDiskImageHelp,
        "Danach schließt Open Record. Ziehen Sie die neue Version in „Programme“ und \
         öffnen Sie sie.",
    ),
    (Key::UpdatePercent, "{percent}\u{a0}%"),
    (Key::UpdateFailedTitle, "Das Update ist nicht gestartet"),
    (
        Key::UpdateProblemUnreachable,
        "GitHub war nicht erreichbar. Prüfen Sie Ihre Internetverbindung und versuchen Sie \
         es erneut.",
    ),
    (
        Key::UpdateProblemBusy,
        "GitHub bittet um Geduld. Versuchen Sie es in einer Stunde erneut.",
    ),
    (
        Key::UpdateProblemUnavailable,
        "GitHub hat das Angefragte nicht geliefert. Versuchen Sie es später erneut.",
    ),
    (
        Key::UpdateProblemCut,
        "der Download wurde abgebrochen. Prüfen Sie Ihre Internetverbindung und versuchen \
         Sie es erneut.",
    ),
    (
        Key::UpdateProblemMismatch,
        "das Installationsprogramm ist nicht das veröffentlichte und wurde daher gelöscht. \
         Versuchen Sie es erneut oder laden Sie es unter „Neuheiten“ herunter.",
    ),
    (
        Key::UpdateProblemNoChecksum,
        "diese Version wurde ohne die Angaben zum Prüfen des Installationsprogramms \
         veröffentlicht, daher wurde nichts heruntergeladen. Warten Sie auf die nächste \
         Version.",
    ),
    (
        Key::UpdateProblemDiskFull,
        "der Datenträger ist voll. Schaffen Sie Platz und versuchen Sie es erneut.",
    ),
    (
        Key::UpdateProblemNotSaved,
        "das Installationsprogramm ließ sich nicht im temporären Ordner speichern. \
         Vielleicht hält ein Virenscanner es fest: Warten Sie kurz und versuchen Sie es \
         erneut.",
    ),
    (
        Key::UpdateProblemNotStarted,
        "das Installationsprogramm ist nicht gestartet. Vielleicht hat ein Virenscanner es \
         gestoppt: Versuchen Sie es erneut oder laden Sie es unter „Neuheiten“ herunter.",
    ),
    (
        Key::UpdateProblemOther,
        "etwas Unerwartetes ist passiert. Versuchen Sie es später erneut.",
    ),
    (
        Key::CameraNameHelp,
        "Unter diesem Namen sehen andere Apps die Kamera. Ist sie an, startet sie für den \
         neuen Namen neu.",
    ),
    (Key::CameraChecking, "Kamera wird geprüft…"),
    (Key::CameraInstalled, "Installiert."),
    (Key::CameraInstalledOn, "Installiert. Die Kamera ist an."),
    (
        Key::CameraInstallHint,
        "Zum Installieren unter „Produktion“ auf „Virtuelle Kamera“ klicken.",
    ),
    (
        Key::CameraNoComponent,
        "Diese Version von Open Record enthält keine Kamerakomponente.",
    ),
    (
        Key::CameraRemoveQuestion,
        "Kamerakomponente entfernen? Apps verlieren die Kamera, und Windows fragt nach \
         Ihrer Erlaubnis.",
    ),
    (Key::CameraRemoved, "Die Kamerakomponente wurde entfernt."),
    (Key::CameraSaved, "Gespeichert."),
    (
        Key::CameraRestarted,
        "Gespeichert. Die Kamera wurde unter dem neuen Namen neu gestartet.",
    ),
    (Key::CameraNameField, "Name der Kamera"),
    (Key::CameraNameSection, "Name"),
    (Key::CameraSaving, "Wird gespeichert…"),
    (Key::CameraComponent, "Komponente"),
    (Key::CameraRemoving, "Wird entfernt…"),
    (Key::CameraRemove, "Kamerakomponente entfernen"),
    (Key::CameraKeep, "Behalten"),
    (Key::CameraRemoveConfirm, "Entfernen"),
    (
        Key::VideoNotPixels,
        "Geben Sie eine ganze Zahl an Pixeln ein.",
    ),
    (Key::VideoTooSmall, "Mindestens 128\u{a0}px."),
    (Key::VideoTooLarge, "Höchstens 8192\u{a0}px."),
    (
        Key::VideoOdd,
        "Nutzen Sie eine gerade Zahl: Video-Encoder brauchen sie.",
    ),
    (
        Key::VideoTooManyPixels,
        "Höchstens 7680 × 4320 Pixel insgesamt.",
    ),
    (
        Key::VideoNotWide,
        "Eine PC-Leinwand ist breiter als hoch. Wählen Sie ein Seitenverhältnis für diese \
         Größe.",
    ),
    (
        Key::VideoNotTall,
        "Eine Mobil-Leinwand ist höher als breit. Wählen Sie ein Seitenverhältnis für \
         diese Größe.",
    ),
    (
        Key::VideoNotSquare,
        "Eine quadratische Leinwand ist so breit wie hoch. Wählen Sie ein Seitenverhältnis \
         für diese Größe.",
    ),
    (
        Key::VideoNotARate,
        "Geben Sie eine Bildrate wie 30, 59.94 oder 30000/1001 ein.",
    ),
    (
        Key::VideoRateOutOfRange,
        "Nutzen Sie 1 bis 240 Bilder pro Sekunde.",
    ),
    (
        Key::VideoRateDenominator,
        "Nutzen Sie einen Bruch mit höchstens 1001 im Nenner.",
    ),
    (Key::VideoSizeHelp, "128 bis 8192\u{a0}px, gerade Zahl."),
    (
        Key::VideoRateHelp,
        "Bilder pro Sekunde, etwa 30 oder 59.94.",
    ),
    (Key::VideoReading, "Leinwände werden gelesen…"),
    (
        Key::VideoCanvasesDrawnSmall,
        "Gilt ab der nächsten Aufnahme oder dem nächsten Stream. Der Software-Encoder \
         dieses Computers verkleinert sie: 640×360 bei einer Leinwand von 1920×1080, \
         höchstens 30 Bilder pro Sekunde.",
    ),
    (
        Key::VideoCanvasesDrawn,
        "Gilt ab der nächsten Aufnahme oder dem nächsten Stream.",
    ),
    (
        Key::VideoCanvasesNotDrawn,
        "Dieser Computer nutzt den Software-Encoder: Er nimmt den Hauptbildschirm auf und \
         zeichnet diese Leinwände nicht.",
    ),
    (
        Key::VideoUsedAtStart,
        "Aufnahme und Stream zeichnen diese Leinwände und lesen sie bei jedem Start; ohne \
         H.264-Encoder nutzt der AV1-Software-Encoder sie verkleinert.",
    ),
    (Key::VideoPcOnly, "Nur PC"),
    (Key::VideoMobileOnly, "Nur Mobil"),
    (Key::VideoDual, "PC und Mobil"),
    (Key::VideoCustom, "Eigene"),
    (Key::VideoCustomSize, "Eigene Größe"),
    (
        Key::VideoSummary,
        "{width} × {height}, {shape}, {rate}\u{a0}FPS",
    ),
    (
        Key::VideoSummaryCustom,
        "{width} × {height}, eigene Größe, {rate}\u{a0}FPS",
    ),
    (
        Key::VideoTooMany,
        "Ein Profil hat höchstens {count} {count:Leinwand|Leinwände}.",
    ),
    (Key::VideoNoneEnabled, "Mindestens eine Leinwand bleibt an."),
    (Key::VideoEmpty, "Es braucht mindestens eine Leinwand."),
    (Key::VideoCanvasName, "Leinwand {number}"),
    (Key::VideoCanvas, "Leinwand"),
    (Key::VideoSaved, "Gespeichert."),
    (
        Key::VideoNotSaved,
        "Die Leinwände konnten nicht gespeichert werden: {reason}.",
    ),
    (Key::VideoWidthName, "Breite von {name} in Pixeln"),
    (Key::VideoHeightName, "Höhe von {name} in Pixeln"),
    (Key::VideoRateName, "Bildrate von {name}"),
    (Key::VideoColourChoice, "Farbe"),
    (Key::VideoShapeChoice, "Format"),
    (Key::VideoColourName, "Farbe von {name}"),
    (Key::VideoRec709, "Rec. 709"),
    (Key::VideoRec709Full, "Rec. 709, voller Bereich"),
    (Key::VideoRec601, "Rec. 601"),
    (Key::VideoRec601Full, "Rec. 601, voller Bereich"),
    (Key::VideoCanvases, "Leinwände"),
    (Key::VideoAdd, "Leinwand hinzufügen"),
    (Key::VideoUseDefaults, "Standardwerte"),
    (
        Key::VideoCustomCaption,
        "Leinwände einzeln einschalten, hinzufügen oder entfernen.",
    ),
    (
        Key::VideoSetupCaption,
        "Welche Leinwände laufen. Eine ausgeschaltete Leinwand behält ihre Einstellungen.",
    ),
    (Key::VideoApply, "Anwenden"),
    (Key::VideoWidth, "Breite"),
    (Key::VideoHeight, "Höhe"),
    (Key::VideoRate, "Bildrate"),
    (Key::VideoOnName, "{name} an"),
    (Key::VideoRemove, "Entfernen"),
];
