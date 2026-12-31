//! The English table of the sentences the services say through their ports (ADR-0294).

use super::Key;

/// The keys that are clauses joined into a sentence.
#[cfg(test)]
pub(super) const FRAGMENTS: &[Key] = &[
    Key::ServiceThisAccountMayNotWriteTo,
    Key::ServiceThisCannotBeDoneHere,
    Key::ServiceNotImplementedOnThisPlatform,
    Key::ServiceStorageFailed,
    Key::ServiceOperationCancelled,
    Key::ServiceSoftware,
    Key::ServiceARecordingIsAlreadyStartingRunning,
    Key::ServiceNothingIsBeingRecorded,
    Key::ServiceTheFileAlreadyExists,
    Key::ServiceTheRecordingHasNoFrameYet,
    Key::ServiceTheRecordingIsPausedAlready,
    Key::ServiceTheRecordingIsNotPaused,
    Key::ServiceTheTimeCannotBePlacedOn,
    Key::ServiceAStreamIsAlreadyStartingRunning,
    Key::ServiceNoStreamIsRunning,
    Key::ServiceItsStreamCouldNotStart,
    Key::ServiceTheChosenCanvasNoLongerExists,
    Key::ServiceTheChosenCanvasIsTurnedOff,
    Key::ServiceThisBuildComposesOneCanvasOnly,
    Key::ServiceTheCanvasesCouldNotBeRead,
    Key::ServiceTooManyCanvases,
    Key::ServiceTheProgramPipelineEnded,
    Key::ServiceARecordingIsAlreadyRunning,
    Key::ServiceAStreamIsAlreadyRunning,
    Key::ServiceARecordingCannotPauseWhileLive,
    Key::ServiceTheRecordingIsPaused,
    Key::ServiceAnotherRecoveryStepIsStillRunning,
    Key::ServiceTheRecordingFileIsMissing,
    Key::ServiceTheRecordingFileCouldNotBe,
    Key::ServiceTheFileIsEmpty,
    Key::ServiceTheFileEndsBeforeItsHeader,
    Key::ServiceTheFileHeaderIsDamaged,
    Key::ServiceTheFileIsNotAFragmented,
    Key::ServiceTheFileIsAClassicMp4,
    Key::ServiceNoFragmentWasCompletelyWritten,
    Key::ServiceTheRecordingUsesAFormatRecovery,
    Key::ServiceItIsCompleteAndWasStopped,
    Key::ServiceItIsNotAnOpenRecord,
    Key::ServiceItDoesNotReadAsComplete,
    Key::ServiceNotEnoughFreeSpace,
    Key::ServiceTheCopyDoesNotMatchThe,
    Key::ServiceTheCopyCouldNotBeChecked,
    Key::ServiceTheCopyWasNotChecked,
    Key::ServiceTheFolderCouldNotBeRead,
    Key::ServiceTheFolderCouldNotBeReadNamed,
    Key::ServicePermissionDenied,
    Key::ServiceThisRecordingIsNoLongerListed,
    Key::ServiceThisRecordingCannotBeRepaired,
    Key::ServiceThisRecordingWasAlreadyRepaired,
    Key::ServiceTheOriginalCanOnlyBeRemoved,
    Key::ServiceTheQuestionNoLongerMatchesThe,
    Key::ServiceItIsBeingRecorded,
    Key::ServiceRecoveryNothingConfirmed,
    Key::ServiceRecoveryNoSpace,
    Key::ServiceRecoveryNoRoomFor,
    Key::ServiceRecoveryFolderGone,
    Key::ServiceRecoveryFreeSpaceUnknown,
    Key::ServiceRecoveryNoCopyName,
    Key::ServiceRecoveryCancelled,
    Key::ServiceRecoveryCopyRemoved,
    Key::ServiceRecoveryDismissUnsupported,
    Key::ServiceRecoveryIsWhole,
    Key::ServiceRecoveryIsPart,
    Key::ServiceRecoveryIsLost,
    Key::ServiceRecoveryIsNewer,
    Key::ServiceRecoveryBoxSize,
    Key::ServiceRecoveryUnexpectedBox,
    Key::ServiceRecoveryHeaderTooLarge,
    Key::ServiceRecoveryOutOfSequence,
    Key::ServiceRecoveryUnknownTrack,
    Key::ServiceRecoveryMalformedHeader,
    Key::ServiceRecoveryDataLayout,
    Key::ServiceRecoveryChecksum,
    Key::ServiceOnlyACompleteRecordingCanBe,
    Key::ServiceThisRecordingWasAlreadyKeptAs,
    Key::ServiceOnlyARecordingNothingCanBe,
    Key::ServiceNoShorterPartOfItIs,
    Key::ServiceStudioModeIsOff,
    Key::ServiceInStudioModeTheProgramChanges,
    Key::ServiceSceneDoesNotExist,
    Key::ServiceVirtualCamera,
    Key::ServiceVirtualCameraFeed,
    Key::ServiceCannotStoreTheAudioRouting,
    Key::ServiceTheAudioEngineRefusedTheRouting,
    Key::ServiceAtMostPresetsAreAllowed,
    Key::ServiceInvalidPresetName,
    Key::ServiceCannotReadThePreset,
    Key::ServiceThePresetIsNotAValid,
    Key::ServiceTheEffectPresetHasNoEffect,
    Key::ServiceAChainHoldsAtMostEffects,
    Key::ServiceThereIsNoEffectTheChain,
    Key::ServiceAtMostNodesMayCarryEffects,
    Key::ServiceThereIsNothingToPaste,
    Key::ServiceANodeCannotFeedItself,
    Key::ServiceAnInputDoesNotReceiveSignal,
    Key::ServiceEveryPointIsRead,
    Key::ServiceThisLinkWouldMakeAFeedback,
    Key::ServiceARecordingTakesTracksOnly,
    Key::ServiceAChannelTakesATrackOrABus,
    Key::ServiceAChannelCannotCarryAMonitoring,
    Key::ServiceAChannelCarriesTwoAudioChannels,
    Key::ServiceTheseTwoAreAlreadyWired,
    Key::ServiceTheseTwoAreNotWired,
    Key::ServiceARecordingKeepsAtLeastOneTrack,
    Key::ServiceAChannelAlwaysCarriesOneSound,
    Key::ServiceAtMostChannelsCarryTheirOwn,
    Key::ServiceTheGainMustBeFromSilence,
    Key::ServiceNothingIsSelected,
    Key::ServiceAudioDevicesAreNotSupported,
    Key::ServiceAudioEndpointNotFound,
    Key::ServiceSeveralAudioEndpointsShareTheRemembered,
    Key::ServiceUnsupportedAudioFormat,
    Key::ServiceAudioDeviceLost,
    Key::ServiceAudioEngineStopped,
    Key::ServiceTheMonitorWouldFeedBack,
    Key::ServiceThisDeviceDoesNotReportThe,
    Key::ServiceThisDeviceReportsBufferSizesThat,
    Key::ServiceThisInputIsNoLongerIn,
    Key::ServiceTheSignInConfigurationIsInvalid,
    Key::ServiceTheSignInListenerCouldNot,
    Key::ServiceTheSignInTimedOut,
    Key::ServiceTheSignInWasCancelled,
    Key::ServiceTheSignInReplyCouldNot,
    Key::ServiceTheSignInReplyCarriedNo,
    Key::ServiceThePlatformRefusedTheSignIn,
    Key::ServiceThePlatformRefusedTheRequest,
    Key::ServiceThePlatformAnsweredWithHttpStatus,
    Key::ServiceThePlatformAnswerCouldNotBe,
    Key::ServiceThePlatformCouldNotBeReached,
    Key::ServiceSigningInToThisPlatformIs,
    Key::ServiceNoAccountIsLinkedToThis,
    Key::ServiceTheSignInHasExpiredOr,
    Key::ServiceThePlatformGaveNoWayTo,
    Key::ServiceSecureCredentialStorageFailed,
    Key::ServiceNoSecretService,
    Key::ServiceTheSystemRandomSourceFailed,
    Key::ServiceARecordingIsRunningStopIt,
    Key::ServiceAStreamIsRunningEndIt,
    Key::ServiceCannotListTheReleasesOnGithub,
    Key::ServiceCannotStartTheInstaller,
    Key::ServiceChooseTheFolderOfTheStingerFrames,
];

