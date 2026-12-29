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
        "There is no recordings folder to open yet.",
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
    (Key::LibraryBrought, "From another program"),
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
        concat!("Asks before moving the file to the ", openrecord_application::recycle_bin_name!(), "."),
    ),
    (Key::LibraryDeleteName, "Delete {name}"),
    (
        Key::LibraryDeleteQuestion,
        concat!("Move {name} to the ", openrecord_application::recycle_bin_name!(), "? You can restore it from there. Its converted copies and exported stems stay."),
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
        "Writes each AAC or PCM audio track to a WAV file named after the track, in a folder \
         next to the recording; the recording stays. Opus and FLAC tracks are left out: Open \
         Record cannot decode them yet.",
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
    (Key::LibraryDeleted, concat!("Moved {name} to the ", openrecord_application::recycle_bin_name!(), ".")),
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
    (Key::LibraryMissing, "{name} is no longer in its folder."),
    // The order and the filter of the list.
    (Key::LibraryNoMatch, "No recording here matches the filter."),
    // The Library tab.
    (Key::LibraryNoRecordings, "Open Record has saved no recording in this folder yet. Press Record in Production and it appears here."),
    (Key::LibraryNoReplays, "No replay in this folder yet. Save one with Replay in Production and it appears here."),
    (Key::LibraryNoScreenshots, "No screenshot in this folder yet. Take one with Screenshot in Production and it appears here."),
    (Key::LibraryReplays, "Replays"),
    (Key::LibraryScreenshots, "Screenshots"),
    (Key::LibraryKinds, "What the library shows"),
    (Key::LibraryPlace, "{index} of {count}"),
    (Key::LibraryPrevious, "Previous"),
    (Key::LibraryNext, "Next"),
    (Key::LibraryNoResult, "Nothing matches the search and the filters."),
    (Key::LibrarySearch, "Search by name"),
    (Key::LibrarySort, "Sort"),
    (Key::LibraryShow, "Show"),
    (Key::LibraryPeriod, "Made"),
    (Key::LibraryPeriodAny, "Any time"),
    (Key::LibraryPeriodDay, "Last 24 hours"),
    (Key::LibraryPeriodWeek, "Last 7 days"),
    (Key::LibraryPeriodMonth, "Last 30 days"),
    (
        Key::LibraryShelf,
        "Game",
    ),
    (
        Key::LibraryShelfEvery,
        "All games",
    ),
    (
        Key::LibraryShelfFavourites,
        "Favorites",
    ),
    (
        Key::LibraryShelfNoGame,
        "No game",
    ),
    (
        Key::LibraryMark,
        "Add to favorites",
    ),
    (
        Key::LibraryUnmark,
        "Remove from favorites",
    ),
    (
        Key::LibraryMarkHint,
        "A favorite is never removed to make room.",
    ),
    (
        Key::LibraryFavouriteName,
        "{name}, favorite",
    ),
    (
        Key::LibraryNotMarked,
        "The favorites could not be saved for {name}.",
    ),
    (
        Key::LibraryTrimStart,
        "Start here",
    ),
    (
        Key::LibraryTrimEnd,
        "End here",
    ),
    (
        Key::LibraryTrimPart,
        "From {start} to {end}",
    ),
    (
        Key::LibraryTrimSave,
        "Save this part",
    ),
    (
        Key::LibraryTrimSaveHint,
        "Writes a new file and keeps this one. Without encoding again, it may start a few seconds earlier.",
    ),
    (
        Key::LibraryTrimNothing,
        "Choose where the part starts or ends first.",
    ),
    (
        Key::LibraryTrimBackwards,
        "The end is not after the start.",
    ),
    (
        Key::LibraryTrimSaved,
        "Part saved as {name}.",
    ),
    (
        Key::LibraryTrimCancelled,
        "The part was not saved: cancelled.",
    ),
    (
        Key::LibraryTrimNotSaved,
        "No part of {name} was saved. {reason}",
    ),
    (
        Key::LibraryTrimExact,
        "Save the exact part",
    ),
    (
        Key::LibraryTrimExactHint,
        "Writes a new file that starts and ends on the exact pictures. Only the few pictures the cut needs are encoded again.",
    ),
    (
        Key::LibraryEditsUnavailable,
        "Open Record cannot encode the pictures of a video again on this system yet.",
    ),
    (
        Key::LibraryTrimOffer,
        "The exact part could not be saved. It can start a little earlier instead, without encoding again.",
    ),
    (
        Key::LibraryTrimOfferSave,
        "Save it from a little earlier",
    ),
    (
        Key::LibraryTall,
        "Vertical version",
    ),
    (
        Key::LibraryTallHint,
        "Makes a 9:16 copy for phones. You choose which part of the picture it shows.",
    ),
    (
        Key::LibraryTallNoPicture,
        "The video has to show a picture first.",
    ),
    (
        Key::LibraryTallAlready,
        "This video is already vertical.",
    ),
    (
        Key::LibraryTallFrame,
        "Vertical frame",
    ),
    (
        Key::LibraryTallWhere,
        "{percent}% from left to right",
    ),
    (
        Key::LibraryTallMove,
        "Drag the frame, or move it with the arrow keys.",
    ),
    (
        Key::LibraryTallSave,
        "Save the vertical version",
    ),
    (
        Key::LibraryTallSaveHint,
        "Writes a new file and keeps this one. Every picture is encoded again, so a long video takes time.",
    ),
    (
        Key::LibraryTallCancelHint,
        "Goes back without saving anything.",
    ),
    (
        Key::LibraryTallSaved,
        "Vertical version saved as {name}.",
    ),
    (
        Key::LibraryTallCancelled,
        "The vertical version was not saved: cancelled.",
    ),
    (
        Key::LibraryTallNotSaved,
        "No vertical version of {name} was saved. {reason}",
    ),
    (
        Key::LibraryTrimSaving,
        "Saving…",
    ),
    (Key::LibraryCloseFile, "Close"),
    (Key::LibraryPlayLater, "This file is being recorded. It can be played once the recording ends."),
    (Key::LibraryPlayer, "Video player"),
    (Key::LibraryPlayerUnavailable, "Open Record cannot play videos on this system yet. Show in folder opens it with another program."),
    (Key::LibraryOpening, "Opening the video…"),
    (Key::LibraryPlay, "Play"),
    (Key::LibraryPause, "Pause"),
    (Key::LibraryPosition, "Position in the video"),
    (Key::LibraryMute, "Mute the player"),
    (Key::LibraryUnmute, "Unmute the player"),
    (Key::LibraryVolume, "Volume of the player"),
    (Key::LibraryPhoto, "Screenshot"),
    (Key::LibraryPhotoUnavailable, "Pictures cannot be shown in this build."),
    (Key::LibraryZoom, "Zoom"),
    (Key::LibraryZoomFit, "Whole"),
    (
        Key::LibraryTrashUnavailable,
        "Deleting moves files to the trash, which Open Record does not reach on this system yet.",
    ),
    (Key::LibraryOrderName, "Sort: {order}"),
    (Key::LibraryOrderHint, "Changes the order of the list."),
    (Key::LibraryOrderNewest, "Newest first"),
    (Key::LibraryOrderOldest, "Oldest first"),
    (Key::LibraryOrderByName, "By name"),
    (Key::LibraryOrderLargest, "Largest first"),
    (Key::LibraryOrderLongest, "Longest first"),
    (Key::LibraryFilterName, "Show: {filter}"),
    (
        Key::LibraryFilterHint,
        "Changes which files the list shows.",
    ),
    (Key::LibraryFilterAll, "All files"),
    (Key::LibraryFilterFinished, "Finished"),
    (Key::LibraryFilterRepaired, "Repaired copies"),
    (Key::LibraryFilterAttention, "Needs a look"),
    (Key::LibraryFilterInProgress, "Being recorded"),
    // The folder and what it does not list.
    (
        Key::LibraryFolderMissing,
        "The recordings folder is not there. The next recording makes it; if it is on another \
         drive, plug that drive in.",
    ),
    (
        Key::LibraryUnreadFolder,
        "{count} subfolder could not be opened: check its permissions. Its recordings are not \
         listed.",
    ),
    (
        Key::LibraryUnreadFolders,
        "{count} subfolders could not be opened: check their permissions. Their recordings are \
         not listed.",
    ),
    (Key::LibraryConverting, "Converting to MP4…"),
    (
        Key::LibraryStemsExportedBody,
        "The folder of the stems is next to the recording, which stays as it was.",
    ),
    (
        Key::ServiceLibraryFolderMissing,
        "The recordings folder is no longer there: it was moved, renamed or deleted. Choose it \
         again in Settings, Recording; otherwise the next recording makes it again, empty.",
    ),
    (
        Key::ServiceLibraryFolderUnreachable,
        "The recordings folder cannot be reached. Plug in its drive or connect to its network, \
         then press Refresh.",
    ),
    (
        Key::ServiceLibraryFolderDenied,
        "You do not have permission to read the recordings folder. Change its permissions, or \
         choose another one in Settings, Recording.",
    ),
];
