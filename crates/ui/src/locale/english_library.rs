//! The English table of the recordings library (ADR-0207).

use super::Key;

/// The keys of the recordings library with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // Why the list or a button waits.
    (
        Key::LibraryUnavailable,
        "The recordings library is not available in this build.",
    ),
    (Key::LibraryReading, "Reading the recordings folder…"),
    (
        Key::LibraryNoFolder,
        "No recordings folder is set. Choose one in Settings, Recording.",
    ),
    (
        Key::LibraryNoFolderYet,
        "No recordings folder was listed yet.",
    ),
    (
        Key::LibraryEmpty,
        "No recordings in this folder yet. Press Record and the file appears here.",
    ),
    (
        Key::LibraryConvertUnavailable,
        "Converting recordings is not available in this build.",
    ),
    (
        Key::LibraryDeleteUnavailable,
        "Deleting recordings is not available in this build.",
    ),
    (Key::LibraryDeleteRecording, "This file is being recorded."),
    (
        Key::LibraryBusy,
        "Another file is being converted, exported or deleted.",
    ),
    (
        Key::LibraryStemsUnavailable,
        "Exporting stems is not available in this build.",
    ),
    // A row.
    (Key::LibraryDateUnknown, "Date unknown"),
    (Key::LibraryJustNow, "Just now"),
    (Key::LibraryMinutesAgo, "{count} min ago"),
    (Key::LibraryHoursAgo, "{count} h ago"),
    (Key::LibraryYesterday, "Yesterday"),
    (Key::LibraryDaysAgo, "{count} days ago"),
    (Key::LibraryFragmentedMp4, "Fragmented MP4"),
    (
        Key::LibraryInterrupted,
        "Interrupted: the recovery report can repair it",
    ),
    (Key::LibraryUnreadable, "Cannot be read"),
    (Key::LibraryBeingRecorded, "Being recorded"),
    (Key::LibraryNewerVersion, "Written by a newer version"),
    (Key::LibraryRepairedCopy, "Repaired copy"),
    // The buttons.
    (Key::LibraryRefresh, "Refresh"),
    (Key::LibraryRefreshName, "Refresh the recordings"),
    (
        Key::LibraryRefreshHint,
        "Reads the recordings folder again.",
    ),
    (Key::LibraryOpenFolder, "Open folder"),
    (Key::LibraryOpenFolderName, "Open the recordings folder"),
    (
        Key::LibraryOpenFolderHint,
        "Opens the recordings folder in the file manager.",
    ),
    (Key::LibraryShowInFolder, "Show in folder"),
    (
        Key::LibraryShowInFolderHint,
        "Opens the file's folder with the file selected.",
    ),
    (Key::LibraryConvert, "Convert to MP4"),
    (
        Key::LibraryConvertHint,
        "Copies the recording into a classic MP4 next to it; the recording stays.",
    ),
    (Key::LibraryCancel, "Cancel"),
    (Key::LibraryCancelName, "Cancel the conversion"),
    (Key::LibraryDelete, "Delete"),
    (
        Key::LibraryDeleteHint,
        "Asks before removing the file from the disk.",
    ),
    (Key::LibraryDeleteName, "Delete {name}"),
    (
        Key::LibraryDeleteQuestion,
        "Delete {name}? The file is removed from the disk and cannot be restored.",
    ),
    (Key::LibraryKeep, "Keep"),
    (Key::LibraryRecordings, "Recordings"),
    (Key::LibraryStems, "Export stems"),
    (Key::LibraryCopyName, "Copy name"),
    (
        Key::LibraryCopyNameName,
        "Copy the recordings folder's name",
    ),
    (
        Key::LibraryCopyNameHint,
        "Puts the recordings folder's name on the clipboard.",
    ),
    (
        Key::LibraryConvertedBody,
        "The MP4 copy is next to the recording, which stays as it was.",
    ),
    (
        Key::LibraryNotConvertedBody,
        "The recording stays as it was.",
    ),
    (
        Key::LibraryStemsHint,
        "Writes each audio track to a WAV file named after the track, in a folder next to the \
         recording; the recording stays.",
    ),
    (Key::LibraryStemsCancelName, "Cancel the stem export"),
    (Key::LibraryStemsProgress, "Exporting stems… {percent} %"),
    // How a step ended.
    (Key::LibraryConverted, "Converted to {name}."),
    (
        Key::LibraryCancelled,
        "The conversion was cancelled; nothing was left behind.",
    ),
    (
        Key::LibraryNotConverted,
        "Could not convert {name}: {reason}",
    ),
    (Key::LibraryDeleted, "Deleted {name}."),
    (Key::LibraryNotDeleted, "Could not delete {name}: {reason}"),
    (
        Key::LibraryStemsExportedOne,
        "Exported {count} stem to {folder}.",
    ),
    (
        Key::LibraryStemsExportedMany,
        "Exported {count} stems to {folder}.",
    ),
    (Key::LibraryStemSkipped, "Skipped {track}: {reason}"),
    (
        Key::LibraryStemsCancelled,
        "The export was cancelled; nothing was left behind.",
    ),
    (
        Key::LibraryStemsNotExported,
        "Could not export the stems of {name}: {reason}",
    ),
];
