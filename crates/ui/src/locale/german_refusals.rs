//! The German texts of `english_refusals.rs`.

use super::Key;

/// The keys of those refusals with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::RefusedItemFlattened,
        "Dieses Element ist auf nichts zusammengedrückt.",
    ),
    (
        Key::RefusedItemCut,
        "Zu viele verschachtelte Szenen schneiden dieses Element ab.",
    ),
    (
        Key::RefusedItemHidden,
        "Die Quelle ist ausgeblendet: Der Effekt kann nicht laufen.",
    ),
    (
        Key::RefusedAlertsNotDrawn,
        "Das Alert-Widget konnte nicht gezeichnet werden.",
    ),
    (
        Key::RefusedAlertsRange,
        "Eine Einstellung des Alert-Widgets ist nicht erlaubt.",
    ),
    (
        Key::RefusedAlertsNoFont,
        "Für das Alert-Widget ist keine Schriftart installiert.",
    ),
    (
        Key::RefusedChatRange,
        "Eine Einstellung des Chat-Widgets ist nicht erlaubt.",
    ),
    (
        Key::RefusedChatNoFont,
        "Für das Chat-Widget ist keine Schriftart installiert.",
    ),
    (
        Key::RefusedTextNotDrawn,
        "Der Text konnte nicht gezeichnet werden.",
    ),
    (
        Key::RefusedTextNoFont,
        "Für Text ist keine Schriftart installiert.",
    ),
    (
        Key::RefusedTextTooLarge,
        "Der Text ist zu groß zum Zeichnen: höchstens {side}\u{a0}Pixel pro Seite und \
         {area}\u{a0}Megapixel.",
    ),
    (
        Key::RefusedPlaylistNone,
        "Keines der Videos der Playlist lässt sich abspielen. {reason}",
    ),
    (
        Key::RefusedSlideImage,
        "Bild {number} von {total}: {reason}",
    ),
    (
        Key::RefusedNoVideoHere,
        "Videodateien sind auf diesem System noch nicht lesbar.",
    ),
    (
        Key::RefusedSwitchNotSaved,
        "Die Wahl wurde nicht gespeichert ({reason}).",
    ),
    (
        Key::RefusedSetupNotFinished,
        "Windows konnte {action} der Kamera nicht abschließen.",
    ),
    (Key::RefusedSetupInstalling, "das Installieren"),
    (Key::RefusedSetupRemoving, "das Entfernen"),
    (Key::RefusedOwnEncoder, "Aufnahme mit eigenem Encoder."),
    (
        Key::RefusedOwnEncoderWhy,
        "Aufnahme mit eigenem Encoder: {reason}.",
    ),
    (
        Key::RefusedOwnPicture,
        "sie nimmt ein anderes Bild auf als der Stream",
    ),
    (
        Key::RefusedOwnCodec,
        "sie nutzt einen anderen Codec als der Stream",
    ),
    (
        Key::RefusedOwnSize,
        "sie nutzt eine andere Größe als der Stream",
    ),
    (
        Key::RefusedOwnRate,
        "sie nutzt eine andere Bildrate als der Stream",
    ),
    (
        Key::RefusedOwnContainer,
        "ihr Dateityp kann das Video des Streams nicht enthalten",
    ),
    (
        Key::RefusedOwnFixedRate,
        "der Encoder des Streams kann seine Bitrate im Betrieb nicht ändern",
    ),
    (
        Key::RefusedDelayNotHere,
        "Das Sofort-Delay läuft in dieser Version nicht",
    ),
    (
        Key::RefusedDelayAsk,
        "das senkt das Delay stark: Es braucht eine Bestätigung",
    ),
    (
        Key::RefusedStreamSettings,
        "zu viele verschiedene Stream-Einstellungen auf einmal; geben Sie einigen Kanälen \
         dieselben",
    ),
    (Key::RefusedRelayUrl, "die Relay-URL passt nicht: {reason}"),
    (
        Key::RefusedRelayKey,
        "der Streamschlüssel des Relays passt nicht: {reason}",
    ),
    (Key::RefusedRelayNone, "kein Relay festgelegt"),
    (
        Key::RefusedRelayTaken,
        "ein Kanal nutzt die Kennung, die für den Schlüssel des Relays reserviert ist; \
         entfernen Sie ihn zuerst",
    ),
    (
        Key::RefusedUploadRange,
        "der Upload muss zwischen 1 und {max}\u{a0}kb/s liegen",
    ),
    (
        Key::RefusedUrlTooLong,
        "die URL ist länger als 2048\u{a0}Byte",
    ),
    (
        Key::RefusedUrlAscii,
        "die URL enthält Zeichen außerhalb von ASCII",
    ),
    (Key::RefusedUrlSpaces, "die URL enthält Leerzeichen"),
    (Key::RefusedUrlControl, "die URL enthält ein Steuerzeichen"),
    (
        Key::RefusedUrlNoScheme,
        "die URL beginnt nicht mit einem Schema wie rtmps://",
    ),
    (
        Key::RefusedUrlScheme,
        "die URL muss für dieses Protokoll mit {scheme}:// beginnen",
    ),
    (
        Key::RefusedUrlWhip,
        "eine WHIP-URL braucht https; http geht nur zu diesem Computer",
    ),
    (Key::RefusedUrlNoHost, "die URL enthält keinen Servernamen"),
    (
        Key::RefusedUrlHost,
        "der Server in der URL ist kein gültiger Name und keine gültige Adresse",
    ),
    (
        Key::RefusedUrlPort,
        "der Port in der URL ist keine Zahl von 1 bis 65535",
    ),
    (
        Key::RefusedUrlUser,
        "die URL enthält Benutzernamen oder Passwort; Zugangsdaten gehören ins Feld für \
         den Streamschlüssel",
    ),
    (Key::RefusedUrlFragment, "die URL enthält ein #-Fragment"),
    (
        Key::RefusedUrlSecret,
        "die SRT-URL enthält eine Passphrase oder streamid; die Passphrase gehört in ihr \
         Feld und die Stream-ID ins Feld für den Streamschlüssel",
    ),
    (Key::RefusedKeyEmpty, "der Streamschlüssel ist leer"),
    (
        Key::RefusedKeyTooLong,
        "der Streamschlüssel ist länger als 1024\u{a0}Byte",
    ),
    (
        Key::RefusedKeySpaces,
        "der Streamschlüssel enthält Leerzeichen",
    ),
    (
        Key::RefusedKeyControl,
        "der Streamschlüssel enthält ein Steuerzeichen",
    ),
    (Key::RefusedNodeInput, "Eingang {id}"),
    (Key::RefusedNodeTrack, "Spur {id}"),
    (Key::RefusedNodeProcessor, "Prozessor {id}"),
    (Key::RefusedNodeConnection, "Verbindung {id}"),
    (Key::RefusedNodeGroup, "Gruppe {id}"),
    (Key::RefusedNodePreset, "Preset {id}"),
    (Key::RefusedNodeEffectPreset, "Effekt-Preset {id}"),
    (Key::RefusedWhatTracks, "Spuren"),
    (Key::RefusedWhatInputs, "Eingänge"),
    (Key::RefusedWhatNodes, "Knoten"),
    (Key::RefusedWhatConnections, "Verbindungen"),
    (Key::RefusedWhatMixes, "Mixe von Zielen"),
    (Key::RefusedWhatGroups, "Gruppen"),
    (Key::RefusedWhatMetadata, "Metadaten"),
    (Key::RefusedWhatChains, "Effektketten"),
    (Key::RefusedRouteRecording, "Aufnahme"),
    (Key::RefusedRouteStreaming, "Stream"),
    (Key::RefusedRouteMonitoring, "Mithören"),
    (Key::RefusedOutputRecorded, "die aufgenommene Spur {id}"),
    (Key::RefusedOutputStreaming, "den Stream-Mix"),
    (Key::RefusedOutputVod, "die VOD-Spur"),
    (Key::RefusedOutputDestination, "den Mix von Ziel {id}"),
    (Key::RefusedIdInUse, "die Kennung {id} ist schon vergeben"),
    (
        Key::RefusedIndexPastEnd,
        "Position {index} liegt hinter dem Ende ({len})",
    ),
    (
        Key::RefusedWrongEffect,
        "Effekt {number} ist von der Art {found}, nicht {expected}",
    ),
    (
        Key::RefusedSendLevel,
        "der Pegel von {link} muss zwischen Stille und +24\u{a0}dB liegen",
    ),
    (
        Key::RefusedLimitReached,
        "höchstens {most} {what} sind erlaubt",
    ),
    (
        Key::RefusedPasteLimit,
        "nach dem Einfügen wären es mehr als {most} {what}",
    ),
    (
        Key::RefusedNameRules,
        "ein Name hat 1 bis {max} Zeichen und kein Steuerzeichen",
    ),
    (
        Key::RefusedNoRoom,
        "im Routing ist kein Platz für einen weiteren Eingang oder Ausgang",
    ),
    (Key::RefusedAlreadyCaptured, "{name} nimmt das schon auf"),
    (
        Key::RefusedNoFactoryPreset,
        "das eingebaute Effekt-Preset {number} gibt es nicht",
    ),
    (
        Key::RefusedEffectPresetLimit,
        "höchstens {max} Effekt-Presets sind erlaubt",
    ),
    (
        Key::RefusedNoEffectToSave,
        "{node}: kein Effekt zum Speichern",
    ),
    (
        Key::RefusedTrimRange,
        "der Eingangspegel von {node} muss zwischen Stille und +24\u{a0}dB liegen",
    ),
    (
        Key::RefusedSyncRange,
        "die Verzögerung von {node} muss zwischen 0 und 1000\u{a0}ms liegen",
    ),
    (
        Key::RefusedLinkGainRange,
        "der Gain der Verbindung von {from} zu {to} muss zwischen Stille und +24\u{a0}dB \
         liegen",
    ),
    (Key::RefusedNoLink, "keine Verbindung von {from} zu {to}"),
    (Key::RefusedNothingToUndo, "nichts rückgängig"),
    (Key::RefusedNothingToRedo, "nichts zu wiederholen"),
    (
        Key::RefusedIdTwice,
        "die Kennung {id} wird mehrfach genutzt",
    ),
    (
        Key::RefusedIdCounter,
        "der Zähler der Kennungen ({next}) liegt nicht über der Kennung {used}",
    ),
    (
        Key::RefusedOverLimit,
        "{count} {what}, höchstens {max} sind erlaubt",
    ),
    (
        Key::RefusedInvalidName,
        "{subject}: der Name ist nicht erlaubt",
    ),
    (
        Key::RefusedGainOutside,
        "{subject}: der Gain liegt nicht zwischen 0 und {max}",
    ),
    (
        Key::RefusedPanOutside,
        "{subject}: das Panorama liegt nicht zwischen -1 und 1",
    ),
    (
        Key::RefusedTrimOutside,
        "{subject}: der Eingangspegel liegt nicht zwischen Stille und +24\u{a0}dB",
    ),
    (
        Key::RefusedSyncOutside,
        "{subject}: die Verzögerung ist länger als eine Sekunde",
    ),
    (
        Key::RefusedMetadataInvalid,
        "{subject}: eine Metadatenangabe ist nicht erlaubt",
    ),
    (
        Key::RefusedBalanceOutside,
        "{subject}: die Balance liegt nicht zwischen -1 und 1",
    ),
    (
        Key::RefusedBalanceStereo,
        "{subject}: die Balance braucht einen Stereo-Eingang",
    ),
    (
        Key::RefusedKeyNodeMissing,
        "{subject}: er steuert einen Knoten, den es nicht gibt",
    ),
    (
        Key::RefusedKeyOfKey,
        "{subject}: ein Sidechain-Eingang kann keinen Sidechain-Eingang steuern",
    ),
    (
        Key::RefusedKeyTwice,
        "{subject}: ein anderer Sidechain-Eingang steuert denselben Knoten",
    ),
    (
        Key::RefusedLinkIntoInput,
        "{link}: ein Eingang kann keine Verbindung empfangen",
    ),
    (
        Key::RefusedLinkFromKey,
        "{link}: ein Sidechain-Eingang speist keinen Knoten",
    ),
    (
        Key::RefusedLinkToItself,
        "{link}: ein Knoten kann sich nicht selbst speisen",
    ),
    (
        Key::RefusedLinkMissingNode,
        "{link} verweist auf etwas, das fehlt: {node}",
    ),
    (
        Key::RefusedLinkTwice,
        "{link} verbindet dieselben Knoten wie {other}",
    ),
    (Key::RefusedLoop, "Rückkopplung: {path}"),
    (
        Key::RefusedChannelOutside,
        "{subject}: Route {index} nutzt einen Kanal, den es hier nicht gibt",
    ),
    (
        Key::RefusedNoRecordedTrack,
        "es wird keine Spur aufgenommen",
    ),
    (
        Key::RefusedDefaultTrack,
        "die Standardspur muss eine der aufgenommenen Spuren sein",
    ),
    (
        Key::RefusedRouteNoTrack,
        "Spur {id} der Route {route} gibt es nicht",
    ),
    (Key::RefusedTrackTwice, "Spur {id} wird zweimal aufgenommen"),
    (
        Key::RefusedRouteNoBus,
        "die Route {route} verweist auf {bus}, den es nicht gibt",
    ),
    (Key::RefusedNotMonitorBus, "{bus} ist kein Mithörbus"),
    (Key::RefusedNotDeviceOutput, "{bus} ist keine Geräteausgabe"),
    (Key::RefusedTwoMasters, "es gibt mehr als einen Master-Bus"),
    (
        Key::RefusedMixNoInput,
        "der Mix von Ziel {id} verweist auf etwas, das fehlt: {node}",
    ),
    (Key::RefusedTwoMixes, "Ziel {id} hat mehr als einen Mix"),
    (
        Key::RefusedMonitorFeeds,
        "{bus} ist ein Mithörbus und speist {output}",
    ),
    (
        Key::RefusedLayoutNoNode,
        "die Anordnung im Editor verweist auf etwas, das fehlt: {node}",
    ),
    (
        Key::RefusedChainNoNode,
        "eine Effektkette liegt auf etwas, das fehlt: {node}",
    ),
    (
        Key::RefusedEffectAt,
        "Effekte von {node}, Effekt {number}: {error}",
    ),
    (Key::RefusedEffectsOf, "Effekte von {node}: {error}"),
    (
        Key::RefusedLayoutNotEncoded,
        "Spur {id} ist {layout}, was {codec} nicht encodieren kann",
    ),
    (
        Key::RefusedBitrateNotEncoded,
        "Spur {id} wird mit {kbps}\u{a0}kbit/s aufgenommen, was {codec} für {layout} nicht \
         annimmt",
    ),
    (Key::RefusedLayoutStereo, "Stereo"),
    (
        Key::RefusedNoDefaultOutput,
        "es gibt kein Standard-Wiedergabegerät",
    ),
    (
        Key::RefusedNoDefaultInput,
        "es gibt kein Standard-Aufnahmegerät",
    ),
    (
        Key::RefusedNotAnOutput,
        "dieses Audiogerät nimmt auf, gebraucht wird ein Wiedergabegerät",
    ),
    (
        Key::RefusedNotAnInput,
        "dieses Audiogerät gibt wieder, gebraucht wird ein Aufnahmegerät",
    ),
    (Key::RefusedDeviceDisabled, "das Audiogerät ist deaktiviert"),
    (
        Key::RefusedDeviceNotPresent,
        "das Audiogerät ist nicht vorhanden",
    ),
    (
        Key::RefusedDeviceUnplugged,
        "am Audiogerät ist nichts angeschlossen",
    ),
    (
        Key::RefusedAudioBackend,
        "das Audiosystem {backend} hat abgelehnt: {error}",
    ),
    (Key::RefusedMixPlan, "dieser Mix ist nicht möglich: {error}"),
    (Key::RefusedNoTap, "den Abgriff {number} gibt es nicht"),
    (Key::RefusedTapLimit, "zu viele Abgriffe (höchstens {max})"),
    (
        Key::RefusedBufferShort,
        "{frames} Frames sind weniger, als dieses Gerät erlaubt (mindestens {min} Frames)",
    ),
    (
        Key::RefusedBufferLong,
        "{frames} Frames sind mehr, als dieses Gerät erlaubt (höchstens {max} Frames)",
    ),
    (
        Key::RefusedBufferStep,
        "dieses Gerät nimmt Puffer von {min} Frames plus Schritte von {step}; {frames} \
         Frames gehören nicht dazu, am nächsten liegen {nearest} Frames",
    ),
    (
        Key::RefusedBufferLatency,
        "ein Eingangspuffer von {period} ist länger als die Latenz der Audio-Engine \
         ({latency}); statt dieses Eingangs wäre Stille zu hören",
    ),
    (Key::RefusedAtCapture, "Bildaufnahme: {error}"),
    (Key::RefusedAtEncoder, "Encoder: {error}"),
    (Key::RefusedAtFile, "Schreiben der Datei: {error}"),
    (Key::RefusedAtThread, "Programm-Thread: {error}"),
    (Key::RefusedAtSound, "Audio: {error}"),
    (Key::RefusedAtPause, "Pause: {error}"),
    (
        Key::RefusedBadPlan,
        "diese Aufnahmeeinstellungen passen nicht zusammen: {error}",
    ),
    (
        Key::RefusedCapturePermission,
        "das System erlaubt diese Bildaufnahme nicht: {what}",
    ),
    (
        Key::RefusedCaptureWindowRefused,
        "das System lehnt die Aufnahme dieses Fensters ab",
    ),
    (
        Key::RefusedCaptureConfig,
        "diese Bildaufnahme wird nicht unterstützt: {error}",
    ),
    (
        Key::RefusedCaptureInit,
        "die Bildaufnahme konnte nicht starten: {error}",
    ),
    (
        Key::RefusedCaptureLost,
        "das Gerät ging verloren, es kann zurückkommen",
    ),
    (Key::RefusedCaptureLostForGood, "das Gerät ging verloren"),
    (Key::RefusedSourceClosed, "die Quelle wurde geschlossen"),
    (
        Key::RefusedBackendFailed,
        "das Modul {backend} hat abgelehnt: {error}",
    ),
    (
        Key::RefusedEncoderConfig,
        "diese Encoder-Einstellungen werden nicht unterstützt: {error}",
    ),
    (
        Key::RefusedEncoderInit,
        "der Encoder konnte nicht starten: {error}",
    ),
    (Key::RefusedEncoderLost, "das Gerät ging verloren"),
    (
        Key::RefusedEncoderFrame,
        "ein Bild hat nicht das richtige Format: {error}",
    ),
    (Key::RefusedEncoderBusy, "der Encoder ist beschäftigt"),
    (Key::RefusedFileUnsupported, "nicht unterstützt: {error}"),
    (
        Key::RefusedFilePacket,
        "ein Paket konnte nicht geschrieben werden: {error}",
    ),
    (
        Key::RefusedFileState,
        "die Datei hat diesen Schreibvorgang nicht erwartet: {error}",
    ),
    (
        Key::RefusedFileIo,
        "die Datei konnte nicht geschrieben werden: {error}",
    ),
    (
        Key::RefusedStingerRate,
        "ein Stinger läuft mit {min} bis {max} Bildern pro Sekunde",
    ),
    (
        Key::RefusedDefectIndex,
        "der Index der Fragmente ist falsch aufgebaut",
    ),
];
