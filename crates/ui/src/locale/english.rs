//! The English table of the catalog: the text every key has in English,
//! the language the interface is written in. Plain sentence case, a full
//! stop after a sentence, `…` after a word that opens a dialog or waits.

use super::Key;

/// The name the system gives the user's folder of videos, in English. In
/// French every system calls it "Vidéos".
#[cfg(not(target_os = "macos"))]
macro_rules! videos_folder {
    () => {
        "Videos"
    };
}
#[cfg(target_os = "macos")]
macro_rules! videos_folder {
    () => {
        "Movies"
    };
}

/// The tables of the language, one per area.
pub(super) const TABLES: &[&[(Key, &str)]] = &[
    TABLE,
    super::english_settings::TABLE,
    super::english_shell::TABLE,
    super::english_production::TABLE,
    super::english_audio::TABLE,
    super::english_search::TABLE,
    super::english_projectors::TABLE,
    super::english_recovery::TABLE,
    super::english_library::TABLE,
    super::english_marketplace::TABLE,
    super::english_indicators::TABLE,
    super::english_scenes::TABLE,
    super::english_inspector::TABLE,
    super::english_transform::TABLE,
    super::english_browser::TABLE,
    super::english_chat::TABLE,
    super::english_delay::TABLE,
    super::english_delay_control::TABLE,
    super::english_stats::TABLE,
    super::english_studio::TABLE,
    super::english_widgets::TABLE,
    super::english_motion::TABLE,
    super::english_notices::TABLE,
    super::english_output::TABLE,
    super::english_plugins::TABLE,
    super::english_plugin_actions::TABLE,
    super::english_startup::TABLE,
    super::english_upkeep::TABLE,
    super::english_adaptive::TABLE,
    super::english_processing::TABLE,
    super::english_rail::TABLE,
    super::english_keys::TABLE,
    super::english_hotkeys::TABLE,
    super::english_causes::TABLE,
    super::english_destinations::TABLE,
    super::english_platforms::TABLE,
    super::english_backup::TABLE,
    super::english_other_programs::TABLE,
    super::english_import_report::TABLE,
    super::english_controls::TABLE,
    super::english_effects::TABLE,
    super::english_inspect::TABLE,
    super::english_service::TABLE,
    super::english_software_encoding::TABLE,
    super::english_refusals::TABLE,
    super::english_transports::TABLE,
    super::english_panels::TABLE,
    super::english_inputs::TABLE,
    super::english_upload::TABLE,
    super::english_setup::TABLE,
    super::english_welcome::TABLE,
    super::english_automation::TABLE,
    super::english_layers::TABLE,
    super::english_setting_controls::TABLE,
    super::english_card_effects::TABLE,
    super::english_source_recordings::TABLE,
];

/// The clauses joined into a sentence of the areas with their own lists, beside
/// the catalog's own (ADR-0207).
#[cfg(test)]
pub(super) const MORE_FRAGMENTS: &[&[Key]] = &[
    super::english_recovery::FRAGMENTS,
    super::english_shell::FRAGMENTS,
    super::english_indicators::FRAGMENTS,
    super::english_scenes::FRAGMENTS,
    super::english_plugins::FRAGMENTS,
    super::english_rail::FRAGMENTS,
    super::english_hotkeys::FRAGMENTS,
    super::english_causes::FRAGMENTS,
    super::english_destinations::FRAGMENTS,
    super::english_backup::FRAGMENTS,
    super::english_other_programs::FRAGMENTS,
    super::english_controls::FRAGMENTS,
    super::english_service::FRAGMENTS,
    super::english_refusals::FRAGMENTS,
    super::english_motion::FRAGMENTS,
    super::english_studio::FRAGMENTS,
    super::english_delay_control::FRAGMENTS,
    super::english_automation::FRAGMENTS,
    super::english_layers::FRAGMENTS,
];

