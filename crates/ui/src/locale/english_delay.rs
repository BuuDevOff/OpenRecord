//! The English table of the Instant Delay page of Settings (ADR-0225,
//! `TASK.md` 17.10b, 17.10c, 17.10e). Same rules as `english.rs`. The
//! messages of a delay that cannot be read are the domain's
//! (`DelayError`), as sentences.

use super::Key;

/// The keys of the Instant Delay page with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::CategoryInstantDelay, "Instant Delay"),
    (
        Key::CategoryInstantDelaySummary,
        "Broadcast delay, your presets and the confirmation before a drop.",
    ),
    (
        Key::SearchWordsInstantDelay,
        "Stream delay, broadcast delay, sniping, latency, protection",
    ),
    (
        Key::DelayNotRunning,
        "These settings are kept for Instant Delay; this build does not delay the stream yet.",
    ),
    (
        Key::DelayAppliesAtGoLive,
        "The delay saved here applies from the next Go Live, to every channel, and stays the same while the stream runs.",
    ),
    (Key::DelayReading, "Reading the saved delay…"),
    // The delay.
    (Key::DelaySection, "Delay"),
    (Key::DelayUnitTitle, "Show delays in"),
    (Key::DelayUnitSeconds, "Seconds"),
    (Key::DelayUnitMinutes, "Minutes and seconds"),
    (Key::DelaySecondsLabel, "Delay in seconds"),
    (Key::DelaySecondsHelp, "Whole seconds, from 0 to 1200."),
    (Key::DelayMinutesLabel, "Delay in MM:SS"),
    (
        Key::DelayMinutesHelp,
        "Minutes and seconds, from 00:00 to 20:00.",
    ),
    (Key::DelaySecondsValue, "{seconds} s"),
    (Key::DelaySliderName, "Delay, by the second"),
    (Key::DelayLess, "One second less"),
    (Key::DelayMore, "One second more"),
    (Key::DelayRevert, "Revert"),
    (Key::DelaySaved, "Saved."),
    (
        Key::DelayNotSaved,
        "Could not save the delay settings: {reason}.",
    ),
    (Key::DelayErrorEmpty, "Enter a delay."),
    (Key::DelayErrorNegative, "A delay cannot be negative."),
    (
        Key::DelayErrorFraction,
        "A delay is a whole number of seconds.",
    ),
    (
        Key::DelayErrorAboveMaximum,
        "A delay is at most 1200 seconds (20:00).",
    ),
    (
        Key::DelayErrorSecondsField,
        "The seconds of MM:SS go from 00 to 59.",
    ),
    (Key::DelayErrorInvalid, "Enter whole seconds or MM:SS."),
    // A large drop.
    (
        Key::DelayDropQuestion,
        "Lower the delay from {from} to {to}? The stream will be held back for less time.",
    ),
    (Key::DelayDropKeep, "Keep {from}"),
    (Key::DelayDropConfirm, "Lower to {to}"),
    (Key::DelayDropSection, "Lowering the delay"),
    (Key::DelayDropAsk, "Ask before a large drop"),
    (
        Key::DelayDropAskHelp,
        "A drop of 10 seconds or more that halves the delay, or that takes 5 minutes or more away.",
    ),
    // The presets.
    (Key::DelayPresetsSection, "Your presets"),
    (
        Key::DelayPresetsNone,
        "No preset yet. Name the delay above to keep it as one.",
    ),
    (Key::DelayPresetNameLabel, "Preset name"),
    (
        Key::DelayPresetNameHelp,
        "Keeps the delay above under this name, 32 characters at most.",
    ),
    (Key::DelayPresetAdd, "Add preset"),
    (Key::DelayPresetUse, "Use"),
    (Key::DelayPresetUseName, "Use {name}, {delay}"),
    (Key::DelayPresetRename, "Rename"),
    (Key::DelayPresetRenameName, "Rename {name}"),
    (Key::DelayPresetRenameLabel, "New name"),
    (Key::DelayPresetRenameCancel, "Cancel"),
    (Key::DelayPresetDelete, "Delete"),
    (Key::DelayPresetDeleteName, "Delete {name}"),
    (Key::DelayPresetNameEmpty, "Name the preset."),
    (
        Key::DelayPresetNameTooLong,
        "A preset name has 32 characters at most.",
    ),
    (
        Key::DelayPresetNameControl,
        "A preset name is one line of text.",
    ),
    (Key::DelayPresetNameTaken, "Another preset has this name."),
    (
        Key::DelayPresetFull,
        "You have 16 presets, the most kept. Delete one to add another.",
    ),
    (Key::DelayPresetMissing, "That preset is no longer there."),
    // The ring file's folder (ADR-0242).
    (Key::DelayFolderSection, "Delay file folder"),
    (Key::DelayFolderHelp, "While a delay runs, the stream waits in a file in this folder. The file is deleted when the delay stops."),
    (Key::DelayFolderReading, "Reading the folder…"),
    (Key::DelayFolderOriginDefault, "The default: Open Record's cache folder."),
    (Key::DelayFolderNone, "This system names no cache folder. Choose one."),
    (Key::DelayFolderFree, "{free} GB free of {total} GB on this drive."),
    (Key::DelayFolderFreeUnknown, "Free space on this drive could not be read."),
    (Key::DelayFolderChoose, "Choose folder"),
    (Key::DelayFolderUseDefault, "Use default"),
    (Key::DelayFolderUnavailable, "Choosing a folder for the delay is not available in this build."),
];
