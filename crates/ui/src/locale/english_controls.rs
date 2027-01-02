//! The English table of Production's panels, transport bar, studio mode and layouts (ADR-0294).

use super::Key;

/// The keys that are clauses joined into a sentence.
#[cfg(test)]
pub(super) const FRAGMENTS: &[Key] = &[Key::PanelNoScene];

/// The keys of Production's panels, transport bar, studio mode and layouts with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // The transport bar's status line.
    (
        Key::PanelIdleNone,
        "Replay and screenshots are not available yet.",
    ),
    (
        Key::PanelIdleBoth,
        "Replays and screenshots go to the recordings folder.",
    ),
    (Key::PanelIdleReplay, "Replays go to the recordings folder."),
    (
        Key::PanelIdleScreenshot,
        "Screenshots go to the recordings folder.",
    ),
    (
        Key::PanelReadoutHint,
        "Resource use. Click for details ({shortcut}).",
    ),
    (Key::PanelChatHint, "Show or hide chat ({shortcut})."),
    (
        Key::PanelLibraryHint,
        "Show or hide the recordings ({shortcut}).",
    ),
    (
        Key::PanelReplayUnwired,
        "Replay needs the replay buffer, which is not built yet.",
    ),
    (
        Key::PanelScreenshotUnwired,
        "Saving a screenshot of the program is not built yet.",
    ),
    (
        Key::PanelReplayReady,
        "Save the replay buffer to the recordings folder.",
    ),
    (
        Key::PanelReplayHint,
        "Save a clip ({shortcut}). Right-click to set its length.",
    ),
    (
        Key::PanelClips,
        "Clips",
    ),
    (
        Key::PanelClipsName,
        "Keep clips ready",
    ),
    (
        Key::PanelClipsTurnOn,
        "Keep the last moments ready for a clip, without recording.",
    ),
    (
        Key::PanelClipsTurnOff,
        "Clips are on. Turn them off to stop capturing.",
    ),
    (
        Key::PanelClipsNotSaved,
        "The clips switch could not be saved.",
    ),
    (
        Key::PanelClipsAreOn,
        "On",
    ),
    (
        Key::PanelClipsAreOff,
        "Off",
    ),
    (
        Key::AreaOpen,
        "Open Open Record",
    ),
    (
        Key::AreaSaveClip,
        "Save a clip",
    ),
    (
        Key::AreaKeepClips,
        "Clipping on",
    ),
    (
        Key::AreaQuit,
        "Quit",
    ),
    (
        Key::QuitAskTitle,
        "Close Open Record?",
    ),
    (
        Key::QuitAskBody,
        "A recording or a stream is running. Closing Open Record ends it.",
    ),
    (
        Key::QuitAskKeep,
        "Keep running",
    ),
    (
        Key::QuitAskEnd,
        "End and close",
    ),
    (
        Key::PanelClipLength,
        "Clip length",
    ),
    (
        Key::PanelClipSeconds,
        "{n} s",
    ),
    (
        Key::PanelClipMinutes,
        "{n} min",
    ),
    (
        Key::PanelClipMemory,
        "Up to {size} MB",
    ),
    (
        Key::PanelClipMore,
        "More settings",
    ),
    (
        Key::PanelClipLengthKept,
        "Clips now last up to {length}.",
    ),
    (
        Key::PanelClipLengthNotKept,
        "The clip length could not be saved.",
    ),
    (
        Key::PanelClipSaved,
        "Clip saved",
    ),
    (
        Key::PanelClipNotSaved,
        "Clip not saved",
    ),
    (
        Key::PanelClipsOnHint,
        "Clips are on: {shortcut} saves one. Right-click: length.",
    ),
    (
        Key::PanelClipsOn,
        "Clips are on",
    ),
    (
        Key::PanelClipsWaiting,
        "Clips are not being kept: {reason}",
    ),
    (
        Key::PanelScreenshotReady,
        "Save the program picture to the recordings folder.",
    ),
    (Key::PanelReplaySaving, "Saving the replay…"),
    (Key::PanelScreenshotSaving, "Saving the screenshot…"),
    (Key::PanelCameraStart, "Start a webcam other apps can use."),
    (Key::PanelCameraInstalling, "Installing the virtual camera…"),
    (Key::PanelShowInFolder, "Show in folder"),
    (Key::PanelSettings, "Settings"),
    (
        Key::PanelShowRecording,
        "Opens the recording's folder with the file selected.",
    ),
    (
        Key::PanelShowSaved,
        "Opens the saved file's folder with the file selected.",
    ),
    (
        Key::PanelOpenSettings,
        "Opens the Recording settings to choose another folder.",
    ),
    (
        Key::PanelSavedMissing,
        "The saved file was moved or deleted.",
    ),
    (Key::PanelReplaySaved, "Replay saved as {file}."),
    (Key::PanelScreenshotSaved, "Screenshot saved as {file}."),
    (
        Key::PanelReplayFailed,
        "Could not save the replay: {reason}.",
    ),
    (
        Key::PanelScreenshotFailed,
        "Could not save the screenshot: {reason}.",
    ),
    (Key::PanelStarting, "Starting…"),
    (Key::PanelCameraStarting, "Starting the virtual camera…"),
    (Key::PanelStopping, "Stopping…"),
    (Key::PanelCameraStopping, "Stopping the virtual camera…"),
    (Key::PanelInstalling, "Installing…"),
    (Key::PanelCamera, "Virtual camera"),
    (Key::PanelCameraChecking, "Checking the virtual camera…"),
    (Key::PanelCameraOn, "Virtual camera on"),
    (Key::PanelCameraStop, "Stop the virtual camera."),
    (Key::PanelReplayBody, "It is in the recordings folder."),
    (
        Key::PanelCameraNotStarted,
        "Could not start the virtual camera: {error}",
    ),
    (
        Key::PanelCameraNotStopped,
        "Could not stop the virtual camera: {error}",
    ),
    (
        Key::PanelCameraNoPicture,
        "The virtual camera shows no picture: {error}",
    ),
    (Key::PanelRetryAll, "Retry the channels that failed"),
    (Key::PanelReplay, "Replay"),
    (Key::PanelScreenshot, "Screenshot"),
    (Key::PanelLibraryName, "Recordings library"),
    (Key::PanelLibrary, "Library"),
    (Key::PanelChat, "Chat"),
    // The virtual camera's setup dialog.
    (Key::PanelSetupTitle, "Set up the virtual camera"),
    (
        Key::PanelSetupPermission,
        "Windows will ask for permission once.",
    ),
    (
        Key::PanelSetupNoComponent,
        "This build of Open Record has no camera component.",
    ),
    (
        Key::PanelSetupNameHelp,
        "Other apps list the camera under this name.",
    ),
    (Key::PanelSetupName, "Camera name"),
    (Key::PanelInstall, "Install"),
    (Key::PanelCancel, "Cancel"),
    // The Channels panel.
    (Key::PanelRetry, "Retry"),
    (Key::PanelRetrying, "Connecting again…"),
    (Key::PanelChannelsUnread, "Could not load channels: {error}"),
    (
        Key::PanelSwitchNotSaved,
        "The channel's switch was not saved: {error}. It is back as it was.",
    ),
    (
        Key::PanelNotRetried,
        "Retry did not connect the channel. {error}",
    ),
    (
        Key::DestRemovedNotFollowed,
        "The destination is removed. {error}",
    ),
    (
        Key::DestEditedOnAir,
        "The destination is saved. The stream still reaches it with its former key and server: turn it off, then on again, to use the new ones. Its canvas and its quality change at the next Go Live.",
    ),
    (
        Key::DestJoinsNextStream,
        "The destination is saved. It joins at the next Go Live: the stream running now started without it.",
    ),
    (
        Key::PanelSwitchNotFollowed,
        "The channel's switch is saved. {error}",
    ),
    (Key::PanelChannelsOn, "{on} of {count} on"),
    (Key::PanelChannels, "Channels"),
    (Key::PanelManageName, "Manage channels in Settings"),
    (Key::PanelManage, "Manage"),
    (Key::PanelLoadingChannels, "Loading channels…"),
    (
        Key::PanelChannelsNote,
        "Channels switched on go live with the stream.",
    ),
    (Key::PanelNoChannels, "No channels yet"),
    (
        Key::PanelNoChannelsBody,
        "Each destination you add in Settings is listed here as a channel.",
    ),
    (Key::PanelAddDestination, "Add a destination in Settings"),
    (Key::PanelSaving, "Saving…"),
    // The Performance and Recordings panels.
    (Key::PanelRecordings, "Recordings"),
    (Key::PanelCloseRecordings, "Close the recordings"),
    (Key::PanelGpu, "GPU, busiest engine"),
    (Key::PanelGpuDrawing, "GPU, drawing"),
    (Key::PanelGpuCopy, "GPU, copies"),
    (Key::PanelGpuEncoder, "GPU, video encoder"),
    (Key::PanelGpuDecoder, "GPU, video decoder"),
    (Key::PanelMemoryReserved, "Memory reserved"),
    (Key::PanelVideoMemory, "Video memory"),
    (Key::PanelSystem, "System"),
    (Key::PanelMemoryInUse, "Memory in use"),
    (
        Key::PanelUpdated,
        "Updated every second. A dash means not measured.",
    ),
    (Key::PanelPerformance, "Performance"),
    (Key::PanelClosePerformance, "Close performance"),
    (Key::PanelUnderMib, "< 1 MiB"),
    (Key::PanelMib, "{count} MiB"),
    (Key::PanelGibTenths, "{whole}.{tenth} GiB"),
    (Key::PanelGib, "{count} GiB"),
    (Key::PanelMemoryOf, "{used} of {total}"),
    (
        Key::PanelReadoutName,
        "Open Record uses CPU {cpu}, GPU {gpu}, memory {memory}, video memory {vram}. Shows \
         details.",
    ),
    // The preview, studio mode and the Program view.
    (Key::PanelPreview, "Preview"),
    (Key::PanelNotDrawnOne, "{source}: {reason}"),
    (Key::PanelNotDrawnMany, "{count} sources are not shown"),
    (Key::PanelPcCanvas, "PC · 16:9"),
    (Key::PanelMobileCanvas, "Mobile · 9:16"),
    (Key::PanelBothCanvases, "Both canvases"),
    (Key::PanelHintPick, "Click a source, on PC or on Mobile."),
    (Key::PanelHintPickShort, "Click a source."),
    (
        Key::PanelHintOne,
        "{name} on {canvas}: drag to move, pull a corner to resize, hold Alt on a side to crop.",
    ),
    (
        Key::PanelHintGroup,
        "{name} on {canvas}: drag to move, pull a corner to resize.",
    ),
    (Key::PanelHintLocked, "{name} is locked on {canvas}."),
    (
        Key::PanelHintSeveral,
        "{count} selected on {canvas}: drag to move them together.",
    ),
    (Key::PanelHintSeveralShort, "{count} selected on {canvas}"),
    (Key::PanelNoScene, "none"),
    (
        Key::PanelCanvasLine,
        "{canvas}: Preview {preview}, Program {program}",
    ),
    (Key::PanelStudioMode, "Studio mode"),
    (Key::PanelStudioCanvases, "Canvases a Transition acts on"),
    (Key::PanelSwap, "Swap"),
    (Key::PanelTransition, "Transition"),
    (Key::PanelNotDrawn, "1 source is not shown"),
    (Key::PanelProgram, "Program"),
    (Key::PanelProgramPc, "Program, PC canvas"),
    // The layout buttons and menu.
    (Key::PanelLayoutLeft, "Scenes and sources panel"),
    (Key::PanelLayoutRight, "Channels panel"),
    (Key::PanelPreviewOnly, "Preview only"),
    (Key::PanelLayout, "Layout"),
    (Key::PanelLayoutsSaved, "Saved layouts"),
    (Key::PanelLayoutDeleteAsk, "Delete \"{name}\"?"),
    (Key::PanelLayoutReset, "Reset layout"),
    (Key::PanelLayoutSave, "Save layout"),
    (Key::PanelLayoutReplaces, "Replaces the oldest"),
    (Key::PanelHideScenes, "Hide the scenes panel"),
    (Key::PanelShowScenes, "Show the scenes panel"),
    (Key::PanelHideChannels, "Hide the channels panel"),
    (Key::PanelShowChannels, "Show the channels panel"),
    (Key::PanelDockRight, "Dock the mixer on the right"),
    (Key::PanelDockBottom, "Dock the mixer under the preview"),
    (Key::PanelDelete, "Delete"),
    (Key::PanelDeleteName, "Delete {name}"),
    (Key::PanelKeep, "Keep"),
    (Key::PanelKeepName, "Keep {name}"),
    (Key::PanelRename, "Rename"),
    (Key::PanelRenameName, "Rename {name}"),
    (Key::PanelName, "Name"),
    (Key::PanelLayoutName, "Layout name"),
    (Key::PanelResizeLeft, "Resize the scenes and sources panel"),
    (Key::PanelResizeRight, "Resize the channels panel"),
    (Key::PanelResizeMixer, "Resize the audio mixer"),
    (Key::PanelNameBlank, "Type a name."),
    (Key::PanelNameTooLong, "Use 64 characters at most."),
    (Key::PanelNameControl, "Remove the tab or line break."),
    (Key::PanelNameTaken, "Another saved layout has this name."),
    (Key::PanelNameGone, "This layout is no longer saved."),
    (Key::PanelLayoutNumber, "Layout {number}"),
];
