//! The English table of the folder of repaired copies and the emergency
//! reserve on Settings > Recovery, and of the crash logs and how long
//! files are kept on Settings > Privacy (ADR-0344).

use super::Key;

/// The keys of these sections with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::CopiesSection, "Folder for repaired copies"),
    (
        Key::CopiesHelp,
        "The next repair writes its copy there. A copy never replaces a file, and \
         the original stays where it is until you remove it. If the folder is \
         missing or full by then, the copy goes next to its recording and the \
         report says so.",
    ),
    (Key::CopiesReading, "Reading the folder."),
    (
        Key::CopiesBeside,
        "No folder is chosen: a copy goes next to its recording.",
    ),
    (
        Key::CopiesGone,
        "This folder cannot be reached now: copies go next to their recording \
         until it can.",
    ),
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
    (
        Key::CopiesPlaceChosen,
        "A repaired copy is written to the folder you chose, with recovered added \
         to its name, as in clip.recovered.mp4.",
    ),
    (Key::ReserveSection, "Emergency reserve"),
    (Key::ReserveLabel, "Size, in MiB"),
    (
        Key::ReserveHelp,
        "From {min} to {max}. This space is held on the disk while recording, and \
         given back when the disk is full so the file can be finished. Where it \
         does not fit above the stop level, the recording starts without it.",
    ),
    (Key::ReserveSaved, "Saved. The next recording uses it."),
    (
        Key::ReserveNotSaved,
        "The size could not be saved: {reason}.",
    ),
    (Key::NumberWhole, "Type a whole number."),
    (Key::NumberBounds, "Choose a number from {min} to {max}."),
    (Key::CrashSection, "Crash logs"),
    (
        Key::CrashHelp,
        "Crash logs stay on this computer. Open Record never sends them anywhere; \
         you can read them, or delete them.",
    ),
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
    (
        Key::KeepWhat,
        "Open Record can remove the old files it wrote for its own use: its crash \
         logs, and the update installers it downloaded. It never removes a \
         recording, a replay, a screenshot, a repaired copy or a setting.",
    ),
    (
        Key::KeepOthers,
        "Whatever you choose, the file of a delayed stream is deleted when the \
         delay stops, or at the next start after a crash. The pictures of the \
         library are never written to disk.",
    ),
    (Key::KeepOff, "Off: no file is removed because of its age."),
    (
        Key::KeepOn,
        "On: these files are removed when Open Record closes, once older than this \
         many days: {days}.",
    ),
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
