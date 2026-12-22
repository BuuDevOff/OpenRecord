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
        "The delays saved here apply from the next Go Live. While the stream runs, change the delay beside Go Live.",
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
    (Key::DelayPresetKeysSet, "Set shortcut"),
    (Key::DelayPresetKeysSetName, "Set the shortcut of {name}"),
    (Key::DelayPresetKeysChange, "Change shortcut"),
    (
        Key::DelayPresetKeysChangeName,
        "Change the shortcut of {name}, now {keys}",
    ),
    (Key::DelayPresetKeysCancel, "Cancel"),
    (
        Key::DelayPresetKeysCancelName,
        "Stop recording the keys of {name}",
    ),
    (Key::DelayPresetKeysRemove, "Remove shortcut"),
    (
        Key::DelayPresetKeysRemoveName,
        "Remove the shortcut of {name}",
    ),
    (Key::DelayPresetKeysPress, "Press the keys"),
    (
        Key::DelayPresetKeysPressName,
        "Press the keys that apply {name} in the Production tab. Escape cancels.",
    ),
    (
        Key::DelayPresetKeysHeld,
        "{keys} is taken by another shortcut of the Production tab: see the Hotkeys page.",
    ),
    (
        Key::DelayPresetKeysHeldBy,
        "{keys} already applies your preset {name}.",
    ),
    (
        Key::DelayPresetKeysRefused,
        "{keys} cannot be a shortcut: hold a modifier key with a letter or a digit, or use a function key.",
    ),
    (
        Key::DelayPresetKeysIdle,
        "This shortcut does nothing: another one has its keys now. Set other keys.",
    ),
    (
        Key::DelayPresetKeysInvalid,
        "These keys cannot be kept as a shortcut.",
    ),
    (
        Key::DelayPresetKeysTaken,
        "Another preset has this shortcut.",
    ),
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
    // How the delayed content is kept (ADR-0302).
    (Key::DelayStorageSection, "Storage"),
    (Key::DelayProfileTitle, "Profile"),
    (Key::DelayProfileCompetitive, "Competitive"),
    (Key::DelayProfileBalanced, "Balanced"),
    (Key::DelayProfileCompetitiveHelp, "The least work while you play: the delayed stream waits on disk, with a few MB of memory."),
    (Key::DelayProfileBalancedHelp, "You choose where the delayed stream waits."),
    (Key::DelayStorageTitle, "Keep the delayed stream"),
    (Key::DelayStorageDisk, "On disk"),
    (Key::DelayStorageHybrid, "On disk and in memory"),
    (Key::DelayStorageMemory, "In memory only"),
    (Key::DelayStorageDiskHelp, "Any delay, with a few MB of memory."),
    (Key::DelayStorageHybridHelp, "The newest part is read from memory instead of the disk; everything is still written to the disk."),
    (Key::DelayStorageMemoryHelp, "For short delays: nothing is written to the disk."),
    (Key::DelayMemoryLimitLabel, "Memory limit in MB"),
    (Key::DelayMemoryLimitHelp, "Whole MB, from {least} to {most}."),
    (Key::DelayMemoryLimitRefused, "The memory limit is a whole number from {least} to {most}."),
    (Key::DelayDiskLimitLabel, "Disk limit in GB"),
    (Key::DelayDiskLimitHelp, "Whole GB, up to {disk}. 0 leaves the free space as the only limit."),
    (Key::DelayDiskLimitRefused, "The disk limit is a whole number from 0 to {disk}."),
    (Key::DelayEstimateDisk, "{delay} at up to {rate} Mbit/s takes at most {disk} GB on disk and {memory} MB of memory."),
    (Key::DelayEstimateMemory, "{delay} at up to {rate} Mbit/s takes at most {memory} MB of memory. Nothing is written to the disk."),
    (Key::DelayEstimateWrites, "It writes up to {second} MB per second, {hour} GB per hour of streaming."),
    (Key::DelayEstimateOver, "This delay does not fit these limits: Go Live refuses to start with it."),
    (Key::DelayPolicyNotRead, "Could not read the storage settings: {reason}."),
    (Key::DelayPolicyNotSaved, "Could not save the storage settings: {reason}."),
    // The delay of each channel and Competitive Protection (ADR-0282).
    (Key::DelayPlanSection, "Channels"),
    (
        Key::DelayPlanHelp,
        "Competitive Protection keeps the channels of every platform at least the minimum behind, self-hosted ones included. Only a custom server is left out. Each channel's switch changes that.",
    ),
    (Key::DelayPlanModeTitle, "Delay of the channels"),
    (Key::DelayPlanModeAll, "One delay for all"),
    (Key::DelayPlanModeEach, "One delay each"),
    (
        Key::DelayPlanMinimumLabel,
        "Competitive Protection minimum in seconds",
    ),
    (
        Key::DelayPlanMinimumHelp,
        "Whole seconds, from 0 to 1200. 0 turns it off.",
    ),
    (
        Key::DelayPlanPublic,
        "Public: Competitive Protection applies.",
    ),
    (Key::DelayPlanExempt, "Custom server: may stay at 0."),
    (
        Key::DelayPlanCovered,
        "Covered by your choice: Competitive Protection applies.",
    ),
    (
        Key::DelayPlanLeftOut,
        "Left out by your choice: may stay at 0.",
    ),
    (
        Key::DelayPlanCover,
        "Cover {name} with Competitive Protection",
    ),
    (Key::DelayPlanCoverShort, "Competitive Protection"),
    (Key::DelayPlanChannelLabel, "Delay of {name} in seconds"),
    (Key::DelayPlanAllowBelow, "Allow {name} below the minimum"),
    (Key::DelayPlanAllowBelowShort, "Allow below the minimum"),
    (
        Key::DelayPlanBelowMinimum,
        "Warning: {name} plays {seconds} s, below the Competitive Protection minimum of {minimum} s.",
    ),
    (
        Key::DelayPlanRaised,
        "{name} plays {minimum} s: Competitive Protection raised it to the minimum.",
    ),
    (
        Key::DelayPlanNoChannels,
        "No channel yet. Add one in Settings, Destinations, to give it its own delay.",
    ),
    (
        Key::DelayPlanNotRead,
        "Could not read the delay of each channel: {reason}.",
    ),
    (
        Key::DelayPlanNotSaved,
        "Could not save the delay of each channel: {reason}.",
    ),
    (
        Key::DelayPlanTooMany,
        "The delays of 64 channels at most are kept.",
    ),
    (
        Key::DelayPlanQuestion,
        "Save this change? {name} would play {seconds} s, a large drop in protection.",
    ),
];
