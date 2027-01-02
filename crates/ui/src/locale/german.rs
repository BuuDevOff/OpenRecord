//! The German table of the catalog: "Sie" throughout, infinitives on buttons,
//! no space before `:`, `;`, `?` and `!`, and German quotation marks.

use super::Key;

/// The tables of the language, one per area.
pub(super) const TABLES: &[&[(Key, &str)]] = &[
    TABLE,
    super::german_settings::TABLE,
    super::german_shell::TABLE,
    super::german_production::TABLE,
    super::german_audio::TABLE,
    super::german_search::TABLE,
    super::german_projectors::TABLE,
    super::german_recovery::TABLE,
    super::german_library::TABLE,
    super::german_marketplace::TABLE,
    super::german_indicators::TABLE,
    super::german_scenes::TABLE,
    super::german_inspector::TABLE,
    super::german_transform::TABLE,
    super::german_browser::TABLE,
    super::german_chat::TABLE,
    super::german_delay::TABLE,
    super::german_delay_control::TABLE,
    super::german_stats::TABLE,
    super::german_studio::TABLE,
    super::german_widgets::TABLE,
    super::german_motion::TABLE,
    super::german_notices::TABLE,
    super::german_output::TABLE,
    super::german_plugins::TABLE,
    super::german_plugin_actions::TABLE,
    super::german_startup::TABLE,
    super::german_upkeep::TABLE,
    super::german_adaptive::TABLE,
    super::german_processing::TABLE,
    super::german_rail::TABLE,
    super::german_keys::TABLE,
    super::german_hotkeys::TABLE,
    super::german_causes::TABLE,
    super::german_destinations::TABLE,
    super::german_platforms::TABLE,
    super::german_backup::TABLE,
    super::german_other_programs::TABLE,
    super::german_import_report::TABLE,
    super::german_setting_controls::TABLE,
    super::german_card_effects::TABLE,
    super::german_controls::TABLE,
    super::german_effects::TABLE,
    super::german_inspect::TABLE,
    super::german_service::TABLE,
    super::german_software_encoding::TABLE,
    super::german_refusals::TABLE,
    super::german_transports::TABLE,
    super::german_panels::TABLE,
    super::german_inputs::TABLE,
    super::german_upload::TABLE,
    super::german_setup::TABLE,
    super::german_welcome::TABLE,
    super::german_source_recordings::TABLE,
    super::german_automation::TABLE,
    super::german_layers::TABLE,
];

