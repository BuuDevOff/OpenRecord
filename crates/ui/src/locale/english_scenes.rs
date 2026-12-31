//! The English table of the scenes rail: the collection menu, the scene
//! and source files, the device and slideshow settings and the rail's
//! captions and questions (ADR-0207).

use super::Key;

/// The keys of the scenes rail that are clauses joined into a sentence
/// by the code that says them, so they start with a small letter in every
/// language.
#[cfg(test)]
pub(super) const FRAGMENTS: &[Key] = &[Key::ScenesNotChosen, Key::ScenesTextEmpty];

/// The keys of the scenes rail with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // The collection menu.
    (Key::CollectionBusy, "Wait for the last change to finish"),
    (
        Key::CollectionNameTaken,
        "Another collection has this name.",
    ),
    (
        Key::CollectionDeleteOpen,
        "Open another collection before removing this one.",
    ),
    (
        Key::CollectionUnknown,
        "That collection is gone. The list is up to date now.",
    ),
    (
        Key::CollectionNotChanged,
        "The collections could not be changed: {reason}.",
    ),
    (Key::CollectionSection, "Collections"),
    (Key::CollectionListingOthers, "{name} (listing the others…)"),
    (Key::CollectionOpenHint, "Open"),
    (Key::CollectionNew, "New collection"),
    (Key::CollectionDuplicate, "Duplicate collection"),
    (Key::CollectionRename, "Rename collection…"),
    (Key::CollectionListing, "Listing the collections"),
    (Key::CollectionAddAnother, "Add another collection first"),
    (Key::CollectionRemove, "Remove collection…"),
    (Key::CollectionImport, "Import collection…"),
    (Key::CollectionExport, "Export collection…"),
    (Key::CollectionUnreadable, "Cannot be opened"),
    (
        Key::CollectionRemoveUnreadable,
        "Remove unreadable collection {number}…",
    ),
    (
        Key::CollectionRemoveUnreadableQuestion,
        "Remove this collection? It cannot be opened, and leaves the list. Its file is kept \
         aside.",
    ),
    (
        Key::CollectionRemoveOpenQuestionOne,
        "Remove the collection “{name}” and its 1 scene? “{next}” opens in its place. \
         Its file is kept aside.",
    ),
    (
        Key::CollectionRemoveOpenQuestionMany,
        "Remove the collection “{name}” and its {count} scenes? “{next}” opens in its place. \
         Its file is kept aside.",
    ),
    (
        Key::CollectionRemoveQuestion,
        "Remove the collection “{name}”? Its file is kept aside.",
    ),
    (
        Key::CollectionNotListed,
        "The collections could not be listed: {reason}.",
    ),
    (Key::CollectionNoScenes, "No scenes to export"),
    (Key::CollectionNotOpened, "Collection not opened. {reason}"),
    (
        Key::CollectionMadeNotOpened,
        "Collection made but not opened. {reason}",
    ),
    (
        Key::CollectionCopyNotOpened,
        "Copy made but not opened. {reason}",
    ),
    (
        Key::CollectionNotRemoved,
        "Collection not removed. {reason}",
    ),
    (Key::CollectionImportPrompt, "Import"),
    (
        Key::CollectionImportNoDialog,
        "Could not import the collection: the file dialog did not open.",
    ),
    (
        Key::CollectionImportFailed,
        "Could not import the collection: {reason}.",
    ),
    (
        Key::CollectionNotImported,
        "Collection not imported. {reason}",
    ),
    (
        Key::CollectionImportedNotOpened,
        "Collection imported but not opened. {reason}",
    ),
    (Key::CollectionNameNotChanged, "Name not changed. {reason}"),
    (Key::CollectionButtonName, "Scene collection: {name}"),
    // Scene and source files.
    (
        Key::ScenesImportNoDialog,
        "Could not import scenes: the file dialog did not open.",
    ),
    (
        Key::ScenesExportNoDialog,
        "Could not export scenes: the file dialog did not open.",
    ),
    (
        Key::ScenesImportFailed,
        "Could not import scenes: {reason}.",
    ),
    (
        Key::ScenesExportFailed,
        "Could not export scenes: {reason}.",
    ),
    (Key::ScenesImportedOne, "1 scene imported."),
    (Key::ScenesImportedMany, "{count} scenes imported."),
    (Key::ScenesExported, "Exported to {file}."),
    (
        Key::ScenesFilesMissing,
        "Some files are not on this computer. Choose them again in the menu of each \
         source: {names}.",
    ),
    (
        Key::ScenesFilesMissingMore,
        "Some files are not on this computer. Choose them again in the menu of each \
         source: {names} and {count} more.",
    ),
    (
        Key::ScenesImportTarget,
        "Not found here, choose what they capture: {names}.",
    ),
    (
        Key::ScenesImportContent,
        "Set their file, address or text again: {names}.",
    ),
    (
        Key::ScenesImportSound,
        "Sounds are set in the mixer, so these were left out: {names}.",
    ),
    (
        Key::ScenesImportUnknown,
        "Open Record has no such source, so these were left out: {names}.",
    ),
    (
        Key::ScenesImportFilters,
        "Some of their filters were left out: {names}.",
    ),
    (Key::ScenesImportLook, "These may look different: {names}."),
    (Key::ScenesImportMore, "{names} and {count} more"),
    // The kinds of source.
    (Key::SourceKindDisplay, "Display"),
    (Key::SourceKindWindow, "Window"),
    (Key::SourceFullScreenGame, "Full-screen game"),
    (Key::SourceKindVideoDevice, "Video device"),
    (Key::SourceKindImage, "Image"),
    (Key::SourceKindColor, "Color"),
    (Key::SourceKindText, "Text"),
    (Key::SourceKindSlideshow, "Slideshow"),
    (Key::SourceKindVideoFile, "Video file"),
    (Key::SourceKindMediaPlaylist, "Media playlist"),
    (Key::SourceKindAudioFile, "Audio file"),
    (Key::SourceKindPlugin, "Plugin"),
    (Key::PluginSourceLoading, "Looking for plugins…"),
    (
        Key::PluginSourceNone,
        "No installed plugin provides a picture. Install one in Settings > Plugins.",
    ),
    (
        Key::PluginSourceMissing,
        "The chosen plugin is not installed.",
    ),
    (
        Key::PluginSourceUnreadable,
        "The installed plugins could not be read.",
    ),
    (Key::PluginSettingNoPicture, "Remove this picture"),
    (
        Key::PluginPictureNotFound,
        "This picture was not found or cannot be read.",
    ),
    (
        Key::PluginPictureNotOne,
        "This file is not a PNG, JPEG, WebP, GIF or BMP picture.",
    ),
    (
        Key::PluginPictureTooLarge,
        "This picture is too large: 16 MB at most.",
    ),
    (Key::PluginSourceNotChosen, "Choose a plugin."),
    (
        Key::PluginSourceNotInThisBuild,
        "Plugins are not available in this build.",
    ),
    (
        Key::PluginSourceNotRunning,
        "This plugin is not running. Turn it on in Settings > Plugins.",
    ),
    (
        Key::PluginSourceTextNotDrawn,
        "The plugin’s text could not be drawn.",
    ),
    // Rows, captions and questions.
    (Key::ScenesMissing, "Missing"),
    (Key::ScenesGroup, "Group"),
    (Key::ScenesNestedScene, "Nested scene"),
    (Key::ScenesGroupEmpty, "Group · empty"),
    (Key::ScenesGroupOne, "Group · {count} item"),
    (Key::ScenesGroupMany, "Group · {count} items"),
    (Key::ScenesNotChosen, "not chosen"),
    (Key::ScenesTextEmpty, "empty"),
    (Key::ScenesContainsThis, "Contains this scene"),
    (Key::ScenesTooDeep, "Would nest too deep"),
    (Key::ScenesCannotPlace, "Cannot be placed here"),
    (Key::ScenesRemoveScene, "Remove “{name}”? You can undo."),
    (
        Key::ScenesRemoveSceneHostedOne,
        "Remove “{name}”? Also removed from {count} other scene. You can undo.",
    ),
    (
        Key::ScenesRemoveSceneHostedMany,
        "Remove “{name}”? Also removed from {count} other scenes. You can undo.",
    ),
    (
        Key::ScenesRemoveItem,
        "Remove “{name}”? Sources used nowhere else go too. You can undo.",
    ),
    (
        Key::ScenesRemoveInstanceOne,
        "Remove “{name}”? Its source stays in {count} other place. You can undo.",
    ),
    (
        Key::ScenesRemoveInstanceMany,
        "Remove “{name}”? Its source stays in {count} other places. You can undo.",
    ),
    (
        Key::ScenesRemoveGroupOne,
        "Remove “{name}” and the item in it? Sources used nowhere else go too. You can undo.",
    ),
    (
        Key::ScenesRemoveGroupMany,
        "Remove “{name}” and the {inside} items in it? Sources used nowhere else go too. You \
         can undo.",
    ),
    (
        Key::ScenesRemoveItems,
        "Remove {count} items? Sources used nowhere else go too. You can undo.",
    ),
    (
        Key::ScenesRemoveItemsGroupedOne,
        "Remove {count} items and {inside} grouped item? Sources used nowhere else go too. You \
         can undo.",
    ),
    (
        Key::ScenesRemoveItemsGroupedMany,
        "Remove {count} items and {inside} grouped items? Sources used nowhere else go too. \
         You can undo.",
    ),
    (Key::ScenesNameTaken, "Another scene has this name."),
    (Key::ScenesNameEmpty, "Enter a name."),
    (Key::ScenesNameTooLong, "Use at most {max} characters."),
    (Key::ScenesNameControl, "Remove control characters."),
    (Key::ScenesCycle, "A scene cannot contain itself."),
    (Key::ScenesNestTooDeep, "Scenes nest at most {max} deep."),
    (Key::ScenesGroupInGroup, "Groups cannot go in groups."),
    (
        Key::ScenesGroupNotUniform,
        "Items cannot move in or out of an unevenly stretched group.",
    ),
    (Key::ScenesLocked, "The item is locked."),
    // A video device source's settings.
    (Key::DeviceLooking, "Looking for cameras and capture cards…"),
    (Key::DeviceNoneFound, "No camera or capture card found."),
    (
        Key::DeviceChosenMissing,
        "The chosen device is not connected.",
    ),
    (
        Key::DeviceUnsupported,
        "Cameras and capture cards are not supported on this system yet.",
    ),
    (Key::DeviceNotConnected, "The device is not connected."),
    (
        Key::DeviceAccessDenied,
        "Camera access is turned off in the system's privacy settings.",
    ),
    (Key::DeviceBusy, "Another application is using the device."),
    (Key::DeviceUnreadable, "The device could not be read."),
    (Key::DeviceFormat, "Format"),
    (Key::DeviceReadingFormats, "Reading the device's formats…"),
    (Key::DeviceAutomatic, "Automatic"),
    (Key::DeviceMoreNotListed, "{count} more not listed."),
    (
        Key::DeviceClosestFormat,
        "The chosen format is not offered: the closest one is used.",
    ),
    (Key::DeviceRunsIn, "Runs in {mode}, {format}."),
    (Key::DeviceReadFormats, "Read the formats again"),
    (Key::DeviceOtherFormat, "Other format"),
    (
        Key::DeviceOtherFormatSentence,
        "Open Record already uses this device in {mode}. This source shows that picture meanwhile.",
    ),
    // A slideshow source's settings.
    (Key::SlideshowNoImage, "No image chosen."),
    (Key::SlideshowOneImage, "{count} image"),
    (Key::SlideshowImages, "{count} images"),
    (Key::PlaylistOneVideo, "{count} video"),
    (Key::PlaylistVideos, "{count} videos"),
    (Key::SlideshowAFolder, "A folder"),
    (Key::SlideshowFolder, "Folder: {name}"),
    (Key::SlideshowChooseImages, "Choose images…"),
    (Key::SlideshowChooseFolder, "Choose folder…"),
    (Key::SlideshowDuration, "Duration"),
    (Key::SlideshowOther, "Other"),
    (Key::SlideshowTransition, "Transition"),
    (Key::SlideshowCut, "Cut"),
    (Key::SlideshowFade, "Fade"),
    (Key::SlideshowAtTheEnd, "At the end"),
    (Key::SlideshowLoop, "Loop"),
    (Key::SlideshowStop, "Stop"),
    (Key::SlideshowShuffle, "Shuffle"),
    (Key::SlideshowOn, "On"),
    (Key::SlideshowOff, "Off"),
    (
        Key::SlideshowTooMany,
        "A slideshow shows at most {max} images: choose fewer, or their folder.",
    ),
    (Key::SlideshowBadPath, "This file's path cannot be used."),
    (Key::SlideshowChoosePrompt, "Choose"),
    (
        Key::SlideshowNoDialog,
        "The system file dialog did not open.",
    ),
    // A media playlist's and an audio file's settings.
    (Key::MediaAddVideosFirst, "Add videos first"),
    (Key::MediaAddVideos, "Add videos…"),
    (Key::MediaAddPrompt, "Add"),
    (Key::MediaPlay, "Play"),
    (Key::MediaPause, "Pause"),
    (Key::MediaPlaying, "Playing"),
    (Key::MediaPaused, "Paused"),
    (Key::MediaPrevious, "Previous"),
    (Key::MediaNext, "Next"),
    (Key::MediaOrder, "Order"),
    (Key::MediaInOrder, "In order"),
    (Key::MediaShuffled, "Shuffled"),
    (Key::MediaWhenShown, "When shown"),
    (Key::MediaRestart, "Restart"),
    (Key::MediaResume, "Resume"),
    (Key::MediaPlayOn, "Play on"),
    (Key::MediaNoVideo, "No video chosen."),
    (Key::MediaVideos, "Videos"),
    (Key::MediaMoreVideos, "And {count} more."),
    (Key::MediaOneVideo, "The list has one video"),
    (Key::MediaPlayingEarlier, "Move the video playing earlier"),
    (Key::MediaPlayingLater, "Move the video playing later"),
    (Key::MediaRemovePlaying, "Remove the video playing"),
    (Key::MediaPlayingFile, "Playing {number} of {count}: {name}"),
    (
        Key::MediaNotPlaying,
        "Not playing: the playlist plays while its scene is shown.",
    ),
    (Key::MediaVideoBadPath, "A file's path cannot be used."),
    (
        Key::MediaPlaylistFull,
        "The playlist already lists as many videos as it can.",
    ),
    (Key::MediaNoAudio, "No audio file chosen."),
    (
        Key::MediaAudioHeard,
        "Heard through the mixer while its scene is shown. WAV, MP3, AAC, FLAC and WMA files.",
    ),
    (Key::MediaChooseAudio, "Choose audio file…"),
    // Network sources.
    (Key::SourceKindNetwork, "Network stream"),
    (Key::NetworkNoAddress, "No address typed."),
    (
        Key::NetworkHow,
        "The pictures of an http or https address, without its sound.",
    ),
    (Key::NetworkType, "Type the address…"),
    (Key::NetworkField, "Address of the stream"),
    (
        Key::NetworkRefused,
        "Type an address that starts with http:// or https://, without a name or a password.",
    ),
    (Key::MediaSoundNone, "This file has no sound."),
    (
        Key::MediaSoundFormat,
        "Not heard: this computer has no decoder for the sound of this file.",
    ),
    (Key::MediaSoundMissing, "Not heard: the file is missing."),
    (
        Key::MediaSoundUnreadable,
        "Not heard: the sound of this file could not be read.",
    ),
    (Key::MediaSoundOfFile, "{name}: {problem}"),
    (
        Key::MediaSoundNoRoom,
        "Not heard: the mixer has no room for another source. Remove one in its patchbay, then \
         switch scenes.",
    ),
];
