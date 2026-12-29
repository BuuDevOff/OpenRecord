//! The English table of what is brought from other programs (ADR-0428).

use super::Key;

/// The keys that are clauses joined into a sentence.
#[cfg(test)]
pub(super) const FRAGMENTS: &[Key] = &[
    Key::OtherLeftContainer,
    Key::OtherLeftQuality,
    Key::OtherLeftBitrate,
    Key::OtherLeftSize,
    Key::OtherLeftRate,
    Key::OtherLeftClips,
    Key::OtherLeftDelay,
    Key::OtherLeftSound,
    Key::OtherLeftSplit,
    Key::OtherLeftReconnect,
];

/// The keys with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::OtherTitle, "From another program"),
    (
        Key::OtherIntro,
        "Open Record only reads the files of the other programs. Stream keys are never read.",
    ),
    (
        Key::OtherLooking,
        "Looking for the files of other programs…",
    ),
    (
        Key::OtherNothing,
        "No scene collection and no OBS Studio profile was found on this computer.",
    ),
    (
        Key::OtherMore,
        "{count} more are not listed here. Import collection, in the Scenes panel, opens any \
         file.",
    ),
    (
        Key::OtherCollectionAbout,
        "Scene collection of {program}. It is added as a new collection.",
    ),
    (
        Key::OtherCollectionAdded,
        "The collection was added and is now open.",
    ),
    (
        Key::OtherNoLibrary,
        "Scene collections are not available in this session.",
    ),
    (
        Key::OtherProfileAbout,
        "Recording and video settings of an OBS Studio profile. You see the changes first.",
    ),
    (Key::OtherImport, "Import"),
    (Key::OtherImporting, "Importing…"),
    (Key::OtherSee, "See changes"),
    (Key::OtherReading, "Reading…"),
    (Key::OtherChange, "{setting}: {before} → {after}"),
    (Key::OtherContainer, "Recording format"),
    (Key::OtherBitrate, "Video bitrate"),
    (Key::OtherSize, "PC canvas size"),
    (Key::OtherRate, "PC canvas frame rate"),
    (Key::OtherClips, "Clip length"),
    (Key::OtherDelay, "Instant Delay"),
    (Key::OtherKbps, "{count} kbit/s"),
    (Key::OtherFps, "{rate} fps"),
    (Key::OtherSeconds, "{count} s"),
    (
        Key::OtherProfileQuestion,
        "Change these settings to those of the profile “{name}”?",
    ),
    (Key::OtherApply, "Change settings"),
    (Key::OtherCancel, "Cancel"),
    (Key::OtherProfileDone, "The settings were changed."),
    (
        Key::OtherProfileSame,
        "Nothing to change: the settings of this profile that Open Record also has are the same \
         here, or the profile does not name them.",
    ),
    (
        Key::OtherProfileFailed,
        "Not every setting was changed ({saved} of {count}): {reason}",
    ),
    (Key::OtherLeftOut, "Not imported: {names}."),
    (Key::OtherLeftContainer, "recording format"),
    (Key::OtherLeftQuality, "recording quality"),
    (Key::OtherLeftBitrate, "video bitrate"),
    (Key::OtherLeftSize, "picture size"),
    (Key::OtherLeftRate, "frame rate"),
    (Key::OtherLeftClips, "replay length"),
    (Key::OtherLeftDelay, "stream delay"),
    (Key::OtherLeftSound, "audio bitrate"),
    (Key::OtherLeftSplit, "file splitting"),
    (Key::OtherLeftReconnect, "reconnection"),
    (
        Key::OtherWhyProfileUnreadable,
        "The settings of this profile could not be read.",
    ),
    (
        Key::OtherWhyProfileLarge,
        "The settings file of this profile is too large.",
    ),
    (
        Key::OtherWhyProfileNone,
        "This file does not hold the settings of a profile.",
    ),
    (Key::OtherMedal, "Clips from Medal"),
    (
        Key::OtherMedalFound,
        "Medal’s folder was found on this computer. The clips are copied, never moved.",
    ),
    (
        Key::OtherMedalChoose,
        "Choose the folder where Medal keeps its clips. They are copied, never moved.",
    ),
    (Key::OtherMedalLook, "Look for clips"),
    (Key::OtherMedalPick, "Choose folder"),
    (
        Key::OtherMedalQuestionOne,
        "Copy 1 clip ({size}) to your recordings folder?",
    ),
    (
        Key::OtherMedalQuestion,
        "Copy {count} clips ({size}) to your recordings folder?",
    ),
    (Key::OtherMedalAlready, "Already copied: {count}."),
    (
        Key::OtherMedalMore,
        "This folder holds more clips than one import takes. Import again to get the others.",
    ),
    (Key::OtherMedalCopy, "Copy clips"),
    (Key::OtherMedalCopying, "Copying clips: {percent}%"),
    (Key::OtherMedalNone, "There is no clip in this folder."),
    (
        Key::OtherMedalNoNew,
        "Every clip of this folder was copied before.",
    ),
    (
        Key::OtherMedalDone,
        "Clips copied: {count}. They are in the Library, under Clips.",
    ),
    (
        Key::OtherMedalFailed,
        "Clips that could not be copied: {count}. Import again to retry.",
    ),
    (Key::OtherNoDialog, "The file dialog could not be opened."),
    (Key::OtherWhyFolder, "This folder could not be read."),
    (
        Key::OtherWhyOwnFolder,
        "Open Record keeps its own clips in this folder, or inside it. Choose the one of Medal.",
    ),
    (
        Key::OtherWhyNoRecordings,
        "The recordings folder cannot be used. Check it in Settings, Recording.",
    ),
    (
        Key::OtherWhyNoSpace,
        "There is not enough free space on the disk of the recordings folder.",
    ),
    (Key::OtherWhyCancelled, "The copy was cancelled."),
    (Key::OtherWhyClip, "A clip could not be read."),
    (Key::OtherWhyWrite, "A copy could not be written."),
];