/// The keys whose German text is the English one: names and words
/// German spells the same way. The catalog's tests check that every
/// other key differs from its English text.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[
    Key::LanguageSystem,
    Key::NamesExampleCanvas,
    Key::MixerTabPatchbay,
    Key::PanLeftShort,
    Key::PanRightShort,
    Key::MixerAddPlugins,
    Key::SendPreEffects,
    Key::SendPre,
    Key::SendPost,
    Key::ColourCyan,
    Key::LabelFieldName,
    Key::PatchKindMix,
    Key::PatchPreEffectsGain,
    Key::PatchPreGain,
    Key::CategoryAutomation,
    Key::AutomationVariableName,
    Key::AutomationRunLine,
    Key::AutomationDb,
    Key::AutomationCheckStream,
    Key::AutomationCheckVariable,
    Key::AutomationPc,
    Key::AutomationVariable,
    Key::AutomationFilter,
    Key::AutomationAnimation,
    Key::SourceKindBrowser,
    Key::EffectPreset,
    Key::ChatBadgeModerator,
    Key::ChatBadgeVip,
    Key::ChatLinks,
    Key::ChatCount,
    Key::ChatEmojiSmileys,
    Key::ChatOutcome,
    Key::ChatTimeUtc,
    Key::PanelClips,
    Key::PanelReplay,
    Key::PanelScreenshot,
    Key::PanelChat,
    Key::PanelSystem,
    Key::PanelNotDrawnOne,
    Key::PanelPcCanvas,
    Key::PanelName,
    Key::DelaySection,
    Key::DelayMinutesLabel,
    Key::DelayQuickReady,
    Key::DelayQuickSentence,
    Key::DelayPanelSlider,
    Key::DestOptional,
    Key::DestPassphrase,
    Key::DestServer,
    Key::DestPluginName,
    Key::DestStream,
    Key::FxEq,
    Key::FxLimiter,
    Key::FxExpander,
    Key::FxDelay,
    Key::FxQ,
    Key::FxGain,
    Key::FxRatio,
    Key::FxKnee,
    Key::FxAttack,
    Key::FxRelease,
    Key::FxFeedback,
    Key::FxMix,
    Key::FxOption,
    Key::FxBand,
    Key::FxRms,
    Key::FxPresets,
    Key::HotkeysSpoken,
    Key::ImportReportCount,
    Key::ImportReportFilter,
    Key::ImportReportRow,
    Key::IndicatorSpoken,
    Key::IndicatorJoin,
    Key::IndicatorCaptionEncoder,
    Key::InspectAlpha,
    Key::InspectMagenta,
    Key::InspectorBlendNormal,
    Key::InspectorGamma,
    Key::InspectorKnobName,
    // The keyboards of a Mac say "ctrl" in German too.
    #[cfg(target_os = "macos")]
    Key::KeyNameCtrl,
    Key::KeyNameCmd,
    Key::KeyNameAlt,
    Key::KeyNameEsc,
    Key::KeyNameReturn,
    Key::LibraryReplays,
    Key::LibraryScreenshots,
    Key::LibraryPause,
    Key::LibraryPhoto,
    Key::LibraryZoom,
    Key::MarketplaceDetails,
    Key::MarketplaceVersion,
    Key::PairLine,
    Key::AnimationTitle,
    Key::OtherChange,
    Key::OutputEncoderBitrate,
    Key::OutputEncoderPreset,
    Key::PanelWindowTitle,
    Key::HotkeysPluginAction,
    Key::CategoryPlugins,
    Key::StreamLiveFor,
    Key::StreamLiveForAt,
    Key::StreamLive,
    Key::StreamLiveAt,
    Key::StreamNoteJoin,
    Key::ChannelOffline,
    Key::ChannelDetail,
    Key::RecordPauseLabel,
    Key::RailStatusLine,
    Key::RailText,
    Key::RailName,
    Key::RecoveryActionName,
    Key::SourceKindText,
    Key::SourceKindPlugin,
    Key::DeviceFormat,
    Key::MediaPause,
    Key::MediaVideos,
    Key::MediaSoundOfFile,
    Key::SettingPartOf,
    Key::CategoryVideo,
    Key::CategoryAudio,
    Key::CategoryHotkeys,
    Key::CategoryUpdates,
    Key::PageVersion,
    Key::AccountsKind,
    Key::PlatformGaming,
    Key::PlatformVideo,
    Key::PlatformRegional,
    Key::AudioMono,
    Key::AudioStereo,
    Key::AudioRoutingTitle,
    Key::CameraNameSection,
    Key::VideoRec709,
    Key::VideoRec601,
    Key::SetupVersion,
    Key::MarketplaceTitle,
    Key::MarketplaceWidgets,
    Key::SystemTitle,
    Key::SystemNoticeLine,
    Key::AppearanceMica,
    Key::AppearanceMotionSystem,
    Key::SelectionPc,
    Key::ShellTabMarketplace,
    Key::SourceRecRunning,
    Key::SourceRecName,
    Key::SourceRecCodec,
    Key::SourceRecEncoder,
    Key::SourceRecBitrate,
    Key::SourceRecContainer,
    Key::PrivacyLevelStandard,
    Key::StatsLostCapture,
    Key::StatsLostEncoder,
    Key::StatsUpload,
    Key::StudioSettingsLine,
    Key::StudioKindStinger,
    Key::TransformPosition,
    Key::TransformX,
    Key::TransformY,
    Key::ScaleFilterBilinear,
    Key::UploadRelay,
    Key::ChatWidgetLinks,
    Key::AlertWidgetAnimation,
    Key::AlertAnimationPop,
    Key::AlertKindRaid,
    Key::AlertKindCheer,
    Key::AlertWidgetTest,
];

