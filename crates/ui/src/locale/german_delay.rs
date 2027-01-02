//! The German texts of `english_delay.rs`.

use super::Key;

/// The keys of the Instant Delay page with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::CategoryInstantDelay, "Sofort-Delay"),
    (
        Key::CategoryInstantDelaySummary,
        "Stream-Delay, Ihre Presets und die Rückfrage vor dem Senken.",
    ),
    (
        Key::SearchWordsInstantDelay,
        "Stream-Delay, Verzögerung, Stream-Sniping, Latenz, Schutz",
    ),
    (
        Key::SearchWordsDelayPerformance,
        "Cache, Datenträger, Festplatte, Lesen, Schreiben, Tempo, RAM",
    ),
    (
        Key::DelayNotRunning,
        "Diese Einstellungen bleiben für das Sofort-Delay gespeichert; diese Version \
         verzögert den Stream noch nicht.",
    ),
    (
        Key::DelayAppliesAtGoLive,
        "Die hier gespeicherten Delays gelten ab dem nächsten Stream. Während der Stream \
         läuft, ändern Sie das Delay neben „Live gehen“.",
    ),
    (Key::DelayReading, "Gespeichertes Delay wird gelesen…"),
    (Key::DelaySection, "Delay"),
    (Key::DelayUnitTitle, "Delays anzeigen in"),
    (Key::DelayUnitSeconds, "Sekunden"),
    (Key::DelayUnitMinutes, "Minuten und Sekunden"),
    (Key::DelaySecondsLabel, "Delay in Sekunden"),
    (Key::DelaySecondsHelp, "Ganze Sekunden, von 0 bis 1200."),
    (Key::DelayMinutesLabel, "Delay in MM:SS"),
    (
        Key::DelayMinutesHelp,
        "Minuten und Sekunden, von 00:00 bis 20:00.",
    ),
    (Key::DelaySecondsValue, "{seconds}\u{a0}s"),
    (Key::DelaySliderName, "Delay, sekundengenau"),
    (Key::DelayLess, "Eine Sekunde weniger"),
    (Key::DelayMore, "Eine Sekunde mehr"),
    (Key::DelayRevert, "Verwerfen"),
    (Key::DelaySaved, "Gespeichert."),
    (
        Key::DelayNotSaved,
        "Die Delay-Einstellungen konnten nicht gespeichert werden: {reason}.",
    ),
    (Key::DelayErrorEmpty, "Geben Sie ein Delay ein."),
    (
        Key::DelayErrorNegative,
        "Ein Delay kann nicht negativ sein.",
    ),
    (
        Key::DelayErrorFraction,
        "Ein Delay ist eine ganze Zahl von Sekunden.",
    ),
    (
        Key::DelayErrorAboveMaximum,
        "Ein Delay beträgt höchstens 1200\u{a0}Sekunden (20:00).",
    ),
    (
        Key::DelayErrorSecondsField,
        "Die Sekunden in MM:SS gehen von 00 bis 59.",
    ),
    (
        Key::DelayErrorInvalid,
        "Geben Sie ganze Sekunden oder MM:SS ein.",
    ),
    (
        Key::DelayDropQuestion,
        "Delay von {from} auf {to} senken? Der Stream wird dann weniger lange \
         zurückgehalten.",
    ),
    (Key::DelayDropKeep, "{from} behalten"),
    (Key::DelayDropConfirm, "Auf {to} senken"),
    (Key::DelayDropSection, "Delay senken"),
    (Key::DelayDropAsk, "Vor starkem Senken fragen"),
    (
        Key::DelayDropAskHelp,
        "Eine Senkung um mindestens 10\u{a0}Sekunden, die das Delay halbiert, oder um \
         mindestens 5\u{a0}Minuten.",
    ),
    (Key::DelayPresetsSection, "Ihre Presets"),
    (
        Key::DelayPresetsNone,
        "Noch kein Preset. Geben Sie dem Delay oben einen Namen, um es als Preset zu \
         behalten.",
    ),
    (Key::DelayPresetNameLabel, "Name des Presets"),
    (
        Key::DelayPresetNameHelp,
        "Behält das Delay oben unter diesem Namen, höchstens 32\u{a0}Zeichen.",
    ),
    (Key::DelayPresetAdd, "Preset hinzufügen"),
    (Key::DelayPresetUse, "Anwenden"),
    (Key::DelayPresetUseName, "{name} anwenden, {delay}"),
    (Key::DelayPresetRename, "Umbenennen"),
    (Key::DelayPresetRenameName, "{name} umbenennen"),
    (Key::DelayPresetRenameLabel, "Neuer Name"),
    (Key::DelayPresetRenameCancel, "Abbrechen"),
    (Key::DelayPresetDelete, "Löschen"),
    (Key::DelayPresetDeleteName, "{name} löschen"),
    (Key::DelayPresetNameEmpty, "Geben Sie einen Namen ein."),
    (
        Key::DelayPresetNameTooLong,
        "Der Name eines Presets hat höchstens 32\u{a0}Zeichen.",
    ),
    (
        Key::DelayPresetNameControl,
        "Der Name eines Presets ist eine Textzeile.",
    ),
    (
        Key::DelayPresetNameTaken,
        "Ein anderes Preset hat diesen Namen.",
    ),
    (
        Key::DelayPresetFull,
        "Sie haben 16\u{a0}Presets, mehr gehen nicht. Löschen Sie eines, um ein neues \
         hinzuzufügen.",
    ),
    (Key::DelayPresetMissing, "Dieses Preset gibt es nicht mehr."),
    (Key::DelayPresetKeysSet, "Hotkey festlegen"),
    (Key::DelayPresetKeysSetName, "Hotkey für {name} festlegen"),
    (Key::DelayPresetKeysChange, "Hotkey ändern"),
    (
        Key::DelayPresetKeysChangeName,
        "Hotkey für {name} ändern, zurzeit {keys}",
    ),
    (Key::DelayPresetKeysCancel, "Abbrechen"),
    (
        Key::DelayPresetKeysCancelName,
        "Tasteneingabe für {name} abbrechen",
    ),
    (Key::DelayPresetKeysRemove, "Hotkey entfernen"),
    (
        Key::DelayPresetKeysRemoveName,
        "Hotkey für {name} entfernen",
    ),
    (Key::DelayPresetKeysPress, "Tasten drücken"),
    (
        Key::DelayPresetKeysPressName,
        "Drücken Sie die Tasten, die {name} im Tab „Produktion“ anwenden. Esc bricht ab.",
    ),
    (
        Key::DelayPresetKeysHeld,
        "{keys} gehört zu einem anderen Tastenkürzel des Tabs „Produktion“: siehe Seite \
         „Hotkeys“.",
    ),
    (
        Key::DelayPresetKeysHeldBy,
        "{keys} wendet schon Ihr Preset {name} an.",
    ),
    (
        Key::DelayPresetKeysRefused,
        "{keys} kann kein Tastenkürzel sein: Halten Sie eine Zusatztaste mit einem \
         Buchstaben oder einer Ziffer oder nutzen Sie eine Funktionstaste.",
    ),
    (
        Key::DelayPresetKeysIdle,
        "Dieses Tastenkürzel tut nichts: Ein anderes nutzt jetzt seine Tasten. Legen Sie \
         andere fest.",
    ),
    (
        Key::DelayPresetKeysInvalid,
        "Diese Tasten lassen sich nicht als Tastenkürzel behalten.",
    ),
    (
        Key::DelayPresetKeysTaken,
        "Ein anderes Preset hat dieses Tastenkürzel.",
    ),
    (Key::DelayFolderSection, "Ordner der Delay-Datei"),
    (
        Key::DelayFolderHelp,
        "Enthält den verzögerten Stream. Die Datei wird gelöscht, wenn das Delay endet.",
    ),
    (Key::DelayFolderReading, "Ordner wird gelesen…"),
    (
        Key::DelayFolderOriginDefault,
        "Standard: der Cache-Ordner von Open Record.",
    ),
    (
        Key::DelayFolderNone,
        "Dieses System nennt keinen Cache-Ordner. Wählen Sie einen Ordner.",
    ),
    (
        Key::DelayFolderFree,
        "{free}\u{a0}GB von {total}\u{a0}GB auf diesem Laufwerk frei.",
    ),
    (
        Key::DelayFolderFreeUnknown,
        "Der freie Platz auf diesem Laufwerk war nicht lesbar.",
    ),
    (Key::DelayFolderChoose, "Ordner wählen"),
    (Key::DelayFolderUseDefault, "Standardordner"),
    (
        Key::DelayFolderUnavailable,
        "In dieser Version lässt sich kein Ordner für das Delay wählen.",
    ),
    (Key::DelayStorageSection, "Speicherung"),
    (Key::DelayProfileTitle, "Profil"),
    (Key::DelayProfileCompetitive, "Wettkampf"),
    (Key::DelayProfileBalanced, "Ausgewogen"),
    (
        Key::DelayProfileCompetitiveHelp,
        "Am wenigsten Last beim Spielen: Der verzögerte Stream wartet auf dem Datenträger, \
         mit wenigen MB Arbeitsspeicher.",
    ),
    (
        Key::DelayProfileBalancedHelp,
        "Sie wählen, wo der verzögerte Stream wartet.",
    ),
    (Key::DelayStorageTitle, "Verzögerten Stream aufbewahren"),
    (Key::DelayStorageDisk, "Datenträger"),
    (Key::DelayStorageHybrid, "Datenträger und RAM"),
    (Key::DelayStorageMemory, "Nur im RAM"),
    (
        Key::DelayStorageDiskHelp,
        "Jedes Delay, mit wenigen MB Arbeitsspeicher.",
    ),
    (Key::DelayPerformance, "Leistungsmodus"),
    (
        Key::DelayPerformanceOnHelp,
        "Schreibt direkt auf den Datenträger und lässt den Cache frei.",
    ),
    (
        Key::DelayPerformanceOffHelp,
        "Nutzt den Cache des Systems: schneller, aber er kann wachsen.",
    ),
    (
        Key::DelayPerformanceWhere,
        "Gilt für das nächste Delay und für Clips auf dem Datenträger. Ein Laufwerk, das \
         direktes Schreiben ablehnt, nutzt den Cache. Für Aufnahmen ändert sich nichts.",
    ),
    (
        Key::DelayStorageHybridHelp,
        "Liest den neuesten Teil aus dem Arbeitsspeicher. Trotzdem wird alles auf den \
         Datenträger geschrieben.",
    ),
    (
        Key::DelayStorageMemoryHelp,
        "Für kurze Delays: Es wird nichts auf den Datenträger geschrieben.",
    ),
    (Key::DelayMemoryLimitLabel, "RAM-Limit in MB"),
    (
        Key::DelayMemoryLimitHelp,
        "Ganze MB, von {least} bis {most}.",
    ),
    (
        Key::DelayMemoryLimitRefused,
        "Das RAM-Limit ist eine ganze Zahl von {least} bis {most}.",
    ),
    (Key::DelayDiskLimitLabel, "Speicherplatz-Limit in GB"),
    (
        Key::DelayDiskLimitHelp,
        "Ganze GB, bis {disk}. Bei 0 begrenzt nur der freie Platz.",
    ),
    (
        Key::DelayDiskLimitRefused,
        "Das Speicherplatz-Limit ist eine ganze Zahl von 0 bis {disk}.",
    ),
    (
        Key::DelayEstimateDisk,
        "{delay} bei bis zu {rate}\u{a0}Mbit/s brauchen höchstens {disk}\u{a0}GB \
         Speicherplatz und {memory}\u{a0}MB Arbeitsspeicher.",
    ),
    (
        Key::DelayEstimateMemory,
        "{delay} bei bis zu {rate}\u{a0}Mbit/s brauchen höchstens {memory}\u{a0}MB \
         Arbeitsspeicher. Es wird nichts auf den Datenträger geschrieben.",
    ),
    (
        Key::DelayEstimateWrites,
        "Geschrieben werden bis zu {second}\u{a0}MB pro Sekunde, {hour}\u{a0}GB pro Stunde \
         Stream.",
    ),
    (
        Key::DelayEstimateOver,
        "Dieses Delay passt nicht in diese Limits: Der Stream startet damit nicht.",
    ),
    (
        Key::DelayPolicyNotRead,
        "Die Einstellungen zur Speicherung konnten nicht gelesen werden: {reason}.",
    ),
    (
        Key::DelayPolicyNotSaved,
        "Die Einstellungen zur Speicherung konnten nicht gespeichert werden: {reason}.",
    ),
    (
        Key::DelayEffectsSection,
        "Während sich das Delay aufbaut und wenn es sinkt",
    ),
    (
        Key::DelayEffectsCompetitive,
        "Wiederholt die letzten Momente, die Ihr Publikum gesehen hat. „Ausgewogen“ bietet \
         auch ein Bild, ein Video oder eine Szene, „Kino“ auch Zeitlupe.",
    ),
    (
        Key::DelayEffectsBalanced,
        "„Kino“ bietet auch Zeitlupe, das Zeichen REPLAY und schnelleres Aufholen.",
    ),
    (Key::DelayProfileCinematic, "Kino"),
    (
        Key::DelayProfileCinematicHelp,
        "Wiederholungen und Aufholen werden neu encodiert, während Sie spielen. Das \
         braucht eine zweite Encoder-Sitzung.",
    ),
    (Key::DelayFiller, "Beim Aufbau des Delays zeigen"),
    (Key::DelayFillerReplay, "Letzte Momente"),
    (Key::DelayFillerMedia, "Bild oder Video"),
    (Key::DelayFillerScene, "Szene"),
    (
        Key::DelayFillerReplayHelp,
        "Momente, die Ihr Publikum schon gesehen hat, oder ein Pausenbild, wenn es keine \
         gibt.",
    ),
    (
        Key::DelayFillerMediaHelp,
        "Die ersten 30\u{a0}Sekunden der Datei in Schleife. Sie gehen ohne Delay raus: \
         Wählen Sie nichts Privates.",
    ),
    (
        Key::DelayFillerSceneHelp,
        "10\u{a0}Sekunden der Szene in Schleife, ohne Ton, Bildschirmaufnahmen, Fenster \
         oder Kameras: Sie gehen ohne Delay raus.",
    ),
    (Key::DelayFillerChooseFile, "Datei wählen…"),
    (Key::DelayFillerPrompt, "Auswählen"),
    (Key::DelayFillerNoScene, "Sie haben noch keine Szene."),
    (
        Key::DelayFillerSceneGone,
        "Die gewählte Szene ist nicht in der offenen Szenensammlung: Stattdessen laufen \
         die letzten Momente.",
    ),
    (Key::DelayReplays, "Moment höchstens wiederholen"),
    (Key::DelayReplaysNever, "Nie"),
    (
        Key::DelayReplaysHelp,
        "So oft darf derselbe Moment in einem Stream wiederkommen. Momente mit der \
         Markierung „Nie wiederholen“ kommen nicht wieder.",
    ),
    (
        Key::DelayReplayBroadcastOnly,
        "Nur was Ihr Publikum gesehen hat",
    ),
    (
        Key::DelayReplayBroadcastOnlyHelp,
        "Ausgeschaltet kann eine Wiederholung auch Übersprungenes zeigen, sobald es für \
         das Delay alt genug ist.",
    ),
    (Key::DelayReplaySign, "Zeichen REPLAY bei Wiederholungen"),
    (
        Key::DelayReplaySignHelp,
        "Steht in der linken oberen Ecke des Bildes. Braucht einen H.264-Stream.",
    ),
    (Key::DelaySlowMotion, "Wiederholungstempo"),
    (
        Key::DelaySlowMotionHelp,
        "Die Tonhöhe bleibt gleich. Braucht einen H.264-Stream.",
    ),
    (Key::DelayOwnSpeed, "Originaltempo"),
    (Key::DelayCatchUp, "Delay nach und nach senken"),
    (
        Key::DelayCatchUpHelp,
        "Frames auslassen kostet nichts. Schneller abspielen wirkt flüssiger.",
    ),
    (Key::DelayCatchUpDrops, "Durch Auslassen von Frames"),
    (Key::DelaySkipMarked, "Markiertes überspringen"),
    (
        Key::DelaySkipMarkedHelp,
        "Überspringt zuerst die Menüs, Warteschlangen und Ladebildschirme, die Sie \
         markiert haben.",
    ),
    (Key::DelayMarksSection, "Markieren, was gerade läuft"),
    (Key::DelayMarkMenu, "Menü"),
    (Key::DelayMarkMatchmaking, "Spielersuche"),
    (Key::DelayMarkLoading, "Laden"),
    (Key::DelayMarkBrb, "Abwesend"),
    (Key::DelayMarkNeverReplay, "Nie wiederholen"),
    (Key::DelayLiveSection, "Live gehaltene Quellen"),
    (
        Key::DelayLiveHelp,
        "Sofort zu hören, während der übrige Stream verzögert ist. Nichts schützt sie.",
    ),
    (
        Key::DelayLiveCompetitive,
        "Das Profil „Wettkampf“ verzögert jede Quelle. Wählen Sie oben „Ausgewogen“, um \
         eine live zu halten.",
    ),
    (Key::DelayLiveMicrophone, "{name} (Mikrofon)"),
    (Key::DelayLiveBus, "Alles aus {name}"),
    (Key::DelayLiveKeep, "{name} live halten"),
    (Key::DelayLiveChannels, "Live hören auf"),
    (
        Key::DelayLiveChannel,
        "Gehaltene Quellen auf {name} live hören",
    ),
    (
        Key::DelayLiveQuestion,
        "Ohne das Delay zu hören: {inputs}. Ihr Publikum hört sie im selben Moment, mit \
         allem, was sie über Ihr Spiel oder Ihr Team verraten.",
    ),
    (Key::DelayLiveKeepDelayed, "Verzögert lassen"),
    (Key::DelayLiveKeepLive, "Live halten"),
    (
        Key::DelayLiveOutdated,
        "Das Audio-Routing hat sich seit Ihrer Zustimmung geändert: Jede Quelle ist \
         verzögert, bis Sie erneut antworten.",
    ),
    (Key::DelayLiveAskAgain, "Zeigen, was live wäre"),
    (
        Key::DelayLiveNotRead,
        "Die live gehaltenen Quellen konnten nicht gelesen werden: {reason}.",
    ),
    (
        Key::DelayLiveNotSaved,
        "Die live gehaltenen Quellen konnten nicht gespeichert werden: {reason}.",
    ),
    (
        Key::DelayLowerGradual,
        "Ein niedrigeres Delay nach und nach erreichen, statt vorzuspringen",
    ),
    (
        Key::DelayLowerSave,
        "Übersprungenes als Clip im Aufnahmeordner speichern",
    ),
    (
        Key::DelayFailureSection,
        "Wenn der verzögerte Stream nicht nutzbar ist",
    ),
    (
        Key::DelayFailureTitle,
        "Nach einem verlorenen oder beschädigten Teil, bei vollem Datenträger oder neuer \
         Encoder-Sitzung",
    ),
    (Key::DelayFailureFill, "Füllen, dann weiter"),
    (Key::DelayFailureStop, "Kanal beenden"),
    (
        Key::DelayFailureFillHelp,
        "Zeigt, was Ihr Publikum schon gesehen hat, oder ein Pausenbild. Der Kanal geht \
         nie live.",
    ),
    (
        Key::DelayFailureStopHelp,
        "Der Kanal bekommt bis zum Ende des Streams nichts mehr. Er geht nie live.",
    ),
    (Key::DelayPlanSection, "Kanäle"),
    (
        Key::DelayPlanHelp,
        "Hält die Kanäle aller Plattformen mindestens so weit zurück. Eigene Server \
         bleiben außen vor.",
    ),
    (Key::DelayPlanModeTitle, "Delay der Kanäle"),
    (Key::DelayPlanModeAll, "Ein Delay für alle"),
    (Key::DelayPlanModeEach, "Je ein eigenes Delay"),
    (
        Key::DelayPlanMinimumLabel,
        "Minimum des Wettkampfschutzes in Sekunden",
    ),
    (
        Key::DelayPlanMinimumHelp,
        "Ganze Sekunden, von 0 bis 1200. 0 schaltet ihn aus.",
    ),
    (
        Key::DelayPlanPublic,
        "Öffentlich: Der Wettkampfschutz gilt.",
    ),
    (Key::DelayPlanExempt, "Eigener Server: darf auf 0 bleiben."),
    (
        Key::DelayPlanCovered,
        "Auf Ihren Wunsch geschützt: Der Wettkampfschutz gilt.",
    ),
    (
        Key::DelayPlanLeftOut,
        "Auf Ihren Wunsch ausgenommen: darf auf 0 bleiben.",
    ),
    (
        Key::DelayPlanCover,
        "{name} mit dem Wettkampfschutz schützen",
    ),
    (Key::DelayPlanCoverShort, "Wettkampfschutz"),
    (Key::DelayPlanChannelLabel, "Delay von {name} in Sekunden"),
    (
        Key::DelayPlanAllowBelow,
        "{name} unter dem Minimum erlauben",
    ),
    (Key::DelayPlanAllowBelowShort, "Unter dem Minimum erlauben"),
    (
        Key::DelayPlanBelowMinimum,
        "Warnung: {name} läuft mit {seconds}\u{a0}s, unter dem Minimum des \
         Wettkampfschutzes von {minimum}\u{a0}s.",
    ),
    (
        Key::DelayPlanRaised,
        "{name} läuft mit {minimum}\u{a0}s: Der Wettkampfschutz hat das Delay auf das \
         Minimum angehoben.",
    ),
    (
        Key::DelayPlanOtherCanvas,
        "Mit einem Delay streamt {name} die Leinwand {program} statt {canvas}. Um {canvas} \
         zu behalten, setzen Sie jedes Delay auf 0.",
    ),
    (
        Key::DelayPlanNoChannels,
        "Noch kein Kanal. Fügen Sie einen unter Einstellungen, „Ziele“ hinzu, um ihm ein \
         eigenes Delay zu geben.",
    ),
    (
        Key::DelayPlanNotRead,
        "Das Delay der einzelnen Kanäle konnte nicht gelesen werden: {reason}.",
    ),
    (
        Key::DelayPlanNotSaved,
        "Das Delay der einzelnen Kanäle konnte nicht gespeichert werden: {reason}.",
    ),
    (
        Key::DelayPlanTooMany,
        "Es werden Delays für höchstens 64\u{a0}Kanäle gespeichert.",
    ),
    (
        Key::DelayPlanQuestion,
        "Diese Änderung speichern? {name} liefe mit {seconds}\u{a0}s, also mit deutlich \
         weniger Schutz.",
    ),
];
