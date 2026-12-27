//! The English table of the folder of repaired copies and the emergency
//! reserve on Settings > Recovery, and of the crash logs and how long
//! files are kept on Settings > Privacy (ADR-0344).

use super::Key;

/// The keys of these sections with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::CopiesSection, "Folder for repaired copies"),
    (Key::CopiesHelp, "Repairs write their copy there. The original is never changed."),
    (Key::CopiesReading, "Reading the folder."),
    (Key::CopiesBeside, "Copies go next to their recording."),
    (Key::CopiesGone, "Folder out of reach: copies go next to their recording."),
    (Key::CopiesChoose, "Choose folder"),
    (Key::CopiesReset, "Next to each recording"),
    (
        Key::CopiesNotSaved,
        "The choice could not be saved: {reason}.",
    ),
    (
        Key::CopiesNotRead,
        "The folder could not be read: {reason}.",
    ),
    (
        Key::CopiesUnavailable,
        "Choosing a folder for repaired copies is not available in this build.",
    ),
    (Key::ReserveSection, "Emergency reserve"),
    (Key::ReserveLabel, "Size, in MiB"),
    (Key::ReserveHelp, "From {min} to {max}. Kept free while recording, so a full disk still leaves room to finish the file."),
    (Key::ReserveSaved, "Saved. The next recording uses it."),
    (
        Key::ReserveNotSaved,
        "The size could not be saved: {reason}.",
    ),
    (Key::NumberWhole, "Type a whole number."),
    (Key::NumberBounds, "Choose a number from {min} to {max}."),
    (Key::CrashSection, "Crash logs"),
    (Key::CrashHelp, "Kept on this computer. You can read or delete them."),
    (Key::CrashNone, "No crash log is kept."),
    (Key::CrashCount, "Crash logs kept: {count} ({size})."),
    (Key::CrashOpen, "Open folder"),
    (Key::CrashDelete, "Delete…"),
    (
        Key::CrashQuestion,
        "Delete every crash log? They cannot be brought back.",
    ),
    (Key::CrashConfirm, "Delete crash logs"),
    (Key::CrashDeleted, "Crash logs deleted: {count}."),
    (Key::KeepSection, "How long files are kept"),
    (Key::KeepWhat, "Removes old crash logs and update installers. Your recordings, clips and settings stay."),
    (Key::KeepOff, "Off: nothing is removed by age."),
    (Key::KeepOn, "On: removed as Open Record closes, once older than {days} days."),
    (Key::KeepLabel, "Days to keep"),
    (Key::KeepHelp, "From {min} to {max}."),
    (Key::KeepTurnOn, "Turn on…"),
    (Key::KeepChange, "Change…"),
    (Key::KeepTurnOff, "Turn off"),
    (
        Key::KeepQuestion,
        "Remove files older than this many days, now and each time Open Record \
         closes: {days}?",
    ),
    (
        Key::KeepCrashNow,
        "Crash logs removed now: {count} ({size}).",
    ),
    (
        Key::KeepInstallersNow,
        "Update installers removed now: {count} ({size}).",
    ),
    (Key::KeepNever, "No recording is ever removed."),
    (Key::KeepConfirm, "Remove old files"),
    (Key::KeepSaved, "Saved. Files removed: {count}."),
    (
        Key::KeepStopped,
        "Turned off. Files stay until you delete them.",
    ),
    (Key::OwnFilesCancel, "Cancel"),
    (
        Key::OwnFilesNotRead,
        "The files could not be read: {reason}.",
    ),
    (
        Key::OwnFilesNotDeleted,
        "Files that could not be deleted, perhaps open in another program: \
         {count}.",
    ),
    (
        Key::OwnFilesNotSaved,
        "The choice could not be saved: {reason}.",
    ),
    (
        Key::RecoveryCopyChosen,
        "It is in the folder for repaired copies.",
    ),
    (
        Key::RecoveryCopyMissing,
        "The folder for repaired copies was not found, so it is next to the \
         recording.",
    ),
    (
        Key::RecoveryCopyFull,
        "The folder for repaired copies has too little room, so it is next to the \
         recording.",
    ),
    (
        Key::RecoveryCopyUnusable,
        "The folder for repaired copies could not be written to, so it is next to \
         the recording.",
    ),
    (
        Key::SearchWordsCopies,
        "Repair, copy, recovered, destination",
    ),
    (Key::SearchWordsReserve, "Disk full, space, safety"),
    (Key::SearchWordsCrash, "Crash reports, log files, bugs"),
    (Key::SearchWordsKeep, "Retention, clean up, old files, days"),
];