/// The keys of the first areas with their English text: the Language section
/// and the Recording page.
const TABLE: &[(Key, &str)] = &[
    (Key::CommonSave, "Save"),
    (Key::CommonUseDefault, "Use default"),
    // Settings > General > Language.
    (Key::LanguageSection, "Language"),
    (Key::LanguageTitle, "Interface language"),
    (Key::LanguageSystem, "System"),
    (
        Key::LanguageFollowsSystem,
        "System follows the display language of this computer: {language}.",
    ),
    (
        Key::LanguageSystemUnsupported,
        "The display language of this computer is not offered yet, so System uses English.",
    ),
    (
        Key::LanguageSystemUnread,
        "Open Record could not read the display language of this computer, so System uses \
         English.",
    ),
    (
        Key::LanguageNotSaved,
        "Could not save the language: {reason}.",
    ),
    // Settings > Recording.
    (Key::RecordingTitle, "Recording"),
    (
        Key::RecordingNoteMemory,
        "Where recordings go. Your choice resets when Open Record closes.",
    ),
    (
        Key::RecordingFactCapture,
        "On Windows, Record captures the scene on air; without a scene, it captures \
         the primary display.",
    ),
    (
        Key::RecordingFactScene,
        "Record captures the scene on air; without a scene, the primary display.",
    ),
    (
        Key::RecordingFactDisplay,
        "On this computer Record uses the software encoder: it captures the primary \
         display, whatever the scene holds.",
    ),
    (Key::FolderSection, "Folder"),
    (Key::FolderLabel, "Recordings folder"),
    (Key::FolderReading, "Reading the folder setting…"),
    (Key::FolderNone, "No folder"),
    (
        Key::FolderDialogFailed,
        "Could not choose a folder: the folder dialog did not open.",
    ),
    (
        Key::FolderDefaultNotMade,
        "This folder is made when you first record.",
    ),
    (
        Key::FolderChosenMissing,
        "This folder cannot be found. If it is on another drive, plug it in.",
    ),
    (Key::FolderChoose, "Choose…"),
    (
        Key::FolderChooseDescription,
        "Choose the folder recordings go to.",
    ),
    (
        Key::FolderResetDescription,
        concat!("Record into Open Record in your ", videos_folder!(), " folder again."),
    ),
    (Key::FolderOpen, "Open folder"),
    (Key::FolderOpenDescription, "Open the recordings folder."),
    (Key::FolderPrompt, "Choose"),
    (
        Key::FolderOriginOverride,
        "Set for this session by OPENRECORD_RECORDINGS_DIR (debug build); your choice \
         applies once it is unset.",
    ),
    (Key::FolderOriginChosen, "Chosen by you."),
    (
        Key::FolderOriginDefault,
        concat!("The default: Open Record in your ", videos_folder!(), " folder."),
    ),
    (
        Key::FolderOriginNoVideos,
        "This system names no Videos folder. Choose one.",
    ),
    (
        Key::FolderOriginUnreadable,
        "Choose a folder, or use the default, to save the setting again.",
    ),
    (Key::FolderRefused, "Could not use that folder. {problem}"),
    (
        Key::FolderNotSavedDefault,
        "Could not save the default folder: {reason}.",
    ),
    (
        Key::FolderNotSavedChosen,
        "Could not save that folder: {reason}.",
    ),
    (
        Key::FolderUnavailable,
        "Choosing a recordings folder is not available in this build.",
    ),
    (Key::FolderProblemNoFolder, "There is no Videos folder."),
    (
        Key::FolderProblemSettingUnreadable,
        "Cannot read the folder setting.",
    ),
    (
        Key::FolderProblemUnavailable,
        "The folder is not available.",
    ),
    (
        Key::FolderProblemNotAFolder,
        "A file has the folder's name.",
    ),
    (Key::FolderProblemDenied, "No permission for the folder."),
    (
        Key::FolderProblemProtected,
        "Windows protects this folder. Allow Open Record in Windows Security, Controlled folder access, or choose another folder.",
    ),
    (Key::FolderProblemReadOnly, "The folder is read-only."),
    (Key::FolderProblemFull, "The disk is full."),
    (Key::FolderProblemNotMade, "The folder could not be made."),
    (
        Key::FolderProblemNotWritable,
        "The folder cannot be written.",
    ),
    (Key::NamesSection, "File names"),
    (Key::NamesField, "File name pattern"),
    (
        Key::NamesHelp,
        "Use {date}, {time}, {canvas}, {scene} and {counter}. A name that is taken gets a \
         number; no file is overwritten.",
    ),
    (Key::NamesReading, "Reading the file name pattern…"),
    (
        Key::NamesSaved,
        "Saved. The next recording is named with it.",
    ),
    (Key::NamesExample, "For example: {name}"),
    (Key::NamesExampleCanvas, "PC"),
    (Key::NamesExampleScene, "Game"),
    (Key::NamesNotSaved, "Could not save the pattern: {reason}."),
    (
        Key::NamesUnavailable,
        "File name patterns cannot be saved in this build.",
    ),
    (Key::TemplateEmpty, "Enter a file name pattern."),
    (Key::TemplateTooLong, "Use at most 100 characters."),
    (
        Key::TemplateForbiddenCharacter,
        "Remove / \\ : * ? \" < > |.",
    ),
    (Key::TemplateControlCharacter, "Remove control characters."),
    (
        Key::TemplateUnmatchedBrace,
        "Close each brace, or write {{ or }}.",
    ),
    (
        Key::TemplateUnknownToken,
        "Use only {date}, {time}, {canvas}, {scene} and {counter}.",
    ),
    (Key::SpaceSection, "Disk space"),
    (Key::SpaceWarnLabel, "Say space is low under"),
    (Key::SpaceStopLabel, "Stop under"),
    (
        Key::SpaceWarnHelp,
        "Record says space is low under this much free space, in GB.",
    ),
    (
        Key::SpaceStopHelp,
        "Record stops, and does not start, under this much free space, in GB. It can stop \
         sooner while it writes fast.",
    ),
    (Key::SpaceReading, "Reading the disk space levels…"),
    (
        Key::SpaceSaved,
        "Saved. The next recording uses these levels.",
    ),
    (Key::SpaceNotANumber, "Type a whole number of GB."),
    (Key::SpaceStopTooLow, "Stop at 1 GB or more."),
    (
        Key::SpaceWarnNotAbove,
        "Warn above the stop level, so the warning comes first.",
    ),
    (Key::SpaceTooHigh, "Use 1024 GB or less."),
    (
        Key::SpaceStopTooHigh,
        "Stop under 1024 GB, so the warning can come first.",
    ),
    (Key::SpaceUseDefaults, "Use defaults"),
    (Key::SpaceNotSaved, "Could not save the levels: {reason}."),
    (Key::OutputSection, "Output"),
    (Key::OutputReading, "Reading the output settings…"),
    (Key::OutputContainerLabel, "Recording format"),
    (
        Key::OutputContainerHelp,
        "Classic MP4 and MOV are finished when the recording stops. The other formats survive a crash as they are.",
    ),
    (
        Key::OutputWebmHelp,
        "WebM needs an AV1 or VP9 picture and Opus sound.",
    ),
    (Key::OutputSaved, "Saved."),
    (Key::OutputNotSaved, "Could not save the choice: {reason}."),
    (Key::ReplaySection, "Replay buffer"),
    (Key::ReplaySecondsLabel, "Replay length, in seconds"),
    (
        Key::ReplaySecondsHelp,
        "How many seconds a replay save holds, from 1 to 1200.",
    ),
    (Key::ReplayMemoryLabel, "Replay memory, in MB"),
    (
        Key::ReplayMemoryHelp,
        "The most memory the replay keeps, from 1 to 4096 MB. 64 MB holds 15 seconds \
         at up to about 30 Mbit/s.",
    ),
    (
        Key::ReplayStreamOnly,
        "On this computer the replay holds what Go Live streams: a recording alone does \
         not fill it.",
    ),
    (
        Key::ClipsSection,
        "Saved clips",
    ),
    (
        Key::ClipLengths,
        "Shorter clips",
    ),
    (
        Key::ClipLengthsHelp,
        "One length per shortcut. Change the keys in Hotkeys.",
    ),
    (
        Key::ClipLengthLabel,
        "{shortcut} saves the last (seconds)",
    ),
    (
        Key::ClipLengthHelp,
        "From 1 to 1200 seconds. A clip starts on a keyframe, so it can be up to two seconds longer.",
    ),
    (
        Key::ClipTracks,
        "Audio tracks in clips",
    ),
    (
        Key::ClipEveryTrack,
        "Every recorded track",
    ),
    (
        Key::ClipTracksHelp,
        "The sound kept in each clip. Choose what feeds a track in the mixer.",
    ),
    (
        Key::ClipNoTrack,
        "Clips have no sound: no track is chosen.",
    ),
    (
        Key::ClipGame,
        "Show the full-screen game",
    ),
    (
        Key::ClipGameHelp,
        "Clips show the game or app that fills the screen. While you record or stream, they show your scene.",
    ),
    (
        Key::ClipNotice,
        "Show a notice over the game",
    ),
    (
        Key::ClipNoticeHelp,
        "Hidden while you record or stream. A game in exclusive full screen can cover it.",
    ),
    (
        Key::ClipSound,
        "Play a sound",
    ),
    (
        Key::ClipSoundHelp,
        "Silent while you record or stream. A clip saved just after can hold it.",
    ),
    (
        Key::ClipGames,
        "Games",
    ),
    (
        Key::ClipWithGames,
        "Keep clips ready while a game is open",
    ),
    (
        Key::ClipWithGamesHelp,
        "Clips start when a game fills the screen and stop when it closes. Turning them off in Production lasts until that game closes.",
    ),
    (
        Key::ClipGameFolders,
        "One folder per game",
    ),
    (
        Key::ClipGameFoldersHelp,
        "Clips take the name of their game. This also puts them in a folder of that name.",
    ),
    (
        Key::ClipPrograms,
        "Programs seen in full screen",
    ),
    (
        Key::ClipProgramsHelp,
        "Correct a name, or turn off what is no game. The list stays on this computer.",
    ),
    (
        Key::ClipProgramsNone,
        "None yet. They show here once clips are on.",
    ),
    (
        Key::ClipProgramName,
        "Name of {program}",
    ),
    (
        Key::ClipProgramGame,
        "{program} is a game",
    ),
    (
        Key::ClipProgramForget,
        "Forget",
    ),
    (
        Key::ClipProgramForgetName,
        "Forget {program}",
    ),
    (
        Key::ClipProgramsNotKept,
        "The list could not be saved.",
    ),
    (
        Key::ClipLimit,
        "Limit the space clips take",
    ),
    (
        Key::ClipOnDisk,
        "Keep long clips on the disk",
    ),
    (
        Key::ClipOnDiskHelp,
        "The last moments wait in a file in the folder of Instant Delay instead of memory, so a length of several minutes is kept whole. The disk is written all the while clips are on. The file is removed when Open Record quits.",
    ),
    (
        Key::ClipOnDiskNow,
        "The file takes {size}\u{a0}GB now.",
    ),
    (
        Key::ClipLimitHelp,
        concat!("After a warning, the oldest clips go to the ", openrecord_application::recycle_bin_name!(), ", where they use the disk until you empty it. Favorites stay and do not count."),
    ),
    (
        Key::ClipLimitField,
        "Space for clips, in GB",
    ),
    (
        Key::ClipLimitFieldHelp,
        "Clips saved before this version do not count.",
    ),
    (
        Key::ClipLimitRange,
        "Type a whole number from 1 to 100,000.",
    ),
    (
        Key::ClipCanvases,
        "Canvas of clips",
    ),
    (
        Key::ClipCanvasesHelp,
        "With both, a clip makes two files, and clips take twice the memory and a second encoder. The Mobile canvas shows its scene, never the full-screen game.",
    ),
    (
        Key::ClipInBackground,
        "Keep clipping when the window closes",
    ),
    (
        Key::ClipInBackgroundHelp,
        "While clips are kept ready, closing the window hides it, unless you record or stream. The icon near the clock brings it back or quits.",
    ),
    (
        Key::ClipWithSystem,
        "Start with Windows",
    ),
    (
        Key::ClipWithSystemHelp,
        "The window stays hidden if clips are kept without it.",
    ),
    (
        Key::ClipWithSystemRefused,
        "Turned off in Windows. Turn it back on in Settings > Apps > Startup.",
    ),
    (
        Key::ClipWithSystemFailed,
        "Windows did not allow the change.",
    ),
    (
        Key::ClipsLabel,
        "Keep clips ready",
    ),
    (
        Key::ClipsOff,
        "While recording or live",
    ),
    (
        Key::ClipsOn,
        "Always",
    ),
    (
        Key::ClipsHelp,
        "Keeps the last moments in memory without recording. Press {shortcut} to save them.",
    ),
    (Key::ReplayNotANumber, "Type a whole number."),
    (Key::ReplaySecondsOutOfRange, "Use 1 to 1200 seconds."),
    (Key::ReplayMemoryOutOfRange, "Use 1 to 4096 MB."),
    (Key::RemuxLabel, "Convert finished recordings"),
    (
        Key::RemuxHelp,
        "Classic MP4 copies each finished recording into a classic MP4 beside it, when \
         the disk has room. The recording itself is kept.",
    ),
    (Key::RemuxOff, "Off"),
    (Key::RemuxClassicMp4, "Classic MP4"),
    (Key::SplitSection, "File splitting"),
    (
        Key::SplitHelp,
        "Starts a new file at either limit. Leave both empty to record one file.",
    ),
    (Key::SplitMinutesLabel, "New file after, in minutes"),
    (
        Key::SplitMinutesHelp,
        "Empty for no time limit, or 1 to 1440 minutes, pauses not counted.",
    ),
    (Key::SplitSizeLabel, "New file after, in MB"),
    (
        Key::SplitSizeHelp,
        "Empty for no size limit, or 100 to 1048576 MB. A file runs a little over it.",
    ),
    (Key::SplitReading, "Reading the file splitting…"),
    (
        Key::SplitNotANumber,
        "Type a whole number, or leave it empty.",
    ),
    (Key::SplitMinutesOutOfRange, "Use 1 to 1440 minutes."),
    (Key::SplitSizeOutOfRange, "Use 100 to 1048576 MB."),
    (Key::SplitTurnOff, "Turn off"),
    (Key::SplitSaved, "Saved."),
    (
        Key::SplitNotSaved,
        "Could not save the file splitting: {reason}.",
    ),
];
