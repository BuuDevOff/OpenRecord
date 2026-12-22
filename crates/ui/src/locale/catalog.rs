//! The string catalog (ADR-0118): one [`Key`] per user-facing string,
//! each with a stable dotted identifier, and the tables of each language
//! mapping every key to its text: one per area (`english.rs` and
//! `french.rs` for the first ones, `*_settings.rs` for the other Settings
//! pages, `*_production.rs` for the Production tab).
//!
//! A table is built into an array indexed by key the first time it is
//! read; a lookup after that is an index, and returns `&'static str`. A
//! key a table lacks falls back to English, and to its identifier if
//! English lacks it too; the tests below make sure neither happens.

use std::sync::LazyLock;

use super::{english, french, Language};

/// Declares [`Key`], [`Key::ALL`] and [`Key::id`] from one list, so a key
/// and its identifier cannot drift apart.
macro_rules! keys {
    ($($(#[$doc:meta])* $key:ident = $id:literal,)*) => {
        /// A user-facing string of the catalog.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub(crate) enum Key {
            $($(#[$doc])* $key,)*
        }

        impl Key {
            /// Every key, in declaration order.
            pub(crate) const ALL: &'static [Key] = &[$(Key::$key,)*];

            /// The key's stable identifier: lower case, dotted by area.
            /// It never changes once shipped, so a translation file can
            /// name it; renaming the variant does not change it.
            pub(crate) fn id(self) -> &'static str {
                match self {
                    $(Key::$key => $id,)*
                }
            }
        }
    };
}

keys! {
    /// A button that saves what was typed.
    CommonSave = "common.save",
    /// A button that goes back to the default.
    CommonUseDefault = "common.use_default",
    /// The title of a page's list of what is true in this build.
    PageInThisBuild = "settings.page.in_this_build",
    /// The title of a page's list of what will come.
    PageComingLater = "settings.page.coming_later",

    /// The language section's header.
    LanguageSection = "settings.language.section",
    /// The language setting's title.
    LanguageTitle = "settings.language.title",
    /// The choice that follows the system.
    LanguageSystem = "settings.language.system",
    /// System follows the computer, in `{language}`.
    LanguageFollowsSystem = "settings.language.follows_system",
    /// The computer's language is not one the interface has.
    LanguageSystemUnsupported = "settings.language.system_unsupported",
    /// The computer's language could not be read.
    LanguageSystemUnread = "settings.language.system_unread",
    /// What is translated so far.
    LanguageScope = "settings.language.scope",
    /// The choice is saved and used again at the next start.
    LanguageSaved = "settings.language.saved",
    /// The choice could not be saved, for `{reason}`.
    LanguageNotSaved = "settings.language.not_saved",

    /// The Recording page's title.
    RecordingTitle = "settings.recording.title",
    /// Under the title, when the choice is saved.
    RecordingNoteSaved = "settings.recording.note_saved",
    /// Under the title, when the choice is kept in memory.
    RecordingNoteMemory = "settings.recording.note_memory",
    /// A fact: what Record captures.
    RecordingFactCapture = "settings.recording.fact_capture",
    /// A fact: Record captures the scene on air, on this computer.
    RecordingFactScene = "settings.recording.fact_scene",
    /// A fact: Record captures the display, on this computer.
    RecordingFactDisplay = "settings.recording.fact_display",
    /// A fact: how recordings are named.
    RecordingFactNames = "settings.recording.fact_names",
    /// A fact: what `{canvas}` and `{scene}` hold in a file name.
    RecordingFactCanvas = "settings.recording.fact_canvas",
    /// A fact: a missing folder stops the start.
    RecordingFactUnreachable = "settings.recording.fact_unreachable",

    /// The folder section's header.
    FolderSection = "settings.recording.folder.section",
    /// The folder row's title.
    FolderLabel = "settings.recording.folder.label",
    /// While the folder is read.
    FolderReading = "settings.recording.folder.reading",
    /// When nothing names a folder.
    FolderNone = "settings.recording.folder.none",
    /// The folder dialog did not open.
    FolderDialogFailed = "settings.recording.folder.dialog_failed",
    /// The default folder is not made yet.
    FolderDefaultNotMade = "settings.recording.folder.default_not_made",
    /// The chosen folder is not there.
    FolderChosenMissing = "settings.recording.folder.chosen_missing",
    /// Choose…
    FolderChoose = "settings.recording.folder.choose",
    /// What Choose… does.
    FolderChooseDescription = "settings.recording.folder.choose_description",
    /// What Use default does.
    FolderResetDescription = "settings.recording.folder.reset_description",
    /// Open folder.
    FolderOpen = "settings.recording.folder.open",
    /// What Open folder does.
    FolderOpenDescription = "settings.recording.folder.open_description",
    /// The folder dialog's button.
    FolderPrompt = "settings.recording.folder.prompt",
    /// Named by the debug override.
    FolderOriginOverride = "settings.recording.folder.origin_override",
    /// Named by the user.
    FolderOriginChosen = "settings.recording.folder.origin_chosen",
    /// The default folder.
    FolderOriginDefault = "settings.recording.folder.origin_default",
    /// The system names no Videos folder.
    FolderOriginNoVideos = "settings.recording.folder.origin_no_videos",
    /// The setting could not be read.
    FolderOriginUnreadable = "settings.recording.folder.origin_unreadable",
    /// A folder was refused: `{problem}`.
    FolderRefused = "settings.recording.folder.refused",
    /// The default folder was not saved: `{reason}`.
    FolderNotSavedDefault = "settings.recording.folder.not_saved_default",
    /// The chosen folder was not saved: `{reason}`.
    FolderNotSavedChosen = "settings.recording.folder.not_saved_chosen",
    /// Choosing a folder is not in this build.
    FolderUnavailable = "settings.recording.folder.unavailable",
    /// `FolderProblem::NoFolder`.
    FolderProblemNoFolder = "settings.recording.folder.problem.no_folder",
    /// `FolderProblem::SettingUnreadable`.
    FolderProblemSettingUnreadable = "settings.recording.folder.problem.setting_unreadable",
    /// `FolderProblem::Unavailable`.
    FolderProblemUnavailable = "settings.recording.folder.problem.unavailable",
    /// `FolderProblem::NotAFolder`.
    FolderProblemNotAFolder = "settings.recording.folder.problem.not_a_folder",
    /// `FolderProblem::Denied`.
    FolderProblemDenied = "settings.recording.folder.problem.denied",
    /// `FolderProblem::ReadOnly`.
    FolderProblemReadOnly = "settings.recording.folder.problem.read_only",
    /// `FolderProblem::Full`.
    FolderProblemFull = "settings.recording.folder.problem.full",
    /// `FolderProblem::NotMade`.
    FolderProblemNotMade = "settings.recording.folder.problem.not_made",
    /// `FolderProblem::NotWritable`.
    FolderProblemNotWritable = "settings.recording.folder.problem.not_writable",

    /// The file names section's header.
    NamesSection = "settings.recording.names.section",
    /// The pattern field's label.
    NamesField = "settings.recording.names.field",
    /// Under the pattern field.
    NamesHelp = "settings.recording.names.help",
    /// While the pattern is read.
    NamesReading = "settings.recording.names.reading",
    /// After a save.
    NamesSaved = "settings.recording.names.saved",
    /// The example name: `{name}`.
    NamesExample = "settings.recording.names.example",
    /// The canvas the example is named after.
    NamesExampleCanvas = "settings.recording.names.example_canvas",
    /// The scene the example is named after.
    NamesExampleScene = "settings.recording.names.example_scene",
    /// The pattern was not saved: `{reason}`.
    NamesNotSaved = "settings.recording.names.not_saved",
    /// Patterns cannot be saved in this build.
    NamesUnavailable = "settings.recording.names.unavailable",
    /// `TemplateError::Empty`.
    TemplateEmpty = "settings.recording.names.error.empty",
    /// `TemplateError::TooLong`.
    TemplateTooLong = "settings.recording.names.error.too_long",
    /// `TemplateError::ForbiddenCharacter`.
    TemplateForbiddenCharacter = "settings.recording.names.error.forbidden_character",
    /// `TemplateError::ControlCharacter`.
    TemplateControlCharacter = "settings.recording.names.error.control_character",
    /// `TemplateError::UnmatchedBrace`.
    TemplateUnmatchedBrace = "settings.recording.names.error.unmatched_brace",
    /// `TemplateError::UnknownToken`.
    TemplateUnknownToken = "settings.recording.names.error.unknown_token",

    /// The disk space section's header.
    SpaceSection = "settings.recording.space.section",
    /// The warning field's label.
    SpaceWarnLabel = "settings.recording.space.warn_label",
    /// The stop field's label.
    SpaceStopLabel = "settings.recording.space.stop_label",
    /// Under the warning field.
    SpaceWarnHelp = "settings.recording.space.warn_help",
    /// Under the stop field.
    SpaceStopHelp = "settings.recording.space.stop_help",
    /// While the levels are read.
    SpaceReading = "settings.recording.space.reading",
    /// After a save.
    SpaceSaved = "settings.recording.space.saved",
    /// A field holds no whole number.
    SpaceNotANumber = "settings.recording.space.not_a_number",
    /// A stop level under 1 GB.
    SpaceStopTooLow = "settings.recording.space.stop_too_low",
    /// A warning level at or under the stop level.
    SpaceWarnNotAbove = "settings.recording.space.warn_not_above",
    /// A level above the largest.
    SpaceTooHigh = "settings.recording.space.too_high",
    /// A stop level that leaves no room for the warning.
    SpaceStopTooHigh = "settings.recording.space.stop_too_high",
    /// The button that restores both levels.
    SpaceUseDefaults = "settings.recording.space.use_defaults",
    /// The levels were not saved: `{reason}`.
    SpaceNotSaved = "settings.recording.space.not_saved",

    /// The output section's header.
    OutputSection = "settings.recording.output.section",
    /// While the output choices are read.
    OutputReading = "settings.recording.output.reading",
    /// The recording format's title.
    OutputContainerLabel = "settings.recording.output.container_label",
    /// Under the recording format.
    OutputContainerHelp = "settings.recording.output.container_help",
    /// Under the recording format, when WebM is chosen.
    OutputWebmHelp = "settings.recording.output.webm_help",
    /// After a save.
    OutputSaved = "settings.recording.output.saved",
    /// The choice was not saved: `{reason}`.
    OutputNotSaved = "settings.recording.output.not_saved",
    /// The replay buffer's title.
    ReplaySection = "settings.recording.output.replay_section",
    /// The replay length field's label.
    ReplaySecondsLabel = "settings.recording.output.replay_seconds_label",
    /// Under the replay length field.
    ReplaySecondsHelp = "settings.recording.output.replay_seconds_help",
    /// The replay memory field's label.
    ReplayMemoryLabel = "settings.recording.output.replay_memory_label",
    /// Under the replay memory field.
    ReplayMemoryHelp = "settings.recording.output.replay_memory_help",
    /// What the replay holds where Record does not feed it.
    ReplayStreamOnly = "settings.recording.output.replay_stream_only",
    /// A replay field holds no whole number.
    ReplayNotANumber = "settings.recording.output.replay_not_a_number",
    /// A replay length outside 1 to 1200.
    ReplaySecondsOutOfRange = "settings.recording.output.replay_seconds_out_of_range",
    /// A replay memory outside 1 to 4096.
    ReplayMemoryOutOfRange = "settings.recording.output.replay_memory_out_of_range",
    /// The automatic conversion's title.
    RemuxLabel = "settings.recording.output.remux_label",
    /// Under the automatic conversion.
    RemuxHelp = "settings.recording.output.remux_help",
    /// The automatic conversion, off.
    RemuxOff = "settings.recording.output.remux_off",
    /// The automatic conversion to classic MP4.
    RemuxClassicMp4 = "settings.recording.output.remux_classic_mp4",
    // Settings > Recording: the File splitting section (ADR-0176).
    /// The section's title.
    SplitSection = "settings.recording.split.section",
    /// What splitting does, under the title.
    SplitHelp = "settings.recording.split.help",
    /// The minutes field.
    SplitMinutesLabel = "settings.recording.split.minutes_label",
    /// Under the minutes field.
    SplitMinutesHelp = "settings.recording.split.minutes_help",
    /// The size field.
    SplitSizeLabel = "settings.recording.split.size_label",
    /// Under the size field.
    SplitSizeHelp = "settings.recording.split.size_help",
    /// Before the first read.
    SplitReading = "settings.recording.split.reading",
    /// A field that holds no whole number.
    SplitNotANumber = "settings.recording.split.not_a_number",
    /// Minutes outside their bounds.
    SplitMinutesOutOfRange = "settings.recording.split.minutes_out_of_range",
    /// A size outside its bounds.
    SplitSizeOutOfRange = "settings.recording.split.size_out_of_range",
    /// The button that stops splitting.
    SplitTurnOff = "settings.recording.split.turn_off",
    /// After a save.
    SplitSaved = "settings.recording.split.saved",
    /// A save that failed; `{reason}` is the port's.
    SplitNotSaved = "settings.recording.split.not_saved",
    // Settings: the rail and the categories.
    SettingsRail = "settings.rail",
    CategoryGeneral = "settings.category.general",
    CategoryGeneralSummary = "settings.category.general_summary",
    CategoryAppearance = "settings.category.appearance",
    CategoryAppearanceSummary = "settings.category.appearance_summary",
    CategoryAccounts = "settings.category.accounts",
    CategoryAccountsSummary = "settings.category.accounts_summary",
    CategoryDestinations = "settings.category.destinations",
    CategoryDestinationsSummary = "settings.category.destinations_summary",
    CategoryOutput = "settings.category.output",
    CategoryOutputSummary = "settings.category.output_summary",
    CategoryRecordingSummary = "settings.category.recording_summary",
    CategoryRecovery = "settings.category.recovery",
    CategoryRecoverySummary = "settings.category.recovery_summary",
    CategoryVideo = "settings.category.video",
    CategoryVideoSummary = "settings.category.video_summary",
    CategoryAudio = "settings.category.audio",
    CategoryAudioSummary = "settings.category.audio_summary",
    CategoryVirtualCamera = "settings.category.virtual_camera",
    CategoryVirtualCameraSummary = "settings.category.virtual_camera_summary",
    CategoryHotkeys = "settings.category.hotkeys",
    CategoryHotkeysSummary = "settings.category.hotkeys_summary",
    CategoryAdvanced = "settings.category.advanced",
    CategoryAdvancedSummary = "settings.category.advanced_summary",
    CategoryPrivacy = "settings.category.privacy",
    CategoryPrivacySummary = "settings.category.privacy_summary",
    CategoryUpdates = "settings.category.updates",
    CategoryUpdatesSummary = "settings.category.updates_summary",
    /// The Plugins category in the rail and its page title.
    CategoryPlugins = "settings.category.plugins",
    /// What the Plugins page covers.
    CategoryPluginsSummary = "settings.category.plugins_summary",
    /// The line under the title of a build without a plugin catalog.
    PluginsUnavailable = "settings.plugins.unavailable",
    /// The title of the list of installed plugins.
    PluginsInstalled = "settings.plugins.installed",
    /// The list while it is read.
    PluginsReading = "settings.plugins.reading",
    /// The list when no plugin is installed.
    PluginsNone = "settings.plugins.none",
    /// The list when the catalog could not read it.
    PluginsNotRead = "settings.plugins.not_read",
    /// Who publishes a plugin, `{publisher}`, and its `{version}`.
    PluginsBy = "settings.plugins.by",
    /// A process plugin: it runs with the user's rights.
    PluginsRunsAsProgram = "settings.plugins.runs_as_program",
    /// A component plugin: it runs in the sandbox.
    PluginsRunsSandboxed = "settings.plugins.runs_sandboxed",
    /// The `{version}` a rollback returns to.
    PluginsRollback = "settings.plugins.rollback",
    /// The title of a plugin's granted permissions.
    PluginsPermissions = "settings.plugins.permissions",
    /// A plugin granted no permission.
    PluginsNoPermissions = "settings.plugins.no_permissions",
    /// A plugin that is installed and not running.
    PluginsStateOff = "settings.plugins.state.off",
    /// A plugin turned on that this run did not start, as in safe mode.
    PluginsStateNotStarted = "settings.plugins.state.not_started",
    /// A plugin enabled and being started.
    PluginsStateStarting = "settings.plugins.state.starting",
    /// A plugin running.
    PluginsStateRunning = "settings.plugins.state.running",
    /// A plugin stopped by a fault, `{faults}` within 10 minutes.
    PluginsStateFaulted = "settings.plugins.state.faulted",
    /// A plugin turned off after too many faults.
    PluginsStateQuarantined = "settings.plugins.state.quarantined",
    /// Coming later: managing plugins from the page.
    PluginsLaterInstall = "settings.plugins.later.install",
    /// Coming later: media from plugins.
    PluginsLaterMedia = "settings.plugins.later.media",
    /// A size of `{count}` bytes.
    PluginsSizeBytes = "settings.plugins.size.bytes",
    /// A size of `{count}` KiB.
    PluginsSizeKib = "settings.plugins.size.kib",
    /// A size of `{count}` MiB.
    PluginsSizeMib = "settings.plugins.size.mib",
    /// A size of `{count}` GiB.
    PluginsSizeGib = "settings.plugins.size.gib",
    /// Permission `read-scenes`.
    PluginsConsentReadScenes = "plugins.consent.read_scenes",
    /// Permission `switch-scenes`.
    PluginsConsentSwitchScenes = "plugins.consent.switch_scenes",
    /// Permission `read-output-state`.
    PluginsConsentReadOutputState = "plugins.consent.read_output_state",
    /// Permission `control-outputs`.
    PluginsConsentControlOutputs = "plugins.consent.control_outputs",
    /// Permission `read-chat`.
    PluginsConsentReadChat = "plugins.consent.read_chat",
    /// Permission `send-chat`.
    PluginsConsentSendChat = "plugins.consent.send_chat",
    /// Permission `notify`.
    PluginsConsentNotify = "plugins.consent.notify",
    /// Permission `storage`, up to `{size}`.
    PluginsConsentStorage = "plugins.consent.storage",
    /// Permission `video-source`.
    PluginsConsentVideoSource = "plugins.consent.video_source",
    /// Permission `audio-source`.
    PluginsConsentAudioSource = "plugins.consent.audio_source",
    /// Permission `audio-effect`.
    PluginsConsentAudioEffect = "plugins.consent.audio_effect",
    /// Permission `video-filter`.
    PluginsConsentVideoFilter = "plugins.consent.video_filter",
    /// Permission: receive the encoded stream.
    PluginsConsentStreamOutput = "plugins.consent.stream_output",
    /// The warning of the permission prompt of a plugin that runs as a program.
    PluginsConsentRunsAsProgram = "plugins.consent.runs_as_program",
    /// The check box of the permission prompt.
    PluginsConsentCheckBox = "plugins.consent.check_box",
    /// The button that asks to turn a plugin on.
    PluginsTurnOn = "settings.plugins.turn_on",
    /// The button that turns a plugin off.
    PluginsTurnOff = "settings.plugins.turn_off",
    /// A plugin being turned on.
    PluginsTurningOn = "settings.plugins.turning_on",
    /// A plugin being turned off.
    PluginsTurningOff = "settings.plugins.turning_off",
    /// The permission prompt's question, `{name}` the plugin.
    PluginsConsentTitle = "settings.plugins.consent.title",
    /// What the permission prompt's list says, `{name}` and `{publisher}` the plugin's.
    PluginsConsentIntro = "settings.plugins.consent.intro",
    /// A permission prompt of a plugin that asks for no permission.
    PluginsConsentNothing = "settings.plugins.consent.nothing",
    /// The permission prompt's button that allows the plugin and turns it on.
    PluginsConsentAllow = "settings.plugins.consent.allow",
    /// The permission prompt's button that closes it and turns nothing on.
    PluginsConsentCancel = "settings.plugins.consent.cancel",
    /// A plugin that could not be turned on, `{name}` it and `{reason}` why.
    PluginsNotTurnedOn = "settings.plugins.not_turned_on",
    /// A plugin that could not be turned off, `{name}` it and `{reason}` why.
    PluginsNotTurnedOff = "settings.plugins.not_turned_off",
    /// Why: the package is not signed by a trusted key.
    PluginsWhyUntrusted = "settings.plugins.why.untrusted",
    /// Why: the plugin's files changed.
    PluginsWhyDamaged = "settings.plugins.why.damaged",
    /// Why: not a valid plugin.
    PluginsWhyInvalid = "settings.plugins.why.invalid",
    /// Why: it needs another version of Open Record.
    PluginsWhyIncompatible = "settings.plugins.why.incompatible",
    /// Why: it does not run on this system.
    PluginsWhyWrongSystem = "settings.plugins.why.wrong_system",
    /// Why: permissions were not granted.
    PluginsWhyNotGranted = "settings.plugins.why.not_granted",
    /// Why: it is no longer installed.
    PluginsWhyNotInstalled = "settings.plugins.why.not_installed",
    /// Why: the plugins folder could not be used.
    PluginsWhyStorage = "settings.plugins.why.storage",
    /// The notification of a plugin that stopped unexpectedly, `{name}` it.
    PluginsNoticeStopped = "plugins.notice.stopped",
    /// What happens to a plugin that stopped.
    PluginsNoticeStoppedBody = "plugins.notice.stopped_body",
    /// The notification of a plugin turned off after too many stops, `{name}` it.
    PluginsNoticeTurnedOff = "plugins.notice.turned_off",
    /// Why a plugin was turned off, and how to turn it on again.
    PluginsNoticeTurnedOffBody = "plugins.notice.turned_off_body",
    /// The notification of a plugin that could not start at launch, `{name}` it.
    PluginsNoticeNotStarted = "plugins.notice.not_started",
    /// Why a plugin did not start, `{reason}` the reason; it was turned off.
    PluginsNoticeNotStartedBody = "plugins.notice.not_started_body",
    /// Why: the package holds no signature.
    PluginsWhyUnsigned = "settings.plugins.why.unsigned",
    /// Why: the registry withdrew the version.
    PluginsWhyRevoked = "settings.plugins.why.revoked",
    /// Why: the package's format is newer than this build.
    PluginsWhyNewerFormat = "settings.plugins.why.newer_format",
    /// Search words for the Plugins page.
    SearchWordsPlugins = "settings.search.words.plugins",
    // Settings > General.
    PageThisBuild = "settings.page.this_build",
    PageVersion = "settings.page.version",
    GeneralAtStartup = "settings.general.at_startup",
    GeneralRecovery = "settings.general.recovery",
    /// The look at startup is turned off (ADR-0249).
    GeneralRecoveryOff = "settings.general.recovery_off",
    GeneralPrefsSaved = "settings.general.prefs_saved",
    GeneralPrefsMemory = "settings.general.prefs_memory",
    // Settings > Privacy.
    PrivacySent = "settings.privacy.sent",
    PrivacyKept = "settings.privacy.kept",
    PrivacyNoTelemetry = "settings.privacy.no_telemetry",
    PrivacyUpdatesNever = "settings.privacy.updates_never",
    PrivacyUpdatesAtStartup = "settings.privacy.updates_at_startup",
    PrivacyUpdatesOnRequest = "settings.privacy.updates_on_request",
    PrivacyInstaller = "settings.privacy.installer",
    PrivacyStreams = "settings.privacy.streams",
    /// The chat is joined when it is opened (ADR-0255).
    PrivacyChat = "settings.privacy.chat",
    /// A sign-in contacts its platform (ADR-0253).
    PrivacySignIn = "settings.privacy.sign_in",
    /// A plugin's network use is its own (ADR-0256).
    PrivacyPlugins = "settings.privacy.plugins",
    PrivacyDestinationsSaved = "settings.privacy.destinations_saved",
    /// The refresh tokens of the sign-ins (ADR-0253).
    PrivacySignInsSaved = "settings.privacy.sign_ins_saved",
    /// The upload speed and the relay (ADR-0179).
    PrivacyUploadSaved = "settings.privacy.upload_saved",
    /// The ring file of Instant Delay (ADR-0242).
    PrivacyDelayFile = "settings.privacy.delay_file",
    PrivacyDestinationsMemory = "settings.privacy.destinations_memory",
    PrivacyPrefsSaved = "settings.privacy.prefs_saved",
    PrivacyPrefsMemory = "settings.privacy.prefs_memory",
    PrivacyScenesSaved = "settings.privacy.scenes_saved",
    PrivacyScenesMemory = "settings.privacy.scenes_memory",
    PrivacyLayoutSaved = "settings.privacy.layout_saved",
    PrivacyRoutingSaved = "settings.privacy.routing_saved",
    PrivacyRecordings = "settings.privacy.recordings",
    PrivacyKeysHidden = "settings.privacy.keys_hidden",
    PrivacyNoLogFile = "settings.privacy.no_log_file",
    PrivacyLater = "settings.privacy.later",
    /// Where crash logs go and what is removed from them (ADR-0265).
    PrivacyCrashLogs = "settings.privacy.crash_logs",
    /// The Telemetry section of the Privacy page.
    PrivacyTelemetry = "settings.privacy.telemetry",
    /// The telemetry consent switch, and its accessible name.
    PrivacyTelemetryConsent = "settings.privacy.telemetry_consent",
    /// What the telemetry consent does: nothing is sent either way.
    PrivacyTelemetryHelp = "settings.privacy.telemetry_help",
    /// The telemetry answer was not saved; `{reason}` says why.
    PrivacyTelemetryNotSaved = "settings.privacy.telemetry_not_saved",
    // The safe mode notice above every tab (ADR-0265).
    /// Its title.
    SafeModeTitle = "shell.safe_mode.title",
    /// Why: `--safe-mode` was given.
    SafeModeAsked = "shell.safe_mode.asked",
    /// Why: `{count}` starts in a row did not finish.
    SafeModeFailedStarts = "shell.safe_mode.failed_starts",
    /// What a safe start leaves closed.
    SafeModeClosed = "shell.safe_mode.closed",
    /// How to leave it when it was asked for.
    SafeModeLeaveAsked = "shell.safe_mode.leave_asked",
    /// How to leave it after starts that did not finish.
    SafeModeLeaveAgain = "shell.safe_mode.leave_again",
    // Settings > Advanced.
    AdvancedFolderWindows = "settings.advanced.folder_windows",
    AdvancedFolderMacos = "settings.advanced.folder_macos",
    AdvancedFolderXdg = "settings.advanced.folder_xdg",
    AdvancedLogs = "settings.advanced.logs",
    AdvancedNoConsole = "settings.advanced.no_console",
    AdvancedChosen = "settings.advanced.chosen",
    AdvancedLater = "settings.advanced.later",
    // Settings > Updates.
    UpdatesHow = "settings.updates.how",
    UpdatesAsksGithub = "settings.updates.asks_github",
    UpdatesInstaller = "settings.updates.installer",
    UpdatesNotSigned = "settings.updates.not_signed",
    UpdatesTestBuilds = "settings.updates.test_builds",
    UpdatesNotWhileRecording = "settings.updates.not_while_recording",
    UpdatesDownloadPage = "settings.updates.download_page",
    UpdatesNeverChecks = "settings.updates.never_checks",
    UpdatesNotSaved = "settings.updates.not_saved",
    UpdatesAtStartup = "settings.updates.at_startup",
    UpdatesAtStartupName = "settings.updates.at_startup_name",
    UpdatesAtStartupHelp = "settings.updates.at_startup_help",
    UpdatesCheckNow = "settings.updates.check_now",
    UpdatesCheckNowName = "settings.updates.check_now_name",
    UpdatesUpdate = "settings.updates.update",
    UpdatesDownload = "settings.updates.download",
    UpdatesUpdateName = "settings.updates.update_name",
    UpdatesDownloadName = "settings.updates.download_name",
    // Settings > Accounts.
    AccountsPlatforms = "settings.accounts.platforms",
    AccountsNone = "settings.accounts.none",
    AccountsUnavailable = "settings.accounts.unavailable",
    /// Sign-in works, but the user set no platform up for it (ADR-0253).
    AccountsNoneSetUp = "settings.accounts.none_set_up",
    AccountsConnect = "settings.accounts.connect",
    AccountsConnectName = "settings.accounts.connect_name",
    AccountsNotYet = "settings.accounts.not_yet",
    AccountsUseKeyButton = "settings.accounts.use_key",
    AccountsUseKeyName = "settings.accounts.use_key_name",
    AccountsSignInOnly = "settings.accounts.sign_in_only",
    AccountsKind = "settings.accounts.kind",
    /// What the page says when this build offers a sign-in.
    AccountsBrowserNote = "settings.accounts.browser_note",
    /// Why a platform's Connect button is disabled when no sign-in is set up for it.
    AccountsNotSetUp = "settings.accounts.not_set_up",
    /// Under a platform with a sign-in, when it has no destination.
    AccountsNoDestination = "settings.accounts.no_destination",
    /// A destination's account while it is read or an action runs.
    AccountsWorking = "settings.accounts.working",
    /// The destinations could not be read, `{error}` why.
    AccountsReadFailed = "settings.accounts.read_failed",
    /// A destination with an account connected.
    AccountsLinked = "settings.accounts.linked",
    /// A destination with an account connected, `{scope}` the access granted.
    AccountsLinkedScope = "settings.accounts.linked_scope",
    /// A destination without an account.
    AccountsNotLinked = "settings.accounts.not_linked",
    /// A sign-in waiting for the browser.
    AccountsWaiting = "settings.accounts.waiting",
    /// The button that stops waiting for the browser.
    AccountsCancelSignIn = "settings.accounts.cancel_sign_in",
    /// Its name, `{channel}` the destination.
    AccountsCancelName = "settings.accounts.cancel_name",
    /// The name of a destination's Connect button.
    AccountsConnectChannel = "settings.accounts.connect_channel",
    /// The button that asks the platform for a fresh token.
    AccountsRefresh = "settings.accounts.refresh",
    /// Its name, `{channel}` the destination.
    AccountsRefreshName = "settings.accounts.refresh_name",
    /// The button that revokes and forgets an account.
    AccountsDisconnect = "settings.accounts.disconnect",
    /// Its name, `{channel}` and `{platform}` the destination.
    AccountsDisconnectName = "settings.accounts.disconnect_name",
    /// A refresh the platform answered.
    AccountsRefreshed = "settings.accounts.refreshed",
    /// A sign-in that nothing renews: connected until it expires.
    AccountsNotRenewable = "settings.accounts.not_renewable",
    /// A sign-in the platform no longer accepts.
    AccountsRelink = "settings.accounts.relink",
    /// A disconnect the platform confirmed.
    AccountsRevoked = "settings.accounts.revoked",
    /// A disconnect the platform did not confirm, `{platform}` it.
    AccountsForgottenHere = "settings.accounts.forgotten_here",
    /// A sign-in that did not finish, `{error}` why.
    AccountsSignInFailed = "settings.accounts.sign_in_failed",
    /// A refresh that failed, `{error}` why.
    AccountsRefreshFailed = "settings.accounts.refresh_failed",
    /// A disconnect that failed, `{error}` why.
    AccountsDisconnectFailed = "settings.accounts.disconnect_failed",
    /// Whether an account is connected could not be read, `{error}` why.
    AccountsReadLinkFailed = "settings.accounts.read_link_failed",
    // The platform catalog's words.
    PlatformGaming = "settings.platform.gaming",
    PlatformSocial = "settings.platform.social",
    PlatformVideo = "settings.platform.video",
    PlatformRegional = "settings.platform.regional",
    PlatformProfessional = "settings.platform.professional",
    PlatformSelfHosted = "settings.platform.self_hosted",
    AuthKeyOnly = "settings.platform.auth_stream_key",
    AuthEither = "settings.platform.auth_either",
    AuthOAuth = "settings.platform.auth_oauth",
    // Settings > Output, Recovery and the Audio page's facts.
    StatusNotWired = "settings.status.not_wired",
    StatusChosen = "settings.status.chosen",
    StatusRecordingRuns = "settings.status.recording_runs",
    StatusShared = "settings.status.shared",
    /// Go Live and Record do not share an encoder on this computer.
    StatusSeparate = "settings.status.separate",
    StatusNoInput = "settings.status.no_input",
    StatusInputs = "settings.status.inputs",
    StatusSilent = "settings.status.silent",
    StatusOneMix = "settings.status.one_mix",
    StatusMixes = "settings.status.mixes",
    StatusMixer = "settings.status.mixer",
    StatusReadingRouting = "settings.status.reading_routing",
    /// The recorder has not said yet what it captures and encodes with.
    StatusReadingSetup = "settings.status.reading_setup",
    StatusNotScanned = "settings.status.not_scanned",
    StatusScanning = "settings.status.scanning",
    StatusScanFailed = "settings.status.scan_failed",
    StatusNoneFound = "settings.status.none_found",
    StatusOneFound = "settings.status.one_found",
    StatusManyFound = "settings.status.many_found",
    StatusRepairCopy = "settings.status.repair_copy",
    StatusReserve = "settings.status.reserve",
    StatusRecoveryLater = "settings.status.recovery_later",
    /// The Recovery page's section of the last look and Scan now.
    RecoverySettingsScanSection = "settings.recovery.scan_section",
    /// The button that looks for unfinished recordings now.
    RecoverySettingsScanNow = "settings.recovery.scan_now",
    /// Its accessible name.
    RecoverySettingsScanNowName = "settings.recovery.scan_now_name",
    /// Said before what Scan now found.
    RecoverySettingsLookedNow = "settings.recovery.looked_now",
    /// Scan now was refused, for `{reason}`.
    RecoverySettingsScanRefused = "settings.recovery.scan_refused",
    /// The switch of the look at startup.
    RecoverySettingsAtStartup = "settings.recovery.at_startup",
    /// Under the switch.
    RecoverySettingsAtStartupHelp = "settings.recovery.at_startup_help",
    /// The switch could not be saved, for `{reason}`.
    RecoverySettingsNotSaved = "settings.recovery.not_saved",
    /// The section of how recordings are kept safe.
    RecoverySettingsKeptSafe = "settings.recovery.kept_safe",
    /// A fact: where a repaired copy is written.
    RecoverySettingsCopyPlace = "settings.recovery.copy_place",
    /// A fact: nothing is removed on its own.
    RecoverySettingsNothingRemoved = "settings.recovery.nothing_removed",
    /// A fact: what happens to a dismissed recording.
    RecoverySettingsDismissed = "settings.recovery.dismissed",
    // Settings > Audio.
    AudioOutputsRun = "settings.audio.outputs_run",
    AudioTracksCaption = "settings.audio.tracks_caption",
    AudioStreamCaption = "settings.audio.stream_caption",
    AudioDefaultCaption = "settings.audio.default_caption",
    AudioNoStreamMix = "settings.audio.no_stream_mix",
    AudioMono = "settings.audio.mono",
    AudioStereo = "settings.audio.stereo",
    AudioCannotStart = "settings.audio.cannot_start",
    AudioRateRefused = "settings.audio.rate_refused",
    AudioLastTrack = "settings.audio.last_track",
    AudioRecorded = "settings.audio.recorded",
    AudioNotRecorded = "settings.audio.not_recorded",
    AudioPending = "settings.audio.pending",
    AudioPendingBare = "settings.audio.pending_bare",
    AudioEditFailed = "settings.audio.edit_failed",
    AudioRecordedTracks = "settings.audio.recorded_tracks",
    AudioDefaultTrack = "settings.audio.default_track",
    AudioKbps = "settings.audio.kbps",
    AudioUseKbps = "settings.audio.use_kbps",
    AudioUseKbpsName = "settings.audio.use_kbps_name",
    AudioRecordName = "settings.audio.record_name",
    AudioBitrateName = "settings.audio.bitrate_name",
    AudioCodecName = "settings.audio.codec_name",
    RecordingOpusNote = "settings.recording.opus_note",
    AudioLayoutName = "settings.audio.layout_name",
    AudioStreamMix = "settings.audio.stream_mix",
    AudioStreamsCarry = "settings.audio.streams_carry",
    AudioStreamName = "settings.audio.stream_name",
    AudioRoutingTitle = "settings.audio.routing",
    AudioMonitorFeedsTrack = "settings.audio.monitor_feeds_track",
    AudioMonitorFeedsStream = "settings.audio.monitor_feeds_stream",
    AudioMonitorFeedsVod = "settings.audio.monitor_feeds_vod",
    AudioMonitorFeedsChannel = "settings.audio.monitor_feeds_channel",
    AudioMonitorFeedsNamedTrack = "settings.audio.monitor_feeds_named_track",
    /// The panel of the routing's inputs.
    AudioSourcesTitle = "settings.audio.sources",
    /// Under its title.
    AudioSourcesCaption = "settings.audio.sources.caption",
    /// The button that lists what can be added.
    AudioSourcesAdd = "settings.audio.sources.add",
    /// The button that lists it again.
    AudioSourcesLookAgain = "settings.audio.sources.look_again",
    /// The button that closes the list.
    AudioSourcesClose = "settings.audio.sources.close",
    /// The devices are being listed.
    AudioSourcesReading = "settings.audio.sources.reading",
    /// They could not be listed, for `{reason}`.
    AudioSourcesNotRead = "settings.audio.sources.not_read",
    /// The heading of the devices that can be added.
    AudioSourcesDevices = "settings.audio.sources.devices",
    /// The heading of the applications that can be added.
    AudioSourcesApplications = "settings.audio.sources.applications",
    /// Every device is an input already, or there is none.
    AudioSourcesNoDevice = "settings.audio.sources.no_device",
    /// No other application plays.
    AudioSourcesNoApplication = "settings.audio.sources.no_application",
    /// No application can be captured here, for `{reason}`.
    AudioSourcesRefused = "settings.audio.sources.refused",
    /// The button that adds a source.
    AudioSourceAdd = "settings.audio.source.add",
    /// The same for a screen reader, with `{source}`.
    AudioSourceAddName = "settings.audio.source.add_name",
    /// The button that removes a source.
    AudioSourceRemove = "settings.audio.source.remove",
    /// The same for a screen reader, with `{source}`.
    AudioSourceRemoveName = "settings.audio.source.remove_name",
    /// The name of a new input on the default microphone.
    AudioSourceMicrophone = "settings.audio.source.microphone",
    /// The name of a new input on the default playback device.
    AudioSourceDesktop = "settings.audio.source.desktop",
    /// What an input captures: the default microphone.
    AudioSourceDefaultMic = "settings.audio.source.default_mic",
    /// What an input captures: the default playback device.
    AudioSourceDefaultPlayback = "settings.audio.source.default_playback",
    /// What an input captures: what `{device}` plays.
    AudioSourcePlayedBy = "settings.audio.source.played_by",
    /// What an input captures: the application `{name}`.
    AudioSourceApplication = "settings.audio.source.application",
    /// What an input captures: an audio file.
    AudioSourceFile = "settings.audio.source.file",
    /// What an input captures: a kind that is not heard yet.
    AudioSourceSilent = "settings.audio.source.silent",
    /// A device whose name is not known.
    AudioSourceUnnamed = "settings.audio.source.unnamed",
    /// How much later a source is mixed, `{ms}`.
    AudioDelayShown = "settings.audio.source.delay",
    /// The button that mixes `{source}` sooner.
    AudioDelayLess = "settings.audio.source.delay_less",
    /// The button that mixes `{source}` later.
    AudioDelayMore = "settings.audio.source.delay_more",
    /// The panel of the VOD track and the mix of each channel.
    AudioChannelsTitle = "settings.audio.channels",
    /// Under its title.
    AudioChannelsCaption = "settings.audio.channels.caption",
    /// The choice of the VOD track.
    AudioVodTrack = "settings.audio.channels.vod",
    /// Under it.
    AudioVodCaption = "settings.audio.channels.vod_caption",
    /// The option that keeps no VOD track.
    AudioVodNone = "settings.audio.channels.vod_none",
    /// No channel is saved.
    AudioChannelsNone = "settings.audio.channels.none",
    /// The channels could not be read, for `{reason}`.
    AudioChannelsNotRead = "settings.audio.channels.not_read",
    /// The option of a channel that carries the stream mix.
    AudioMixStream = "settings.audio.channels.mix_stream",
    /// The option of a channel that carries a mix of the inputs.
    AudioMixOwn = "settings.audio.channels.mix_own",
    /// What `{channel}`'s mix choice is, for a screen reader.
    AudioMixName = "settings.audio.channels.mix_name",
    /// A channel carries the mix `{mix}`.
    AudioMixCarries = "settings.audio.channels.mix_carries",
    /// A channel carries a mix of its own.
    AudioMixCarriesOwn = "settings.audio.channels.mix_carries_own",
    /// A channel's mix has more than two channels, so it streams the
    /// stream mix.
    AudioMixTooWide = "settings.audio.channels.mix_too_wide",
    /// The switch of `{input}` in the mix of `{channel}`.
    AudioOwnHeard = "settings.audio.channels.own_heard",
    /// Lower `{input}` in the mix of `{channel}`.
    AudioOwnLower = "settings.audio.channels.own_lower",
    /// Raise `{input}` in the mix of `{channel}`.
    AudioOwnRaise = "settings.audio.channels.own_raise",
    /// An input a channel's own mix leaves out.
    AudioOwnLeftOut = "settings.audio.channels.own_left_out",
    MatrixMute = "audio.matrix.mute",
    MatrixUnmute = "audio.matrix.unmute",
    MatrixMuteName = "audio.matrix.mute_name",
    MatrixUnmuteName = "audio.matrix.unmute_name",
    MatrixMuteHint = "audio.matrix.mute_hint",
    // The update notice and the Updates page's status line.
    UpdateAvailable = "update.available",
    UpdateInstalling = "update.installing",
    UpdateDidNotStart = "update.did_not_start",
    UpdateWhileRecording = "update.while_recording",
    UpdateWhileLive = "update.while_live",
    UpdateEndedEarly = "update.ended_early",
    UpdateUnchecked = "update.unchecked",
    UpdateChecking = "update.checking",
    UpdateUpToDate = "update.up_to_date",
    UpdateDownloading = "update.downloading",
    UpdateCheckFailed = "update.check_failed",
    UpdateInstallName = "update.install_name",
    UpdatePageName = "update.page_name",
    UpdateNotesName = "update.notes_name",
    UpdateWhatsNew = "update.whats_new",
    UpdateHideName = "update.hide_name",
    UpdateHide = "update.hide",
    // Production: the stream's status, beside Go Live and on each channel's row.
    StreamNoServer = "production.stream.reason.not_configured",
    StreamNoProtocol = "production.stream.reason.unsupported_protocol",
    StreamNoCodec = "production.stream.reason.unsupported_codec",
    StreamBadUrl = "production.stream.reason.invalid_server_url",
    StreamNoHost = "production.stream.reason.host_not_found",
    StreamRefused = "production.stream.reason.connection_refused",
    StreamTimedOut = "production.stream.reason.timed_out",
    StreamLost = "production.stream.reason.connection_lost",
    StreamStalled = "production.stream.reason.stalled",
    StreamCertificate = "production.stream.reason.certificate",
    StreamTls = "production.stream.reason.tls",
    StreamHandshake = "production.stream.reason.handshake",
    StreamRejected = "production.stream.reason.rejected",
    StreamProtocolError = "production.stream.reason.protocol",
    StreamInternal = "production.stream.reason.internal",
    StreamWhyNotConfigured = "production.stream.why.not_configured",
    StreamWhyUnsupportedProtocol = "production.stream.why.unsupported_protocol",
    StreamWhyUnsupportedCodec = "production.stream.why.unsupported_codec",
    StreamWhyInvalidServerUrl = "production.stream.why.invalid_server_url",
    StreamWhyHostNotFound = "production.stream.why.host_not_found",
    StreamWhyConnectionRefused = "production.stream.why.connection_refused",
    StreamWhyTimedOut = "production.stream.why.timed_out",
    StreamWhyConnectionLost = "production.stream.why.connection_lost",
    StreamWhyStalled = "production.stream.why.stalled",
    StreamWhyCertificate = "production.stream.why.certificate",
    StreamWhyTls = "production.stream.why.tls",
    StreamWhyHandshake = "production.stream.why.handshake",
    StreamWhyRejected = "production.stream.why.rejected",
    StreamWhyProtocol = "production.stream.why.protocol",
    StreamWhyInternal = "production.stream.why.internal",
    StreamFailedShort = "production.stream.failed_short",
    StreamFailedSentence = "production.stream.failed_sentence",
    StreamKbps = "production.stream.kbps",
    StreamMbps = "production.stream.mbps",
    StreamLiveFor = "production.stream.live_for",
    StreamLiveForAt = "production.stream.live_for_at",
    StreamLive = "production.stream.live",
    StreamLiveAt = "production.stream.live_at",
    StreamDroppedOne = "production.stream.dropped_one",
    StreamDroppedMany = "production.stream.dropped_many",
    StreamDroppedSentenceOne = "production.stream.dropped_sentence_one",
    StreamDroppedSentenceMany = "production.stream.dropped_sentence_many",
    StreamShare = "production.stream.share",
    StreamShareUnder = "production.stream.share_under",
    StreamCongested = "production.stream.congested",
    StreamCongestedSentence = "production.stream.congested_sentence",
    StreamReconnecting = "production.stream.reconnecting",
    StreamReconnectingWhy = "production.stream.reconnecting_why",
    StreamChannelsOne = "production.stream.channels_one",
    StreamChannelsMany = "production.stream.channels_many",
    StreamOnOf = "production.stream.on_of",
    StreamCongestedOn = "production.stream.congested_on",
    StreamConnecting = "production.stream.connecting",
    StreamStopping = "production.stream.stopping",
    StreamFailedOn = "production.stream.failed_on",
    StreamFailedOnMany = "production.stream.failed_on_many",
    StreamOnAir = "production.stream.on_air",
    StreamNoteJoin = "production.stream.note_join",
    StreamLostFramesOne = "production.stream.health.lost_one",
    StreamLostFramesMany = "production.stream.health.lost_many",
    StreamLeftOutOne = "production.stream.health.left_out_one",
    StreamLeftOutMany = "production.stream.health.left_out_many",
    StreamJumpedOne = "production.stream.health.jumped_one",
    StreamJumpedMany = "production.stream.health.jumped_many",
    StreamDriftedOne = "production.stream.health.drifted_one",
    StreamDriftedMany = "production.stream.health.drifted_many",
    // A channel's row in the Channels panel.
    ChannelOffline = "production.channel.offline",
    ChannelStopped = "production.channel.stopped",
    ChannelConnecting = "production.channel.connecting",
    ChannelReconnecting = "production.channel.reconnecting",
    ChannelStopping = "production.channel.stopping",
    ChannelFailed = "production.channel.failed",
    ChannelDetail = "production.channel.detail",
    ChannelUnnamed = "production.channel.unnamed",
    PlatformUnknown = "production.channel.unknown_platform",
    ChannelRetryName = "production.channel.retry_name",
    ChannelSwitchName = "production.channel.switch_name",
    // Settings > Virtual camera.
    CameraNameHelp = "settings.camera.name_help",
    CameraChecking = "settings.camera.checking",
    CameraInstalled = "settings.camera.installed",
    CameraInstalledOn = "settings.camera.installed_on",
    CameraInstallHint = "settings.camera.install_hint",
    CameraNoComponent = "settings.camera.no_component",
    CameraRemoveQuestion = "settings.camera.remove_question",
    CameraRemoved = "settings.camera.removed",
    CameraSaved = "settings.camera.saved",
    CameraRestarted = "settings.camera.restarted",
    CameraNameField = "settings.camera.name_field",
    CameraNameSection = "settings.camera.name_section",
    CameraSaving = "settings.camera.saving",
    CameraComponent = "settings.camera.component",
    CameraRemoving = "settings.camera.removing",
    CameraRemove = "settings.camera.remove",
    CameraKeep = "settings.camera.keep",
    CameraRemoveConfirm = "settings.camera.remove_confirm",
    // Settings > Video.
    VideoNotPixels = "settings.video.not_pixels",
    VideoTooSmall = "settings.video.too_small",
    VideoTooLarge = "settings.video.too_large",
    VideoOdd = "settings.video.odd",
    VideoTooManyPixels = "settings.video.too_many_pixels",
    VideoNotWide = "settings.video.not_wide",
    VideoNotTall = "settings.video.not_tall",
    VideoNotSquare = "settings.video.not_square",
    VideoNotARate = "settings.video.not_a_rate",
    VideoRateOutOfRange = "settings.video.rate_out_of_range",
    VideoRateDenominator = "settings.video.rate_denominator",
    VideoSizeHelp = "settings.video.size_help",
    VideoRateHelp = "settings.video.rate_help",
    VideoReading = "settings.video.reading",
    /// Record and Go Live draw the canvases, on this computer.
    VideoCanvasesDrawn = "settings.video.canvases_drawn",
    VideoCanvasesDrawnSmall = "settings.video.canvases_drawn_small",
    /// They do not, on this computer.
    VideoCanvasesNotDrawn = "settings.video.canvases_not_drawn",
    /// Whether they do, while this computer's encoder is not known.
    VideoUsedAtStart = "settings.video.used_at_start",
    VideoPcOnly = "settings.video.pc_only",
    VideoMobileOnly = "settings.video.mobile_only",
    VideoDual = "settings.video.dual",
    VideoCustom = "settings.video.custom",
    VideoCustomSize = "settings.video.custom_size",
    VideoSummary = "settings.video.summary",
    VideoSummaryCustom = "settings.video.summary_custom",
    VideoTooMany = "settings.video.too_many",
    VideoNoneEnabled = "settings.video.none_enabled",
    VideoEmpty = "settings.video.empty",
    VideoCanvasName = "settings.video.canvas_name",
    VideoCanvas = "settings.video.canvas",
    VideoSaved = "settings.video.saved",
    VideoNotSaved = "settings.video.not_saved",
    VideoWidthName = "settings.video.width_name",
    VideoHeightName = "settings.video.height_name",
    VideoRateName = "settings.video.rate_name",
    VideoColour = "settings.video.colour",
    VideoCanvases = "settings.video.canvases",
    VideoAdd = "settings.video.add",
    VideoUseDefaults = "settings.video.use_defaults",
    VideoCustomCaption = "settings.video.custom_caption",
    VideoSetupCaption = "settings.video.setup_caption",
    VideoApply = "settings.video.apply",
    VideoWidth = "settings.video.width",
    VideoHeight = "settings.video.height",
    VideoRate = "settings.video.rate",
    VideoOnName = "settings.video.on_name",
    VideoRemove = "settings.video.remove",
    // Production: the Go Live and Record controls.
    GoLiveLabel = "production.go_live.label",
    GoLiveEnd = "production.go_live.end",
    GoLiveStartingLabel = "production.go_live.starting_label",
    GoLiveEndingLabel = "production.go_live.ending_label",
    GoLiveChecking = "production.go_live.checking",
    GoLiveNoChannel = "production.go_live.no_channel",
    GoLiveStart = "production.go_live.start",
    GoLiveStop = "production.go_live.stop",
    GoLiveStarting = "production.go_live.starting",
    GoLiveStopping = "production.go_live.stopping",
    GoLiveUploadWarning = "production.go_live.upload_warning",
    /// The notification of a channel that dropped and connects again
    /// (ADR-0206): `{reason}` is a `StreamWhy*` clause.
    NotifyDroppedOne = "notifications.stream.dropped_one",
    NotifyDroppedMany = "notifications.stream.dropped_many",
    NotifyDroppedBody = "notifications.stream.dropped_body",
    /// The notification of a channel that gave up (ADR-0206).
    NotifyStoppedOne = "notifications.stream.stopped_one",
    NotifyStoppedMany = "notifications.stream.stopped_many",
    NotifyStoppedBody = "notifications.stream.stopped_body",
    /// What the system shows of a saved replay while the window is not in
    /// front (ADR-0247); fixed text, as it can show on the lock screen.
    SystemNoticeReplaySaved = "notifications.system.replay_saved",
    /// Its body.
    SystemNoticeReplaySavedBody = "notifications.system.replay_saved_body",
    /// What the system shows of a finished remux.
    SystemNoticeRemuxDone = "notifications.system.remux_done",
    /// Its body.
    SystemNoticeRemuxDoneBody = "notifications.system.remux_done_body",
    /// What the system shows of an automatic conversion that failed.
    SystemNoticeRemuxFailed = "notifications.system.remux_failed",
    /// Its body.
    SystemNoticeRemuxFailedBody = "notifications.system.remux_failed_body",
    /// What the system shows of a title not set at Go Live.
    SystemNoticeTitleNotSet = "notifications.system.title_not_set",
    /// Its body.
    SystemNoticeTitleNotSetBody = "notifications.system.title_not_set_body",
    /// What the system shows of a live channel that dropped.
    SystemNoticeChannelDropped = "notifications.system.channel_dropped",
    /// Its body.
    SystemNoticeChannelDroppedBody = "notifications.system.channel_dropped_body",
    /// What the system shows of a recording stopped for low disk space.
    SystemNoticeLowSpace = "notifications.system.low_space",
    /// Its body.
    SystemNoticeLowSpaceBody = "notifications.system.low_space_body",
    /// What the system shows once the content the viewers of a delayed
    /// stream did not see was saved.
    SystemNoticeDelayClip = "notifications.system.delay_clip",
    /// Its body.
    SystemNoticeDelayClipBody = "notifications.system.delay_clip_body",
    /// What the system shows when it could not be saved.
    SystemNoticeDelayClipFailed = "notifications.system.delay_clip_failed",
    /// Its body.
    SystemNoticeDelayClipFailedBody = "notifications.system.delay_clip_failed_body",
    /// The General page's Notifications section header.
    GeneralNotifications = "settings.general.notifications",
    /// The Hotkeys page refuses `{keys}`: they open the notifications.
    HotkeyOpensNotifications = "settings.hotkeys.opens_notifications",
    /// The switch of system notifications.
    GeneralSystemNotices = "settings.general.system_notices",
    /// Its accessible name.
    GeneralSystemNoticesName = "settings.general.system_notices_name",
    /// What it does.
    GeneralSystemNoticesHelp = "settings.general.system_notices_help",
    /// Why it does nothing in this copy.
    GeneralSystemNoticesUnavailable = "settings.general.system_notices_unavailable",
    /// The switch could not be saved: `{reason}`.
    GeneralSystemNoticesNotSaved = "settings.general.system_notices_not_saved",
    RecordLabel = "production.record.label",
    RecordStopLabel = "production.record.stop_label",
    RecordStopName = "production.record.stop_name",
    RecordStartingLabel = "production.record.starting_label",
    RecordStoppingLabel = "production.record.stopping_label",
    RecordChecking = "production.record.checking",
    RecordStarting = "production.record.starting",
    RecordStopping = "production.record.stopping",
    RecordStartHint = "production.record.start_hint",
    RecordStopHint = "production.record.stop_hint",
    RecordPauseLabel = "production.record.pause_label",
    RecordResumeLabel = "production.record.resume_label",
    RecordPauseName = "production.record.pause_name",
    RecordResumeName = "production.record.resume_name",
    RecordPauseHint = "production.record.pause_hint",
    RecordResumeHint = "production.record.resume_hint",
    RecordSaved = "production.record.saved",
    /// `{file}` was saved without one of its frames.
    RecordSavedLostOne = "production.record.saved_lost_one",
    /// `{file}` was saved without `{count}` of its frames.
    RecordSavedLost = "production.record.saved_lost",
    RecordPaused = "production.record.paused",
    RecordRecordingTo = "production.record.recording_to",
    RecordSaving = "production.record.saving",
    RecordMissing = "production.record.missing",
    // Audio: what the routing views say about a change.
    RoutingPendingOne = "audio.routing.pending_one",
    RoutingPendingMany = "audio.routing.pending_many",
    RoutingNotApplied = "audio.routing.not_applied",
    // Audio: the routing matrix.
    MatrixHint = "audio.matrix.hint",
    MatrixUnavailable = "audio.matrix.unavailable",
    MatrixReading = "audio.matrix.reading",
    MatrixReadingDetail = "audio.matrix.reading_detail",
    MatrixEmpty = "audio.matrix.empty",
    MatrixEmptyDetail = "audio.matrix.empty_detail",
    MatrixName = "audio.matrix.name",
    MatrixCorner = "audio.matrix.corner",
    MatrixCellName = "audio.matrix.cell_name",
    MatrixSaid = "audio.matrix.said",
    MatrixGainReset = "audio.matrix.gain_reset",
    MatrixGainRaise = "audio.matrix.gain_raise",
    MatrixGainLower = "audio.matrix.gain_lower",
    MatrixConnected = "audio.matrix.connected",
    MatrixConnectedMuted = "audio.matrix.connected_muted",
    MatrixNotConnected = "audio.matrix.not_connected",
    MatrixThrough = "audio.matrix.through",
    MatrixBadName = "audio.matrix.bad_name",
    MatrixTrackName = "audio.matrix.track_name",
    MatrixRenameField = "audio.matrix.rename_field",
    MatrixRenameTitle = "audio.matrix.rename_title",
    MatrixNotRenamed = "audio.matrix.not_renamed",
    MatrixHistoryFailed = "audio.matrix.history_failed",
    // Audio: the Simple and Advanced modes on the Audio page.
    RoutingModeName = "audio.mode.name",
    RoutingModeSimple = "audio.mode.simple",
    RoutingModeAdvanced = "audio.mode.advanced",
    RoutingModeSimpleCaption = "audio.mode.simple_caption",
    RoutingModeAdvancedCaption = "audio.mode.advanced_caption",
    RoutingModeNotSaved = "audio.mode.not_saved",
    SimpleMicrophones = "audio.simple.microphones",
    SimpleDesktopAudio = "audio.simple.desktop_audio",
    SimpleApplications = "audio.simple.applications",
    SimpleSourceGone = "audio.simple.source_gone",
    SimpleUnavailable = "audio.simple.unavailable",
    SimpleReadingDetail = "audio.simple.reading_detail",
    SimpleEmpty = "audio.simple.empty",
    SimpleEmptyDetail = "audio.simple.empty_detail",
    SimpleHiddenOne = "audio.simple.hidden_one",
    SimpleHiddenMany = "audio.simple.hidden_many",
    SimpleVolumeName = "audio.simple.volume_name",
    SimpleMuteName = "audio.simple.mute_name",
    SimpleMuted = "audio.simple.muted",
    SimpleMute = "audio.simple.mute",
    SimpleThroughName = "audio.simple.through_name",
    SimpleVia = "audio.simple.via",
    // Audio: the mixer's dock, strips, sends and colours.
    MixerTitle = "audio.mixer.title",
    MixerDockRight = "audio.mixer.dock_right",
    MixerDockRightName = "audio.mixer.dock_right_name",
    MixerDockBelow = "audio.mixer.dock_below",
    MixerDockBelowName = "audio.mixer.dock_below_name",
    MixerShowName = "audio.mixer.show_name",
    MixerHideName = "audio.mixer.hide_name",
    MixerShow = "audio.mixer.show",
    MixerHide = "audio.mixer.hide",
    MixerViewName = "audio.mixer.view_name",
    MixerTabStrips = "audio.mixer.tab_strips",
    MixerTabStripsName = "audio.mixer.tab_strips_name",
    MixerTabPatchbay = "audio.mixer.tab_patchbay",
    MixerTabPatchbayName = "audio.mixer.tab_patchbay_name",
    MixerUnavailable = "audio.mixer.unavailable",
    MixerEmpty = "audio.mixer.empty",
    MixerEmptyDetail = "audio.mixer.empty_detail",
    MixerNotApplied = "audio.mixer.not_applied",
    MixerTrimNotApplied = "audio.mixer.trim_not_applied",
    MixerHistoryFailed = "audio.mixer.history_failed",
    StripLabelName = "audio.strip.label_name",
    StripFaderName = "audio.strip.fader_name",
    StripSoloName = "audio.strip.solo_name",
    StripClipName = "audio.strip.clip_name",
    StripEffectsName = "audio.strip.effects_name",
    StripPanName = "audio.strip.pan_name",
    StripTrimName = "audio.strip.trim_name",
    PanCentreShort = "audio.pan.centre_short",
    PanLeftShort = "audio.pan.left_short",
    PanRightShort = "audio.pan.right_short",
    PanCentre = "audio.pan.centre",
    PanLeft = "audio.pan.left",
    PanRight = "audio.pan.right",
    MonitorFeedback = "audio.monitor.feedback",
    MonitorOff = "audio.monitor.off",
    MonitorOnly = "audio.monitor.only",
    MonitorAndOutput = "audio.monitor.and_output",
    MonitorShortOff = "audio.monitor.short_off",
    MonitorShortOnly = "audio.monitor.short_only",
    MonitorShortBoth = "audio.monitor.short_both",
    MonitorSpoken = "audio.monitor.spoken",
    MonitorNotChanged = "audio.monitor.not_changed",
    MonitorMenuName = "audio.monitor.menu_name",
    RouteNoSend = "audio.route.no_send",
    RouteOneSend = "audio.route.one_send",
    RouteSends = "audio.route.sends",
    RouteHeard = "audio.route.heard",
    RouteNotHeard = "audio.route.not_heard",
    RouteShown = "audio.route.shown",
    RouteSpoken = "audio.route.spoken",
    SendLevelName = "audio.send.level_name",
    SendTapName = "audio.send.tap_name",
    SendMuteName = "audio.send.mute_name",
    SendPre = "audio.send.pre",
    SendPost = "audio.send.post",
    SendGone = "audio.send.gone",
    SendNotApplied = "audio.send.not_applied",
    ColourSection = "audio.colour.section",
    ColourBlue = "audio.colour.blue",
    ColourGreen = "audio.colour.green",
    ColourAmber = "audio.colour.amber",
    ColourRed = "audio.colour.red",
    ColourViolet = "audio.colour.violet",
    ColourCyan = "audio.colour.cyan",
    ColourSilver = "audio.colour.silver",
    ColourNone = "audio.colour.none",
    LabelBadName = "audio.label.bad_name",
    LabelFieldName = "audio.label.field_name",
    LabelNotChanged = "audio.label.not_changed",
    LabelMenuName = "audio.label.menu_name",
    LabelRename = "audio.label.rename",
    // Audio: the patchbay's menus, fields and link labels.
    /// The nodes whose compressor listens to a sidechain input.
    PatchKeySection = "audio.patchbay.key",
    /// A sidechain input that no compressor listens to.
    PatchKeyNothing = "audio.patchbay.key_nothing",
    /// No node has a compressor to key.
    PatchKeyNoCompressor = "audio.patchbay.key_no_compressor",
    PatchCurrent = "audio.patchbay.current",
    PatchAddNode = "audio.patchbay.add_node",
    PatchPaste = "audio.patchbay.paste",
    PatchNothingCopied = "audio.patchbay.nothing_copied",
    PatchFit = "audio.patchbay.fit",
    PatchNothingToFit = "audio.patchbay.nothing_to_fit",
    PatchUnmute = "audio.patchbay.unmute",
    PatchNoFader = "audio.patchbay.no_fader",
    PatchGroup = "audio.patchbay.group",
    PatchGroupNodes = "audio.patchbay.group_nodes",
    PatchRemove = "audio.patchbay.remove",
    PatchRemoveNodes = "audio.patchbay.remove_nodes",
    PatchArrange = "audio.patchbay.arrange",
    PatchSelectBoxes = "audio.patchbay.select_boxes",
    PatchAlignLeft = "audio.patchbay.align_left",
    PatchAlignRight = "audio.patchbay.align_right",
    PatchAlignTop = "audio.patchbay.align_top",
    PatchAlignBottom = "audio.patchbay.align_bottom",
    PatchAlignCentresX = "audio.patchbay.align_centres_x",
    PatchAlignCentresY = "audio.patchbay.align_centres_y",
    PatchDistributeX = "audio.patchbay.distribute_x",
    PatchDistributeY = "audio.patchbay.distribute_y",
    PatchExpand = "audio.patchbay.expand",
    PatchCollapse = "audio.patchbay.collapse",
    PatchUngroup = "audio.patchbay.ungroup",
    PatchMakePre = "audio.patchbay.make_pre",
    PatchMakePreMany = "audio.patchbay.make_pre_many",
    PatchMakePost = "audio.patchbay.make_post",
    PatchMakePostMany = "audio.patchbay.make_post_many",
    PatchMuteLinks = "audio.patchbay.mute_links",
    PatchUnmuteLinks = "audio.patchbay.unmute_links",
    PatchRemoveLinks = "audio.patchbay.remove_links",
    PatchResetGain = "audio.patchbay.reset_gain",
    PatchAtUnity = "audio.patchbay.at_unity",
    PatchNodeActions = "audio.patchbay.node_actions",
    PatchGroupActions = "audio.patchbay.group_actions",
    PatchLinkActions = "audio.patchbay.link_actions",
    PatchActions = "audio.patchbay.actions",
    PatchFind = "audio.patchbay.find",
    PatchAdd = "audio.patchbay.add",
    PatchGroupName = "audio.patchbay.group_name",
    PatchNodeName = "audio.patchbay.node_name",
    PatchRenameGroup = "audio.patchbay.rename_group",
    PatchRenameNode = "audio.patchbay.rename_node",
    PatchNoMatch = "audio.patchbay.no_match",
    PatchOneMatch = "audio.patchbay.one_match",
    PatchMatches = "audio.patchbay.matches",
    PatchNothingToAdd = "audio.patchbay.nothing_to_add",
    PatchPreGain = "audio.patchbay.pre_gain",
    PatchSilent = "audio.patchbay.silent",
    // Settings search (ADR-0208).
    /// The search field's placeholder and accessible name.
    SearchField = "settings.search.field",
    /// The accessible name of the list of results.
    SearchResults = "settings.search.results",
    /// Nothing matches `{query}`.
    SearchNone = "settings.search.none",
    /// The keys of the results, under them.
    SearchKeys = "settings.search.keys",
    /// Keywords of the Appearance page's Theme section.
    SearchWordsTheme = "settings.search.words.theme",
    /// Keywords of the Glass section.
    SearchWordsGlass = "settings.search.words.glass",
    /// Keywords of the Display section.
    SearchWordsDisplay = "settings.search.words.display",
    /// Keywords of Window opacity.
    SearchWordsOpacity = "settings.search.words.opacity",
    /// Keywords of Background blur.
    SearchWordsBlur = "settings.search.words.blur",
    /// Keywords of Blur material.
    SearchWordsMaterial = "settings.search.words.material",
    /// Keywords of Ambient light.
    SearchWordsLight = "settings.search.words.light",
    /// Keywords of Glow.
    SearchWordsGlow = "settings.search.words.glow",
    /// Keywords of Opaque mode.
    SearchWordsOpaque = "settings.search.words.opaque",
    /// Keywords of Opaque canvases.
    SearchWordsOpaqueCanvases = "settings.search.words.opaque_canvases",
    /// Keywords of Pointer light.
    SearchWordsPointer = "settings.search.words.pointer",
    /// Keywords of Interface scale.
    SearchWordsScale = "settings.search.words.scale",
    /// Keywords of Motion.
    SearchWordsMotion = "settings.search.words.motion",
    /// Keywords of Preview quality.
    SearchWordsPreviewQuality = "settings.search.words.preview_quality",
    /// Keywords of Layout.
    SearchWordsLayout = "settings.search.words.layout",
    /// Keywords of the Recording page's Canvases and tracks section.
    SearchWordsSelection = "settings.search.words.selection",
    /// Keywords of the Audio page's Devices section.
    SearchWordsDevices = "settings.search.words.devices",
    /// Words that find the audio sources.
    SearchWordsSources = "settings.search.words.sources",
    /// Keywords of the Advanced page's System section.
    SearchWordsSystem = "settings.search.words.system",
    /// Keywords of the General page's Notifications section.
    SearchWordsNotifications = "settings.search.words.notifications",
    /// Keywords of the Hotkeys page's switches that let a shortcut work
    /// while Open Record is in the background.
    SearchWordsBackground = "settings.search.words.background",
    // The recovery notice and report (ADR-0207).
    RecoveryRefused = "recovery.refused",
    RecoveryScanFailed = "recovery.scan_failed",
    RecoveryDoneCopies = "recovery.done_copies",
    RecoveryDoneKept = "recovery.done_kept",
    RecoveryDoneDismissed = "recovery.done_dismissed",
    RecoveryNeedsOne = "recovery.needs_one",
    RecoveryNeedsMany = "recovery.needs_many",
    RecoveryReview = "recovery.review",
    RecoveryReviewName = "recovery.review_name",
    RecoveryChecking = "recovery.checking",
    RecoveryCheckAgain = "recovery.check_again",
    RecoveryRescanName = "recovery.rescan_name",
    RecoveryHide = "recovery.hide",
    RecoveryHideName = "recovery.hide_name",
    RecoveryTitle = "recovery.title",
    RecoveryNothingLeft = "recovery.nothing_left",
    RecoveryToReview = "recovery.to_review",
    RecoveryExplain = "recovery.explain",
    RecoveryOneStep = "recovery.one_step",
    RecoveryFoundWhole = "recovery.found_whole",
    RecoveryFoundRecoverable = "recovery.found_recoverable",
    RecoveryFoundUnrecoverable = "recovery.found_unrecoverable",
    RecoveryFoundNewer = "recovery.found_newer",
    RecoveryRepairingConfirmed = "recovery.repairing_confirmed",
    RecoveryRepairingComplete = "recovery.repairing_complete",
    RecoveryRepairFailed = "recovery.repair_failed",
    RecoveryRemovingOriginal = "recovery.removing_original",
    RecoveryRemoveFailed = "recovery.remove_failed",
    RecoveryRemoved = "recovery.removed",
    RecoveryKeepingCheck = "recovery.keeping_check",
    RecoveryKeepFailed = "recovery.keep_failed",
    RecoveryKept = "recovery.kept",
    RecoveryDismissingNote = "recovery.dismissing_note",
    RecoveryDismissFailed = "recovery.dismiss_failed",
    RecoveryDismissed = "recovery.dismissed",
    RecoveryRepairedWhole = "recovery.repaired_whole",
    RecoveryRepairedPartial = "recovery.repaired_partial",
    RecoveryCutEnd = "recovery.cut_end",
    RecoveryAtLeastEnd = "recovery.at_least_end",
    RecoveryRepair = "recovery.repair",
    RecoveryTryAgain = "recovery.try_again",
    RecoveryRepairing = "recovery.repairing",
    RecoveryRemoving = "recovery.removing",
    RecoveryKeeping = "recovery.keeping",
    RecoveryDismissing = "recovery.dismissing",
    RecoveryActionName = "recovery.action_name",
    RecoveryRemoveOriginalAsk = "recovery.remove_original_ask",
    RecoveryRemoveOriginalName = "recovery.remove_original_name",
    RecoveryKeepAsIs = "recovery.keep_as_is",
    RecoveryKeepAsIsName = "recovery.keep_as_is_name",
    RecoveryCopyConfirmed = "recovery.copy_confirmed",
    RecoveryCopyConfirmedName = "recovery.copy_confirmed_name",
    RecoveryDismissAsk = "recovery.dismiss_ask",
    RecoveryDismissName = "recovery.dismiss_name",
    RecoveryRemoveQuestionWhole = "recovery.remove_question_whole",
    RecoveryRemoveQuestionPartial = "recovery.remove_question_partial",
    RecoveryDismissQuestion = "recovery.dismiss_question",
    RecoveryKeep = "recovery.keep",
    RecoveryKeepListed = "recovery.keep_listed",
    RecoveryRemoveOriginal = "recovery.remove_original",
    RecoveryDismiss = "recovery.dismiss",
    // The recordings library (ADR-0207).
    LibraryUnavailable = "library.unavailable",
    LibraryReading = "library.reading",
    LibraryNoFolder = "library.no_folder",
    LibraryNoFolderYet = "library.no_folder_yet",
    LibraryEmpty = "library.empty",
    LibraryConvertUnavailable = "library.convert_unavailable",
    LibraryDeleteUnavailable = "library.delete_unavailable",
    LibraryDeleteRecording = "library.delete_recording",
    LibraryBusy = "library.busy",
    LibraryStemsUnavailable = "library.stems_unavailable",
    LibraryDateUnknown = "library.date_unknown",
    LibraryJustNow = "library.just_now",
    LibraryMinutesAgo = "library.minutes_ago",
    LibraryHoursAgo = "library.hours_ago",
    LibraryYesterday = "library.yesterday",
    LibraryDaysAgo = "library.days_ago",
    LibraryFragmentedMp4 = "library.fragmented_mp4",
    LibraryInterrupted = "library.interrupted",
    LibraryUnreadable = "library.unreadable",
    LibraryBeingRecorded = "library.being_recorded",
    LibraryNewerVersion = "library.newer_version",
    LibraryRepairedCopy = "library.repaired_copy",
    LibraryRefresh = "library.refresh",
    LibraryRefreshName = "library.refresh_name",
    LibraryRefreshHint = "library.refresh_hint",
    LibraryOpenFolder = "library.open_folder",
    LibraryOpenFolderName = "library.open_folder_name",
    LibraryOpenFolderHint = "library.open_folder_hint",
    LibraryShowInFolder = "library.show_in_folder",
    LibraryShowInFolderHint = "library.show_in_folder_hint",
    LibraryConvert = "library.convert",
    LibraryConvertHint = "library.convert_hint",
    LibraryCancel = "library.cancel",
    LibraryCancelName = "library.cancel_name",
    LibraryDelete = "library.delete",
    LibraryDeleteHint = "library.delete_hint",
    LibraryDeleteName = "library.delete_name",
    LibraryDeleteQuestion = "library.delete_question",
    LibraryKeep = "library.keep",
    LibraryRecordings = "library.recordings",
    LibraryStems = "library.stems",
    LibraryCopyName = "library.copy_name",
    LibraryCopyNameName = "library.copy_name_name",
    LibraryCopyNameHint = "library.copy_name_hint",
    LibraryConvertedBody = "library.converted_body",
    LibraryNotConvertedBody = "library.not_converted_body",
    LibraryStemsHint = "library.stems_hint",
    LibraryStemsCancelName = "library.stems_cancel_name",
    LibraryStemsProgress = "library.stems_progress",
    LibraryConverted = "library.converted",
    LibraryCancelled = "library.cancelled",
    LibraryNotConverted = "library.not_converted",
    LibraryDeleted = "library.deleted",
    LibraryNotDeleted = "library.not_deleted",
    LibraryStemsExportedOne = "library.stems_exported_one",
    LibraryStemsExportedMany = "library.stems_exported_many",
    LibraryStemSkipped = "library.stem_skipped",
    LibraryStemsCancelled = "library.stems_cancelled",
    LibraryStemsNotExported = "library.stems_not_exported",
    LibraryNoMatch = "library.no_match",
    LibraryTrashUnavailable = "library.trash_unavailable",
    LibraryMissing = "library.missing",
    LibraryOrderName = "library.order_name",
    LibraryOrderHint = "library.order_hint",
    LibraryOrderNewest = "library.order_newest",
    LibraryOrderOldest = "library.order_oldest",
    LibraryOrderByName = "library.order_by_name",
    LibraryOrderLargest = "library.order_largest",
    LibraryOrderLongest = "library.order_longest",
    LibraryFilterName = "library.filter_name",
    LibraryFilterHint = "library.filter_hint",
    LibraryFilterAll = "library.filter_all",
    LibraryFilterFinished = "library.filter_finished",
    LibraryFilterRepaired = "library.filter_repaired",
    LibraryFilterAttention = "library.filter_attention",
    LibraryFilterInProgress = "library.filter_in_progress",
    // Production: the resource indicators of the transport bar (ADR-0207).
    IndicatorNameEncoder = "production.indicator.name_encoder",
    IndicatorNameMemory = "production.indicator.name_memory",
    IndicatorNameVram = "production.indicator.name_vram",
    IndicatorNameDropped = "production.indicator.name_dropped",
    IndicatorNameDisk = "production.indicator.name_disk",
    IndicatorSpoken = "production.indicator.spoken",
    IndicatorSpokenHigh = "production.indicator.spoken_high",
    IndicatorSpokenVeryHigh = "production.indicator.spoken_very_high",
    IndicatorJoin = "production.indicator.join",
    IndicatorReadout = "production.indicator.readout",
    IndicatorAlsoHigh = "production.indicator.also_high",
    IndicatorCaptionEncoder = "production.indicator.caption_encoder",
    IndicatorCaptionDropped = "production.indicator.caption_dropped",
    IndicatorCaptionDisk = "production.indicator.caption_disk",
    IndicatorProcessor = "production.indicator.processor",
    IndicatorBusiestEngine = "production.indicator.busiest_engine",
    IndicatorBusyVeryHigh = "production.indicator.busy_very_high",
    IndicatorBusyHigh = "production.indicator.busy_high",
    IndicatorBusyBoth = "production.indicator.busy_both",
    IndicatorBusyOwn = "production.indicator.busy_own",
    IndicatorBusySystem = "production.indicator.busy_system",
    IndicatorUnmeasured = "production.indicator.unmeasured",
    IndicatorMemoryInUse = "production.indicator.memory_in_use",
    IndicatorMemoryFull = "production.indicator.memory_full",
    IndicatorMemoryBoth = "production.indicator.memory_both",
    IndicatorMemoryOwn = "production.indicator.memory_own",
    IndicatorMemorySystem = "production.indicator.memory_system",
    IndicatorMemoryUnmeasured = "production.indicator.memory_unmeasured",
    IndicatorVramUses = "production.indicator.vram_uses",
    IndicatorVramUnmeasured = "production.indicator.vram_unmeasured",
    IndicatorEncoder = "production.indicator.encoder",
    IndicatorEncoderHigh = "production.indicator.encoder_high",
    IndicatorNoFrame = "production.indicator.no_frame",
    IndicatorOneFrame = "production.indicator.one_frame",
    IndicatorFrames = "production.indicator.frames",
    IndicatorDropped = "production.indicator.dropped",
    IndicatorDroppedRising = "production.indicator.dropped_rising",
    IndicatorDroppedMany = "production.indicator.dropped_many",
    IndicatorDiskAmple = "production.indicator.disk_ample",
    IndicatorDiskLow = "production.indicator.disk_low",
    IndicatorDiskCritical = "production.indicator.disk_critical",
    /// The Performance panel's render section title (ADR-0240).
    StatsRender = "production.stats.render",
    /// Its dropped frames section title.
    StatsDropped = "production.stats.dropped",
    /// Its audio and upload section title.
    StatsAudioUpload = "production.stats.audio_upload",
    /// The title over each live channel's upload.
    StatsUploadByChannel = "production.stats.upload_by_channel",
    /// The program canvas's time per frame.
    StatsFrameTime = "production.stats.frame_time",
    /// From a frame's capture to the composed output.
    StatsCaptureToOutput = "production.stats.capture_to_output",
    /// From a frame's capture to the preview on screen.
    StatsCaptureToPreview = "production.stats.capture_to_preview",
    /// The encode latency.
    StatsEncode = "production.stats.encode",
    /// Frames lost at capture.
    StatsLostCapture = "production.stats.lost_capture",
    /// Frames lost by the canvas.
    StatsLostCanvas = "production.stats.lost_canvas",
    /// Frames skipped while the encoder was busy.
    StatsLostEncoder = "production.stats.lost_encoder",
    /// Frames the destinations dropped.
    StatsLostNetwork = "production.stats.lost_network",
    /// Audio blocks filled with silence for want of data.
    StatsAudioUnderruns = "production.stats.audio_underruns",
    /// The upload to every destination together.
    StatsUpload = "production.stats.upload",
    /// p50, p95 and p99 of a latency, in milliseconds.
    StatsQuantiles = "production.stats.quantiles",
    /// A bitrate below 1 Mbit/s.
    StatsKilobits = "production.stats.kilobits",
    /// A bitrate from 1 Mbit/s.
    StatsMegabits = "production.stats.megabits",
    /// The dropped frames pill when none was lost.
    StatsNoneLost = "production.stats.none_lost",
    /// The dropped frames pill for one frame.
    StatsLostOne = "production.stats.lost_one",
    /// The dropped frames pill for more frames.
    StatsLostMany = "production.stats.lost_many",
    // Production: the scenes rail (ADR-0207).
    CollectionBusy = "production.scenes.collection_busy",
    CollectionNameTaken = "production.scenes.collection_name_taken",
    CollectionDeleteOpen = "production.scenes.collection_delete_open",
    CollectionUnknown = "production.scenes.collection_unknown",
    CollectionNotChanged = "production.scenes.collection_not_changed",
    CollectionSection = "production.scenes.collection_section",
    CollectionListingOthers = "production.scenes.collection_listing_others",
    CollectionOpenHint = "production.scenes.collection_open_hint",
    CollectionNew = "production.scenes.collection_new",
    CollectionDuplicate = "production.scenes.collection_duplicate",
    CollectionRename = "production.scenes.collection_rename",
    CollectionListing = "production.scenes.collection_listing",
    CollectionAddAnother = "production.scenes.collection_add_another",
    CollectionRemove = "production.scenes.collection_remove",
    CollectionImport = "production.scenes.collection_import",
    CollectionExport = "production.scenes.collection_export",
    CollectionUnreadable = "production.scenes.collection_unreadable",
    CollectionRemoveUnreadable = "production.scenes.collection_remove_unreadable",
    CollectionRemoveUnreadableQuestion = "production.scenes.collection_remove_unreadable_question",
    CollectionRemoveOpenQuestionOne = "production.scenes.collection_remove_open_question_one",
    CollectionRemoveOpenQuestionMany = "production.scenes.collection_remove_open_question_many",
    CollectionRemoveQuestion = "production.scenes.collection_remove_question",
    CollectionNotListed = "production.scenes.collection_not_listed",
    CollectionNoScenes = "production.scenes.collection_no_scenes",
    CollectionNotOpened = "production.scenes.collection_not_opened",
    CollectionMadeNotOpened = "production.scenes.collection_made_not_opened",
    CollectionCopyNotOpened = "production.scenes.collection_copy_not_opened",
    CollectionNotRemoved = "production.scenes.collection_not_removed",
    CollectionImportPrompt = "production.scenes.collection_import_prompt",
    CollectionImportNoDialog = "production.scenes.collection_import_no_dialog",
    CollectionImportFailed = "production.scenes.collection_import_failed",
    CollectionNotImported = "production.scenes.collection_not_imported",
    CollectionImportedNotOpened = "production.scenes.collection_imported_not_opened",
    CollectionNameNotChanged = "production.scenes.collection_name_not_changed",
    CollectionButtonName = "production.scenes.collection_button_name",
    ScenesImportNoDialog = "production.scenes.scenes_import_no_dialog",
    ScenesExportNoDialog = "production.scenes.scenes_export_no_dialog",
    ScenesImportFailed = "production.scenes.scenes_import_failed",
    ScenesExportFailed = "production.scenes.scenes_export_failed",
    SourceKindDisplay = "production.scenes.source_kind_display",
    SourceKindWindow = "production.scenes.source_kind_window",
    SourceFullScreenGame = "production.scenes.source_full_screen_game",
    SourceKindVideoDevice = "production.scenes.source_kind_video_device",
    SourceKindImage = "production.scenes.source_kind_image",
    SourceKindColor = "production.scenes.source_kind_color",
    SourceKindText = "production.scenes.source_kind_text",
    SourceKindSlideshow = "production.scenes.source_kind_slideshow",
    SourceKindVideoFile = "production.scenes.source_kind_video_file",
    SourceKindMediaPlaylist = "production.scenes.source_kind_media_playlist",
    SourceKindAudioFile = "production.scenes.source_kind_audio_file",
    SourceKindPlugin = "production.scenes.source_kind_plugin",
    // The menu of a plugin source, and why it is not shown (ADR-0306).
    PluginSourceLoading = "production.scenes.plugin.loading",
    PluginSourceNone = "production.scenes.plugin.none",
    PluginSourceMissing = "production.scenes.plugin.missing",
    PluginSourceUnreadable = "production.scenes.plugin.unreadable",
    PluginSourceNotChosen = "production.scenes.plugin.not_chosen",
    PluginSourceNotInThisBuild = "production.scenes.plugin.not_in_this_build",
    PluginSourceNotRunning = "production.scenes.plugin.not_running",
    PluginSourceTextNotDrawn = "production.scenes.plugin.text_not_drawn",
    SourceKindChatWidget = "production.scenes.source_kind_chat_widget",
    ScenesMissing = "production.scenes.scenes_missing",
    ScenesGroup = "production.scenes.scenes_group",
    ScenesNestedScene = "production.scenes.scenes_nested_scene",
    ScenesGroupEmpty = "production.scenes.scenes_group_empty",
    ScenesGroupOne = "production.scenes.scenes_group_one",
    ScenesGroupMany = "production.scenes.scenes_group_many",
    ScenesNotChosen = "production.scenes.scenes_not_chosen",
    ScenesTextEmpty = "production.scenes.scenes_text_empty",
    ScenesContainsThis = "production.scenes.scenes_contains_this",
    ScenesTooDeep = "production.scenes.scenes_too_deep",
    ScenesCannotPlace = "production.scenes.scenes_cannot_place",
    ScenesRemoveScene = "production.scenes.scenes_remove_scene",
    ScenesRemoveSceneHostedOne = "production.scenes.scenes_remove_scene_hosted_one",
    ScenesRemoveSceneHostedMany = "production.scenes.scenes_remove_scene_hosted_many",
    ScenesRemoveItem = "production.scenes.scenes_remove_item",
    ScenesRemoveGroupOne = "production.scenes.scenes_remove_group_one",
    ScenesRemoveGroupMany = "production.scenes.scenes_remove_group_many",
    ScenesRemoveItems = "production.scenes.scenes_remove_items",
    ScenesRemoveItemsGroupedOne = "production.scenes.scenes_remove_items_grouped_one",
    ScenesRemoveItemsGroupedMany = "production.scenes.scenes_remove_items_grouped_many",
    ScenesNameTaken = "production.scenes.scenes_name_taken",
    ScenesNameEmpty = "production.scenes.scenes_name_empty",
    ScenesNameTooLong = "production.scenes.scenes_name_too_long",
    ScenesNameControl = "production.scenes.scenes_name_control",
    ScenesCycle = "production.scenes.scenes_cycle",
    ScenesNestTooDeep = "production.scenes.scenes_nest_too_deep",
    ScenesGroupInGroup = "production.scenes.scenes_group_in_group",
    ScenesGroupNotUniform = "production.scenes.scenes_group_not_uniform",
    ScenesLocked = "production.scenes.scenes_locked",
    DeviceLooking = "production.scenes.device_looking",
    DeviceNoneFound = "production.scenes.device_none_found",
    DeviceChosenMissing = "production.scenes.device_chosen_missing",
    DeviceUnsupported = "production.scenes.device_unsupported",
    DeviceNotConnected = "production.scenes.device_not_connected",
    DeviceAccessDenied = "production.scenes.device_access_denied",
    DeviceBusy = "production.scenes.device_busy",
    DeviceUnreadable = "production.scenes.device_unreadable",
    DeviceFormat = "production.scenes.device_format",
    DeviceReadingFormats = "production.scenes.device_reading_formats",
    DeviceAutomatic = "production.scenes.device_automatic",
    DeviceMoreNotListed = "production.scenes.device_more_not_listed",
    DeviceClosestFormat = "production.scenes.device_closest_format",
    DeviceRunsIn = "production.scenes.device_runs_in",
    DeviceOtherFormat = "production.scenes.device_other_format",
    DeviceOtherFormatSentence = "production.scenes.device_other_format_sentence",
    SlideshowNoImage = "production.scenes.slideshow_no_image",
    SlideshowOneImage = "production.scenes.slideshow_one_image",
    SlideshowImages = "production.scenes.slideshow_images",
    PlaylistOneVideo = "production.scenes.playlist_one_video",
    PlaylistVideos = "production.scenes.playlist_videos",
    SlideshowAFolder = "production.scenes.slideshow_a_folder",
    SlideshowFolder = "production.scenes.slideshow_folder",
    SlideshowChooseImages = "production.scenes.slideshow_choose_images",
    SlideshowChooseFolder = "production.scenes.slideshow_choose_folder",
    SlideshowDuration = "production.scenes.slideshow_duration",
    SlideshowOther = "production.scenes.slideshow_other",
    SlideshowTransition = "production.scenes.slideshow_transition",
    SlideshowCut = "production.scenes.slideshow_cut",
    SlideshowFade = "production.scenes.slideshow_fade",
    SlideshowAtTheEnd = "production.scenes.slideshow_at_the_end",
    SlideshowLoop = "production.scenes.slideshow_loop",
    SlideshowStop = "production.scenes.slideshow_stop",
    SlideshowShuffle = "production.scenes.slideshow_shuffle",
    SlideshowOn = "production.scenes.slideshow_on",
    SlideshowOff = "production.scenes.slideshow_off",
    SlideshowTooMany = "production.scenes.slideshow_too_many",
    SlideshowBadPath = "production.scenes.slideshow_bad_path",
    SlideshowChoosePrompt = "production.scenes.slideshow_choose_prompt",
    SlideshowNoDialog = "production.scenes.slideshow_no_dialog",
    // The media playlist and audio file menus.
    MediaAddVideosFirst = "production.scenes.media_add_videos_first",
    MediaAddVideos = "production.scenes.media_add_videos",
    MediaAddPrompt = "production.scenes.media_add_prompt",
    MediaPlay = "production.scenes.media_play",
    MediaPause = "production.scenes.media_pause",
    MediaPlaying = "production.scenes.media_playing",
    MediaPaused = "production.scenes.media_paused",
    MediaPrevious = "production.scenes.media_previous",
    MediaNext = "production.scenes.media_next",
    MediaOrder = "production.scenes.media_order",
    MediaInOrder = "production.scenes.media_in_order",
    MediaShuffled = "production.scenes.media_shuffled",
    MediaWhenShown = "production.scenes.media_when_shown",
    MediaRestart = "production.scenes.media_restart",
    MediaResume = "production.scenes.media_resume",
    MediaPlayOn = "production.scenes.media_play_on",
    MediaNoVideo = "production.scenes.media_no_video",
    MediaVideos = "production.scenes.media_videos",
    MediaMoreVideos = "production.scenes.media_more_videos",
    MediaOneVideo = "production.scenes.media_one_video",
    MediaPlayingEarlier = "production.scenes.media_playing_earlier",
    MediaPlayingLater = "production.scenes.media_playing_later",
    MediaRemovePlaying = "production.scenes.media_remove_playing",
    MediaPlayingFile = "production.scenes.media_playing_file",
    MediaNotPlaying = "production.scenes.media_not_playing",
    MediaVideoBadPath = "production.scenes.media_video_bad_path",
    MediaPlaylistFull = "production.scenes.media_playlist_full",
    MediaNoAudio = "production.scenes.media_no_audio",
    MediaAudioHeard = "production.scenes.media_audio_heard",
    MediaChooseAudio = "production.scenes.media_choose_audio",
    // Production: the source inspector (ADR-0207).
    InspectorColorCorrection = "production.inspector.color_correction",
    InspectorChroma = "production.inspector.chroma",
    InspectorImageMask = "production.inspector.image_mask",
    InspectorAddColorCorrection = "production.inspector.add_color_correction",
    InspectorAddChroma = "production.inspector.add_chroma",
    InspectorAddImageMask = "production.inspector.add_image_mask",
    InspectorBlendNormal = "production.inspector.blend_normal",
    InspectorBlendAdd = "production.inspector.blend_add",
    InspectorBlendMultiply = "production.inspector.blend_multiply",
    InspectorBlendScreen = "production.inspector.blend_screen",
    InspectorBrightness = "production.inspector.brightness",
    InspectorContrast = "production.inspector.contrast",
    InspectorSaturation = "production.inspector.saturation",
    InspectorGamma = "production.inspector.gamma",
    InspectorHueShift = "production.inspector.hue_shift",
    InspectorOpacity = "production.inspector.opacity",
    InspectorSimilarity = "production.inspector.similarity",
    InspectorSmoothness = "production.inspector.smoothness",
    InspectorSpill = "production.inspector.spill",
    InspectorKeyRed = "production.inspector.key_red",
    InspectorKeyGreen = "production.inspector.key_green",
    InspectorKeyBlue = "production.inspector.key_blue",
    InspectorSource = "production.inspector.source",
    InspectorScene = "production.inspector.scene",
    InspectorKnobName = "production.inspector.knob_name",
    InspectorFilterName = "production.inspector.filter_name",
    InspectorFilterNameOff = "production.inspector.filter_name_off",
    /// The transform editor (ADR-0272).
    /// The transform editor's heading with nothing selected.
    TransformTitle = "production.transform.title",
    /// The transform editor's accessible name, `{name}` what it edits.
    TransformDialogName = "production.transform.dialog_name",
    /// The heading of several items, `{count}` how many.
    TransformSeveral = "production.transform.several",
    /// The editor with nothing selected.
    TransformNothing = "production.transform.nothing",
    /// The button that closes the editor.
    TransformClose = "production.transform.close",
    /// The Close button's accessible name.
    TransformCloseName = "production.transform.close_name",
    /// The position's caption.
    TransformPosition = "production.transform.position",
    /// The size's caption.
    TransformSize = "production.transform.size",
    /// The rotation's caption and field name.
    TransformRotation = "production.transform.rotation",
    /// The caption of the alignment that pins the position.
    TransformAlignment = "production.transform.alignment",
    /// The crop's caption.
    TransformCrop = "production.transform.crop",
    /// The bounds' caption.
    TransformBounds = "production.transform.bounds",
    /// The bounds size's caption.
    TransformBoundsSize = "production.transform.bounds_size",
    /// The caption of the content's alignment in its bounds.
    TransformBoundsAlignment = "production.transform.bounds_alignment",
    /// The short label of the X field.
    TransformX = "production.transform.x",
    /// The short label of the Y field.
    TransformY = "production.transform.y",
    /// The short label of a width field.
    TransformWidth = "production.transform.width",
    /// The short label of a height field.
    TransformHeight = "production.transform.height",
    /// The X field's accessible name.
    TransformPositionX = "production.transform.position_x",
    /// The Y field's accessible name.
    TransformPositionY = "production.transform.position_y",
    /// The width field's accessible name.
    TransformWidthName = "production.transform.width_name",
    /// The height field's accessible name.
    TransformHeightName = "production.transform.height_name",
    /// A crop field's accessible name.
    TransformCropLeft = "production.transform.crop_left",
    /// A crop field's accessible name.
    TransformCropTop = "production.transform.crop_top",
    /// A crop field's accessible name.
    TransformCropRight = "production.transform.crop_right",
    /// A crop field's accessible name.
    TransformCropBottom = "production.transform.crop_bottom",
    /// The bounds width field's accessible name.
    TransformBoundsWidth = "production.transform.bounds_width",
    /// The bounds height field's accessible name.
    TransformBoundsHeight = "production.transform.bounds_height",
    /// An alignment.
    TransformTopLeft = "production.transform.top_left",
    /// An alignment, and a crop field's label.
    TransformTop = "production.transform.top",
    /// An alignment.
    TransformTopRight = "production.transform.top_right",
    /// An alignment, and a crop field's label.
    TransformLeft = "production.transform.left",
    /// An alignment.
    TransformCenter = "production.transform.center",
    /// An alignment, and a crop field's label.
    TransformRight = "production.transform.right",
    /// An alignment.
    TransformBottomLeft = "production.transform.bottom_left",
    /// An alignment, and a crop field's label.
    TransformBottom = "production.transform.bottom",
    /// An alignment.
    TransformBottomRight = "production.transform.bottom_right",
    /// No bounds.
    TransformBoundsNone = "production.transform.bounds_none",
    /// Bounds the content fills exactly.
    TransformBoundsStretch = "production.transform.bounds_stretch",
    /// Bounds the content fits inside.
    TransformBoundsContain = "production.transform.bounds_contain",
    /// Bounds the content covers.
    TransformBoundsCover = "production.transform.bounds_cover",
    /// Bounds whose width the content takes.
    TransformBoundsFitWidth = "production.transform.bounds_fit_width",
    /// Bounds whose height the content takes.
    TransformBoundsFitHeight = "production.transform.bounds_fit_height",
    /// The caption of the buttons that align one item on the canvas.
    TransformAlignOnCanvas = "production.transform.align_on_canvas",
    /// The caption of the buttons that align several items.
    TransformAlignTogether = "production.transform.align_together",
    /// A button that aligns left edges.
    TransformAlignLeft = "production.transform.align_left",
    /// A button that aligns vertical centre lines.
    TransformAlignCenter = "production.transform.align_center",
    /// A button that aligns right edges.
    TransformAlignRight = "production.transform.align_right",
    /// A button that aligns top edges.
    TransformAlignTop = "production.transform.align_top",
    /// A button that aligns horizontal centre lines.
    TransformAlignMiddle = "production.transform.align_middle",
    /// A button that aligns bottom edges.
    TransformAlignBottom = "production.transform.align_bottom",
    /// The button that resets the transform.
    TransformReset = "production.transform.reset",
    /// The Reset button's accessible name.
    TransformResetName = "production.transform.reset_name",
    /// A note on an item that is hidden or whose size is not known.
    TransformNotShown = "production.transform.not_shown",
    /// A note on a locked item.
    TransformLockedNote = "production.transform.locked_note",
    /// A note on several items, some locked.
    TransformSomeLocked = "production.transform.some_locked",
    /// A typed value that is not a number.
    TransformNotANumber = "production.transform.not_a_number",
    /// A typed value the item cannot take.
    TransformOutOfRange = "production.transform.out_of_range",
    /// A change refused because an item is locked.
    TransformLockedNotice = "production.transform.locked_notice",
    /// A change the scene refused.
    TransformNotApplied = "production.transform.not_applied",
    // Production: the chat panel and the chat widget (ADR-0232).
    ChatTitleGlobal = "production.chat.title_global",
    ChatTitleProvider = "production.chat.title_provider",
    ChatHide = "production.chat.hide",
    ChatPin = "production.chat.pin",
    ChatUnpin = "production.chat.unpin",
    ChatPinned = "production.chat.pinned",
    ChatNotConnected = "production.chat.not_connected",
    ChatNotConnectedBody = "production.chat.not_connected_body",
    ChatNoMessages = "production.chat.no_messages",
    ChatNoMessagesBody = "production.chat.no_messages_body",
    ChatNoMatch = "production.chat.no_match",
    ChatRemoved = "production.chat.removed",
    ChatShowingLast = "production.chat.showing_last",
    ChatChannelsJoined = "production.chat.channels_joined",
    /// A chat whose connection was given up, `{channel}` and `{reason}`, a
    /// whole sentence.
    ChatFailed = "production.chat.failed",
    ChatSignInToUse = "production.chat.sign_in_to_use",
    ChatNotSent = "production.chat.not_sent",
    ChatWriteOnly = "production.chat.write_only",
    ChatNotLive = "production.chat.not_live",
    ChatBadgeBroadcaster = "production.chat.badge_broadcaster",
    ChatBadgeModerator = "production.chat.badge_moderator",
    ChatBadgeVip = "production.chat.badge_vip",
    ChatBadgeSubscriber = "production.chat.badge_subscriber",
    ChatBadgeVerified = "production.chat.badge_verified",
    ChatAllPlatforms = "production.chat.all_platforms",
    ChatSearch = "production.chat.search",
    ChatUser = "production.chat.user",
    ChatLinksAny = "production.chat.links_any",
    ChatLinksOnly = "production.chat.links_only",
    ChatLinksNone = "production.chat.links_none",
    ChatEmotePictures = "production.chat.emote_pictures",
    ChatAvatars = "production.chat.avatars",
    ChatPicturesNote = "production.chat.pictures_note",
    ChatSendTo = "production.chat.send_to",
    ChatNoTargets = "production.chat.no_targets",
    ChatReadOnly = "production.chat.read_only",
    ChatMessage = "production.chat.message",
    ChatSend = "production.chat.send",
    ChatSent = "production.chat.sent",
    ChatWriteFirst = "production.chat.write_first",
    ChatTooLong = "production.chat.too_long",
    ChatChooseTarget = "production.chat.choose_target",
    ChatOutcome = "production.chat.outcome",
    ChatReasonNotJoined = "production.chat.reason_not_joined",
    ChatReasonReadOnly = "production.chat.reason_read_only",
    ChatReasonNotSignedIn = "production.chat.reason_not_signed_in",
    ChatReasonTooLong = "production.chat.reason_too_long",
    ChatReasonRateLimited = "production.chat.reason_rate_limited",
    ChatReasonNetwork = "production.chat.reason_network",
    ChatReasonTls = "production.chat.reason_tls",
    ChatReasonCertificate = "production.chat.reason_certificate",
    ChatReasonRefused = "production.chat.reason_refused",
    ChatReasonProtocol = "production.chat.reason_protocol",
    ChatReasonClosed = "production.chat.reason_closed",
    ChatReasonInvalidChannel = "production.chat.reason_invalid_channel",
    ChatReasonQuotaUsed = "production.chat.reason_quota_used",
    ChatReasonMessageRefused = "production.chat.reason_message_refused",
    ChatTimeUtc = "production.chat.time_utc",
    ChatMessageLabel = "production.chat.message_label",
    // The chat and alert widget editors, and the alerts drawn on the
    // canvas (ADR-0239).
    SourceKindAlertWidget = "production.scenes.source_kind_alert_widget",
    WidgetFont = "production.widget.font",
    WidgetFontSans = "production.widget.font_sans",
    WidgetFontSerif = "production.widget.font_serif",
    WidgetFontMonospace = "production.widget.font_monospace",
    WidgetTextSize = "production.widget.text_size",
    WidgetLarger = "production.widget.larger",
    WidgetSmaller = "production.widget.smaller",
    WidgetLargest = "production.widget.largest",
    WidgetSmallest = "production.widget.smallest",
    WidgetTextColor = "production.widget.text_color",
    WidgetBackground = "production.widget.background",
    WidgetOpacityValue = "production.widget.opacity_value",
    WidgetColorWhite = "production.widget.color_white",
    WidgetColorBlack = "production.widget.color_black",
    WidgetColorViolet = "production.widget.color_violet",
    WidgetColorYellow = "production.widget.color_yellow",
    WidgetColorGrey = "production.widget.color_grey",
    WidgetColorOther = "production.widget.color_other",
    WidgetBackgroundNone = "production.widget.background_none",
    WidgetBackgroundDim = "production.widget.background_dim",
    WidgetBackgroundDark = "production.widget.background_dark",
    WidgetOn = "production.widget.on",
    WidgetOff = "production.widget.off",
    WidgetShown = "production.widget.shown",
    WidgetHidden = "production.widget.hidden",
    WidgetSizeCaption = "production.widget.size_caption",
    WidgetLayoutLandscape = "production.widget.layout_landscape",
    WidgetLayoutPortrait = "production.widget.layout_portrait",
    ChatWidgetAuthorColors = "production.chat_widget.author_colors",
    ChatWidgetSpacingValue = "production.chat_widget.spacing_value",
    ChatWidgetBadges = "production.chat_widget.badges",
    ChatWidgetLifetimeValue = "production.chat_widget.lifetime_value",
    ChatWidgetLifetimeForever = "production.chat_widget.lifetime_forever",
    ChatWidgetCountValue = "production.chat_widget.count_value",
    ChatWidgetLinks = "production.chat_widget.links",
    AlertWidgetAccent = "production.alert_widget.accent",
    AlertWidgetAnimation = "production.alert_widget.animation",
    AlertAnimationNone = "production.alert.animation_none",
    AlertAnimationFade = "production.alert.animation_fade",
    AlertAnimationSlide = "production.alert.animation_slide",
    AlertAnimationPop = "production.alert.animation_pop",
    AlertWidgetShownValue = "production.alert_widget.shown_value",
    AlertWidgetGapValue = "production.alert_widget.gap_value",
    AlertWidgetPerMinuteValue = "production.alert_widget.per_minute_value",
    AlertWidgetMessages = "production.alert_widget.messages",
    AlertWidgetKinds = "production.alert_widget.kinds",
    AlertKindFollow = "production.alert.kind_follow",
    AlertKindSubscription = "production.alert.kind_subscription",
    AlertKindGifted = "production.alert.kind_gifted",
    AlertKindRaid = "production.alert.kind_raid",
    AlertKindCheer = "production.alert.kind_cheer",
    AlertKindDonation = "production.alert.kind_donation",
    AlertWidgetTestSection = "production.alert_widget.test_section",
    AlertWidgetTestCaption = "production.alert_widget.test_caption",
    AlertWidgetTest = "production.alert_widget.test",
    AlertWidgetSkip = "production.alert_widget.skip",
    AlertWidgetClear = "production.alert_widget.clear",
    AlertTestQueued = "production.alert.test_queued",
    AlertTestQueueFull = "production.alert.test_queue_full",
    AlertTestNoWidget = "production.alert.test_no_widget",
    AlertPhraseFollow = "production.alert.phrase_follow",
    AlertPhraseFollows = "production.alert.phrase_follows",
    AlertPhraseSubscription = "production.alert.phrase_subscription",
    AlertPhraseResubscription = "production.alert.phrase_resubscription",
    AlertPhraseGiftedSubscription = "production.alert.phrase_gifted_subscription",
    AlertPhraseGiftedSubscriptions = "production.alert.phrase_gifted_subscriptions",
    AlertPhraseRaid = "production.alert.phrase_raid",
    AlertPhraseCheer = "production.alert.phrase_cheer",
    AlertPhraseDonation = "production.alert.phrase_donation",
    AlertTestName = "production.alert.test_name",
    AlertTestMessage = "production.alert.test_message",

    /// The Instant Delay page's name in the rail (ADR-0225).
    CategoryInstantDelay = "settings.category.instant_delay",
    /// What the Instant Delay page covers.
    CategoryInstantDelaySummary = "settings.category.instant_delay_summary",
    /// The words that find the Instant Delay page.
    SearchWordsInstantDelay = "settings.search.words.instant_delay",
    /// The line saying no controller applies the settings yet.
    DelayNotRunning = "settings.delay.not_running",
    /// The page's line when the app delays the stream: when the saved
    /// delay applies.
    DelayAppliesAtGoLive = "settings.delay.applies_at_go_live",
    /// Before the first read.
    DelayReading = "settings.delay.reading",
    /// The delay section's header.
    DelaySection = "settings.delay.section",
    /// The unit choice's title.
    DelayUnitTitle = "settings.delay.unit.title",
    /// The unit of whole seconds.
    DelayUnitSeconds = "settings.delay.unit.seconds",
    /// The unit of minutes and seconds.
    DelayUnitMinutes = "settings.delay.unit.minutes",
    /// The seconds field's label.
    DelaySecondsLabel = "settings.delay.seconds.label",
    /// Under the seconds field.
    DelaySecondsHelp = "settings.delay.seconds.help",
    /// The MM:SS field's label.
    DelayMinutesLabel = "settings.delay.minutes.label",
    /// Under the MM:SS field.
    DelayMinutesHelp = "settings.delay.minutes.help",
    /// A delay in whole seconds, `{seconds}`.
    DelaySecondsValue = "settings.delay.seconds.value",
    /// The slider's accessible name.
    DelaySliderName = "settings.delay.slider",
    /// The step button that takes a second away.
    DelayLess = "settings.delay.less",
    /// The step button that adds a second.
    DelayMore = "settings.delay.more",
    /// The button that puts the saved delay back in the fields.
    DelayRevert = "settings.delay.revert",
    /// After a save.
    DelaySaved = "settings.delay.saved",
    /// A save the port refused, with its `{reason}`.
    DelayNotSaved = "settings.delay.not_saved",
    /// Nothing typed (`DelayError::Empty`).
    DelayErrorEmpty = "settings.delay.error.empty",
    /// A negative delay (`DelayError::Negative`).
    DelayErrorNegative = "settings.delay.error.negative",
    /// A fraction of a second (`DelayError::Fraction`).
    DelayErrorFraction = "settings.delay.error.fraction",
    /// Above 1200 s (`DelayError::AboveMaximum`).
    DelayErrorAboveMaximum = "settings.delay.error.above_maximum",
    /// Seconds of MM:SS above 59 (`DelayError::SecondsField`).
    DelayErrorSecondsField = "settings.delay.error.seconds_field",
    /// Neither seconds nor MM:SS (`DelayError::Invalid`).
    DelayErrorInvalid = "settings.delay.error.invalid",
    /// Asks before a large drop from `{from}` to `{to}`.
    DelayDropQuestion = "settings.delay.drop.question",
    /// Keeps the delay `{from}`.
    DelayDropKeep = "settings.delay.drop.keep",
    /// Lowers the delay to `{to}`.
    DelayDropConfirm = "settings.delay.drop.confirm",
    /// The confirmation section's header.
    DelayDropSection = "settings.delay.drop.section",
    /// The switch that asks before a large drop.
    DelayDropAsk = "settings.delay.drop.ask",
    /// What counts as a large drop.
    DelayDropAskHelp = "settings.delay.drop.ask_help",
    /// The presets section's header.
    DelayPresetsSection = "settings.delay.presets.section",
    /// No preset kept yet.
    DelayPresetsNone = "settings.delay.presets.none",
    /// The new preset's name field.
    DelayPresetNameLabel = "settings.delay.presets.name_label",
    /// Under the new preset's name field.
    DelayPresetNameHelp = "settings.delay.presets.name_help",
    /// Adds the delay typed above as a preset.
    DelayPresetAdd = "settings.delay.presets.add",
    /// Puts a preset's delay in the fields.
    DelayPresetUse = "settings.delay.presets.use",
    /// Its accessible name: `{name}` and its `{delay}`.
    DelayPresetUseName = "settings.delay.presets.use_name",
    /// Opens a preset's rename field.
    DelayPresetRename = "settings.delay.presets.rename",
    /// Its accessible name, `{name}`.
    DelayPresetRenameName = "settings.delay.presets.rename_name",
    /// The rename field's label.
    DelayPresetRenameLabel = "settings.delay.presets.rename_label",
    /// Closes the rename field.
    DelayPresetRenameCancel = "settings.delay.presets.rename_cancel",
    /// Deletes a preset.
    DelayPresetDelete = "settings.delay.presets.delete",
    /// Its accessible name, `{name}`.
    DelayPresetDeleteName = "settings.delay.presets.delete_name",
    /// A name left empty.
    DelayPresetNameEmpty = "settings.delay.presets.name_empty",
    /// A name too long.
    DelayPresetNameTooLong = "settings.delay.presets.name_too_long",
    /// A name with a line break or another control character.
    DelayPresetNameControl = "settings.delay.presets.name_control",
    /// A name another preset has.
    DelayPresetNameTaken = "settings.delay.presets.name_taken",
    /// The list is full.
    DelayPresetFull = "settings.delay.presets.full",
    /// A preset gone from the list.
    DelayPresetMissing = "settings.delay.presets.missing",
    /// Starts recording the shortcut of a preset without one (ADR-0302).
    DelayPresetKeysSet = "settings.delay.presets.keys.set",
    /// Its accessible name; `{name}` is the preset.
    DelayPresetKeysSetName = "settings.delay.presets.keys.set_name",
    /// Starts recording another shortcut.
    DelayPresetKeysChange = "settings.delay.presets.keys.change",
    /// Its accessible name; `{name}` is the preset, `{keys}` its shortcut.
    DelayPresetKeysChangeName = "settings.delay.presets.keys.change_name",
    /// Stops recording.
    DelayPresetKeysCancel = "settings.delay.presets.keys.cancel",
    /// Its accessible name; `{name}` is the preset.
    DelayPresetKeysCancelName = "settings.delay.presets.keys.cancel_name",
    /// Takes the shortcut away.
    DelayPresetKeysRemove = "settings.delay.presets.keys.remove",
    /// Its accessible name; `{name}` is the preset.
    DelayPresetKeysRemoveName = "settings.delay.presets.keys.remove_name",
    /// In the field that records the keys.
    DelayPresetKeysPress = "settings.delay.presets.keys.press",
    /// The field's accessible name; `{name}` is the preset.
    DelayPresetKeysPressName = "settings.delay.presets.keys.press_name",
    /// Keys a shortcut of the tab has; `{keys}`.
    DelayPresetKeysHeld = "settings.delay.presets.keys.held",
    /// Keys another preset has; `{keys}`, `{name}` is that preset.
    DelayPresetKeysHeldBy = "settings.delay.presets.keys.held_by",
    /// Keys no shortcut may have; `{keys}`.
    DelayPresetKeysRefused = "settings.delay.presets.keys.refused",
    /// A saved shortcut that does nothing since another took its keys.
    DelayPresetKeysIdle = "settings.delay.presets.keys.idle",
    /// Keys the preferences do not keep.
    DelayPresetKeysInvalid = "settings.delay.presets.keys.invalid",
    /// Another preset was given these keys meanwhile.
    DelayPresetKeysTaken = "settings.delay.presets.keys.taken",
    /// The ring file folder section's header (ADR-0242).
    DelayFolderSection = "settings.delay.folder.section",
    /// What the ring file is.
    DelayFolderHelp = "settings.delay.folder.help",
    /// Before the folder is read.
    DelayFolderReading = "settings.delay.folder.reading",
    /// The folder is the default one.
    DelayFolderOriginDefault = "settings.delay.folder.origin_default",
    /// No folder chosen and no cache folder.
    DelayFolderNone = "settings.delay.folder.none",
    /// Free space, `{free}` and `{total}` whole gigabytes.
    DelayFolderFree = "settings.delay.folder.free",
    /// Free space that could not be read.
    DelayFolderFreeUnknown = "settings.delay.folder.free_unknown",
    /// The button that picks a folder.
    DelayFolderChoose = "settings.delay.folder.choose",
    /// The button that goes back to the default folder.
    DelayFolderUseDefault = "settings.delay.folder.use_default",
    /// No folder can be chosen in this build.
    DelayFolderUnavailable = "settings.delay.folder.unavailable",
    /// How the delayed content is kept (ADR-0302).
    DelayStorageSection = "settings.delay.storage.section",
    /// The title of the choice of the profile.
    DelayProfileTitle = "settings.delay.storage.profile.title",
    /// The Competitive profile.
    DelayProfileCompetitive = "settings.delay.storage.profile.competitive",
    /// The Balanced profile.
    DelayProfileBalanced = "settings.delay.storage.profile.balanced",
    /// What the Competitive profile does.
    DelayProfileCompetitiveHelp = "settings.delay.storage.profile.competitive_help",
    /// What the Balanced profile does.
    DelayProfileBalancedHelp = "settings.delay.storage.profile.balanced_help",
    /// The title of the choice of the storage.
    DelayStorageTitle = "settings.delay.storage.mode.title",
    /// The disk only.
    DelayStorageDisk = "settings.delay.storage.mode.disk",
    /// The disk and a window of memory.
    DelayStorageHybrid = "settings.delay.storage.mode.hybrid",
    /// Memory only.
    DelayStorageMemory = "settings.delay.storage.mode.memory",
    /// What the disk alone does.
    DelayStorageDiskHelp = "settings.delay.storage.mode.disk_help",
    /// What the disk and memory do.
    DelayStorageHybridHelp = "settings.delay.storage.mode.hybrid_help",
    /// What memory alone does.
    DelayStorageMemoryHelp = "settings.delay.storage.mode.memory_help",
    /// The memory limit's field.
    DelayMemoryLimitLabel = "settings.delay.storage.memory.label",
    /// Under it; `{least}` and `{most}` are its bounds.
    DelayMemoryLimitHelp = "settings.delay.storage.memory.help",
    /// A memory limit that does not read; `{least}`, `{most}`.
    DelayMemoryLimitRefused = "settings.delay.storage.memory.refused",
    /// The disk limit's field.
    DelayDiskLimitLabel = "settings.delay.storage.disk.label",
    /// Under it; `{disk}` is the largest.
    DelayDiskLimitHelp = "settings.delay.storage.disk.help",
    /// A disk limit that does not read; `{disk}`.
    DelayDiskLimitRefused = "settings.delay.storage.disk.refused",
    /// What a delay takes; `{delay}`, `{rate}`, `{disk}`, `{memory}`.
    DelayEstimateDisk = "settings.delay.storage.estimate.disk",
    /// What a delay kept in memory takes; `{delay}`, `{rate}`, `{memory}`.
    DelayEstimateMemory = "settings.delay.storage.estimate.memory",
    /// What it writes; `{second}`, `{hour}`.
    DelayEstimateWrites = "settings.delay.storage.estimate.writes",
    /// The limits do not hold the delay.
    DelayEstimateOver = "settings.delay.storage.estimate.over",
    /// The policy could not be read; `{reason}` is the port's.
    DelayPolicyNotRead = "settings.delay.storage.not_read",
    /// The policy could not be saved; `{reason}` is the port's.
    DelayPolicyNotSaved = "settings.delay.storage.not_saved",
    /// The section of the delay of each channel (ADR-0282).
    DelayPlanSection = "settings.delay.plan.section",
    /// What Competitive Protection does.
    DelayPlanHelp = "settings.delay.plan.help",
    /// The title of the choice between one delay and one each.
    DelayPlanModeTitle = "settings.delay.plan.mode.title",
    /// One delay for every channel.
    DelayPlanModeAll = "settings.delay.plan.mode.all",
    /// A delay of each channel's own.
    DelayPlanModeEach = "settings.delay.plan.mode.each",
    /// The minimum's field.
    DelayPlanMinimumLabel = "settings.delay.plan.minimum.label",
    /// Under the minimum's field.
    DelayPlanMinimumHelp = "settings.delay.plan.minimum.help",
    /// A public channel, in words.
    DelayPlanPublic = "settings.delay.plan.public",
    /// A custom server, in words.
    DelayPlanExempt = "settings.delay.plan.exempt",
    /// A channel's delay field; `{name}` is the channel.
    DelayPlanChannelLabel = "settings.delay.plan.channel.label",
    /// The accessible name of a channel's switch; `{name}` is the channel.
    DelayPlanAllowBelow = "settings.delay.plan.allow_below",
    /// The words next to that switch.
    DelayPlanAllowBelowShort = "settings.delay.plan.allow_below_short",
    /// A public channel below the minimum; `{name}`, `{seconds}`,
    /// `{minimum}`.
    DelayPlanBelowMinimum = "settings.delay.plan.below_minimum",
    /// A public channel raised to the minimum; `{name}`, `{minimum}`.
    DelayPlanRaised = "settings.delay.plan.raised",
    /// No channel to list.
    DelayPlanNoChannels = "settings.delay.plan.no_channels",
    /// The plan could not be read; `{reason}` is the port's.
    DelayPlanNotRead = "settings.delay.plan.not_read",
    /// The plan could not be saved; `{reason}` is the port's.
    DelayPlanNotSaved = "settings.delay.plan.not_saved",
    /// The plan holds as many channels as it keeps.
    DelayPlanTooMany = "settings.delay.plan.too_many",
    /// The question before a change with a large drop; `{name}` is the
    /// channel, `{seconds}` the delay it would play.
    DelayPlanQuestion = "settings.delay.plan.question",
    /// The quick control with no delay (ADR-0236).
    DelayQuickOff = "production.delay.off",
    /// A `{delay}` set before the stream goes live.
    DelayQuickReady = "production.delay.ready",
    /// The delay builds, `{left}` to go.
    DelayQuickBuilding = "production.delay.building",
    /// The delay builds, time left unknown.
    DelayQuickBuildingUntimed = "production.delay.building_untimed",
    /// Protected at the current `{delay}`.
    DelayQuickProtected = "production.delay.protected",
    /// Protected at `{delay}`, going to `{target}`.
    DelayQuickProtectedTo = "production.delay.protected_to",
    /// The delay goes down to `{delay}`.
    DelayQuickLowering = "production.delay.lowering",
    /// Going back to no delay.
    DelayQuickReturning = "production.delay.returning",
    /// The destination reconnects.
    DelayQuickReconnecting = "production.delay.reconnecting",
    /// The delayed output stops.
    DelayQuickStopping = "production.delay.stopping",
    /// The delayed data cannot be used: filler plays.
    DelayQuickDegraded = "production.delay.degraded",
    /// No fallback is left: the destination is suspended.
    DelayQuickSuspended = "production.delay.suspended",
    /// The store's medium is gone.
    DelayQuickStorageLost = "production.delay.storage_lost",
    /// The leak guard refused a packet.
    DelayQuickNotProtected = "production.delay.not_protected",
    /// The protection, when no delay is asked.
    DelayQuickProtectionOff = "production.delay.protection.off",
    /// The protection, asked and not built.
    DelayQuickProtectionRequested = "production.delay.protection.requested",
    /// The protection, in force.
    DelayQuickProtectionActive = "production.delay.protection.active",
    /// The protection, broken.
    DelayQuickProtectionViolated = "production.delay.protection.violated",
    /// The `{current}` and the `{target}` delay.
    DelayQuickDetail = "production.delay.detail",
    /// The control's accessible name: `{name}`, `{state}`, `{detail}`, `{protection}`.
    DelayQuickSentence = "production.delay.sentence",
    /// The menu's accessible name.
    DelayQuickMenu = "production.delay.menu",
    /// The built-in presets' heading.
    DelayQuickPresets = "production.delay.presets",
    /// The preset with no delay.
    DelayQuickPresetOff = "production.delay.preset_off",
    /// Return to live.
    DelayQuickReturnToLive = "production.delay.return_to_live",
    /// Emergency protection.
    DelayQuickEmergency = "production.delay.emergency",
    /// Asks before a large drop to `{delay}`.
    DelayQuickQuestion = "production.delay.question",
    /// Keeps the delay, the safe answer.
    DelayQuickKeep = "production.delay.keep",
    /// Lowers it.
    DelayQuickLower = "production.delay.lower",
    /// No Instant Delay runs in this build.
    DelayQuickUnavailable = "production.delay.unavailable",
    /// The delay goes down little by little, with the time it still takes.
    DelayQuickCatchingUp = "production.delay.catching_up",
    /// The delayed stream plays out what it holds, with the time left.
    DelayQuickFinishing = "production.delay.finishing",
    /// The menu's section on how a lower delay is reached.
    DelayQuickLowerSection = "production.delay.lower_section",
    /// Reach a lower delay little by little.
    DelayQuickGradual = "production.delay.gradual",
    /// Save what a skip to a lower delay jumps over.
    DelayQuickSaveSkipped = "production.delay.save_skipped",
    /// The menu's section on how a delayed stream stops.
    DelayQuickStopSection = "production.delay.stop_section",
    /// Play out what waits, then stop.
    DelayQuickFinish = "production.delay.finish",
    /// Stop now and save what waits.
    DelayQuickSaveAndStop = "production.delay.save_and_stop",
    /// Play out what waits for one channel, then stop it.
    DelayQuickFinishChannel = "production.delay.finish_channel",
    /// Stop one channel now and save what waits.
    DelayQuickSaveChannel = "production.delay.save_channel",
    /// A command refused for a `{reason}`.
    DelayQuickRefused = "production.delay.refused",
    /// The last delay shortcut with no delay used yet.
    DelayQuickNoDelay = "production.delay.no_delay",
    /// Public channels below the minimum, in the quick control's menu;
    /// `{count}` (ADR-0282).
    DelayQuickBelowMinimum = "production.delay.below_minimum",
    /// Channels suspended rather than sent anything early; `{count}`.
    DelayQuickChannelsSuspended = "production.delay.channels_suspended",

    // The window's frame: the title bar and the Marketplace tab.
    /// The title bar's badge of the release stage, in small letters.
    TitleBarPreAlpha = "window.title_bar.pre_alpha",
    /// The title bar's badge of a debug build, in small letters.
    TitleBarDeveloperMode = "window.title_bar.developer_mode",
    /// The window button that minimizes the window.
    TitleBarMinimize = "window.title_bar.minimize",
    /// The window button that maximizes the window.
    TitleBarMaximize = "window.title_bar.maximize",
    /// The window button that gives a maximized window its size back.
    TitleBarRestore = "window.title_bar.restore",
    /// The window button that closes the window.
    TitleBarClose = "window.title_bar.close",
    /// The Marketplace tab's title.
    MarketplaceTitle = "marketplace.title",
    /// A category of plugins: sources.
    MarketplaceSources = "marketplace.category.sources",
    /// A category of plugins: audio effects.
    MarketplaceAudioEffects = "marketplace.category.audio_effects",
    /// A category of plugins: widgets.
    MarketplaceWidgets = "marketplace.category.widgets",
    /// A category of plugins: destinations.
    MarketplaceDestinations = "marketplace.category.destinations",
    /// A category of plugins: themes.
    MarketplaceThemes = "marketplace.category.themes",
    /// The title of the panel saying nothing can be browsed yet.
    MarketplaceNotYet = "marketplace.not_yet",
    /// What the tab will do, and that this build cannot.
    MarketplaceBody = "marketplace.body",
    /// How plugins will run.
    MarketplaceSandbox = "marketplace.sandbox",

    // The fullscreen projectors (ADR-0166, ADR-0334).
    /// The button of the projector menu, and the menu's name.
    ProjectorButton = "projector.button",
    /// What the system calls a projector's window.
    ProjectorWindowTitle = "projector.window_title",
    /// The section of the scene being prepared.
    ProjectorPreview = "projector.preview",
    /// The section of the Program of `{canvas}`.
    ProjectorProgram = "projector.program",
    /// The display `{number}`, `{width}` by `{height}`.
    ProjectorDisplay = "projector.display",
    /// Beside the main display.
    ProjectorMainDisplay = "projector.main_display",
    /// Beside a display that shows the projector already.
    ProjectorShowing = "projector.showing",
    /// The entry that closes them all.
    ProjectorCloseAll = "projector.close_all",
    /// Under the entries: the key that closes a projector.
    ProjectorEscape = "projector.escape",
    /// A projector closed: its display is gone.
    ProjectorClosedDisplay = "projector.closed_display",
    /// A projector closed: its canvas is off.
    ProjectorClosedCanvas = "projector.closed_canvas",
    /// A projector closed: its scene is gone.
    ProjectorClosedScene = "projector.closed_scene",
    /// The system opened no window.
    ProjectorNotOpened = "projector.not_opened",
    /// A projector asked for on a display that is gone.
    ProjectorNoDisplay = "projector.no_display",
    /// A projector asked for of a canvas that is off.
    ProjectorNoCanvas = "projector.no_canvas",
    /// A projector asked for of a scene that is gone.
    ProjectorNoScene = "projector.no_scene",
    /// A build without projectors.
    ProjectorUnavailable = "projector.unavailable",
    // Settings > Advanced: the System section (TASK.md 3.2, ADR-0167).
    /// The System section's title on the Advanced page.
    SystemTitle = "settings.system.title",
    /// What the System section says first.
    SystemIntro = "settings.system.intro",
    /// Said while the probes run.
    SystemChecking = "settings.system.checking",
    /// Said where no probe is wired.
    SystemNotWired = "settings.system.not_wired",
    /// The title of the list of what the probes found.
    SystemFound = "settings.system.found",
    /// The title of the list of the path each part takes.
    SystemUsed = "settings.system.used",
    /// The button that probes again.
    SystemCheckAgain = "settings.system.check_again",
    /// The button while the probes run.
    SystemCheckingButton = "settings.system.checking_button",
    /// Said when the report has no notice.
    SystemAllPreferred = "settings.system.all_preferred",
    /// A notice after its `{severity}` word: `{notice}`.
    SystemNoticeLine = "settings.system.notice_line",
    /// The word before an error.
    SystemSeverityError = "settings.system.severity.error",
    /// The word before a warning.
    SystemSeverityWarning = "settings.system.severity.warning",
    /// The word before a note.
    SystemSeverityNote = "settings.system.severity.note",
    /// A feature the probe found.
    SystemAvailable = "settings.system.available",
    /// A feature the probe did not find.
    SystemUnavailable = "settings.system.unavailable",
    /// A feature not probed on this system.
    SystemNotChecked = "settings.system.not_checked",
    /// Direct3D 11, not used on this system.
    SystemNotUsed = "settings.system.not_used",
    /// No path at all.
    SystemNone = "settings.system.none",
    /// The line of the operating system.
    SystemLabelOs = "settings.system.label.os",
    /// The operating system could not be read.
    SystemOsUnread = "settings.system.os_unread",
    /// The line of a graphics adapter.
    SystemLabelAdapter = "settings.system.label.adapter",
    /// No graphics adapter was found.
    SystemAdaptersNone = "settings.system.adapters_none",
    /// Graphics adapters are not listed on this system.
    SystemAdaptersUnlisted = "settings.system.adapters_unlisted",
    /// An adapter's video memory, `{count}` gigabytes.
    SystemAdapterGb = "settings.system.adapter_gb",
    /// An adapter's video memory, `{count}` megabytes.
    SystemAdapterMb = "settings.system.adapter_mb",
    /// Said of a software adapter, in brackets after its name.
    SystemAdapterSoftware = "settings.system.adapter_software",
    /// A hardware device at feature `{level}`, then the `{warp}` clause.
    SystemDirect3dHardware = "settings.system.direct3d_hardware",
    /// No hardware device, then the `{warp}` clause.
    SystemDirect3dNoHardware = "settings.system.direct3d_no_hardware",
    /// The software rasterizer is there.
    SystemWarpAvailable = "settings.system.warp_available",
    /// The software rasterizer is not there.
    SystemWarpUnavailable = "settings.system.warp_unavailable",
    /// The software rasterizer was not probed.
    SystemWarpUnknown = "settings.system.warp_unknown",
    /// The line of the NVIDIA encoder.
    SystemLabelNvenc = "settings.system.label.nvenc",
    /// The driver is there, with NVENC API `{major}`.`{minor}`.
    SystemNvencPresent = "settings.system.nvenc_present",
    /// The driver is too old, at NVENC API `{major}`.`{minor}`.
    SystemNvencTooOld = "settings.system.nvenc_too_old",
    /// No NVIDIA driver.
    SystemNvencAbsent = "settings.system.nvenc_absent",
    /// The line of window transparency.
    SystemLabelTransparency = "settings.system.label.transparency",
    /// The path of display capture.
    SystemLabelCapture = "settings.system.label.capture",
    /// Displays captured by duplication alone.
    SystemCaptureDuplication = "settings.system.capture_duplication",
    /// The path of drawing.
    SystemLabelDrawing = "settings.system.label.drawing",
    /// Drawing on the adapter at feature `{level}`.
    SystemRenderHardware = "settings.system.render_hardware",
    /// Drawing in software.
    SystemRenderWarp = "settings.system.render_warp",
    /// The path of the video encoder.
    SystemLabelEncoder = "settings.system.label.encoder",
    /// The software encoder.
    SystemEncoderSoftware = "settings.system.encoder_software",
    /// The path of the window surfaces.
    SystemLabelSurfaces = "settings.system.label.surfaces",
    /// Glass surfaces, as set in Appearance.
    SystemSurfacesGlass = "settings.system.surfaces_glass",
    /// Opaque surfaces are advised.
    SystemSurfacesOpaque = "settings.system.surfaces_opaque",
    /// Notice: this Windows is too old.
    SystemNoticeUnsupportedWindows = "settings.system.notice.unsupported_windows",
    /// Notice: the system's version could not be read.
    SystemNoticeUnknownOs = "settings.system.notice.unknown_os",
    /// Notice: the virtual camera needs Windows 11.
    SystemNoticeNoVirtualCamera = "settings.system.notice.no_virtual_camera",
    /// Notice: displays are captured by duplication.
    SystemNoticeCaptureByDuplication = "settings.system.notice.capture_by_duplication",
    /// Notice: no display capture.
    SystemNoticeNoScreenCapture = "settings.system.notice.no_screen_capture",
    /// Notice: drawing in software.
    SystemNoticeSoftwareRendering = "settings.system.notice.software_rendering",
    /// Notice: the default adapter is a software one.
    SystemNoticeSoftwareAdapter = "settings.system.notice.software_adapter",
    /// Notice: no Direct3D 11.
    SystemNoticeNoDirect3d11 = "settings.system.notice.no_direct3d11",
    /// Notice: the NVIDIA driver is too old.
    SystemNoticeNvencDriverTooOld = "settings.system.notice.nvenc_driver_too_old",
    /// Notice: encoding in software.
    SystemNoticeSoftwareEncoding = "settings.system.notice.software_encoding",
    /// Notice: no translucent windows.
    SystemNoticeOpaqueWindows = "settings.system.notice.opaque_windows",

    // Settings > Appearance and the display settings.
    /// Under the title, when the appearance is saved.
    AppearanceNoteSaved = "settings.appearance.note_saved",
    /// Under the title, when the appearance is kept in memory.
    AppearanceNoteMemory = "settings.appearance.note_memory",
    /// The Theme section's title.
    AppearanceThemeTitle = "settings.appearance.theme",
    /// The dark theme.
    AppearanceDarkGlass = "settings.appearance.theme.dark_glass",
    /// The light theme.
    AppearanceLightGlass = "settings.appearance.theme.light_glass",
    /// The Glass section's title.
    AppearanceGlassTitle = "settings.appearance.glass",
    /// Said in the Glass section while the system's high contrast is on.
    AppearanceHighContrast = "settings.appearance.high_contrast",
    /// In the Glass section while the system's transparency effects are
    /// off.
    AppearanceNoTransparency = "settings.appearance.no_transparency",
    /// The window opacity slider.
    AppearanceOpacity = "settings.appearance.opacity",
    /// Under the window opacity slider.
    AppearanceOpacityCaption = "settings.appearance.opacity_caption",
    /// The background blur slider.
    AppearanceBlur = "settings.appearance.blur",
    /// Under the background blur slider.
    AppearanceBlurCaption = "settings.appearance.blur_caption",
    /// The ambient light slider.
    AppearanceLight = "settings.appearance.light",
    /// Under the ambient light slider.
    AppearanceLightCaption = "settings.appearance.light_caption",
    /// The glow slider.
    AppearanceGlow = "settings.appearance.glow",
    /// Under the glow slider.
    AppearanceGlowCaption = "settings.appearance.glow_caption",
    /// The blur material row.
    AppearanceMaterialTitle = "settings.appearance.material",
    /// Under the blur material row.
    AppearanceMaterialCaption = "settings.appearance.material_caption",
    /// The acrylic material.
    AppearanceAcrylic = "settings.appearance.material.acrylic",
    /// The Mica material.
    AppearanceMica = "settings.appearance.material.mica",
    /// The opaque mode switch.
    AppearanceOpaque = "settings.appearance.opaque",
    /// Under the opaque mode switch.
    AppearanceOpaqueCaption = "settings.appearance.opaque_caption",
    /// The opaque canvases switch.
    AppearanceOpaqueCanvases = "settings.appearance.opaque_canvases",
    /// Under the opaque canvases switch.
    AppearanceOpaqueCanvasesCaption = "settings.appearance.opaque_canvases_caption",
    /// The pointer light switch.
    AppearancePointerLight = "settings.appearance.pointer_light",
    /// Under the pointer light switch.
    AppearancePointerLightCaption = "settings.appearance.pointer_light_caption",
    /// The Display section's title.
    AppearanceDisplayTitle = "settings.appearance.display",
    /// The interface scale row.
    AppearanceScaleTitle = "settings.appearance.scale",
    /// Under the interface scale row.
    AppearanceScaleCaption = "settings.appearance.scale_caption",
    /// The motion row.
    AppearanceMotionTitle = "settings.appearance.motion",
    /// Under the motion row, where the system's setting is read.
    AppearanceMotionCaption = "settings.appearance.motion_caption",
    /// Under the motion row, where the system's setting is not read.
    AppearanceMotionCaptionUnread = "settings.appearance.motion_caption_unread",
    /// Motion as the system says.
    AppearanceMotionSystem = "settings.appearance.motion.system",
    /// Full motion.
    AppearanceMotionFull = "settings.appearance.motion.full",
    /// Reduced motion.
    AppearanceMotionReduced = "settings.appearance.motion.reduced",
    /// The preview quality row.
    AppearancePreviewQualityTitle = "settings.appearance.preview_quality",
    /// Under the preview quality row.
    AppearancePreviewQualityCaption = "settings.appearance.preview_quality_caption",
    /// The full preview quality.
    PreviewQualityFull = "settings.appearance.preview_quality.full",
    /// The balanced preview quality.
    PreviewQualityBalanced = "settings.appearance.preview_quality.balanced",
    /// The low preview quality.
    PreviewQualityLow = "settings.appearance.preview_quality.low",
    /// The layout row.
    AppearanceLayoutTitle = "settings.appearance.layout",
    /// Under the layout row.
    AppearanceLayoutCaption = "settings.appearance.layout_caption",
    /// The first layout preset.
    AppearanceLayoutDefault = "settings.appearance.layout.default",
    /// The layout preset that gives the preview the room.
    AppearanceLayoutPreview = "settings.appearance.layout.preview",
    /// The layout preset with a large mixer.
    AppearanceLayoutMixer = "settings.appearance.layout.mixer",
    /// The display settings could not be read: `{error}`.
    DisplayReadFailed = "settings.appearance.display_read_failed",
    /// The display settings could not be saved: `{error}`.
    DisplaySaveFailed = "settings.appearance.display_save_failed",

    // Settings > Recording: the Canvases and tracks section (ADR-0191), and
    // the shared menu.
    /// A menu entry that cannot be used now, and `{reason}`.
    MenuUnavailable = "common.menu.unavailable",
    /// The Canvases and tracks section's title.
    SelectionTitle = "settings.recording.selection.title",
    /// What the section is for; `{canvas}` is the pattern's own token, shown as it is.
    SelectionHelp = "settings.recording.selection.help",
    /// Before the first answer.
    SelectionReading = "settings.recording.selection.reading",
    /// The canvas choice's title.
    SelectionCanvas = "settings.recording.selection.canvas",
    /// The PC canvas alone.
    SelectionPc = "settings.recording.selection.pc",
    /// The Mobile canvas alone.
    SelectionMobile = "settings.recording.selection.mobile",
    /// Both canvases.
    SelectionBoth = "settings.recording.selection.both",
    /// The Every track switch.
    SelectionEveryTrack = "settings.recording.selection.every_track",
    /// Under the switches when every track is recorded.
    SelectionEveryTrackHelp = "settings.recording.selection.every_track_help",
    /// Under the switches when no track is chosen.
    SelectionNoTrack = "settings.recording.selection.no_track",
    /// When the routing could not be read.
    SelectionNoRouting = "settings.recording.selection.no_routing",
    /// Mobile or Both where only the PC canvas is recorded.
    SelectionPcOnly = "settings.recording.selection.pc_only",
    /// After a save.
    SelectionSaved = "settings.recording.selection.saved",
    /// A save that failed, with the port's `{reason}`.
    SelectionNotSaved = "settings.recording.selection.not_saved",

    // The shared text field's reveal button.
    /// The button that shows a secret field's text.
    TextInputShow = "common.text_input.show",
    /// The button that hides a secret field's text again.
    TextInputHide = "common.text_input.hide",
    /// The Show button's name: show the field `{name}`.
    TextInputShowNamed = "common.text_input.show_named",
    /// The Hide button's name: hide the field `{name}`.
    TextInputHideNamed = "common.text_input.hide_named",

    // Settings > Audio: the Devices panel (TASK.md 6.10b, ADR-0113).
    /// The Devices panel's title.
    AudioDevicesTitle = "settings.audio.devices.title",
    /// Under the title.
    AudioDevicesCaption = "settings.audio.devices.caption",
    /// While the first report is read.
    AudioDevicesReading = "settings.audio.devices.reading",
    /// Above the refusals of the feedback guard.
    AudioDevicesRefusedTitle = "settings.audio.devices.refused_title",
    /// An input whose device is being opened.
    AudioDevicesStateOpening = "settings.audio.devices.state.opening",
    /// An input whose device is there.
    AudioDevicesStatePresent = "settings.audio.devices.state.present",
    /// An input whose device is opened again.
    AudioDevicesStateReconnecting = "settings.audio.devices.state.reconnecting",
    /// An input whose device is gone.
    AudioDevicesStateGone = "settings.audio.devices.state.gone",
    /// What Opening means.
    AudioDevicesMeansOpening = "settings.audio.devices.means.opening",
    /// What Connected means.
    AudioDevicesMeansPresent = "settings.audio.devices.means.present",
    /// What Reconnecting means.
    AudioDevicesMeansReconnecting = "settings.audio.devices.means.reconnecting",
    /// What Disconnected means.
    AudioDevicesMeansGone = "settings.audio.devices.means.gone",
    /// An input's `{name}` and its `{state}`.
    AudioDevicesInputState = "settings.audio.devices.input_state",
    /// The buffer in use, `{size}`, the device's default.
    AudioDevicesBufferDefault = "settings.audio.devices.buffer_default",
    /// The buffer in use, `{size}`.
    AudioDevicesBuffer = "settings.audio.devices.buffer",
    /// The buffer runs at `{size}` instead: another input has the device
    /// open at `{other}`.
    AudioDevicesBufferShared = "settings.audio.devices.buffer_shared",
    /// No buffer size can be chosen, for the port's `{reason}`.
    AudioDevicesBufferRefused = "settings.audio.devices.buffer_refused",
    /// An input the monitor does not play.
    AudioDevicesNotMonitored = "settings.audio.devices.not_monitored",
    /// An input's part of the latency, not known yet.
    AudioDevicesInputNotOpen = "settings.audio.devices.input_not_open",
    /// The `{processing}` time, of which `{effects}` for effects.
    AudioDevicesProcessingWithEffects = "settings.audio.devices.processing_with_effects",
    /// The `{total}` time to the monitor and its `{input}`, `{processing}` and `{output}` parts.
    AudioDevicesLatency = "settings.audio.devices.latency",
    /// At least `{total}` to the monitor, without the output's part.
    AudioDevicesLatencyAtLeast = "settings.audio.devices.latency_at_least",
    /// An input whose buffer is longer than the engine's latency.
    AudioDevicesInputLate = "settings.audio.devices.input_late",
    /// Why a loopback of the monitor's device is kept off the monitor.
    AudioDevicesFeedbackLoopback = "settings.audio.devices.feedback_loopback",
    /// Why a microphone on the monitor's device is kept off the monitor.
    AudioDevicesFeedbackSameDevice = "settings.audio.devices.feedback_same_device",
    /// A source that is not one of the report's inputs.
    AudioDevicesAnotherInput = "settings.audio.devices.another_input",
    /// `{name}` is kept off the monitor, for `{reason}`.
    AudioDevicesKeptOff = "settings.audio.devices.kept_off",
    /// One other source, `{names}`, silenced with the mix it shares.
    AudioDevicesSharesOne = "settings.audio.devices.shares_one",
    /// Other sources, `{names}`, silenced with the mix they share.
    AudioDevicesSharesMany = "settings.audio.devices.shares_many",
    /// No Monitor bus plays.
    AudioDevicesMonitorOff = "settings.audio.devices.monitor_off",
    /// The monitor's buffer of `{size}`.
    AudioDevicesMonitorBuffer = "settings.audio.devices.monitor_buffer",
    /// The monitor's device reports no buffer size.
    AudioDevicesMonitorNoBuffer = "settings.audio.devices.monitor_no_buffer",
    /// The monitor's device cannot be used, for the port's `{reason}`.
    AudioDevicesMonitorUnusable = "settings.audio.devices.monitor_unusable",
    /// The report could not be read: `{error}`.
    AudioDevicesReadFailed = "settings.audio.devices.read_failed",
    /// A buffer size that was not set: `{error}`.
    AudioDevicesBufferNotChanged = "settings.audio.devices.buffer_not_changed",

    // The choice of the monitoring device on the Audio page (ADR-0254).
    /// The monitoring device's title.
    MonitorDeviceTitle = "settings.audio.monitor_device.title",
    /// What the monitoring device is for, and when it plays.
    MonitorDeviceCaption = "settings.audio.monitor_device.caption",
    /// The choice that follows the default playback device.
    MonitorDeviceDefault = "settings.audio.monitor_device.default",
    /// The chosen device `{name}`, which is not connected now.
    MonitorDeviceMissing = "settings.audio.monitor_device.missing",
    /// A chosen device whose name was not kept.
    MonitorDeviceUnnamed = "settings.audio.monitor_device.unnamed",
    /// The playback devices are being read.
    MonitorDeviceReading = "settings.audio.monitor_device.reading",
    /// The playback devices could not be read: `{error}`.
    MonitorDeviceReadFailed = "settings.audio.monitor_device.read_failed",
    /// The monitoring device was not changed: `{error}`.
    MonitorDeviceNotChanged = "settings.audio.monitor_device.not_changed",

    // The adaptive resource policy (ADR-0220, ADR-0266).
    /// The section's title in Settings > Advanced.
    AdaptiveSection = "settings.advanced.adaptive.section",
    /// The switch that turns the policy on.
    AdaptiveSwitch = "settings.advanced.adaptive.switch",
    /// What the policy does, under the switch.
    AdaptiveSwitchHelp = "settings.advanced.adaptive.switch_help",
    /// The same where the stream's bitrate cannot change while it runs.
    AdaptiveSwitchHelpPreview = "settings.advanced.adaptive.switch_help_preview",
    /// The leave to lower a recording that shares the stream's encoder.
    AdaptiveRecording = "settings.advanced.adaptive.recording",
    /// What that leave means.
    AdaptiveRecordingHelp = "settings.advanced.adaptive.recording_help",
    /// The lowest share of the stream's bitrate.
    AdaptiveFloor = "settings.advanced.adaptive.floor",
    /// What the lowest share means.
    AdaptiveFloorHelp = "settings.advanced.adaptive.floor_help",
    /// One choice of the lowest share: `{percent}`.
    AdaptiveFloorChoice = "settings.advanced.adaptive.floor_choice",
    /// The build runs no policy.
    AdaptiveUnavailable = "settings.advanced.adaptive.unavailable",
    /// The setting was not saved: `{reason}`.
    AdaptiveNotSaved = "settings.advanced.adaptive.not_saved",
    /// The preview drawn at three quarters of its size.
    AdaptivePreviewReduced = "notice.adaptive.preview_reduced",
    /// The preview drawn at half its size.
    AdaptivePreviewLowest = "notice.adaptive.preview_lowest",
    /// The preview drawn as chosen again.
    AdaptivePreviewFull = "notice.adaptive.preview_full",
    /// The stream sent at `{percent}` of its bitrate.
    AdaptiveStreamLowered = "notice.adaptive.stream_lowered",
    /// The stream back at its full bitrate.
    AdaptiveStreamFull = "notice.adaptive.stream_full",
    /// The recording follows the stream's bitrate.
    AdaptiveRecordingFollows = "notice.adaptive.recording_follows",

    // SRT and WHIP in the destination form (ADR-0312).
    /// The label of the SRT latency.
    TransportLatency = "settings.destinations.transport.latency",
    /// The SRT latency nobody typed.
    TransportLatencyAutomatic = "settings.destinations.transport.latency_automatic",
    /// What the latency is for; `{default}` milliseconds without one.
    TransportLatencyHelp = "settings.destinations.transport.latency_help",
    /// A latency that is no number from `{min}` to `{max}`.
    TransportLatencyWrong = "settings.destinations.transport.latency_wrong",
    /// An SRT key length that does not exist.
    TransportSrtKeyLength = "settings.destinations.transport.srt_key_length",
    /// An SRT address that asks for another mode than calling live.
    TransportSrtMode = "settings.destinations.transport.srt_mode",
    /// An SRT address that carries a secret.
    TransportSrtSecret = "settings.destinations.transport.srt_secret",
    /// What SRT carries.
    TransportSrtCarries = "settings.destinations.transport.srt_carries",
    /// What WHIP carries.
    TransportWhipCarries = "settings.destinations.transport.whip_carries",

    // The upload and the relay on the Destinations page (ADR-0179).
    /// The section's title.
    UploadSection = "settings.destinations.upload.section",
    /// The build keeps no upload settings.
    UploadUnavailable = "settings.destinations.upload.unavailable",
    /// Before the first read.
    UploadReading = "settings.destinations.upload.reading",
    /// The settings could not be read: `{reason}`.
    UploadReadFailed = "settings.destinations.upload.read_failed",
    /// The upload speed field's label.
    UploadSpeed = "settings.destinations.upload.speed",
    /// What the upload speed is for.
    UploadSpeedHelp = "settings.destinations.upload.speed_help",
    /// A speed that is not a whole number.
    UploadSpeedNotANumber = "settings.destinations.upload.speed_not_a_number",
    /// A speed out of its range, up to `{max}`.
    UploadSpeedOutOfRange = "settings.destinations.upload.speed_out_of_range",
    /// The button that saves the speed.
    UploadSpeedSave = "settings.destinations.upload.speed_save",
    /// The relay's title within the section.
    UploadRelay = "settings.destinations.upload.relay",
    /// What a relay is.
    UploadRelayHelp = "settings.destinations.upload.relay_help",
    /// The relay URL field's label.
    UploadRelayUrl = "settings.destinations.upload.relay_url",
    /// What the relay URL holds.
    UploadRelayUrlHelp = "settings.destinations.upload.relay_url_help",
    /// A relay URL that cannot be used: `{reason}`.
    UploadRelayUrlRefused = "settings.destinations.upload.relay_url_refused",
    /// The relay key field's label.
    UploadRelayKeyField = "settings.destinations.upload.relay_key",
    /// The relay key field's placeholder when no key is saved.
    UploadRelayKeyNew = "settings.destinations.upload.relay_key_new",
    /// The relay key field's placeholder when a key is saved.
    UploadRelayKeySaved = "settings.destinations.upload.relay_key_saved",
    /// The switch that sends the stream through the relay.
    UploadRelaySwitch = "settings.destinations.upload.relay_switch",
    /// What the switch off means.
    UploadRelaySwitchHelp = "settings.destinations.upload.relay_switch_help",
    /// The button that saves the relay.
    UploadRelaySave = "settings.destinations.upload.relay_save",
    /// The button that forgets the relay and its key.
    UploadRelayRemove = "settings.destinations.upload.relay_remove",
    /// After a change was saved.
    UploadSaved = "settings.destinations.upload.saved",
    /// A change was not saved: `{reason}`.
    UploadNotSaved = "settings.destinations.upload.not_saved",
    /// Under the protocol of a destination that sends its key in clear.
    DestinationPlainRtmp = "settings.destinations.form.plain_rtmp",
    /// Words the Settings search finds the section by.
    SearchWordsUpload = "settings.search.words.upload",

    // The notification centre (ADR-0206).
    /// The title of the notification centre, and what its button is called.
    NoticeCentre = "window.notifications.title",
    /// What the button is called with one notification not seen yet.
    NoticeCentreOneNew = "window.notifications.one_new",
    /// What the button is called with `{count}` not seen yet.
    NoticeCentreManyNew = "window.notifications.many_new",
    /// What the button does, and its shortcut `{keys}`.
    NoticeCentreOpens = "window.notifications.opens",
    /// The button that hides a toast.
    NoticeHide = "window.notifications.hide",
    /// The button that removes a notification.
    NoticeDismiss = "window.notifications.dismiss",
    /// The button that copies the details of a failure.
    NoticeCopyDetails = "window.notifications.copy_details",
    /// The same button once they are copied.
    NoticeCopied = "window.notifications.copied",
    /// The button that removes every notification.
    NoticeClearAll = "window.notifications.clear_all",
    /// The button that closes the centre.
    NoticeCentreClose = "window.notifications.close",
    /// The centre with nothing in it.
    NoticeCentreEmpty = "window.notifications.empty",

    // The window's tabs and the appearance's save.
    /// The Production tab.
    ShellTabProduction = "window.tab.production",
    /// The Settings tab.
    ShellTabSettings = "window.tab.settings",
    /// The Marketplace tab.
    ShellTabMarketplace = "window.tab.marketplace",
    /// What a screen reader calls the tab list.
    ShellTabs = "window.tabs",
    /// The appearance settings could not be saved: `{error}`.
    ShellAppearanceNotSaved = "window.appearance_not_saved",
    /// The Production tab's layout could not be saved: `{reason}`.
    WorkspaceNotSaved = "production.workspace.not_saved",
    /// The Output page's video encoder section title (ADR-0245).
    OutputEncoderSection = "settings.output.encoder.section",
    /// Said when the build does not say which encoder records.
    OutputEncoderUnknown = "settings.output.encoder.unknown",
    /// Before the saved settings are read.
    OutputEncoderReading = "settings.output.encoder.reading",
    /// The encoder the settings are for, `{name}`.
    OutputEncoderBackend = "settings.output.encoder.backend",
    /// The rate control choice's title.
    OutputEncoderRate = "settings.output.encoder.rate",
    /// A constant bitrate.
    OutputEncoderRateCbr = "settings.output.encoder.rate_cbr",
    /// A variable bitrate.
    OutputEncoderRateVbr = "settings.output.encoder.rate_vbr",
    /// A constant quality.
    OutputEncoderRateCq = "settings.output.encoder.rate_cq",
    /// A constant quantization parameter.
    OutputEncoderRateCqp = "settings.output.encoder.rate_cqp",
    /// Under the rate control choice.
    OutputEncoderRateHelp = "settings.output.encoder.rate_help",
    /// The bitrate field.
    OutputEncoderBitrate = "settings.output.encoder.bitrate",
    /// Under the bitrate field.
    OutputEncoderBitrateHelp = "settings.output.encoder.bitrate_help",
    /// The peak field of a variable bitrate.
    OutputEncoderPeak = "settings.output.encoder.peak",
    /// Under the peak field.
    OutputEncoderPeakHelp = "settings.output.encoder.peak_help",
    /// Under the peak field when the encoder follows only the average.
    OutputEncoderPeakNotHeld = "settings.output.encoder.peak_not_held",
    /// The quality field.
    OutputEncoderQuality = "settings.output.encoder.quality",
    /// Under the quality field.
    OutputEncoderQualityHelp = "settings.output.encoder.quality_help",
    /// The keyframe interval field, in seconds.
    OutputEncoderKeyframe = "settings.output.encoder.keyframe",
    /// Under the keyframe interval field.
    OutputEncoderKeyframeHelp = "settings.output.encoder.keyframe_help",
    /// The B-frames field.
    OutputEncoderBFrames = "settings.output.encoder.b_frames",
    /// Under the B-frames field, `{max}`.
    OutputEncoderBFramesHelp = "settings.output.encoder.b_frames_help",
    /// Said when the encoder makes no B-frames.
    OutputEncoderNoBFrames = "settings.output.encoder.no_b_frames",
    /// The preset choice's title.
    OutputEncoderPreset = "settings.output.encoder.preset",
    /// The fastest preset.
    OutputEncoderPresetFastest = "settings.output.encoder.preset_fastest",
    /// A fast preset.
    OutputEncoderPresetFast = "settings.output.encoder.preset_fast",
    /// The balanced preset.
    OutputEncoderPresetBalanced = "settings.output.encoder.preset_balanced",
    /// A slower, better preset.
    OutputEncoderPresetQuality = "settings.output.encoder.preset_quality",
    /// The slowest, best preset.
    OutputEncoderPresetBest = "settings.output.encoder.preset_best",
    /// What the preset is on this encoder, `{parameters}`.
    OutputEncoderPresetHelp = "settings.output.encoder.preset_help",
    /// The low-latency switch.
    OutputEncoderLowLatency = "settings.output.encoder.low_latency",
    /// Under the low-latency switch.
    OutputEncoderLowLatencyHelp = "settings.output.encoder.low_latency_help",
    /// A field left empty.
    OutputEncoderEmpty = "settings.output.encoder.empty",
    /// A field that holds no whole number.
    OutputEncoderNotANumber = "settings.output.encoder.not_a_number",
    /// A number outside `{min}` to `{max}`.
    OutputEncoderRange = "settings.output.encoder.range",
    /// A rate control the encoder does not offer.
    OutputEncoderNotOffered = "settings.output.encoder.not_offered",
    /// A peak below the average.
    OutputEncoderPeakBelow = "settings.output.encoder.peak_below",
    /// After a save.
    OutputEncoderSaved = "settings.output.encoder.saved",
    /// A save that failed, `{reason}`.
    OutputEncoderNotSaved = "settings.output.encoder.not_saved",
}

impl Key {
    /// Position in [`Key::ALL`].
    fn index(self) -> usize {
        self as usize
    }
}

/// The tables of `language`, one per area.
pub(super) fn tables(language: Language) -> &'static [&'static [(Key, &'static str)]] {
    match language {
        Language::English => english::TABLES,
        Language::French => french::TABLES,
    }
}

/// `tables` as one array indexed by key; a key they lack takes
/// `fallback`'s text for that key.
fn build(
    tables: &[&[(Key, &'static str)]],
    fallback: impl Fn(Key) -> &'static str,
) -> Box<[&'static str]> {
    let mut texts: Vec<Option<&'static str>> = vec![None; Key::ALL.len()];
    for (key, text) in tables.iter().copied().flatten() {
        texts[key.index()] = Some(text);
    }
    Key::ALL
        .iter()
        .map(|key| texts[key.index()].unwrap_or_else(|| fallback(*key)))
        .collect()
}

static ENGLISH: LazyLock<Box<[&'static str]>> =
    LazyLock::new(|| build(tables(Language::English), Key::id));

static FRENCH: LazyLock<Box<[&'static str]>> =
    LazyLock::new(|| build(tables(Language::French), |key| ENGLISH[key.index()]));

/// The text of `key` in `language`.
pub(crate) fn text(key: Key, language: Language) -> &'static str {
    let table = match language {
        Language::English => &ENGLISH,
        Language::French => &FRENCH,
    };
    table[key.index()]
}

/// The text of `key` in `language`, its `{name}` slots replaced by the
/// values of `slots`. It allocates: the Settings pages call it while
/// drawing, but a view held to drawing without building text (the
/// transport bar) must make the sentence once, when its value changes.
pub(crate) fn fill(key: Key, language: Language, slots: &[(&str, &str)]) -> String {
    let mut out = text(key, language).to_owned();
    for (name, value) in slots {
        out = out.replace(&format!("{{{name}}}"), value);
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    /// The `{name}` slots of `text`, sorted: lower-case names only, so
    /// `{{` and the like are not slots.
    fn slots(text: &str) -> Vec<&str> {
        let mut found = Vec::new();
        let mut rest = text;
        while let Some(open) = rest.find('{') {
            rest = &rest[open + 1..];
            let Some(close) = rest.find('}') else {
                break;
            };
            let name = &rest[..close];
            if !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') {
                found.push(name);
            }
        }
        found.sort_unstable();
        found
    }

    #[test]
    fn every_key_is_in_every_language_once_and_nothing_else_is() {
        for language in Language::ALL {
            let mut seen = HashSet::new();
            for (key, text) in tables(language).iter().copied().flatten() {
                assert!(seen.insert(*key), "{key:?} twice in {language:?}");
                assert!(!text.trim().is_empty(), "{key:?} empty in {language:?}");
                assert_eq!(text.trim(), *text, "{key:?} padded in {language:?}");
            }
            for key in Key::ALL {
                assert!(seen.contains(key), "{key:?} missing in {language:?}");
                assert_ne!(text(*key, language), key.id(), "{key:?} in {language:?}");
            }
            assert_eq!(seen.len(), Key::ALL.len(), "{language:?}");
        }
    }

    #[test]
    fn identifiers_are_stable_dotted_lower_case_and_unique() {
        let mut ids = HashSet::new();
        for key in Key::ALL {
            let id = key.id();
            assert!(ids.insert(id), "{id} twice");
            assert!(id.contains('.'), "{id}");
            for part in id.split('.') {
                assert!(!part.is_empty(), "{id}");
                assert!(
                    part.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
                    "{id}"
                );
            }
        }
        // A shipped identifier never changes.
        assert_eq!(Key::CommonSave.id(), "common.save");
        assert_eq!(Key::FolderChoose.id(), "settings.recording.folder.choose");
    }

    /// The keys that are clauses, joined into a sentence by the code that
    /// says them (a reason after a colon, a note after a semicolon), so
    /// they start with a small letter in every language.
    const FRAGMENTS: &[Key] = &[
        Key::StreamWhyNotConfigured,
        Key::StreamWhyUnsupportedProtocol,
        Key::StreamWhyUnsupportedCodec,
        Key::StreamWhyInvalidServerUrl,
        Key::StreamWhyHostNotFound,
        Key::StreamWhyConnectionRefused,
        Key::StreamWhyTimedOut,
        Key::StreamWhyConnectionLost,
        Key::StreamWhyStalled,
        Key::StreamWhyCertificate,
        Key::StreamWhyTls,
        Key::StreamWhyHandshake,
        Key::StreamWhyRejected,
        Key::StreamWhyProtocol,
        Key::StreamWhyInternal,
        Key::StreamShareUnder,
        Key::StreamLostFramesOne,
        Key::StreamLostFramesMany,
        Key::StreamJumpedOne,
        Key::StreamJumpedMany,
        Key::StreamDriftedOne,
        Key::StreamDriftedMany,
        Key::UpdateWhileRecording,
        Key::UpdateWhileLive,
        Key::UpdateEndedEarly,
    ];

    #[test]
    fn translations_keep_the_slots_and_the_closing_punctuation() {
        for key in Key::ALL {
            let english = text(*key, Language::English);
            let french = text(*key, Language::French);
            assert_eq!(slots(english), slots(french), "{key:?}");
            for end in ['.', '…', ':'] {
                assert_eq!(
                    english.ends_with(end),
                    french.ends_with(end),
                    "{key:?}: {english} / {french}"
                );
            }
            // Sentence case: a capital first letter in both, or a slot;
            // a clause joined into a sentence starts small in both.
            let fragment = FRAGMENTS.contains(key)
                || super::super::english_audio::FRAGMENTS.contains(key)
                || super::super::english::MORE_FRAGMENTS
                    .iter()
                    .any(|list| list.contains(key));
            for text in [english, french] {
                let first_ok = if fragment {
                    text.starts_with(char::is_lowercase)
                } else {
                    text.starts_with(char::is_uppercase) || text.starts_with('{')
                };
                assert!(first_ok, "{key:?}: {text}");
            }
        }
    }

    #[test]
    fn french_text_is_translated_and_spaced_the_french_way() {
        for key in Key::ALL {
            let english = text(*key, Language::English);
            let french = text(*key, Language::French);
            // A word French spells as English does is listed as such, so
            // a forgotten translation still fails.
            assert_eq!(
                english == french,
                french::SAME_AS_ENGLISH.contains(key)
                    || super::super::french_audio::SAME_AS_ENGLISH.contains(key)
                    || super::super::french::MORE_SAME_AS_ENGLISH
                        .iter()
                        .any(|list| list.contains(key)),
                "{key:?} is not translated, or is listed as the same: {french}"
            );
            // A no-break space before the high punctuation, never a plain
            // one, and typographic apostrophes. The forbidden characters
            // of a file name are listed as themselves, not as punctuation.
            if *key != Key::TemplateForbiddenCharacter {
                for mark in [" :", " ;", " ?", " !"] {
                    assert!(!french.contains(mark), "{key:?}: {french}");
                }
            }
            assert!(!french.contains('\''), "{key:?}: {french}");
        }
    }

    #[test]
    fn a_lookup_reads_the_table_and_slots_are_filled() {
        assert_eq!(text(Key::CommonSave, Language::English), "Save");
        assert_eq!(text(Key::CommonSave, Language::French), "Enregistrer");
        assert_eq!(
            fill(
                Key::NamesExample,
                Language::French,
                &[("name", "Prise 001.mp4")]
            ),
            "Par exemple\u{a0}: Prise 001.mp4"
        );
        // A slot with no value stays as it is; a value is not read again.
        assert_eq!(
            fill(Key::FolderRefused, Language::English, &[("other", "x")]),
            "Could not use that folder. {problem}"
        );
        assert_eq!(
            fill(
                Key::FolderRefused,
                Language::English,
                &[("problem", "{problem}")]
            ),
            "Could not use that folder. {problem}"
        );
        assert_eq!(
            slots("Close each brace, or write {{ or }}."),
            Vec::<&str>::new()
        );
        assert_eq!(slots("{date} and {time} {Not}"), vec!["date", "time"]);
    }

    #[test]
    fn a_missing_translation_falls_back_to_english_then_to_the_identifier() {
        let french = build(&[&[(Key::CommonSave, "Enregistrer")]], |key| {
            text(key, Language::English)
        });
        assert_eq!(french[Key::CommonSave.index()], "Enregistrer");
        assert_eq!(french[Key::FolderOpen.index()], "Open folder");
        let english = build(&[], Key::id);
        assert_eq!(
            english[Key::FolderOpen.index()],
            "settings.recording.folder.open"
        );
    }
}