/// The keys of the first areas with their German text: the Language section
/// and the Recording page.
const TABLE: &[(Key, &str)] = &[
    (Key::CommonSave, "Speichern"),
    (Key::CommonUseDefault, "Standard"),
    (Key::LanguageSection, "Sprache"),
    (Key::LanguageTitle, "Sprache der Oberfläche"),
    (Key::LanguageSystem, "System"),
    (
        Key::LanguageFollowsSystem,
        "„System“ folgt der Anzeigesprache dieses Computers: {language}.",
    ),
    (
        Key::LanguageSystemUnsupported,
        "Die Anzeigesprache dieses Computers gibt es hier noch nicht, daher nutzt „System“ \
         Englisch.",
    ),
    (
        Key::LanguageSystemUnread,
        "Open Record konnte die Anzeigesprache dieses Computers nicht lesen, daher nutzt \
         „System“ Englisch.",
    ),
    (
        Key::LanguageNotSaved,
        "Die Sprache konnte nicht gespeichert werden: {reason}.",
    ),
    (Key::RecordingTitle, "Aufnahme"),
    (
        Key::RecordingNoteMemory,
        "Wohin Aufnahmen gehen. Ihre Wahl gilt, bis Open Record geschlossen wird.",
    ),
    (
        Key::RecordingFactCapture,
        "Unter Windows nimmt „Aufnehmen“ die Szene auf Sendung auf, ohne Szene den \
         Hauptbildschirm.",
    ),
    (
        Key::RecordingFactScene,
        "„Aufnehmen“ nimmt die Szene auf Sendung auf, ohne Szene den Hauptbildschirm.",
    ),
    (
        Key::RecordingFactDisplay,
        "Auf diesem Computer nutzt „Aufnehmen“ den Software-Encoder: Es nimmt den \
         Hauptbildschirm auf, egal was die Szene enthält.",
    ),
    (Key::FolderSection, "Ordner"),
    (Key::FolderLabel, "Aufnahmeordner"),
    (Key::FolderReading, "Ordnereinstellung wird gelesen…"),
    (Key::FolderNone, "Kein Ordner"),
    (
        Key::FolderDialogFailed,
        "Es konnte kein Ordner gewählt werden: Das Auswahlfenster ging nicht auf.",
    ),
    (
        Key::FolderDefaultNotMade,
        "Dieser Ordner wird bei Ihrer ersten Aufnahme angelegt.",
    ),
    (
        Key::FolderChosenMissing,
        "Dieser Ordner fehlt. Liegt er auf einem anderen Laufwerk, schließen Sie es an.",
    ),
    (Key::FolderChoose, "Auswählen…"),
    (
        Key::FolderChooseDescription,
        "Den Ordner für Aufnahmen wählen.",
    ),
    (
        Key::FolderResetDescription,
        if cfg!(target_os = "macos") {
            "Wieder in „Open Record“ in Ihrem Ordner „Filme“ aufnehmen."
        } else {
            "Wieder in „Open Record“ in Ihrem Ordner „Videos“ aufnehmen."
        },
    ),
    (Key::FolderOpen, "Ordner öffnen"),
    (Key::FolderOpenDescription, "Den Aufnahmeordner öffnen."),
    (Key::FolderPrompt, "Auswählen"),
    (
        Key::FolderOriginOverride,
        "Für diese Sitzung durch OPENRECORD_RECORDINGS_DIR festgelegt (Debug-Version); \
         Ihre Wahl gilt, sobald die Variable entfernt ist.",
    ),
    (Key::FolderOriginChosen, "Von Ihnen gewählt."),
    (
        Key::FolderOriginDefault,
        if cfg!(target_os = "macos") {
            "Standard: „Open Record“ in Ihrem Ordner „Filme“."
        } else {
            "Standard: „Open Record“ in Ihrem Ordner „Videos“."
        },
    ),
    (
        Key::FolderOriginNoVideos,
        if cfg!(target_os = "macos") {
            "Dieses System nennt keinen Ordner „Filme“. Wählen Sie einen Ordner."
        } else {
            "Dieses System nennt keinen Ordner „Videos“. Wählen Sie einen Ordner."
        },
    ),
    (
        Key::FolderOriginUnreadable,
        "Wählen Sie einen Ordner oder den Standard, um die Einstellung neu zu speichern.",
    ),
    (
        Key::FolderRefused,
        "Dieser Ordner ist nicht nutzbar. {problem}",
    ),
    (
        Key::FolderNotSavedDefault,
        "Der Standardordner konnte nicht gespeichert werden: {reason}.",
    ),
    (
        Key::FolderNotSavedChosen,
        "Der Ordner konnte nicht gespeichert werden: {reason}.",
    ),
    (
        Key::FolderUnavailable,
        "In dieser Version lässt sich kein Aufnahmeordner wählen.",
    ),
    (
        Key::FolderProblemNoFolder,
        if cfg!(target_os = "macos") {
            "Es gibt keinen Ordner „Filme“."
        } else {
            "Es gibt keinen Ordner „Videos“."
        },
    ),
    (
        Key::FolderProblemSettingUnreadable,
        "Die Ordnereinstellung ist nicht lesbar.",
    ),
    (
        Key::FolderProblemUnavailable,
        "Der Ordner ist nicht verfügbar.",
    ),
    (
        Key::FolderProblemNotAFolder,
        "Eine Datei trägt den Namen des Ordners.",
    ),
    (
        Key::FolderProblemDenied,
        "Keine Berechtigung für den Ordner.",
    ),
    (
        Key::FolderProblemProtected,
        "Windows schützt diesen Ordner. Erlauben Sie Open Record in der Windows-Sicherheit \
         unter „Überwachter Ordnerzugriff“ oder wählen Sie einen anderen Ordner.",
    ),
    (
        Key::FolderProblemReadOnly,
        "Der Ordner ist schreibgeschützt.",
    ),
    (Key::FolderProblemFull, "Der Datenträger ist voll."),
    (
        Key::FolderProblemNotMade,
        "Der Ordner konnte nicht angelegt werden.",
    ),
    (
        Key::FolderProblemNotWritable,
        "In den Ordner kann nicht geschrieben werden.",
    ),
    (Key::NamesSection, "Dateinamen"),
    (Key::NamesField, "Muster für Dateinamen"),
    (
        Key::NamesHelp,
        "Nutzen Sie {date}, {time}, {canvas}, {scene} und {counter}. Ein vergebener Name \
         erhält eine Nummer; keine Datei wird überschrieben.",
    ),
    (Key::NamesReading, "Muster für Dateinamen wird gelesen…"),
    (
        Key::NamesSaved,
        "Gespeichert. Die nächste Aufnahme wird danach benannt.",
    ),
    (Key::NamesExample, "Zum Beispiel: {name}"),
    (Key::NamesExampleCanvas, "PC"),
    (Key::NamesExampleScene, "Spiel"),
    (
        Key::NamesNotSaved,
        "Das Muster konnte nicht gespeichert werden: {reason}.",
    ),
    (
        Key::NamesUnavailable,
        "In dieser Version lassen sich keine Muster für Dateinamen speichern.",
    ),
    (
        Key::TemplateEmpty,
        "Geben Sie ein Muster für Dateinamen ein.",
    ),
    (Key::TemplateTooLong, "Höchstens 100 Zeichen."),
    (
        Key::TemplateForbiddenCharacter,
        "Entfernen Sie diese Zeichen: / \\ : * ? \" < > |.",
    ),
    (
        Key::TemplateControlCharacter,
        "Entfernen Sie die Steuerzeichen.",
    ),
    (
        Key::TemplateUnmatchedBrace,
        "Schließen Sie jede Klammer oder schreiben Sie {{ oder }}.",
    ),
    (
        Key::TemplateUnknownToken,
        "Nutzen Sie nur {date}, {time}, {canvas}, {scene} und {counter}.",
    ),
    (Key::SpaceSection, "Speicherplatz"),
    (Key::SpaceWarnLabel, "Wenig Platz melden unter"),
    (Key::SpaceStopLabel, "Stoppen unter"),
    (
        Key::SpaceWarnHelp,
        "Die Aufnahme meldet wenig Platz, wenn weniger als so viele GB frei sind.",
    ),
    (
        Key::SpaceStopHelp,
        "Die Aufnahme stoppt und startet nicht, wenn weniger als so viele GB frei sind. \
         Schreibt sie schnell, kann sie früher stoppen.",
    ),
    (Key::SpaceReading, "Speicherplatzschwellen werden gelesen…"),
    (
        Key::SpaceSaved,
        "Gespeichert. Die nächste Aufnahme nutzt diese Schwellen.",
    ),
    (Key::SpaceNotANumber, "Geben Sie eine ganze Zahl in GB ein."),
    (Key::SpaceStopTooLow, "Mindestens 1\u{a0}GB."),
    (
        Key::SpaceWarnNotAbove,
        "Warnen Sie über der Stopp-Schwelle, damit die Warnung zuerst kommt.",
    ),
    (Key::SpaceTooHigh, "Höchstens 1024\u{a0}GB."),
    (
        Key::SpaceStopTooHigh,
        "Stoppen Sie unter 1024\u{a0}GB, damit die Warnung zuerst kommen kann.",
    ),
    (Key::SpaceUseDefaults, "Standardwerte"),
    (
        Key::SpaceNotSaved,
        "Die Schwellen konnten nicht gespeichert werden: {reason}.",
    ),
    (Key::OutputSection, "Ausgabe"),
    (Key::OutputReading, "Ausgabeeinstellungen werden gelesen…"),
    (Key::OutputContainerLabel, "Aufnahmeformat"),
    (
        Key::OutputContainerHelp,
        "Klassisches MP4 und MOV werden erst beim Beenden der Aufnahme fertig. Die anderen \
         Formate überstehen einen Absturz so, wie sie sind.",
    ),
    (
        Key::OutputWebmHelp,
        "WebM braucht ein Bild in AV1 oder VP9 und Ton in Opus.",
    ),
    (Key::OutputSaved, "Gespeichert."),
    (
        Key::OutputNotSaved,
        "Die Wahl konnte nicht gespeichert werden: {reason}.",
    ),
    (Key::ReplaySection, "Replay-Puffer"),
    (Key::ReplaySecondsLabel, "Länge des Replays in Sekunden"),
    (
        Key::ReplaySecondsHelp,
        "Wie viele Sekunden ein gespeichertes Replay enthält, von 1 bis 1200.",
    ),
    (Key::ReplayMemoryLabel, "Speicher fürs Replay in MB"),
    (
        Key::ReplayMemoryHelp,
        "So viel Arbeitsspeicher nutzt das Replay höchstens, von 1 bis 4096\u{a0}MB. \
         64\u{a0}MB fassen 15\u{a0}Sekunden bei bis zu etwa 30\u{a0}Mbit/s.",
    ),
    (
        Key::ReplayStreamOnly,
        "Auf diesem Computer enthält das Replay, was der Stream sendet: Eine Aufnahme \
         allein füllt es nicht.",
    ),
    (Key::ClipsSection, "Gespeicherte Clips"),
    (Key::ClipLengths, "Kürzere Clips"),
    (
        Key::ClipLengthsHelp,
        "Eine Länge pro Tastenkürzel. Die Tasten ändern Sie unter „Hotkeys“.",
    ),
    (
        Key::ClipLengthLabel,
        "{shortcut} speichert die letzten (Sekunden)",
    ),
    (
        Key::ClipLengthHelp,
        "Von 1 bis 1200\u{a0}Sekunden. Ein Clip beginnt auf einem Keyframe und kann daher \
         bis zu zwei Sekunden länger sein.",
    ),
    (Key::ClipTracks, "Audiospuren in Clips"),
    (Key::ClipEveryTrack, "Alle aufgenommenen Spuren"),
    (
        Key::ClipTracksHelp,
        "Der Ton in jedem Clip. Was auf einer Spur landet, wählen Sie im Audiomixer.",
    ),
    (
        Key::ClipNoTrack,
        "Clips haben keinen Ton: Es ist keine Spur gewählt.",
    ),
    (Key::ClipGame, "Das Spiel im Vollbild zeigen"),
    (
        Key::ClipGameHelp,
        "Clips zeigen das Spiel oder die App im Vollbild. Während Sie aufnehmen oder \
         streamen, zeigen sie Ihre Szene.",
    ),
    (Key::ClipNotice, "Hinweis über dem Spiel anzeigen"),
    (
        Key::ClipNoticeHelp,
        "Ausgeblendet, während Sie aufnehmen oder streamen. Ein Spiel im exklusiven \
         Vollbild kann ihn verdecken.",
    ),
    (Key::ClipSound, "Ton abspielen"),
    (
        Key::ClipSoundHelp,
        "Still, während Sie aufnehmen oder streamen. Ein kurz danach gespeicherter Clip \
         kann ihn enthalten.",
    ),
    (Key::ClipGames, "Spiele"),
    (
        Key::ClipWithGames,
        "Clips bereithalten, solange ein Spiel läuft",
    ),
    (
        Key::ClipWithGamesHelp,
        "Clips starten, wenn ein Spiel den Bildschirm füllt, und enden, wenn es schließt. \
         Schalten Sie sie unter „Produktion“ aus, gilt das, bis dieses Spiel schließt.",
    ),
    (Key::ClipGameFolders, "Ein Ordner pro Spiel"),
    (
        Key::ClipGameFoldersHelp,
        "Clips tragen den Namen ihres Spiels. Damit kommen sie auch in einen Ordner mit \
         diesem Namen.",
    ),
    (Key::ClipPrograms, "Im Vollbild gesehene Programme"),
    (
        Key::ClipProgramsHelp,
        "Korrigieren Sie einen Namen oder schalten Sie aus, was kein Spiel ist. Die Liste \
         bleibt auf diesem Computer.",
    ),
    (
        Key::ClipProgramsNone,
        "Noch keine. Sie erscheinen hier, sobald Clips eingeschaltet sind.",
    ),
    (Key::ClipProgramName, "Name von {program}"),
    (Key::ClipProgramGame, "{program} ist ein Spiel"),
    (Key::ClipProgramForget, "Vergessen"),
    (Key::ClipProgramForgetName, "{program} vergessen"),
    (
        Key::ClipProgramsNotKept,
        "Die Liste konnte nicht gespeichert werden.",
    ),
    (Key::ClipLimit, "Speicherplatz für Clips begrenzen"),
    (Key::ClipOnDisk, "Lange Clips auf dem Datenträger halten"),
    (
        Key::ClipOnDiskHelp,
        "Die letzten Momente liegen in einer Datei im Ordner des Sofort-Delays statt im \
         Arbeitsspeicher, so bleibt eine Länge von mehreren Minuten vollständig. Solange \
         Clips eingeschaltet sind, wird ständig geschrieben. Beim Beenden von Open Record \
         wird die Datei gelöscht.",
    ),
    (
        Key::ClipOnDiskNow,
        "Die Datei belegt zurzeit {size}\u{a0}GB.",
    ),
    (
        Key::ClipLimitHelp,
        "Nach einer Warnung kommen die ältesten Clips in den Papierkorb; dort belegen sie \
         Platz, bis Sie ihn leeren. Favoriten bleiben und zählen nicht mit.",
    ),
    (Key::ClipLimitField, "Platz für Clips in GB"),
    (
        Key::ClipLimitFieldHelp,
        "Clips aus älteren Versionen zählen nicht mit.",
    ),
    (
        Key::ClipLimitRange,
        "Geben Sie eine ganze Zahl von 1 bis 100.000 ein.",
    ),
    (Key::ClipCanvases, "Leinwand der Clips"),
    (
        Key::ClipCanvasesHelp,
        "Mit beiden ergibt ein Clip zwei Dateien, und Clips brauchen doppelt so viel \
         Arbeitsspeicher und einen zweiten Encoder. Die Mobil-Leinwand zeigt ihre Szene, \
         nie das Spiel im Vollbild.",
    ),
    (
        Key::ClipInBackground,
        "Clips bei geschlossenem Fenster fortsetzen",
    ),
    (
        Key::ClipInBackgroundHelp,
        "Solange Clips bereitgehalten werden, wird das Fenster beim Schließen nur \
         ausgeblendet, außer Sie nehmen auf oder streamen. Das Symbol neben der Uhr holt \
         es zurück oder beendet die App.",
    ),
    (Key::ClipWithSystem, "Mit Windows starten"),
    (
        Key::ClipWithSystemHelp,
        "Das Fenster bleibt ausgeblendet, wenn Clips auch ohne es laufen.",
    ),
    (
        Key::ClipWithSystemRefused,
        "In Windows ausgeschaltet. Schalten Sie es unter Einstellungen > Apps > Autostart \
         wieder ein.",
    ),
    (
        Key::ClipWithSystemFailed,
        "Windows hat die Änderung nicht erlaubt.",
    ),
    (Key::ClipsLabel, "Clips bereithalten"),
    (Key::ClipsOff, "Bei Aufnahme oder Stream"),
    (Key::ClipsOn, "Immer"),
    (
        Key::ClipsHelp,
        "Hält die letzten Momente im Arbeitsspeicher, ohne aufzunehmen. Drücken Sie \
         {shortcut}, um sie zu speichern.",
    ),
    (Key::ReplayNotANumber, "Geben Sie eine ganze Zahl ein."),
    (
        Key::ReplaySecondsOutOfRange,
        "Nutzen Sie 1 bis 1200\u{a0}Sekunden.",
    ),
    (
        Key::ReplayMemoryOutOfRange,
        "Nutzen Sie 1 bis 4096\u{a0}MB.",
    ),
    (Key::RemuxLabel, "Fertige Aufnahmen umwandeln"),
    (
        Key::RemuxHelp,
        "„Klassisches MP4“ kopiert jede fertige Aufnahme in ein klassisches MP4 daneben, \
         wenn genug Platz ist. Die Aufnahme selbst bleibt erhalten.",
    ),
    (Key::RemuxOff, "Aus"),
    (Key::RemuxClassicMp4, "Klassisches MP4"),
    (Key::SplitSection, "Dateien aufteilen"),
    (
        Key::SplitHelp,
        "Beginnt an jeder der beiden Grenzen eine neue Datei. Lassen Sie beide leer, um \
         eine einzige Datei aufzunehmen.",
    ),
    (Key::SplitMinutesLabel, "Neue Datei nach (Minuten)"),
    (
        Key::SplitMinutesHelp,
        "Leer für keine Zeitgrenze, sonst 1 bis 1440\u{a0}Minuten; Pausen zählen nicht.",
    ),
    (Key::SplitSizeLabel, "Neue Datei nach (MB)"),
    (
        Key::SplitSizeHelp,
        "Leer für keine Größengrenze, sonst 100 bis 1048576\u{a0}MB. Eine Datei wird etwas \
         größer.",
    ),
    (Key::SplitReading, "Aufteilung der Dateien wird gelesen…"),
    (
        Key::SplitNotANumber,
        "Geben Sie eine ganze Zahl ein oder lassen Sie das Feld leer.",
    ),
    (
        Key::SplitMinutesOutOfRange,
        "Nutzen Sie 1 bis 1440\u{a0}Minuten.",
    ),
    (
        Key::SplitSizeOutOfRange,
        "Nutzen Sie 100 bis 1048576\u{a0}MB.",
    ),
    (Key::SplitTurnOff, "Ausschalten"),
    (Key::SplitSaved, "Gespeichert."),
    (
        Key::SplitNotSaved,
        "Die Aufteilung der Dateien konnte nicht gespeichert werden: {reason}.",
    ),
];