/// The keys of the sentences the services say through their ports with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // What this build or this system lacks.
    (
        Key::ServiceImportingAndExportingScenesIsNot,
        "Importing and exporting scenes is not available in this build.",
    ),
    (
        Key::ServiceTheProgramViewIsNotAvailable,
        "The Program view is not available in this build.",
    ),
    (
        Key::ServiceThePreviewIsNotAvailableIn,
        "The preview is not available in this build.",
    ),
    (
        Key::ServiceTheVirtualCameraIsNotAvailable,
        "The virtual camera is not available in this build yet.",
    ),
    (
        Key::ServiceTheDisplaysCannotBePicturedIn,
        "The displays cannot be pictured in this build.",
    ),
    (
        Key::ServiceRecordingIsNotAvailableInThis,
        "Recording is not available in this build.",
    ),
    (
        Key::ServiceStreamingIsNotAvailableInThis,
        "Streaming is not available in this build.",
    ),
    (
        Key::ServiceRecoveryIsNotAvailableInThis,
        "Recovery is not available in this build.",
    ),
    (
        Key::ServiceAudioIsNotAvailableInThis,
        "Audio is not available in this build.",
    ),
    (
        Key::ServiceProjectorsAreNotAvailableInThis,
        "Projectors are not available in this build.",
    ),
    (
        Key::ServiceEffectPresetsCannotBeExportedOr,
        "Effect presets cannot be exported or imported in this build.",
    ),
    (
        Key::ServiceChoosingARecordingsFolderIsNot,
        "Choosing a recordings folder is not available in this build.",
    ),
    (
        Key::ServiceSettingsAreNotSavedInThis,
        "Settings are not saved in this session, so they cannot be exported, imported or reset.",
    ),
    (
        Key::ServiceNoStreamRunsSetADelay,
        "No stream runs: set a delay before going live to protect it from the start.",
    ),
    (
        Key::ServiceTheDelayNeedsMoreThanItsLimitOnDisk,
        "The delay needs {needed} GB on disk, more than its limit of {most} GB: choose a \
         shorter delay or raise the limit on the Instant Delay page of Settings.",
    ),
    (
        Key::ServiceTheDelayNeedsMoreThanItsLimitOfMemory,
        "The delay needs {needed} MB of memory, more than its limit of {most} MB: choose a \
         shorter delay, raise the limit or keep it on disk on the Instant Delay page of \
         Settings.",
    ),
    (
        Key::ServiceDisplayCaptureIsNotAvailableOn,
        "Display capture is not available on this system yet.",
    ),
    (
        Key::ServiceRecordingIsNotAvailableOnThis,
        "Recording is not available on this system yet.",
    ),
    (
        Key::ServiceThisBuildRecordsThePcCanvas,
        "This build records the PC canvas only.",
    ),
    (
        Key::ServiceThisBuildRecordsEveryAudioTrack,
        "This build records every audio track; choose All tracks on the Recording page.",
    ),
    (
        Key::ServiceThisEncoderRecordsThePcCanvas,
        "This encoder records the PC canvas only.",
    ),
    (
        Key::ServiceThisEncoderRecordsMp4Only,
        "This encoder records MP4 only.",
    ),
    (Key::ServiceThisCannotBeDoneHere, "this cannot be done here"),
    (
        Key::ServiceNotImplementedOnThisPlatform,
        "not implemented on this platform: {what}",
    ),
    (Key::ServiceStorageFailed, "storage failed: {error}"),
    (
        Key::ServiceCouldNotReadTheSavedAppearance,
        "Could not read the saved appearance, so defaults are used: {error}.",
    ),
    (Key::ServiceOperationCancelled, "operation cancelled"),
    // The recorder.
    (
        Key::ServiceDisplayCaptureNeedsANewerWindows,
        "Display capture needs a newer Windows.",
    ),
    (
        Key::ServiceARecordingThreadFailed,
        "A recording thread failed.",
    ),
    (
        Key::ServiceTheRecordingHasNotStartedYet,
        "The recording has not started yet; try again in a moment.",
    ),
    (
        Key::ServiceTheRecordingCouldNotResume,
        "The recording could not resume.",
    ),
    (Key::ServiceNoDisplayToRecord, "No display to record."),
    (
        Key::ServiceTheCanvasCouldNotBeMade,
        "The canvas could not be made.",
    ),
    (
        Key::ServiceTheFolderMayNotBeWritten,
        "The folder may not be written.",
    ),
    (Key::ServiceTheDiskIsFull, "The disk is full."),
    (
        Key::ServiceTheFileCouldNotBeCreated,
        "The file could not be created.",
    ),
    (
        Key::ServiceTheDisplayCaptureFailed,
        "The display capture failed.",
    ),
    (
        Key::ServiceTheEncoderCouldNotStart,
        "The encoder could not start.",
    ),
    (
        Key::ServiceOneEncoderMoreCouldNotStart,
        "The encoder could not start: close other apps that record or stream, or turn off a \
         canvas you do not need, then try again.",
    ),
    (
        Key::ServiceTheEncoderCouldNotOpen,
        "The encoder could not open.",
    ),
    (
        Key::ServiceTheFileCouldNotBeWritten,
        "The file could not be written.",
    ),
    (
        Key::ServiceTheThreadsCouldNotStart,
        "The threads could not start.",
    ),
    (
        Key::ServiceTheSettingsAreNotValid,
        "The settings are not valid.",
    ),
    (
        Key::ServiceTheNameHasAnotherFileType,
        "The name has another file type.",
    ),
    (
        Key::ServicePrimaryDisplayAtFps,
        "Primary display, {size} at {fps} fps, {codec} ({encoder}).",
    ),
    (
        Key::ServiceTheActiveSceneAtFps,
        "The active scene, {size} at {fps} fps, {codec} ({encoder}).",
    ),
    (Key::ServiceSoftware, "software"),
    (
        Key::ServiceCannotHoldSound,
        "{container} cannot hold {codec} sound.",
    ),
    (
        Key::ServiceCannotHoldVideo,
        "{container} cannot hold {codec} video.",
    ),
    (
        Key::ServiceTheRecordingCouldNotStart,
        "The recording could not start.",
    ),
    (
        Key::ServicePauseIsNotAvailableWhileLive,
        "Pause is not available while live.",
    ),
    (
        Key::ServiceTheSceneShowsNothingTheRecording,
        "The scene shows nothing: the recording is black.",
    ),
    (
        Key::ServiceNoSourceOfTheSceneIs,
        "No source of the scene is drawn yet: the recording is black.",
    ),
    (
        Key::ServiceTheVendorsEncoderGaveWayToMicrosofts,
        "The {vendor} graphics card's encoder did not open: the software H.264 encoder is used instead.",
    ),
    (
        Key::ServiceTheVendorsEncoderGaveWayToAv1,
        "The {vendor} graphics card's encoder did not open: the software AV1 encoder is used instead.",
    ),
    (Key::ServiceTheChosenCardIsNotThere, "The graphics card chosen in Settings is not there: the automatic choice is used instead."),
    (
        Key::ServiceTheCardsEncoderGaveWayToMicrosofts,
        "The graphics card's encoder did not open: the software H.264 encoder is used instead.",
    ),
    (
        Key::ServiceTheCardsEncoderGaveWayToAv1,
        "The graphics card's encoder did not open: the software AV1 encoder is used instead.",
    ),
    (
        Key::ServiceMicrosoftsEncoderGaveWayToAv1,
        "The software H.264 encoder did not open: the software AV1 encoder is used instead.",
    ),
    (
        Key::ServiceRecordingOnTheStreamEncoderThe,
        "Recording on the stream's encoder: the file gets the streamed packets.",
    ),
    (
        Key::ServiceRecordingInVp9OnAnEncoder,
        "Recording in VP9 on an encoder of its own.",
    ),
    (
        Key::ServiceVp9HasNoWorkingEncoderOn,
        "VP9 has no working encoder on this computer: recording in the usual codec.",
    ),
    (
        Key::ServiceNoVp9EncoderWorksHere,
        "No VP9 encoder works here.",
    ),
    (
        Key::ServiceRecordingInAv1OnAnEncoder,
        "Recording in AV1 on an encoder of its own.",
    ),
    (
        Key::ServiceAv1HasNoWorkingEncoderOn,
        "AV1 has no working encoder on this computer: recording in the usual codec.",
    ),
    (
        Key::ServiceNoAv1EncoderWorksHere,
        "No AV1 encoder works here.",
    ),
    (
        Key::ServiceNoSceneIsOnAirOn,
        "No scene is on air on this canvas: add a scene first.",
    ),
    (
        Key::ServiceTheEncoderRefusesASetting,
        "The encoder refuses a setting.",
    ),
    (
        Key::Service1SourceOfTheSceneIs,
        "1 source of the scene is not drawn.",
    ),
    (
        Key::ServiceSourcesOfTheSceneAreNot,
        "{count} sources of the scene are not drawn.",
    ),
    (
        Key::ServiceRecordingWithoutSoundNoAudioOn,
        "Recording without sound: no audio on this system.",
    ),
    (
        Key::ServiceRecordingWithoutSoundAudioDidNot,
        "Recording without sound: audio did not start.",
    ),
    (
        Key::ServiceRecordingWithoutSoundAudioIsStill,
        "Recording without sound: audio is still starting.",
    ),
    (
        Key::ServiceRecordingWithoutSoundAudioHasStopped,
        "Recording without sound: audio has stopped.",
    ),
    (
        Key::ServiceRecordingWithoutSoundTheRoutingIs,
        "Recording without sound: the routing is not valid.",
    ),
    (
        Key::ServiceRecordingWithoutSoundTheTracksFailed,
        "Recording without sound: the tracks failed.",
    ),
    (
        Key::ServiceARecordingIsAlreadyStartingRunning,
        "a recording is already starting, running or stopping",
    ),
    (
        Key::ServiceNothingIsBeingRecorded,
        "nothing is being recorded",
    ),
    (Key::ServiceTheFileAlreadyExists, "the file already exists"),
    (
        Key::ServiceThisRecordingCannotBePaused,
        "This recording cannot be paused.",
    ),
    (
        Key::ServiceTheRecordingEndedWithAnError,
        "The recording ended with an error; the file was kept.",
    ),
    (
        Key::ServiceNothingWasRecordedStopped,
        "Nothing was recorded: stopped before the first picture.",
    ),
    (
        Key::ServiceEveryNameIsTakenTryAgain,
        "Every name is taken; try again.",
    ),
    (
        Key::ServiceTheCanvasIsNotRecorded,
        "The {name} canvas is not recorded: {error}",
    ),
    (
        Key::ServiceCouldNotStartRecording,
        "Could not start recording: {error}",
    ),
    (
        Key::ServiceCouldNotStopRecording,
        "Could not stop recording: {reason}",
    ),
    (
        Key::ServiceTheRecordingStoppedBecauseItsFile,
        "The recording stopped because its file could not be written.",
    ),
    (
        Key::ServiceTheRecordingStoppedBecauseItsFileCould,
        "The recording stopped because its file could not be written; what was recorded was kept.",
    ),
    (
        Key::ServiceTheRecordingStoppedBecauseItsDisk,
        "The recording stopped because its disk stopped taking data, so the stream could go \
         on; what was recorded was kept.",
    ),
    (
        Key::ServiceTheRecordingStoppedBecauseTheCapture,
        "The recording stopped because the capture or the encoder failed; what was recorded \
         was kept.",
    ),
    (
        Key::ServiceTheRecordingHasNoFrameYet,
        "the recording has no frame yet",
    ),
    (
        Key::ServiceTheRecordingIsPausedAlready,
        "the recording is paused already",
    ),
    (
        Key::ServiceTheRecordingIsNotPaused,
        "the recording is not paused",
    ),
    (
        Key::ServiceTheTimeCannotBePlacedOn,
        "the time cannot be placed on the frame grid",
    ),
    (
        Key::ServiceTheRecordingFolderIsNotKnown,
        "The recording's folder is not known.",
    ),
    // Going live.
    (
        Key::ServiceTheChannelsCouldNotBeRead,
        "The channels could not be read.",
    ),
    (
        Key::ServiceTheStreamCouldNotStart,
        "The stream could not start.",
    ),
    (
        Key::ServiceResumeTheRecordingBeforeGoingLive,
        "Resume the recording before going live.",
    ),
    (
        Key::ServiceTheChannelCouldNotBeConnected,
        "The channel could not be connected again.",
    ),
    (
        Key::ServiceTheRelaySettingsCouldNotBe,
        "The relay settings could not be read.",
    ),
    (
        Key::ServiceThatChannelIsAlreadyOn,
        "That channel is already on.",
    ),
    (
        Key::ServiceThatChannelIsNotPartOf,
        "That channel is not part of this stream; it joins at the next Go Live.",
    ),
    (
        Key::ServiceTheChannelCouldNotBeStopped,
        "The channel could not be stopped: end the stream to stop it.",
    ),
    (
        Key::ServiceTheStreamGoesThroughYourRelay,
        "The stream goes through your relay: turn its channels on or off there.",
    ),
    (Key::ServiceCouldNotGoLive, "Could not go live: {error}"),
    (
        Key::ServiceAStreamIsAlreadyStartingRunning,
        "a stream is already starting, running or stopping",
    ),
    (Key::ServiceNoStreamIsRunning, "no stream is running"),
    (Key::ServiceTurnOnAChannelFirst, "Turn on a channel first."),
    (Key::ServiceAddASceneFirst, "Add a scene first."),
    (
        Key::ServiceThatChannelHasNotFailed,
        "That channel has not failed.",
    ),
    (
        Key::ServiceThisStreamCannotStopOrStart,
        "This stream cannot stop or start one channel alone.",
    ),
    (
        Key::ServiceTheStreamStoppedBecauseTheCapture,
        "The stream stopped because the capture or the encoder failed.",
    ),
    (
        Key::ServiceTheCanvasCannotStream,
        "The {name} canvas cannot stream: {reason}.",
    ),
    (
        Key::ServiceItsStreamCouldNotStart,
        "its stream could not start",
    ),
    (
        Key::ServiceTheChosenCanvasNoLongerExists,
        "the chosen canvas no longer exists",
    ),
    (
        Key::ServiceTheChosenCanvasIsTurnedOff,
        "the chosen canvas is turned off in Settings > Video",
    ),
    (
        Key::ServiceThisBuildComposesOneCanvasOnly,
        "this build composes one canvas only",
    ),
    (
        Key::ServiceTheCanvasesCouldNotBeRead,
        "the canvases could not be read",
    ),
    (Key::ServiceTooManyCanvases, "too many canvases"),
    (
        Key::ServiceThisEncoderCannotChangeItsBitrate,
        "This encoder cannot change its bitrate while it records, so it cannot stream at the \
         same time.",
    ),
    (
        Key::ServiceTheEncoderCouldNotChangeIts,
        "The encoder could not change its bitrate.",
    ),
    (
        Key::ServiceTheProgramPipelineHasEnded,
        "The program pipeline has ended.",
    ),
    (
        Key::ServiceTheProgramPipelineEnded,
        "the program pipeline ended",
    ),
    (
        Key::ServiceARecordingIsAlreadyRunning,
        "a recording is already running",
    ),
    (
        Key::ServiceAStreamIsAlreadyRunning,
        "a stream is already running",
    ),
    (
        Key::ServiceARecordingCannotPauseWhileLive,
        "a recording cannot pause while live",
    ),
    (Key::ServiceTheRecordingIsPaused, "the recording is paused"),
    // Instant Delay.
    (
        Key::ServiceTheDelayIsFixedWhileThe,
        "The delay is fixed while the stream runs: stop the stream to change it.",
    ),
    (
        Key::ServiceTheStreamStartedWithoutADelay,
        "The stream started without a delay: stop it, set the delay, then go live again.",
    ),
    (
        Key::ServiceEmergencyProtectionHoldsEveryChannelBack,
        "Emergency protection holds every channel back: return to live or set a delay for all \
         of them first.",
    ),
    (
        Key::ServiceYourRelayGivesAllItsChannels,
        "Your relay gives all its channels the same delay: set it for all of them.",
    ),
    (
        Key::ServiceThisChannelIsFinishingWhatIt,
        "This channel is finishing what it holds: its delay cannot change any more.",
    ),
    (
        Key::ServiceThisChannelIsNoLongerIn,
        "This channel is no longer in your list.",
    ),
    (
        Key::ServiceTooManyChannelsToGiveEach,
        "Too many channels to give each its own delay.",
    ),
    (
        Key::ServiceTheDelaySettingCouldNotBe,
        "The delay setting could not be read or saved.",
    ),
    (
        Key::ServiceTheStorageSettingsOfTheDelay,
        "The storage settings of the delay could not be read.",
    ),
    (
        Key::ServiceTheStreamEndedBecauseEveryChannel,
        "The stream ended because every channel had failed.",
    ),
    (
        Key::ServiceThisStreamIsNotDelayed,
        "This stream is not delayed.",
    ),
    (
        Key::ServiceTheStreamIsStartingChangeThe,
        "The stream is starting: change the delay once it runs.",
    ),
    (
        Key::ServiceThisStreamCannotBeDelayedWhile,
        "This stream cannot be delayed while it runs: stop it, set the delay, then go live again.",
    ),
    (
        Key::ServiceTheStreamIsFinishingWhatIt,
        "The stream is finishing what it holds: the delay cannot change any more.",
    ),
    (
        Key::ServiceTheDelayCouldNotStart,
        "The delay could not start.",
    ),
    (
        Key::ServiceNoFolderCanHoldTheDelay,
        "No folder can hold the delay: choose one on the Instant Delay page of Settings.",
    ),
    (
        Key::ServiceTheFolderForTheDelayCould,
        "The folder for the delay could not be read.",
    ),
    (
        Key::ServiceTheDelayNeedsGbOnDisk,
        "The delay needs {needed} GB on disk and {available} GB are free: choose a shorter \
         delay or another folder on the Instant Delay page of Settings.",
    ),
    (
        Key::ServiceTheDelayIsTooLongFor,
        "The delay is too long for its file.",
    ),
    (
        Key::ServiceMarksAreForADelayedStream,
        "Marks are for a delayed stream: go live with a delay, then mark what you play.",
    ),
    // The replay and screenshots.
    (
        Key::ServiceTheReplayBufferIsOff,
        "The replay buffer is off.",
    ),
    (
        Key::ServiceTheReplayBufferHoldsNothingYet,
        "The replay buffer holds nothing yet: record, go live or keep clips ready first.",
    ),
    (
        Key::ServiceTheReplayBufferKeepsTheCanvas,
        "The replay buffer keeps the {name} canvas only: record or stream that canvas first.",
    ),
    (
        Key::ServiceTheReplayBufferHoldsNothingTo,
        "The replay buffer holds nothing to save yet.",
    ),
    (
        Key::ServiceThereIsNotEnoughFreeDisk,
        "There is not enough free disk space for the replay.",
    ),
    (
        Key::ServiceTooManyReplaysHaveTheSame,
        "Too many replays have the same name.",
    ),
    (
        Key::ServiceTheDiskFilledUpWhileThe,
        "The disk filled up while the replay was saved, so it was not kept: free some space \
         and save again.",
    ),
    (
        Key::ServiceTheClipSettingsCouldNotBeRead,
        "The clip settings could not be read.",
    ),
    (
        Key::ServiceTheReplayCouldNotBeWritten,
        "The replay could not be written.",
    ),
    (
        Key::ServiceThereIsNoProgramPictureTo,
        "There is no program picture to save yet: it is taken from the preview of the PC \
         canvas, so turn that on and keep it in view.",
    ),
    (
        Key::ServiceTheProgramPictureCannotBeSaved,
        "The program picture cannot be saved.",
    ),
    (
        Key::ServiceThereIsNotEnoughFreeDiskSpace,
        "There is not enough free disk space for the screenshot.",
    ),
    (
        Key::ServiceTheFrameCannotBeSavedAs,
        "The frame cannot be saved as an image.",
    ),
    (
        Key::ServiceTooManyScreenshotsHaveTheSame,
        "Too many screenshots have the same name.",
    ),
    (
        Key::ServiceTheImageCouldNotBeWritten,
        "The image could not be written.",
    ),
    (
        Key::ServiceTheFolderOrItsDriveIs,
        "The folder or its drive is not available.",
    ),
    (
        Key::ServiceTheFolderIsNotAvailable,
        "The folder is not available.",
    ),
    (
        Key::ServiceNoPermissionForTheFolder,
        "No permission for the folder.",
    ),
    (
        Key::ServiceWindowsProtectsThisFolder,
        "Windows protects this folder.",
    ),
    (
        Key::ServiceFreeSpaceCouldNotBeRead,
        "Free space could not be read.",
    ),
    // The library: conversion, stems and the trash.
    (
        Key::ServiceTheRecordingsCouldNotBeListed,
        "The recordings could not be listed: {reason}.",
    ),
    (
        Key::ServiceThisRecordingIsStillBeingWritten,
        "This recording is still being written.",
    ),
    (
        Key::ServiceThisRecordingCannotBeConvertedTo,
        "This recording cannot be converted to that format.",
    ),
    (
        Key::ServiceThisRecordingFormatCannotBeConverted,
        "This recording's format cannot be converted.",
    ),
    (
        Key::ServiceTheRecordingIsNotCompleteRepair,
        "The recording is not complete; repair it first.",
    ),
    (
        Key::ServiceTheRecordingHasAGapAnd,
        "The recording has a gap and cannot be converted.",
    ),
    (
        Key::ServiceTheRecordingCouldNotBeRead,
        "The recording could not be read.",
    ),
    (
        Key::ServiceTooManyConvertedCopiesHaveThe,
        "Too many converted copies have the same name.",
    ),
    (
        Key::ServiceTheConversionWasCancelled,
        "The conversion was cancelled.",
    ),
    (
        Key::ServiceTheRecordingChangedTryAgain,
        "The recording changed; try again.",
    ),
    (
        Key::ServiceTheConvertedFileCouldNotBe,
        "The converted file could not be written.",
    ),
    (
        Key::ServiceEditOtherSettings,
        "This video was encoded with other settings than those of now.",
    ),
    (
        Key::ServiceEditNotHere,
        "Pictures cannot be encoded again on this system yet.",
    ),
    (
        Key::ServiceEditNoEncoder,
        "The encoder could not encode the pictures again.",
    ),
    (
        Key::ServiceEditHdr,
        "An HDR video can only be cut at a keyframe.",
    ),
    (
        Key::ServiceEditAlreadyTall,
        "This video is already vertical.",
    ),
    (
        Key::ServiceEditOtherPictures,
        "The pictures of this video could not be read one by one.",
    ),
    (
        Key::ServiceThereIsNotEnoughFreeDiskSpaceTo,
        "There is not enough free disk space to convert the recording.",
    ),
    (
        Key::ServiceFreeSpaceFellUnderTheStop,
        "Free space fell under the stop level, so the conversion stopped and its unfinished \
         copy was removed; the recording is unchanged.",
    ),
    (
        Key::ServiceThereIsNotEnoughFreeDiskSpaceToExport,
        "There is not enough free disk space to export the stems.",
    ),
    (
        Key::ServiceFreeSpaceFellUnderTheStopLevel,
        "Free space fell under the stop level, so the export stopped and its unfinished files \
         were removed; the recording is unchanged.",
    ),
    (
        Key::ServiceOpenRecordCannotDecodeTracksYet,
        "Open Record cannot decode {codec} tracks yet.",
    ),
    (
        Key::ServiceThisTrackCannotBeDecoded,
        "This {codec} track cannot be decoded: {what}.",
    ),
    (
        Key::ServiceThisRecordingFormatCannotBeRead,
        "This recording's format cannot be read for export.",
    ),
    (
        Key::ServiceTheRecordingHasNoAudioTrack,
        "The recording has no audio track.",
    ),
    (
        Key::ServiceNoAudioTrackCanBeExported,
        "No audio track can be exported: {reason}",
    ),
    (
        Key::ServiceTooManyStemFoldersHaveThe,
        "Too many stem folders have the same name.",
    ),
    (
        Key::ServiceTheExportWasCancelled,
        "The export was cancelled.",
    ),
    (
        Key::ServiceATrackCouldNotBeDecoded,
        "A track could not be decoded.",
    ),
    (
        Key::ServiceTheStemsCouldNotBeWritten,
        "The stems could not be written.",
    ),
    (
        Key::ServiceMovingFilesToTheTrashIs,
        "Moving files to the trash is not available on {system} yet.",
    ),
    (
        Key::ServiceTheFileIsNoLongerThere,
        "The file is no longer there.",
    ),
    (Key::ServiceTheFileWasKept, "The file was kept."),
    (
        Key::ServiceThisDriveHasNoRecycleBin,
        concat!("This drive has no ", openrecord_application::recycle_bin_name!(), ", so Open Record will not delete the file. Delete it yourself if you want it gone."),
    ),
    (
        Key::ServiceTheRecycleBinOfThisDrive,
        concat!("The ", openrecord_application::recycle_bin_name!(), " of this drive removes files at once, so Open Record will not delete the file. Delete it yourself if you want it gone."),
    ),
    (
        Key::ServiceTheFileIsLargerThanThe,
        concat!("The file is larger than the ", openrecord_application::recycle_bin_name!(), " of this drive can hold, so Open Record will not delete it. Delete it yourself if you want it gone."),
    ),
    (
        Key::ServiceThisFileCannotGoToThe,
        concat!("This file cannot go to the ", openrecord_application::recycle_bin_name!(), ", so Open Record will not delete it. Delete it yourself if you want it gone."),
    ),
    (
        Key::ServiceTheSystemRemovedTheFileFor,
        concat!("The system removed the file for good instead of moving it to the ", openrecord_application::recycle_bin_name!(), "."),
    ),
    (
        Key::ServiceTheSystemDidNotMoveThe,
        "The system did not move the file. It may be open in another program.",
    ),
    // Recovery.
    (
        Key::ServiceAnotherRecoveryStepIsStillRunning,
        "another recovery step is still running",
    ),
    (
        Key::ServiceTheRecordingFileIsMissing,
        "the recording file is missing",
    ),
    (
        Key::ServiceTheRecordingFileCouldNotBe,
        "the recording file could not be read",
    ),
    (Key::ServiceTheFileIsEmpty, "the file is empty"),
    (
        Key::ServiceTheFileEndsBeforeItsHeader,
        "the file ends before its header was completely written",
    ),
    (
        Key::ServiceTheFileHeaderIsDamaged,
        "the file header is damaged",
    ),
    (
        Key::ServiceTheFileIsNotAFragmented,
        "the file is not a fragmented recording",
    ),
    (
        Key::ServiceTheFileIsAClassicMp4,
        "the file is a classic MP4 or MOV whose index is written only when it is finished, and \
         that index was never written",
    ),
    (
        Key::ServiceNoFragmentWasCompletelyWritten,
        "no fragment was completely written",
    ),
    (
        Key::ServiceTheRecordingUsesAFormatRecovery,
        "the recording uses a format recovery does not handle",
    ),
    (
        Key::ServiceItIsCompleteAndWasStopped,
        "it is complete and was stopped cleanly",
    ),
    (
        Key::ServiceItIsNotAnOpenRecord,
        "it is not an Open Record recording",
    ),
    (
        Key::ServiceItDoesNotReadAsComplete,
        "it does not read as complete any more",
    ),
    (Key::ServiceNotEnoughFreeSpace, "not enough free space"),
    (
        Key::ServiceTheCopyDoesNotMatchThe,
        "the copy \"{copy}\" does not match the recording",
    ),
    (
        Key::ServiceTheCopyCouldNotBeChecked,
        "the copy \"{copy}\" could not be checked: {error}",
    ),
    (
        Key::ServiceTheCopyWasNotChecked,
        "the copy \"{copy}\" was not checked",
    ),
    (
        Key::ServiceTheFolderCouldNotBeRead,
        "the folder \"{folder}\" could not be read ({error})",
    ),
    (
        Key::ServiceTheFolderCouldNotBeReadNamed,
        "the folder could not be read",
    ),
    (Key::ServicePermissionDenied, "permission denied"),
    (
        Key::ServiceThisRecordingIsNoLongerListed,
        "this recording is no longer listed; check the list again",
    ),
    (
        Key::ServiceThisRecordingCannotBeRepaired,
        "this recording cannot be repaired",
    ),
    (
        Key::ServiceThisRecordingWasAlreadyRepaired,
        "this recording was already repaired",
    ),
    (
        Key::ServiceTheOriginalCanOnlyBeRemoved,
        "the original can only be removed after a checked repair",
    ),
    (
        Key::ServiceTheQuestionNoLongerMatchesThe,
        "the question no longer matches the copy; confirm again",
    ),
    (Key::ServiceItIsBeingRecorded, "it is being recorded"),
    (
        Key::ServiceOnlyACompleteRecordingCanBe,
        "only a complete recording can be kept as it is",
    ),
    (
        Key::ServiceThisRecordingWasAlreadyKeptAs,
        "this recording was already kept as it is",
    ),
    (
        Key::ServiceOnlyARecordingNothingCanBe,
        "only a recording nothing can be recovered from can be dismissed",
    ),
    (
        Key::ServiceNoShorterPartOfItIs,
        "no shorter part of it is confirmed as saved to disk",
    ),
    (Key::ServiceCanBeKept, "Can be kept: {content}."),
    (
        Key::ServiceConfirmedAsSavedToDisk,
        "Confirmed as saved to disk: {duration}.",
    ),
    (
        Key::ServiceRepairedCopiesMadeEarlier,
        "Repaired copies made earlier: {names}.",
    ),
    (
        Key::ServiceInFragments,
        "{duration} in {count} fragments, {size}",
    ),
    (Key::ServiceIn1Fragment, "{duration} in 1 fragment, {size}"),
    (Key::ServiceBytes, "{count} bytes"),
    (Key::ServiceKb, "{count} KB"),
    (Key::ServiceMb, "{count} MB"),
    (Key::ServiceGb, "{count} GB"),
    (Key::ServiceTb, "{count} TB"),
    (
        Key::ServiceLostAtLeastFramesStillBeing,
        "Lost: at least {duration}. Frames still being encoded at the crash never reached the \
         file.",
    ),
    (
        Key::ServiceLostAtLeastInTheLast,
        "Lost: at least {duration}, in the last {size} of the file. Frames still being encoded \
         at the crash never reached the file.",
    ),
    (
        Key::ServiceLostTheLastOfTheFile,
        "Lost: the last {size} of the file; how long they lasted is unknown. Frames still \
         being encoded at the crash never reached the file.",
    ),
    (
        Key::ServiceTheLastWereWrittenButNot,
        "The last {duration} were written but not confirmed as saved to disk; they may show \
         damage if the computer lost power.",
    ),
    (
        Key::ServiceTheFileLastsButItsJournal,
        "The file lasts {found}, but its journal recorded {expected}.",
    ),
    (
        Key::ServiceAnEarlierRepairWasInterruptedAnd,
        "An earlier repair was interrupted and left 1 unfinished file; the next repair removes \
         it.",
    ),
    (
        Key::ServiceAnEarlierRepairWasInterruptedAndLeft,
        "An earlier repair was interrupted and left {count} unfinished files; the next repair \
         removes them.",
    ),
    (
        Key::ServiceTheFileCouldNotBeRead,
        "The file could not be read ({cause}).",
    ),
    (
        Key::ServiceTheRecoveryJournalIsDamagedAnd,
        "The recovery journal is damaged and was ignored; the file was checked on its own.",
    ),
    (
        Key::ServiceTheRecoveryJournalCouldNotBe,
        "The recovery journal could not be read and was ignored; the file was checked on its own.",
    ),
    (
        Key::ServicePartOfTheRecoveryJournalIs,
        "Part of the recovery journal is damaged; only the records before the damage were used.",
    ),
    (
        Key::ServiceTheRecoveryJournalNamesADifferent,
        "The recovery journal names a different file and was ignored; the file was checked on \
         its own.",
    ),
    (
        Key::ServiceTheRecoveryJournalSaysMoreWas,
        "The recovery journal says more was saved to disk than the file now holds; the disk \
         may have lost data.",
    ),
    (
        Key::ServiceTheRecoveryJournalDoesNotMatch,
        "The recovery journal does not match the file; the file was checked on its own.",
    ),
    (
        Key::ServiceTheRecordingWasStoppedCleanlyBut,
        "The recording was stopped cleanly, but the file no longer matches what was written; \
         it may have been cut or changed since.",
    ),
    (
        Key::ServiceThisFileChangedAFewSeconds,
        "This file changed a few seconds ago and may still be recording.",
    ),
    (
        Key::ServiceItWasDismissedEarlierButIt,
        "It was dismissed earlier, but it changed since or can be recovered now, so it is \
         listed again.",
    ),
    (
        Key::ServiceANoteThatItWasDismissed,
        "A note that it was dismissed earlier could not be read, so it is listed again.",
    ),
    (
        Key::ServiceTheFileEndsInTheMiddle,
        "The file ends in the middle of a fragment: the last {size} were not complete.",
    ),
    (
        Key::ServiceTheFragmentIndexAtTheEnd,
        "The fragment index at the end of the file is damaged; its {size} are not used. Every \
         fragment before it is complete.",
    ),
    (
        Key::ServiceThisRecordingShowsTheDisplay,
        "This recording shows the display, not the scene: stop and record again.",
    ),
    (
        Key::ServiceRecoveryNotRepairable,
        "\"{name}\" cannot be repaired or validated: {reason}",
    ),
    (
        Key::ServiceRecoveryNothingConfirmed,
        "nothing in \"{name}\" is confirmed as saved to disk; repair every complete fragment instead",
    ),
    (
        Key::ServiceRecoveryChangedSinceScan,
        "\"{name}\" changed since it was checked; scan the folder again",
    ),
    (
        Key::ServiceRecoveryNoSpace,
        "not enough free space: the copy needs {size} with its safety margin, {free} are free",
    ),
    (
        Key::ServiceRecoveryFreeSpaceUnknown,
        "the free space of the folder \"{name}\" could not be read ({reason})",
    ),
    (
        Key::ServiceRecoveryNoCopyName,
        "every name for a repaired copy of \"{name}\" is already taken",
    ),
    (
        Key::ServiceRecoveryCancelled,
        "the operation was cancelled",
    ),
    (
        Key::ServiceRecoveryNotACopy,
        "\"{name}\" is not a repaired copy of this recording",
    ),
    (
        Key::ServiceRecoveryCopyRemoved,
        "the copy \"{name}\" did not check out after it was written and was removed",
    ),
    (
        Key::ServiceRecoveryNotValidated,
        "\"{name}\" has no passing validation in this session; validate it first",
    ),
    (
        Key::ServiceRecoveryChangedSinceCheck,
        "\"{name}\" changed since it was validated; validate it again",
    ),
    (
        Key::ServiceRecoveryMayStillRecord,
        "\"{name}\" changed a few seconds ago and may still be recording; nothing was removed",
    ),
    (
        Key::ServiceRecoveryNotDismissable,
        "\"{name}\" cannot be dismissed: {reason}",
    ),
    (
        Key::ServiceRecoveryDismissUnsupported,
        "recordings cannot be dismissed here",
    ),
    (
        Key::ServiceRecoveryFileFailed,
        "\"{name}\" could not be read, written or removed ({reason})",
    ),
    (
        Key::ServiceRecoveryFileHeld,
        "\"{name}\" is open in another program; close it there, then try again",
    ),
    (
        Key::ServiceRecoveryFileGone,
        "\"{name}\" is no longer there; check the folder again",
    ),
    (
        Key::ServiceRecoveryNoRoomFor,
        "the disk has no room left for \"{name}\"; free some space, then try again",
    ),
    (
        Key::ServiceRecoveryAnotherProgram,
        "Another program has this file open.",
    ),
    (
        Key::ServiceRecoveryFolderGone,
        "the recordings folder you chose was not found; connect its drive, then check again",
    ),
    (
        Key::ServiceRecoveryIsWhole,
        "it is complete but was not stopped cleanly",
    ),
    (
        Key::ServiceRecoveryIsPart,
        "part of it can be recovered",
    ),
    (
        Key::ServiceRecoveryIsLost,
        "nothing can be recovered: {reason}",
    ),
    (
        Key::ServiceRecoveryIsNewer,
        "it was recorded by a newer version of Open Record (journal version {version})",
    ),
    (
        Key::ServiceRecoveryDamaged,
        "Fragment {fragment} is damaged ({reason}); it and everything after it, {size}, cannot be used.",
    ),
    (
        Key::ServiceRecoveryBlank,
        "The file holds blank space where the next fragment should start; the last {size} cannot be used.",
    ),
    (
        Key::ServiceRecoveryTrackSkips,
        "Track {track} skips {duration} at fragment {fragment}.",
    ),
    (
        Key::ServiceRecoveryTrackGoesBack,
        "Track {track} goes back {duration} at fragment {fragment}.",
    ),
    (
        Key::ServiceRecoveryMoreJumps,
        "The timeline jumps {count} more times.",
    ),
    (
        Key::ServiceRecoveryBoxSize,
        "a box has an impossible size",
    ),
    (
        Key::ServiceRecoveryUnexpectedBox,
        "it holds a box that does not belong there",
    ),
    (
        Key::ServiceRecoveryHeaderTooLarge,
        "its header is far larger than any recording writes",
    ),
    (
        Key::ServiceRecoveryOutOfSequence,
        "its number does not follow the previous fragment",
    ),
    (
        Key::ServiceRecoveryUnknownTrack,
        "it names a track the file does not declare",
    ),
    (
        Key::ServiceRecoveryMalformedHeader,
        "its header is malformed",
    ),
    (
        Key::ServiceRecoveryDataLayout,
        "its sample data does not match its header",
    ),
    (
        Key::ServiceRecoveryChecksum,
        "its content does not match the checksum its journal recorded",
    ),
    // The preview, scenes and sources.
    (
        Key::ServiceTheGraphicsDeviceWasResetThe,
        "The graphics device was reset; the capture is being opened again.",
    ),
    (
        Key::ServiceThePreviewCouldNotStart,
        "The preview could not start.",
    ),
    (
        Key::ServiceThePreviewCouldNotBeDrawn,
        "The preview could not be drawn.",
    ),
    (
        Key::ServiceTheSceneCouldNotBeLaid,
        "The scene could not be laid out.",
    ),
    (
        Key::ServiceTheTransitionCouldNotBeDrawn,
        "The transition could not be drawn.",
    ),
    (
        Key::ServiceTheFiltersCouldNotBeDrawn,
        "The filters could not be drawn.",
    ),
    (
        Key::ServiceTheMaskImageCouldNotBe,
        "The mask image could not be read.",
    ),
    (
        Key::ServiceThisSourceHasNotSentA,
        "This source has not sent a picture yet.",
    ),
    (
        Key::ServiceChooseACameraOrCaptureCard,
        "Choose a camera or capture card.",
    ),
    (Key::ServiceChooseAnImageFile, "Choose an image file."),
    (Key::ServiceChooseADisplay, "Choose a display."),
    (Key::ServiceChooseAWindow, "Choose a window."),
    (Key::ServiceTextIsNotDrawnYet, "Text is not drawn yet."),
    (
        Key::ServiceTheChatWidgetIsNotDrawn,
        "The chat widget is not drawn on the canvas yet.",
    ),
    (
        Key::ServiceTheAlertWidgetIsNotDrawn,
        "The alert widget is not drawn on the canvas yet.",
    ),
    (
        Key::ServiceTheSourceStoppedBeforeItWas,
        "The source stopped before it was ready.",
    ),
    (
        Key::ServiceTheCaptureDeliveredFramesThePreview,
        "The capture delivered frames the preview cannot draw.",
    ),
    (
        Key::ServiceTheSourceCouldNotBeOpened,
        "The source could not be opened.",
    ),
    (
        Key::ServiceTheDisplaysCouldNotBeListed,
        "The displays could not be listed.",
    ),
    (
        Key::ServiceThisDisplayIsNotConnected,
        "This display is not connected.",
    ),
    (
        Key::ServiceTheDisplayCouldNotBeCaptured,
        "The display could not be captured.",
    ),
    (
        Key::ServicePortalChooseAScreen,
        "Choose a screen…",
    ),
    (
        Key::ServicePortalChooseAWindow,
        "Choose a window…",
    ),
    (
        Key::ServiceChosenScreen,
        "Chosen screen {count}",
    ),
    (
        Key::ServiceChosenWindow,
        "Chosen window {count}",
    ),
    (
        Key::ServiceNoDesktopSession,
        "The screen cannot be captured: Open Record does not run in a desktop session.",
    ),
    (
        Key::ServiceNoCapturePortal,
        "The screen cannot be captured: this Wayland desktop has no screen capture portal. Install xdg-desktop-portal and the portal made for this desktop.",
    ),
    (
        Key::ServiceNoPipeWire,
        "The screen cannot be captured: PipeWire is not installed.",
    ),
    (
        Key::ServiceNoXServer,
        "The screen cannot be captured: the X server does not answer.",
    ),
    (
        Key::ServiceXDesktopColours,
        "The screen cannot be captured: this X11 desktop does not use 24-bit colours.",
    ),
    (
        Key::ServiceMacosKeepsFromRecordingTheScreen,
        "Open Record may not record the screen yet. Allow it in System Settings, Privacy & Security, then open it again.",
    ),
    (
        Key::ServiceTheSystemDoesNotAllowDisplays,
        "The system does not allow displays to be captured.",
    ),
    (
        Key::ServiceTheDisplayIsNoLongerAvailable,
        "The display is no longer available.",
    ),
    (
        Key::ServiceTheWindowsCouldNotBeListed,
        "The windows could not be listed.",
    ),
    (Key::ServiceThisWindowIsNotOpen, "This window is not open."),
    (
        Key::ServiceTheWindowCouldNotBeCaptured,
        "The window could not be captured.",
    ),
    (
        Key::ServiceTheSystemDoesNotAllowWindows,
        "The system does not allow windows to be captured.",
    ),
    (
        Key::ServiceThisVersionOfWindowsDoesNot,
        "This system does not allow this window to be captured.",
    ),
    (Key::ServiceTheWindowWasClosed, "The window was closed."),
    (
        Key::ServiceThisBuildCannotCapturePartOf,
        "This build cannot capture part of a display.",
    ),
    (
        Key::ServiceTheChosenPartDoesNotFit,
        "The chosen part does not fit the display.",
    ),
    (
        Key::ServiceWaitingForTheFirstFrame,
        "Waiting for the first frame.",
    ),
    (
        Key::ServiceSkewedItemsAreNotDrawnYet,
        "Skewed items are not drawn yet.",
    ),
    (
        Key::ServiceItemsCutByANestedScene,
        "Items cut by a nested scene's edges are not drawn yet.",
    ),
    (
        Key::ServiceThePictureOfTheDisplayCould,
        "The picture of the display could not be shown.",
    ),
    (
        Key::ServiceTheDisplaysCouldNotBePlaced,
        "The displays could not be placed.",
    ),
    (
        Key::ServiceNoPictureOfTheDisplayCould,
        "No picture of the display could be taken.",
    ),
    (
        Key::ServiceTheDisplayIsNotConnected,
        "The display is not connected.",
    ),
    (
        Key::ServiceScreenCaptureIsNotAllowedFor,
        "Screen capture is not allowed for Open Record.",
    ),
    (
        Key::ServiceTheSlideshowFolderCouldNotBe,
        "The slideshow folder could not be opened.",
    ),
    (
        Key::ServiceChooseTheSlideshowFolderNotA,
        "Choose the slideshow's folder, not a file.",
    ),
    (
        Key::ServiceTheSlideshowFolderCouldNotBeRead,
        "The slideshow folder could not be read.",
    ),
    (
        Key::ServiceTheSlideshowFolderHoldsNoPng,
        "The slideshow folder holds no PNG, JPEG, BMP, GIF or WebP image.",
    ),
    (
        Key::ServiceTheSlideshowFolderHoldsImagesAt,
        "The slideshow folder holds {count} images; at most {most} are shown.",
    ),
    (
        Key::ServiceTheImageIsTooLargeAt,
        "The image is too large: at most {side} pixels a side and {area} megapixels.",
    ),
    (
        Key::ServiceTheImageFileCouldNotBe,
        "The image file could not be opened.",
    ),
    (
        Key::ServiceChooseAFileNotAFolder,
        "Choose a file, not a folder.",
    ),
    (
        Key::ServiceTheImageFileIsLargerThan,
        "The image file is larger than {size} MiB.",
    ),
    (
        Key::ServiceChooseAPngJpegBmpGif,
        "Choose a PNG, JPEG, BMP, GIF or WebP image.",
    ),
    (Key::ServiceTheImageIsTooLarge, "The image is too large."),
    (
        Key::ServiceTheImageFileCouldNotBeRead,
        "The image file could not be read.",
    ),
    (
        Key::ServiceTheImageFileIsDamagedOr,
        "The image file is damaged or not an image.",
    ),
    (
        Key::ServiceTheVideoFileIsMissing,
        "The video file is missing.",
    ),
    (
        Key::ServiceThisIsAFolderNotA,
        "This is a folder, not a video file.",
    ),
    (
        Key::ServiceTheVideoCouldNotBeOpened,
        "The video could not be opened.",
    ),
    (
        Key::ServiceMediaFoundationIsNotAvailableOn,
        "Media Foundation is not available on this system.",
    ),
    (
        Key::ServiceTheVideoFileCannotBeRead,
        "The video file cannot be read: access is denied.",
    ),
    (
        Key::ServiceTheVideoFileIsInUse,
        "The video file is in use by another program.",
    ),
    (
        Key::ServiceWindowsCannotReadThisKindOf,
        "This system cannot read this kind of file.",
    ),
    (
        Key::ServiceThisComputerCannotReadThisKindOf,
        "This computer cannot read this kind of file.",
    ),
    (
        Key::ServiceTheVideoFileCouldNotBe,
        "The video file could not be opened.",
    ),
    (
        Key::ServiceWindowsHasNoDecoderForThis,
        "This system has no decoder for this video's format ({name}).",
    ),
    (
        Key::ServiceThisComputerHasNoDecoderForThis,
        "This computer has no decoder for this video's format ({name}).",
    ),
    (
        Key::ServiceWindowsHasNoDecoderForThisVideo,
        "This system has no decoder for this video's format.",
    ),
    (
        Key::ServiceThisComputerHasNoDecoderForThisVideo,
        "This computer has no decoder for this video's format.",
    ),
    (Key::ServiceThisFileHasNoVideo, "This file has no video."),
    (
        Key::ServiceTheVideoFileCouldNotBeRead,
        "The video file could not be read.",
    ),
    (
        Key::ServiceTheVideoFileCannotBeReadFrom,
        "The video file cannot be read from there.",
    ),
    (
        Key::ServiceAPictureOfTheVideoCould,
        "A picture of the video could not be read.",
    ),
    (
        Key::ServiceThatDisplayIsNotConnected,
        "That display is not connected.",
    ),
    (
        Key::ServiceThatCanvasNoLongerExists,
        "That canvas no longer exists.",
    ),
    (
        Key::ServiceThatCanvasIsTurnedOff,
        "That canvas is turned off.",
    ),
    (
        Key::ServiceThatSceneNoLongerExists,
        "That scene no longer exists.",
    ),
    (Key::ServiceStudioModeIsOff, "studio mode is off"),
    (
        Key::ServiceInStudioModeTheProgramChanges,
        "in studio mode the Program changes only through a transition",
    ),
    (Key::ServiceSceneDoesNotExist, "scene {id} does not exist"),
    // Cameras and capture cards.
    (
        Key::ServiceTheRequestedSizeIsEmpty,
        "The requested size is empty.",
    ),
    (
        Key::ServiceTheRequestedFrameRateIsNot,
        "The requested frame rate is not valid.",
    ),
    (
        Key::ServiceTheDeviceListsNoVideoModes,
        "The device lists no video modes.",
    ),
    (
        Key::ServiceTheDeviceOnlyOffersFormatsOpen,
        "The device only offers formats Open Record cannot read.",
    ),
    (
        Key::ServiceTheDeviceDoesNotOfferThe,
        "The device does not offer the {format} format.",
    ),
    (
        Key::ServiceTheDeviceDoesNotOffer,
        "The device does not offer {size}.",
    ),
    (
        Key::ServiceTheDeviceOffersNoModeAt,
        "The device offers no mode at {rate} frames per second that fits the request.",
    ),
    // The virtual camera.
    (Key::ServiceEnterAName, "Enter a name."),
    (
        Key::ServiceUseAtMost64Characters,
        "Use at most 64 characters.",
    ),
    (
        Key::ServiceRemoveControlCharacters,
        "Remove control characters.",
    ),
    (
        Key::ServiceWindowsDidNotGetPermissionSo,
        "Windows did not get permission, so nothing changed.",
    ),
    (
        Key::ServiceThisBuildOfOpenRecordHas,
        "This build of Open Record has no camera component.",
    ),
    (
        Key::ServiceAnAppIsUsingTheCamera,
        "An app is using the camera. Close camera apps and try again.",
    ),
    (
        Key::ServiceCouldNotSaveTheName,
        "Could not save the name: {error}",
    ),
    (Key::ServiceVirtualCamera, "virtual camera: {reason}"),
    (
        Key::ServiceVirtualCameraFeed,
        "virtual camera feed: {reason}",
    ),
    (
        Key::ServiceTheProgramStoppedSendingPicturesTo,
        "The program stopped sending pictures to the camera.",
    ),
    (
        Key::ServiceTheCameraAskedForAPicture,
        "The camera asked for a picture with no size or rate.",
    ),
    (
        Key::ServiceTheProgramHasNoPictureFor,
        "The program has no picture for the camera.",
    ),
    // The audio routing and its devices.
    (
        Key::ServiceCannotStoreTheAudioRouting,
        "cannot store the audio routing: {error}",
    ),
    (
        Key::ServiceTheAudioEngineRefusedTheRouting,
        "the audio engine refused the routing: {error}",
    ),
    (Key::ServiceDoesNotExist, "{node} does not exist"),
    (
        Key::ServiceAtMostPresetsAreAllowed,
        "at most {max} presets are allowed",
    ),
    (Key::ServiceInvalidPresetName, "invalid preset name"),
    (
        Key::ServiceCannotReadThePreset,
        "cannot read the preset: {error}",
    ),
    (
        Key::ServiceThePresetIsNotAValid,
        "the preset is not a valid routing ({count} issues)",
    ),
    (
        Key::ServiceTheEffectPresetHasNoEffect,
        "the effect preset has no effect, too many, or a value out of range",
    ),
    (
        Key::ServiceAChainHoldsAtMostEffects,
        "a chain holds at most {max} effects",
    ),
    (
        Key::ServiceThereIsNoEffectTheChain,
        "there is no effect {number} (the chain holds {count})",
    ),
    (
        Key::ServiceAtMostNodesMayCarryEffects,
        "at most {max} nodes may carry effects",
    ),
    (
        Key::ServiceCannotBeMonitored,
        "{name} cannot be monitored: {reason}",
    ),
    (
        Key::ServiceThereIsNothingToPaste,
        "there is nothing to paste",
    ),
    (
        Key::ServiceANodeCannotFeedItself,
        "a node cannot feed itself",
    ),
    (
        Key::ServiceAnInputDoesNotReceiveSignal,
        "an input does not receive signal",
    ),
    (
        Key::ServiceAlreadyJoinsTheseNodes,
        "{link} already joins these nodes; duplicate it to read the source at another point",
    ),
    (
        Key::ServiceAlreadyReadsThatPoint,
        "{link} already reads the source at that point",
    ),
    (
        Key::ServiceEveryPointIsRead,
        "the links between these nodes already read the source at every point",
    ),
    (
        Key::ServiceThisLinkWouldMakeAFeedback,
        "this link would make a feedback loop",
    ),
    (
        Key::ServiceARecordingTakesTracksOnly,
        "a recording takes tracks only: send this sound to a track first",
    ),
    (
        Key::ServiceAChannelTakesATrackOrABus,
        "a channel takes a track or a bus: send this sound to a track first",
    ),
    (
        Key::ServiceAChannelCannotCarryAMonitoring,
        "a channel cannot carry a monitoring bus or a device output",
    ),
    (
        Key::ServiceAChannelCarriesTwoAudioChannels,
        "a channel carries two audio channels at most",
    ),
    (
        Key::ServiceTheseTwoAreAlreadyWired,
        "these two are already wired",
    ),
    (
        Key::ServiceTheseTwoAreNotWired,
        "these two are not wired",
    ),
    (
        Key::ServiceARecordingKeepsAtLeastOneTrack,
        "a recording keeps at least one track",
    ),
    (
        Key::ServiceAChannelAlwaysCarriesOneSound,
        "a channel always carries one sound: wire another track to it to replace this one",
    ),
    (
        Key::ServiceAtMostChannelsCarryTheirOwn,
        "at most {limit} channels carry a sound of their own",
    ),
    (
        Key::ServiceTheGainMustBeFromSilence,
        "the gain must be from silence to +24 dB",
    ),
    (Key::ServiceAlwaysHasAColour, "{node} always has a colour"),
    (Key::ServiceHasNoFaderToMute, "{node} has no fader to mute"),
    (Key::ServiceNothingIsSelected, "nothing is selected"),
    (Key::ServiceIsNotAnAuxBus, "{bus} is not an Aux bus"),
    (Key::ServiceIsNotASend, "{link} is not a send"),
    (
        Key::ServiceAudioDevicesAreNotSupported,
        "audio devices are not supported: {what}",
    ),
    (
        Key::ServiceAudioEndpointNotFound,
        "audio endpoint not found",
    ),
    (
        Key::ServiceSeveralAudioEndpointsShareTheRemembered,
        "several audio endpoints share the remembered name",
    ),
    (
        Key::ServiceUnsupportedAudioFormat,
        "unsupported audio format: {format}",
    ),
    (Key::ServiceAudioDeviceLost, "audio device lost"),
    (Key::ServiceAudioEngineStopped, "audio engine stopped"),
    (
        Key::ServiceTheMonitorWouldFeedBack,
        "the monitor would feed back: {reason}",
    ),
    (
        Key::ServiceThisDeviceDoesNotReportThe,
        "this device does not report the buffer sizes it accepts; its default is used",
    ),
    (
        Key::ServiceThisDeviceReportsBufferSizesThat,
        "this device reports buffer sizes that cannot be used",
    ),
    (
        Key::ServiceThisInputIsNoLongerIn,
        "this input is no longer in the audio routing",
    ),
    (
        Key::ServiceSafeModeTheSavedAudioRouting,
        "Safe mode: the saved audio routing is not opened in this session.",
    ),
    (
        Key::ServiceTheAudioRoutingCouldNotBe,
        "The audio routing could not be loaded or saved: see the log.",
    ),
    (
        Key::ServiceTheLowestStreamBitrateMustBe,
        "The lowest stream bitrate must be from 25 to 100 %.",
    ),
    // Signing in to a platform.
    (
        Key::ServiceTheSignInConfigurationIsInvalid,
        "the sign-in configuration is invalid: {what}",
    ),
    (
        Key::ServiceTheSignInListenerCouldNot,
        "the sign-in listener could not be opened on the loopback interface",
    ),
    (Key::ServiceTheSignInTimedOut, "the sign-in timed out"),
    (
        Key::ServiceTheSignInWasCancelled,
        "the sign-in was cancelled",
    ),
    (
        Key::ServiceTheSignInReplyCouldNot,
        "the sign-in reply could not be verified",
    ),
    (
        Key::ServiceTheSignInReplyCarriedNo,
        "the sign-in reply carried no authorization code",
    ),
    (
        Key::ServiceThePlatformRefusedTheSignIn,
        "the platform refused the sign-in ({code})",
    ),
    (
        Key::ServiceThePlatformRefusedTheRequest,
        "the platform refused the request ({code})",
    ),
    (
        Key::ServiceThePlatformAnsweredWithHttpStatus,
        "the platform answered with HTTP status {status}",
    ),
    (
        Key::ServiceThePlatformAnswerCouldNotBe,
        "the platform's answer could not be read",
    ),
    (
        Key::ServiceThePlatformCouldNotBeReached,
        "the platform could not be reached",
    ),
    (
        Key::ServiceSigningInToThisPlatformIs,
        "signing in to this platform is not available right now; try again later",
    ),
    (
        Key::ServiceNoAccountIsLinkedToThis,
        "no account is linked to this destination",
    ),
    (
        Key::ServiceTheSignInHasExpiredOr,
        "the sign-in has expired or was revoked; sign in again",
    ),
    (
        Key::ServiceThePlatformGaveNoWayTo,
        "the platform gave no way to renew this sign-in; it lasts until it expires",
    ),
    (
        Key::ServiceSecureCredentialStorageFailed,
        "secure credential storage failed",
    ),
    (
        Key::ServiceNoSecretService,
        "secure credential storage is unavailable: no Secret Service, such as GNOME Keyring or KWallet, answers in this session",
    ),
    (
        Key::ServiceTheSystemRandomSourceFailed,
        "the system's random source failed",
    ),
    // Files of scenes.
    // Updates and plugins.
    (
        Key::ServiceARecordingIsRunningStopIt,
        "a recording is running. Stop it, then update",
    ),
    (
        Key::ServiceAStreamIsRunningEndIt,
        "a stream is running. End it, then update",
    ),
    (
        Key::ServiceCannotListTheReleasesOnGithub,
        "cannot list the releases on GitHub: {reason}",
    ),
    (
        Key::ServiceCannotStartTheInstaller,
        "cannot start the installer: {reason}",
    ),
    (
        Key::ServiceThePackageIsNotSignedBy,
        "The package is not signed by a trusted key.",
    ),
    (
        Key::ServiceThePackageIsDamagedOrWas,
        "The package is damaged or was changed.",
    ),
    (
        Key::ServiceThePackageIsNotAValid,
        "The package is not a valid Open Record plugin.",
    ),
    (
        Key::ServiceThisPluginNeedsADifferentVersion,
        "This plugin needs a different version of Open Record.",
    ),
    (
        Key::ServiceThisPluginDoesNotRunOn,
        "This plugin does not run on this system.",
    ),
    (
        Key::ServiceThePluginNeedsPermissionsThatWere,
        "The plugin needs permissions that were not granted.",
    ),
    (
        Key::ServiceNoSuchPluginIsInstalled,
        "No such plugin is installed.",
    ),
    (
        Key::ServicePluginsCouldNotBeReadOr,
        "Plugins could not be read or written.",
    ),
    // Free space, canvases, more sources and the virtual camera.
    (
        Key::ServiceTooLittleFreeSpaceToRecord,
        "Too little free space to record: free some space, choose another folder, or lower the \
         stop level in Settings.",
    ),
    (
        Key::ServiceDiskSpaceIsLowTheRecording,
        "Disk space is low: the recording stops before the disk is full.",
    ),
    (
        Key::ServiceFreeSpaceFellUnderTheStopLevelSo,
        "Free space fell under the stop level, so the recording stopped; the file was kept.",
    ),
    (
        Key::ServiceNoMobileCanvasIsOnTurn,
        "No Mobile canvas is on: turn one on in Settings > Video, or record another canvas.",
    ),
    (
        Key::ServiceNoPcCanvasIsOnTurn,
        "No PC canvas is on: turn one on in Settings > Video, or record another canvas.",
    ),
    (
        Key::ServiceDoesNotTakeSoundChooseMp4,
        "{container} does not take {codec} sound: choose {formats}, another codec in Settings > \
         Audio, or no track.",
    ),
    (Key::ServiceMp4OrMkv, "MP4 or MKV"),
    (Key::ServiceMp4MkvOrWebm, "MP4, MKV or WebM"),
    (
        Key::ServiceThereIsNotEnoughFreeSpace,
        "There is not enough free space for the emergency reserve.",
    ),
    (
        Key::ServiceTheEmergencyReserveCouldNotBe,
        "The emergency reserve could not be written or removed.",
    ),
    (
        Key::ServiceChoosingAFolderForTheDelay,
        "Choosing a folder for the delay is not available in this build.",
    ),
    (
        Key::ServiceThisPermissionCannotBeAskedFor,
        "This permission cannot be asked for here.",
    ),
    (
        Key::ServiceThePermissionRequestFailed,
        "The permission request failed.",
    ),
    (
        Key::ServiceTooManyAlertsAreWaitingTo,
        "Too many alerts are waiting to be shown.",
    ),
    (
        Key::ServiceThisAlertWidgetIsNotIn,
        "This alert widget is not in the scenes.",
    ),
    (
        Key::ServiceTheCouldNotBeListed,
        "The {what} could not be listed.",
    ),
    (
        Key::ServiceTheChatWidgetCouldNotBe,
        "The chat widget could not be drawn.",
    ),
    (
        Key::ServiceThisBuildCannotCaptureCamerasOr,
        "This build cannot capture cameras or capture cards.",
    ),
    (
        Key::ServiceAddVideosToThePlaylist,
        "Add videos to the playlist.",
    ),
    (
        Key::ServiceVideoFilesAreNotPlayedIn,
        "Video files are not played in this build.",
    ),
    (
        Key::ServiceThePlaylistCouldNotBeOpened,
        "The playlist could not be opened.",
    ),
    (
        Key::ServiceThisVideoHasNoPicture,
        "This video has no picture.",
    ),
    (
        Key::ServiceThisVideoIsLargerThan3840,
        "This video is larger than 3840 × 2160.",
    ),
    (
        Key::ServiceConnectingToTheAddress,
        "Connecting to the address.",
    ),
    (
        Key::ServiceTheAddressCouldNotBeOpened,
        "The address could not be opened.",
    ),
    (
        Key::ServiceTheStreamEnded,
        "The stream ended.",
    ),
    (
        Key::ServiceTypeTheAddressOfTheStream,
        "Type the address of the stream.",
    ),
    (
        Key::ServiceNetworkStreamsAreNotPlayedIn,
        "Network streams are not played in this build.",
    ),
    (
        Key::ServiceWindowsCannotReadWhatThis,
        "This system cannot read what this address sends.",
    ),
    (
        Key::ServiceThisComputerCannotReadWhatThisAddress,
        "This computer cannot read what this address sends.",
    ),
    (
        Key::ServiceChooseTheSlideshowImages,
        "Choose the slideshow's images.",
    ),
    (
        Key::ServiceSlideshowFoldersAreNotReadIn,
        "Slideshow folders are not read in this build.",
    ),
    (
        Key::ServiceTheSlideshowFolderHoldsNoImage,
        "The slideshow folder holds no image.",
    ),
    (
        Key::ServiceTheImageCouldNotBeDecoded,
        "The image could not be decoded.",
    ),
    (
        Key::ServiceTheImageWasNotDecodedInto,
        "The image was not decoded into memory.",
    ),
    (
        Key::ServiceTheImageWasDecodedIntoA,
        "The image was decoded into a format slideshows cannot show.",
    ),
    (
        Key::ServiceTheDecodedImageIsIncomplete,
        "The decoded image is incomplete.",
    ),
    (Key::ServiceTheImageIsEmpty, "The image is empty."),
    (Key::ServiceChooseAVideoFile, "Choose a video file."),
    (
        Key::ServiceTheCameraOrCaptureCardIs,
        "The camera or capture card is not connected.",
    ),
    (
        Key::ServiceAnotherApplicationIsUsingTheCamera,
        "Another application is using the camera or capture card.",
    ),
    (
        Key::ServiceCameraAccessIsTurnedOffIn,
        "Camera access is turned off in the system's privacy settings.",
    ),
    (
        Key::ServiceTheDeviceOffersNoFormatThe,
        "The device offers no format the source can use.",
    ),
    (
        Key::ServiceTheDeviceCouldNotBeOpened,
        "The device could not be opened after several tries.",
    ),
    (
        Key::ServiceTheCameraOrCaptureCardStopped,
        "The camera or capture card stopped; it is being opened again.",
    ),
    (
        Key::ServiceTheCameraOrCaptureCardCould,
        "The camera or capture card could not be opened.",
    ),
    (
        Key::ServiceTheStingerFolderCouldNotBe,
        "The stinger folder could not be opened.",
    ),
    (
        Key::ServiceChooseTheFolderOfTheStinger,
        "Choose the folder of the stinger's frames, not a file.",
    ),
    (
        Key::ServiceTheStingerFolderCouldNotBeRead,
        "The stinger folder could not be read.",
    ),
    (
        Key::ServiceTheStingerFolderHoldsNoPng,
        "The stinger folder holds no PNG, JPEG, BMP, GIF or WebP frame.",
    ),
    (
        Key::ServiceTheStingerHasFramesAtMost,
        "The stinger has {count} frames; at most {most} are played.",
    ),
    (
        Key::ServiceStingerFrameIsXPixelsAnd,
        "Stinger frame {number} is {width} x {height} pixels and the first one {first}: every \
         frame must have the same size.",
    ),
    (
        Key::ServiceTheStingerFramesOfPixelsWould,
        "The stinger's {count} frames of {size} pixels would take {memory} MiB of memory; at \
         most {most} MiB.",
    ),
    (
        Key::ServiceChooseTheFolderOfTheStingerFrames,
        "choose the folder of the stinger's frames",
    ),
    (
        Key::ServiceThisOperatingSystemHasNoSupported,
        "This operating system has no supported virtual camera.",
    ),
    (
        Key::ServiceOnLinuxTheCameraIsA,
        "On Linux the camera is a v4l2loopback device, which is loaded outside Open Record.",
    ),
    (
        Key::ServiceV4l2loopbackIsNotLoaded,
        "The v4l2loopback module is not loaded. Install v4l2loopback, then load it with: sudo \
         modprobe v4l2loopback exclusive_caps=1 card_label=\"Open Record\"",
    ),
    (
        Key::ServiceV4l2loopbackHasNoDevice,
        "The v4l2loopback module is loaded but has no device. Unload it with: sudo modprobe -r v4l2loopback, \
         then load it with: sudo modprobe v4l2loopback exclusive_caps=1 card_label=\"Open Record\"",
    ),
    (
        Key::ServiceThisAccountMayNotWriteTo,
        "this account may not write to {name}: the administrator of this computer can allow it",
    ),
    (
        Key::ServiceMacosTakesASignedCamera,
        "Open Record has no virtual camera on macOS: macOS accepts one only from an app signed \
         with a paid Apple developer account, which Open Record does not have.",
    ),
    (
        Key::ServiceTheStoreCopyHasNoCamera,
        "The Microsoft Store version has no virtual camera: Windows takes one only from an \
         installer. The version from openrecord.studio has it.",
    ),
    (
        Key::ServiceTheVirtualCameraNeedsWindows11,
        "The virtual camera needs Windows 11, build 22000 or later.",
    ),
    (
        Key::ServiceTheCameraIsNotInstalledYet,
        "The camera is not installed yet.",
    ),
    (
        Key::ServiceTheCameraComponentIsMissingInstall,
        "The camera component is missing. Install it again.",
    ),
    (
        Key::ServiceThisWindowsAccountIsNotSet,
        "This Windows account is not set up for the camera yet.",
    ),
    (
        Key::ServiceThisWindowsAccountCannotBeIdentified,
        "This Windows account cannot be identified.",
    ),
    (
        Key::ServiceMediaFoundationVirtualCamerasAreNot,
        "Media Foundation virtual cameras are not available on this edition of Windows \
         ({detail}). Windows N editions need the Media Feature Pack.",
    ),
    (
        Key::ServiceWindowsDeniedCameraAccessTurnOn,
        "Windows denied camera access. Turn on \"Let desktop apps access your camera\" in \
         Settings > Privacy & security > Camera.",
    ),
    (
        Key::ServiceTheVirtualCameraNeeds64Bit,
        "The virtual camera needs 64-bit Windows 11.",
    ),
    (
        Key::ServiceOpenRecordCouldNotAskWindows,
        "Open Record could not ask Windows for permission.",
    ),
    (
        Key::ServiceTheCameraComponentOfThisBuild,
        "The camera component of this build does not work on this PC.",
    ),
    (
        Key::ServiceThisWindowsAccountCannotBeGiven,
        "This Windows account cannot be given the camera.",
    ),
    (
        Key::ServiceTheListeningDeviceDidNotStart,
        "The listening device did not start.",
    ),
    (
        Key::ServiceNoListeningDeviceWasFound,
        "No listening device was found.",
    ),
    (
        Key::ServiceTheListeningDeviceCouldNotBeOpened,
        "The listening device could not be opened.",
    ),
    (
        Key::ServiceTheSoundOfThisVideoStopped,
        "The sound of this video stopped.",
    ),
    (
        Key::ServiceOpenRecordCannotPlaySoundOn,
        "Open Record cannot play sound on this system yet.",
    ),
    (
        Key::ServiceAPictureOfThisVideoCould,
        "A picture of this video could not be read.",
    ),
    (
        Key::ServiceThisPictureCouldNotBeRead,
        "This picture could not be read.",
    ),
    (
        Key::ServiceOpenRecordCannotPlayVideosOn,
        "Open Record cannot play videos on this system yet.",
    ),
    (
        Key::ServiceClipsNeedMobile,
        "Clips of the Mobile canvas need it turned on in Settings > Video.",
    ),
    (
        Key::ServiceClipOneCanvas,
        "Only one of the two canvases was saved. {reason}",
    ),
    (
        Key::ServiceClipsNoDisk,
        "Clips cannot be kept on the disk here: they stay in memory.",
    ),
    (
        Key::ServiceClipsDiskFailed,
        "The file of the clips could not be made: they stay in memory.",
    ),
    (
        Key::ServiceClipsDiskFull,
        "The disk is full: clips stay in memory.",
    ),
    (
        Key::ServiceClipsNoFolder,
        "The folder of Instant Delay cannot be used: clips stay in memory. Choose another one on the Instant Delay page of Settings.",
    ),
    (
        Key::ServiceClipsNeedGbOnDisk,
        "Clips need {needed} GB on disk and {available} GB are free: they stay in memory.",
    ),
    (
        Key::ServiceClipsNeedAnEncoder,
        "Clips without a recording need an H.264 encoder on the graphics card.",
    ),
    (
        Key::ServiceClipsCouldNotStart,
        "Clips could not start.",
    ),
];
