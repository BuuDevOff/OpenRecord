//! The German texts of `english_production.rs`.

use super::Key;

/// The keys of the Production tab with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::StreamNoServer, "Server/Schlüssel fehlt"),
    (Key::StreamNoProtocol, "Protokoll geht nicht"),
    (Key::StreamNoCodec, "Codec abgelehnt"),
    (Key::StreamNoAac, "Kein AAC-Encoder"),
    (Key::StreamBadUrl, "Server-URL unbrauchbar"),
    (Key::StreamNoHost, "Server nicht gefunden"),
    (Key::StreamRefused, "Verbindung abgelehnt"),
    (Key::StreamTimedOut, "Zeit abgelaufen"),
    (Key::StreamLost, "Verbindung verloren"),
    (Key::StreamStalled, "Netzwerk stockt"),
    (Key::StreamCertificate, "Zertifikat abgelehnt"),
    (Key::StreamTls, "Keine sichere Verbindung"),
    (Key::StreamHandshake, "Handshake unvollständig"),
    (Key::StreamRejected, "Schlüssel abgelehnt"),
    (Key::StreamProtocolError, "Serverdaten fehlerhaft"),
    (Key::StreamPluginOff, "Plugin läuft nicht"),
    (Key::StreamPluginBehind, "Plugin zu langsam"),
    (Key::StreamPluginRefused, "Plugin nicht verfügbar"),
    (Key::StreamInternal, "Panne in Open Record"),
    (
        Key::StreamWhyNotConfigured,
        "das Ziel hat keine nutzbare Server-URL oder keinen Streamschlüssel",
    ),
    (
        Key::StreamWhyUnsupportedProtocol,
        "dieses Protokoll wird noch nicht unterstützt",
    ),
    (
        Key::StreamWhyUnsupportedCodec,
        "das Protokoll kann die Codecs des Streams nicht übertragen",
    ),
    (
        Key::StreamWhyNoAac,
        "dieser Computer hat keinen AAC-Encoder für den Ton",
    ),
    (
        Key::StreamWhyInvalidServerUrl,
        "die Server-URL passt nicht zu diesem Protokoll",
    ),
    (
        Key::StreamWhyHostNotFound,
        "der Servername konnte nicht aufgelöst werden",
    ),
    (
        Key::StreamWhyConnectionRefused,
        "der Server hat die Verbindung abgelehnt oder war nicht erreichbar",
    ),
    (
        Key::StreamWhyTimedOut,
        "der Server hat nicht rechtzeitig geantwortet",
    ),
    (Key::StreamWhyConnectionLost, "die Verbindung ging verloren"),
    (
        Key::StreamWhyStalled,
        "das Netzwerk nimmt keine Daten mehr an",
    ),
    (
        Key::StreamWhyCertificate,
        "das Zertifikat des Servers konnte nicht geprüft werden",
    ),
    (
        Key::StreamWhyTls,
        "die sichere Verbindung kam nicht zustande",
    ),
    (
        Key::StreamWhyHandshake,
        "der Server hat den Handshake des Protokolls nicht abgeschlossen",
    ),
    (
        Key::StreamWhyRejected,
        "der Server hat den Stream abgelehnt; prüfen Sie den Streamschlüssel",
    ),
    (
        Key::StreamWhyProtocol,
        "der Server hat Daten gesendet, die gegen das Protokoll verstoßen",
    ),
    (Key::StreamWhyPluginOff, "das Plugin läuft nicht"),
    (
        Key::StreamWhyPluginBehind,
        "das Plugin kommt mit dem Stream nicht mit",
    ),
    (
        Key::StreamWhyPluginRefused,
        "das Plugin darf den Stream nicht übernehmen oder übernimmt schon den eines \
         anderen Kanals",
    ),
    (
        Key::StreamWhyInternal,
        "ein interner Fehler hat den Stream gestoppt",
    ),
    (
        Key::StreamDoKey,
        "Kopieren Sie Server und Streamschlüssel erneut von der Plattform in Einstellungen \
         > Ziele und klicken Sie in der Zeile des Kanals auf „Wiederholen“.",
    ),
    (
        Key::StreamDoSetup,
        "Prüfen Sie unter Einstellungen > Ziele Server und Streamschlüssel des Kanals. \
         Streamt er eine eigene Leinwand, prüfen Sie unter Einstellungen > Video, ob diese \
         Leinwand an ist. Klicken Sie dann in der Zeile des Kanals auf „Wiederholen“.",
    ),
    (
        Key::StreamDoCodec,
        "Geben Sie dem Kanal unter Einstellungen > Ziele einen anderen Codec oder ein \
         anderes Protokoll. Setzen Sie bei WHIP die B-Frames unter Einstellungen > Ausgabe \
         auf 0, und wenn Sie den Kanal während einer Aufnahme eingeschaltet haben, beenden \
         Sie die Aufnahme. Beenden Sie dann den Stream und gehen Sie erneut live.",
    ),
    (
        Key::StreamDoAac,
        "Installieren Sie unter Linux FFmpeg mit Ihrer Paketverwaltung, unter einer \
         N-Edition von Windows das Media Feature Pack. Starten Sie Open Record dann neu.",
    ),
    (
        Key::StreamDoAddress,
        "Prüfen Sie die Serveradresse unter Einstellungen > Ziele und die \
         Internetverbindung dieses Computers und klicken Sie dann in der Zeile des Kanals \
         auf „Wiederholen“.",
    ),
    (
        Key::StreamDoServer,
        "Prüfen Sie die Serveradresse unter Einstellungen > Ziele und ob der Server läuft, \
         und klicken Sie dann in der Zeile des Kanals auf „Wiederholen“.",
    ),
    (
        Key::StreamDoNetwork,
        "Prüfen Sie die Internetverbindung dieses Computers und klicken Sie dann in der \
         Zeile des Kanals auf „Wiederholen“. Geht sie sofort wieder verloren, prüfen Sie \
         den Streamschlüssel: Manche Plattformen trennen die Verbindung, wenn er falsch \
         ist.",
    ),
    (
        Key::StreamDoCertificate,
        "Prüfen Sie die Serveradresse unter Einstellungen > Ziele sowie Datum und Uhrzeit \
         dieses Computers. Stimmt beides, sagen Sie dem Betreiber des Servers, dass dessen \
         Zertifikat nicht vertrauenswürdig ist.",
    ),
    (
        Key::StreamDoPlugin,
        "Prüfen Sie unter Einstellungen > Plugins, ob das Plugin an ist, und unter \
         Einstellungen > Ziele, dass kein anderer Kanal es nutzt. Klicken Sie dann in der \
         Zeile des Kanals auf „Wiederholen“.",
    ),
    (
        Key::StreamDoAgain,
        "Klicken Sie in der Zeile des Kanals auf „Wiederholen“. Hilft das nicht, beenden \
         Sie den Stream und gehen Sie erneut live.",
    ),
    (Key::StreamFailedShort, "Ausfall: {reason}"),
    (Key::StreamFailedSentence, "Ausfall: {reason}."),
    (Key::StreamKbps, "{kbps}\u{a0}kbit/s"),
    (Key::StreamMbps, "{whole},{tenth}\u{a0}Mbit/s"),
    (Key::StreamLiveFor, "Live {time}"),
    (Key::StreamLiveForAt, "Live {time} · {bitrate}"),
    (Key::StreamLive, "Live"),
    (Key::StreamLiveAt, "Live · {bitrate}"),
    (Key::StreamDroppedOne, "{count} verloren"),
    (Key::StreamDroppedMany, "{count} verloren"),
    (
        Key::StreamDroppedSentenceOne,
        "Bisher {count} Videoframe verloren ({share}).",
    ),
    (
        Key::StreamDroppedSentenceMany,
        "Bisher {count} Videoframes verloren ({share}).",
    ),
    (Key::StreamShare, "{whole},{tenth}\u{a0}%"),
    (Key::StreamShareUnder, "unter 0,1\u{a0}%"),
    (Key::StreamCongested, "Überlastet"),
    (
        Key::StreamCongestedSentence,
        "Überlastet: Die Verbindung kommt nicht mit, daher gehen Videoframes verloren.",
    ),
    (Key::StreamReconnecting, "Neuverbindung (Versuch {attempt})"),
    (
        Key::StreamReconnectingWhy,
        "Neuverbindung (Versuch {attempt}): {reason}.",
    ),
    (Key::StreamChannelsOne, "{count} Kanal"),
    (Key::StreamChannelsMany, "{count} Kanäle"),
    (Key::StreamOnOf, "{summary}, auf {live} von {channels}"),
    (
        Key::StreamCongestedOn,
        "{summary}, überlastet auf {channels}",
    ),
    (Key::StreamConnecting, "Verbindet…"),
    (Key::StreamStopping, "Endet…"),
    (Key::StreamFailedOn, "{summary}, auf {channels}"),
    (Key::StreamFailedOnMany, "Ausfall auf {channels}"),
    (Key::StreamOnAir, "Auf Sendung seit {time}"),
    (Key::StreamNoteJoin, "{first}; {second}"),
    (
        Key::StreamLostFramesOne,
        "das Programm hat {count} Frame verloren",
    ),
    (
        Key::StreamLostFramesMany,
        "das Programm hat {count} Frames verloren",
    ),
    (
        Key::StreamLeftOutOne,
        "{count} Paket wurde wegen seines Zeitstempels ausgelassen",
    ),
    (
        Key::StreamLeftOutMany,
        "{count} Pakete wurden wegen ihrer Zeitstempel ausgelassen",
    ),
    (
        Key::StreamJumpedOne,
        "die Zeit des Streams ist {count}-mal gesprungen",
    ),
    (
        Key::StreamJumpedMany,
        "die Zeit des Streams ist {count}-mal gesprungen",
    ),
    (
        Key::StreamDriftedOne,
        "der Ton lief {count}-mal vom Bild weg",
    ),
    (
        Key::StreamDriftedMany,
        "der Ton lief {count}-mal vom Bild weg",
    ),
    (Key::ChannelOffline, "Offline"),
    (Key::ChannelStopped, "Beendet"),
    (Key::ChannelConnecting, "Verbindet"),
    (Key::ChannelReconnecting, "Neuverbindung"),
    (Key::ChannelStopping, "Endet"),
    (Key::ChannelFailed, "Ausfall"),
    (Key::ChannelDetail, "{status} · {platform} · {protocol}"),
    (Key::ChannelUnnamed, "Kanal ohne Namen"),
    (Key::PlatformUnknown, "Unbekannte Plattform"),
    (Key::ChannelRetryName, "Wiederholen: {channel}"),
    (Key::ChannelSwitchName, "Auf {channel} live gehen"),
    (
        Key::NotifyDroppedOne,
        "Ein Kanal ist ausgefallen: {reason}.",
    ),
    (
        Key::NotifyDroppedNamed,
        "{channel} ist ausgefallen: {reason}.",
    ),
    (
        Key::NotifyStoppedNamed,
        "{channel} streamt nicht mehr: {reason}.",
    ),
    (
        Key::NotifyDroppedMany,
        "{count} Kanäle sind ausgefallen: {reason}.",
    ),
    (
        Key::NotifyDroppedBody,
        "Open Record verbindet sich von selbst neu.",
    ),
    (
        Key::NotifyStoppedOne,
        "Ein Kanal streamt nicht mehr: {reason}.",
    ),
    (
        Key::NotifyStoppedMany,
        "{count} Kanäle streamen nicht mehr: {reason}.",
    ),
    (Key::GoLiveLabel, "Live gehen"),
    (Key::GoLiveEnd, "Stream beenden"),
    (Key::GoLiveStartingLabel, "Startet…"),
    (Key::GoLiveEndingLabel, "Endet…"),
    (Key::GoLiveChecking, "Der Stream wird geprüft…"),
    (Key::GoLiveNoChannel, "Zuerst einen Kanal einschalten."),
    (Key::GoLiveNoScene, "Zuerst eine Szene hinzufügen."),
    (Key::GoLiveAskTitle, "Stream beenden?"),
    (Key::GoLiveAskPlain, "Er endet auf allen Kanälen."),
    (
        Key::GoLiveAskDelayed,
        "Ihr Publikum liegt {left} zurück. Es sieht den Rest, dann endet der Stream.",
    ),
    (Key::GoLiveCutTitle, "Stream jetzt abbrechen?"),
    (
        Key::GoLiveCutBody,
        "Ihr Publikum hat noch {left} vor sich. Dieser Teil geht verloren.",
    ),
    (Key::GoLiveCutNow, "Jetzt abbrechen"),
    (Key::GoLiveCutKeep, "Zu Ende senden"),
    (Key::GoLiveEndsIn, "Endet in {left}"),
    (
        Key::GoLiveCutHint,
        "Den Stream sofort und ohne den Rest beenden.",
    ),
    (
        Key::GoLiveStart,
        "Auf den eingeschalteten Kanälen live gehen.",
    ),
    (Key::GoLiveStop, "Den Stream auf allen Kanälen beenden."),
    (Key::GoLiveStarting, "Sie gehen live…"),
    (Key::GoLiveStopping, "Der Stream wird beendet…"),
    (
        Key::GoLiveUploadWarning,
        "Der Stream braucht etwa {need}\u{a0}kb/s Upload, mehr als die {usable}\u{a0}kb/s, \
         die er von {capacity}\u{a0}kb/s nutzen sollte ({margin}\u{a0}% bleiben für \
         Spitzen und anderen Datenverkehr frei). Schalten Sie einen Kanal aus oder senken \
         Sie die Bitrate, oder klicken Sie erneut auf „Live gehen“, um trotzdem zu \
         starten.",
    ),
    (
        Key::GoLiveTermsTitle,
        "Auf mehreren Plattformen gleichzeitig:",
    ),
    (Key::GoLiveTermsForbidden, "Verboten bei {platforms}."),
    (
        Key::GoLiveTermsConditions,
        "Unter Bedingungen erlaubt bei {platforms}.",
    ),
    (
        Key::GoLiveTermsUnknown,
        "Regel nicht bekannt für {platforms}.",
    ),
    (
        Key::GoLiveTermsMore,
        "Das hält nichts auf. Einzelheiten stehen unter Einstellungen > Ziele.",
    ),
    (Key::RecordLabel, "Aufnehmen"),
    (Key::RecordStopLabel, "Beenden"),
    (Key::RecordStopName, "Aufnahme beenden"),
    (Key::RecordStartingLabel, "Startet…"),
    (Key::RecordStoppingLabel, "Endet…"),
    (Key::RecordChecking, "Die Aufnahme wird geprüft…"),
    (Key::RecordStarting, "Die Aufnahme startet…"),
    (Key::RecordStopping, "Die Aufnahme wird beendet…"),
    (Key::RecordStartHint, "Aufnahme starten ({shortcut})."),
    (Key::RecordStopHint, "Aufnahme beenden ({shortcut})."),
    (Key::RecordPauseLabel, "Pause"),
    (Key::RecordResumeLabel, "Fortsetzen"),
    (Key::RecordPauseName, "Aufnahme pausieren"),
    (Key::RecordResumeName, "Aufnahme fortsetzen"),
    (
        Key::RecordPauseHint,
        "Aufnahme pausieren; sie geht in derselben Datei weiter.",
    ),
    (
        Key::RecordResumeHint,
        "Die Aufnahme in derselben Datei fortsetzen.",
    ),
    (Key::RecordSaved, "Gespeichert: {file}"),
    (Key::RecordSavedLostOne, "Ein Frame verloren in {file}"),
    (Key::RecordSavedLost, "{count} Frames verloren in {file}"),
    (Key::RecordPaused, "Pausiert: {file}"),
    (Key::RecordRecordingTo, "Aufnahme in {file}"),
    (Key::RecordSaving, "{file} wird gespeichert…"),
    (
        Key::RecordMissing,
        "Die letzte Aufnahme wurde verschoben oder gelöscht.",
    ),
];
