//! The English table of the Settings pages moved onto the catalog after
//! the Recording page: the rail, General, Advanced, Privacy, Updates and
//! the pages that follow. Same rules as `english.rs`.

use super::Key;

/// The keys of the other Settings pages with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // Settings: the rail and the categories.
    (Key::SettingsRail, "Settings categories"),
    (Key::CategoryGeneral, "General"),
    (Key::CategoryGeneralSummary, "Language, startup and notifications."),
    (Key::CategoryAppearance, "Appearance"),
    (
        Key::CategoryAppearanceSummary,
        "Theme, glass and preview canvases.",
    ),
    (Key::CategoryAccounts, "Accounts"),
    (
        Key::CategoryAccountsSummary,
        "Platform accounts you sign in to.",
    ),
    (Key::CategoryDestinations, "Destinations"),
    (
        Key::CategoryDestinationsSummary,
        "Where you stream, with servers and keys.",
    ),
    (Key::CategoryOutput, "Output"),
    (
        Key::CategoryOutputSummary,
        "Encoders, bitrate and keyframes.",
    ),
    (
        Key::CategoryRecordingSummary,
        "Containers, file names, folders and splitting.",
    ),
    (Key::CategoryRecovery, "Recovery"),
    (Key::CategoryRecoverySummary, "Unfinished recordings and how recordings are kept safe."),
    (Key::CategoryVideo, "Video"),
    (Key::CategoryVideoSummary, "Canvases, resolutions and frame rates."),
    (Key::CategoryAudio, "Audio"),
    (
        Key::CategoryAudioSummary,
        "Devices, tracks, routing and monitoring.",
    ),
    (Key::CategoryVirtualCamera, "Virtual camera"),
    (
        Key::CategoryVirtualCameraSummary,
        "The webcam other apps can use, and its name.",
    ),
    (Key::CategoryHotkeys, "Hotkeys"),
    (Key::CategoryHotkeysSummary, "Global and in-app shortcuts."),
    (Key::CategoryAdvanced, "Advanced"),
    (Key::CategoryAdvancedSummary, "This computer, settings backup and adaptive resources."),
    (Key::CategoryPrivacy, "Privacy"),
    (Key::CategoryPrivacySummary, "What is sent, what is kept, and telemetry."),
    (Key::CategoryUpdates, "Updates"),
    (
        Key::CategoryUpdatesSummary,
        "Looking for a newer version of Open Record.",
    ),
    // Settings > General.
    (Key::PageThisBuild, "This build"),
    (Key::PageVersion, "Open Record {version}"),
    (Key::GeneralAtStartup, "At startup"),
    (
        Key::GeneralRecovery,
        "Open Record looks for recordings cut short and offers to repair them; the \
         Recovery page says what it found.",
    ),
    (
        Key::GeneralRecoveryOff,
        "Open Record does not look for recordings cut short: that is turned off on the \
         Recovery page, where Scan now looks for them.",
    ),
    (
        Key::GeneralPrefsSaved,
        "The appearance and the other preferences are read from your settings folder.",
    ),
    (
        Key::GeneralPrefsMemory,
        "Preferences are not saved in this session, so Open Record starts with the \
         defaults.",
    ),
    // Settings > Privacy.
    (Key::PrivacySent, "Sent from this computer"),
    (Key::PrivacyKept, "Kept on this computer"),
    (
        Key::PrivacyNoTelemetry,
        "Open Record never sends what you record, stream or type. What it sends about \
         how it runs is listed below.",
    ),
    (
        Key::PrivacyUpdatesNever,
        "This build never looks for updates.",
    ),
    (
        Key::PrivacyUpdatesAtStartup,
        "When it starts, Open Record asks GitHub for its list of releases, with no account, \
         token or identifier. The General and Updates pages turn this off.",
    ),
    (
        Key::PrivacyUpdatesOnRequest,
        "Open Record does not look for updates when it starts; Check now on the Updates \
         page asks GitHub once, with no account, token or identifier.",
    ),
    (
        Key::PrivacyInstaller,
        "An installer is downloaded only when you press Update.",
    ),
    (
        Key::PrivacyStreams,
        "Streams go only to the channels you turn on, or only to your relay while it is \
         on, and only once you press Go Live; a stream key is sent only to its own \
         server.",
    ),
    (
        Key::PrivacySources,
        "Browser sources, network streams and network sounds connect by themselves to the \
         address they were given, when Open Record starts too: a picture while something \
         shows it, a sound while it is in the audio routing. Scenes you import can hold some.",
    ),
    (
        Key::PrivacyChat,
        "Opening the chat connects to the chat servers of the channels you turned on, \
         without your account; emote pictures are read from the platform only once you turn \
         them on.",
    ),
    (
        Key::PrivacyChatSignedIn,
        "Opening the chat connects to the chat servers of the channels you turned on, \
         signed in with the account you connected to a channel, if any; emote pictures \
         are read from the platform only once you turn them on.",
    ),
    (
        Key::PrivacyStreamTitles,
        "Once a stream you started runs, the title and category you saved for a channel \
         are sent to its platform, with the account connected to that channel.",
    ),
    (
        Key::PrivacySignIn,
        "Connect on the Accounts page opens the platform's sign-in in your browser; \
         Open Record then asks that platform for its access, and renews it when the chat \
         or a title sent at Go Live needs it.",
    ),
    (
        Key::PrivacyPlugins,
        "A plugin you turn on that runs as a program has your rights: it can use the \
         network, and Open Record does not control what it sends. One that runs in the \
         sandbox cannot use the network.",
    ),
    (
        Key::PrivacyDestinationsSaved,
        "Destinations are saved in destinations.json in your settings folder, stream \
         keys in the system credential store.",
    ),
    (Key::PrivacySignInsSaved, "Account sign-ins are kept in the system credential store."),
    (
        Key::PrivacyUploadSaved,
        "The upload speed and the relay are saved in upload.json in your settings \
         folder, the relay's key in the system credential store.",
    ),
    (
        Key::PrivacyDelayFile,
        "While Instant Delay runs, the delayed stream waits in a file in the folder of \
         the Instant Delay page; the file is deleted when the delay stops.",
    ),
    (
        Key::PrivacyDestinationsMemory,
        "Destinations and stream keys are lost when Open Record closes.",
    ),
    (
        Key::PrivacyPrefsSaved,
        "Preferences, such as the appearance and the recordings folder, are saved in \
         preferences.json in your settings folder.",
    ),
    (
        Key::PrivacyPrefsMemory,
        "Preferences reset when Open Record closes.",
    ),
    (
        Key::PrivacyScenesSaved,
        "Scenes are saved in the scene-collections folder, in your settings folder.",
    ),
    (
        Key::PrivacyScenesMemory,
        "Scenes are lost when Open Record closes.",
    ),
    (
        Key::PrivacyLayoutSaved,
        "The layout of the Production tab is saved in workspace.json in your settings \
         folder, unless that file could not be opened.",
    ),
    (
        Key::PrivacyRoutingSaved,
        "The audio routing is saved in audio-routing.json in your settings folder.",
    ),
    (
        Key::PrivacyRecordings,
        "Recordings go to the folder shown on the Recording page; a recovery journal is \
         written beside each one so that a recording cut short can be repaired.",
    ),
    (
        Key::PrivacyLibraryIndex,
        "The recordings library keeps the names, sizes and lengths of the recordings it listed \
         in library.json, in Open Record's data folder, so that it opens faster.",
    ),
    (
        Key::PrivacyKeysHidden,
        "Stream keys stay hidden until you press Show and are never copied.",
    ),
    (
        Key::PrivacyNoLogFile,
        "Logs go to standard output only: Open Record writes no log file.",
    ),
    (
        Key::PrivacyLater,
        "Data retention.",
    ),
    // Settings > Advanced.
    (
        Key::AdvancedFolderWindows,
        "Your settings folder is %LOCALAPPDATA%\\OpenRecord; the OPENRECORD_CONFIG_DIR \
         variable replaces it.",
    ),
    (
        Key::AdvancedFolderMacos,
        "Your settings folder is ~/Library/Application Support/OpenRecord; the \
         OPENRECORD_CONFIG_DIR variable replaces it.",
    ),
    (
        Key::AdvancedFolderXdg,
        "Your settings folder is $XDG_CONFIG_HOME/openrecord, or ~/.config/openrecord; the \
         OPENRECORD_CONFIG_DIR variable replaces it.",
    ),
    (
        Key::AdvancedLogs,
        "Logs go to standard output. RUST_LOG sets their level: info, and debug for Open \
         Record, when it is not set.",
    ),
    (
        Key::AdvancedNoConsole,
        "A Windows release build has no console, so its logs are not shown.",
    ),
    (
        Key::AdvancedChosen,
        "The capture and the encoder are chosen for this computer; the Output page says \
         which and holds the encoder's settings.",
    ),
    // Settings > Updates.
    (Key::UpdatesHow, "How updates come"),
    (
        Key::UpdatesAsksGithub,
        "Open Record asks GitHub for the list of its releases. The request carries no \
         account, token or identifier.",
    ),
    (
        Key::UpdatesInstaller,
        "Update downloads the installer, checks its SHA-256 against SHA256SUMS.txt of the \
         same release and starts it. Open Record closes, and the installer opens it again.",
    ),
    (
        Key::UpdatesNotSigned,
        "Releases are not signed yet: the checksum shows the file is the one the release \
         lists, not who published it.",
    ),
    (
        Key::UpdatesTestBuilds,
        "A test build, such as 1.0.0-rc.1, is offered only to someone who runs one.",
    ),
    (
        Key::UpdatesNotWhileRecording,
        "Nothing is installed while a recording runs.",
    ),
    (
        Key::UpdatesDownloadPage,
        "Download opens the release page; get the new version from there.",
    ),
    (
        Key::UpdatesNeverChecks,
        "This build does not look for updates: it is a development build, or its version is \
         not a release.",
    ),
    (
        Key::UpdatesNotSaved,
        "Could not save the update setting: {reason}.",
    ),
    (
        Key::UpdatesAtStartup,
        "Look for updates when Open Record starts",
    ),
    (
        Key::UpdatesAtStartupName,
        "Look for a newer version when Open Record starts",
    ),
    (
        Key::UpdatesAtStartupHelp,
        "Once per start, off the screen; a check that gets no answer shows nothing.",
    ),
    (Key::UpdatesCheckNow, "Check now"),
    (Key::UpdatesCheckNowName, "Look for a newer version now"),
    (Key::UpdatesUpdate, "Update"),
    (Key::UpdatesDownload, "Download"),
    (Key::UpdatesUpdateName, "Update Open Record {version}"),
    (Key::UpdatesDownloadName, "Download Open Record {version}"),
    // Settings > Accounts.
    (Key::AccountsPlatforms, "Platforms with sign-in"),
    (Key::AccountsNone, "No platform offers sign-in yet."),
    (Key::AccountsUnavailable, "Sign-in is not available yet."),
    (
        Key::AccountsNoneSetUp,
        "No platform is set up for sign-in: it needs an application of yours on the \
         platform, named in oauth-providers.json in your settings folder.",
    ),
    (Key::AccountsConnect, "Connect"),
    (Key::AccountsConnectName, "Connect {platform}"),
    (Key::AccountsNotYet, "Sign-in not available yet"),
    (Key::AccountsUseKeyButton, "Use a stream key"),
    (Key::AccountsUseKeyName, "Add {platform} with a stream key"),
    (Key::AccountsSignInOnly, "Sign-in only"),
    (Key::AccountsKind, "{category} · {auth}"),
    (
        Key::AccountsBrowserNote,
        "Connect opens the platform's sign-in page in your browser. The browser comes back to Open Record on this computer only, and the sign-in is kept in the system's credential store.",
    ),
    (
        Key::AccountsNotSetUp,
        "Sign-in is not set up for this platform",
    ),
    (
        Key::AccountsNoDestination,
        "Add a destination on this platform to connect an account to it.",
    ),
    (
        Key::AccountsWorking,
        "Checking…",
    ),
    (
        Key::AccountsReadFailed,
        "Could not read the destinations: {error}",
    ),
    (
        Key::AccountsLinked,
        "Account connected",
    ),
    (
        Key::AccountsLinkedScope,
        "Account connected, with access to {scope}",
    ),
    (
        Key::AccountsNotLinked,
        "No account connected",
    ),
    (
        Key::AccountsWaiting,
        "Waiting for the browser: finish the sign-in there.",
    ),
    (
        Key::AccountsCancelSignIn,
        "Cancel",
    ),
    (
        Key::AccountsCancelName,
        "Cancel the sign-in of {channel}",
    ),
    (
        Key::AccountsConnectChannel,
        "Connect an account to {channel} on {platform}",
    ),
    (
        Key::AccountsRefresh,
        "Refresh",
    ),
    (
        Key::AccountsRefreshName,
        "Refresh the sign-in of {channel}",
    ),
    (
        Key::AccountsDisconnect,
        "Disconnect",
    ),
    (
        Key::AccountsDisconnectName,
        "Disconnect the account of {channel} on {platform}",
    ),
    (
        Key::AccountsRefreshed,
        "The platform still accepts this sign-in.",
    ),
    (
        Key::AccountsNotRenewable,
        "The platform gave no way to renew this sign-in: the account stays connected until it expires or Open Record closes.",
    ),
    (
        Key::AccountsRelink,
        "The sign-in expired or was revoked: connect again.",
    ),
    (
        Key::AccountsRevoked,
        "Disconnected: the platform revoked Open Record's access.",
    ),
    (
        Key::AccountsForgottenHere,
        "Disconnected here. Also remove Open Record's access on {platform}'s own page.",
    ),
    (
        Key::AccountsSignInFailed,
        "The sign-in did not finish: {error}",
    ),
    (
        Key::AccountsRefreshFailed,
        "Could not refresh the sign-in: {error}",
    ),
    (
        Key::AccountsDisconnectFailed,
        "Could not disconnect: {error}",
    ),
    (
        Key::AccountsReadLinkFailed,
        "Could not read the account: {error}",
    ),
    (
        Key::AccountsChannelAdded,
        "{channel} is ready: it goes live with your next stream.",
    ),
    (
        Key::AccountsChannelUpdated,
        "{channel} was already there: its stream key is up to date.",
    ),
    (
        Key::AccountsCannotStream,
        "{platform} does not let this account go live yet. Finish setting up live streaming on {platform}, then connect again.",
    ),
    (
        Key::AccountsNoChannel,
        "This account has no channel on {platform}. Create one there, then connect again.",
    ),
    (Key::AccountsKeyPages, "Platforms with a key to copy"),
    (Key::AccountsOpenKeyPage, "Get the key"),
    (Key::AccountsOpenKeyPageName, "Get the {platform} stream key in the browser"),
    (
        Key::AccountsTikTokKey,
        "TikTok gives no key to other apps. Copy the server and key from its LIVE Center, if your account can use streaming software.",
    ),
    (
        Key::AccountsInstagramKey,
        "Instagram gives a new key for each live: on instagram.com, choose Create, then Live video.",
    ),
    // The platform catalog's words.
    (Key::PlatformGaming, "Gaming"),
    (Key::PlatformSocial, "Social"),
    (Key::PlatformVideo, "Video"),
    (Key::PlatformRegional, "Regional"),
    (Key::PlatformProfessional, "Professional"),
    (Key::PlatformSelfHosted, "Self-hosted"),
    (Key::AuthKeyOnly, "Stream key"),
    (Key::AuthEither, "Sign-in or stream key"),
    (Key::AuthOAuth, "Sign-in only: not available yet"),
    // Settings > Output, Recovery and the Audio page's facts.
    (
        Key::StatusNotWired,
        "Open Record was started without its services, so nothing can be read.",
    ),
    (Key::StatusChosen, "Chosen for this computer: {setup}"),
    (
        Key::StatusRecordingRuns,
        "A recording is running; its setup shows here once it ends.",
    ),
    (
        Key::StatusShared,
        "Go Live and Record share one capture and one video encoder for each canvas.",
    ),
    (
        Key::StatusSeparate,
        "Go Live and Record each have a capture and a video encoder of their own.",
    ),
    (Key::StatusNoInput, "No audio input yet."),
    (Key::StatusInputs, "Inputs: {names}."),
    (
        Key::StatusSilent,
        "Silent until their kind of capture is built: {names}.",
    ),
    (Key::StatusOneMix, "One channel has a mix of its own."),
    (
        Key::StatusMixes,
        "{count} channels have a mix of their own.",
    ),
    (
        Key::StatusMixer,
        "Faders, mute, solo, pan and effects are in the mixer of the Production tab.",
    ),
    (Key::StatusReadingRouting, "Reading the audio routing."),
    (
        Key::StatusReadingSetup,
        "Reading what this computer can record with.",
    ),
    (
        Key::StatusNotScanned,
        "Open Record has not looked for unfinished recordings yet.",
    ),
    (Key::StatusScanning, "Looking for unfinished recordings."),
    (
        Key::StatusScanFailed,
        "The last look for unfinished recordings failed: {reason}.",
    ),
    (Key::StatusNoneFound, "No recording needs attention."),
    (
        Key::StatusOneFound,
        "One recording needs attention; the notice at the top of the window opens the \
         report, unless you hid it.",
    ),
    (
        Key::StatusManyFound,
        "Recordings that need attention: {count}; the notice at the top of the window opens \
         the report, unless you hid it.",
    ),
    (
        Key::StatusRepairCopy,
        "A repair writes a copy; the original is removed only when you confirm.",
    ),
    (
        Key::StatusReserve,
        "While recording, {mib} MiB of the drive is held in reserve and given back before a \
         low-space stop; the levels are on the Recording page.",
    ),
    (
        Key::StatusRecoveryLater,
        "A folder of their own for repaired copies, how long dismissed recordings stay out \
         of the list, and a choice of the disk reserve.",
    ),
    (Key::RecoverySettingsScanSection, "Unfinished recordings"),
    (Key::RecoverySettingsScanNow, "Scan now"),
    (
        Key::RecoverySettingsScanNowName,
        "Look for unfinished recordings now",
    ),
    (Key::RecoverySettingsLookedNow, "Looked again just now."),
    (
        Key::RecoverySettingsScanRefused,
        "Could not look now: {reason}.",
    ),
    (
        Key::RecoverySettingsAtStartup,
        "Look for unfinished recordings at startup",
    ),
    (
        Key::RecoverySettingsAtStartupHelp,
        "When off, Open Record looks only when you choose Scan now. A change applies at the \
         next start.",
    ),
    (
        Key::RecoverySettingsNotSaved,
        "Could not save the recovery setting: {reason}.",
    ),
    (
        Key::RecoverySettingsKeptSafe,
        "How recordings are kept safe",
    ),
    (
        Key::RecoverySettingsCopyPlace,
        "A repaired copy is written next to its recording, with recovered added to its \
         name, as in clip.recovered.mp4.",
    ),
    (
        Key::RecoverySettingsNothingRemoved,
        "Nothing is removed on its own: originals, copies and dismissed recordings stay \
         until you remove them.",
    ),
    (
        Key::RecoverySettingsDismissed,
        "A dismissed recording stays on disk and is listed again if it or its journal \
         changes.",
    ),
    // Settings > Audio.
    (
        Key::AudioOutputsRun,
        "These settings cannot change while a recording or a stream runs: each keeps the \
         tracks and the mix it started with.",
    ),
    (
        Key::AudioTracksCaption,
        "The tracks written to each recording, in file order, with the codec and the bitrate \
         of each. MP4 and MOV take AAC, MP4 and WebM take Opus, and MKV takes all four. The \
         next recording uses them.",
    ),
    (
        Key::AudioStreamCaption,
        "What streams carry, unless a channel has a mix of its own. The next stream uses \
         it.",
    ),
    (
        Key::AudioDefaultCaption,
        "The track a player selects first when it opens a recording.",
    ),
    (Key::AudioNoStreamMix, "No mix is chosen for streams."),
    (Key::AudioMono, "Mono"),
    (Key::AudioStereo, "Stereo"),
    (
        Key::AudioCannotStart,
        "{layout}. Recorded, but a recording cannot start: {codec} does not take this \
         layout. Choose another codec or layout.",
    ),
    (
        Key::AudioRateRefused,
        "{layout}, recorded at {kbps} kbit/s, which {codec} does not take: choose a \
         bitrate before recording.",
    ),
    (
        Key::AudioLastTrack,
        "{layout}, recorded. Recordings carry at least one track.",
    ),
    (Key::AudioRecorded, "{layout}, recorded."),
    (Key::AudioNotRecorded, "{layout}, not recorded."),
    (
        Key::AudioPending,
        "Not applied yet: the audio routing has another change that does not check out \
         ({issue}). Fix it in the mixer of the Production tab.",
    ),
    (
        Key::AudioPendingBare,
        "Not applied yet: the audio routing does not check out.",
    ),
    (
        Key::AudioEditFailed,
        "Could not change the audio routing: {reason}.",
    ),
    (Key::AudioRecordedTracks, "Recorded tracks"),
    (Key::AudioDefaultTrack, "Default track"),
    (Key::AudioKbps, "{kbps} kbit/s"),
    (Key::AudioUseKbps, "Use {kbps} kbit/s"),
    (Key::AudioUseKbpsName, "Use {kbps} kbit/s for {track}"),
    (Key::AudioRecordName, "Record {track}"),
    (Key::AudioBitrateName, "Bitrate of {track}"),
    (Key::AudioCodecName, "Codec of {track}"),
    (
        Key::RecordingOpusNote,
        "Recorded in Opus: {tracks}. Opus sounds close to the source at a lower bitrate than \
         AAC. MP4, MKV and WebM take it, MOV does not, and some video editors and players do \
         not read it in MP4.",
    ),
    (Key::AudioLayoutName, "Channels of {track}"),
    (Key::AudioStreamMix, "Stream mix"),
    (Key::AudioStreamsCarry, "Streams carry {mix}."),
    (Key::AudioStreamName, "Stream {mix}"),
    (Key::AudioRoutingTitle, "Routing"),
    (
        Key::AudioMonitorFeedsTrack,
        "The monitoring bus {bus} feeds it: solo and the monitor's fader would change what \
         it records.",
    ),
    (
        Key::AudioMonitorFeedsStream,
        "The monitoring bus {bus} feeds the stream mix: solo and the monitor's fader would \
         change what streams carry.",
    ),
    (
        Key::AudioMonitorFeedsVod,
        "The monitoring bus {bus} feeds the VOD track: solo and the monitor's fader would \
         change what it carries.",
    ),
    (
        Key::AudioMonitorFeedsChannel,
        "The monitoring bus {bus} feeds a channel's own mix: solo and the monitor's fader \
         would change what that channel carries.",
    ),
    (
        Key::AudioMonitorFeedsNamedTrack,
        "The monitoring bus {bus} feeds {track}: solo and the monitor's fader would change \
         what it records.",
    ),
    (Key::MatrixMute, "Mute"),
    (Key::MatrixUnmute, "Unmute"),
    (Key::MatrixMuteName, "Mute the crosspoint"),
    (Key::MatrixUnmuteName, "Unmute the crosspoint"),
    (Key::MatrixMuteHint, "M mutes or unmutes it."),
    // The update notice and the Updates page's status line.
    (Key::UpdateAvailable, "Open Record {version} is available."),
    (
        Key::UpdateInstalling,
        "Downloading and checking Open Record {version}. Open Record closes when the \
         installer starts.",
    ),
    (Key::UpdateDidNotStart, "The update did not start: {reason}"),
    (
        Key::UpdateWhileRecording,
        "a recording is running. Stop it, then update.",
    ),
    (
        Key::UpdateWhileLive,
        "a stream is running. End it, then update.",
    ),
    (
        Key::UpdateEndedEarly,
        "the installer ended without replacing Open Record. The Windows permission prompt \
         may have been refused.",
    ),
    (
        Key::UpdateUnchecked,
        "Not checked since Open Record started.",
    ),
    (Key::UpdateChecking, "Looking for a newer version."),
    (Key::UpdateUpToDate, "Open Record is up to date."),
    (
        Key::UpdateDownloading,
        "Downloading and checking Open Record {version}.",
    ),
    (Key::UpdateCheckFailed, "The check failed: {reason}"),
    (
        Key::UpdateInstallName,
        "Download and check the installer; Open Record closes and opens again",
    ),
    (
        Key::UpdatePageName,
        "Open the release page to download the update",
    ),
    (Key::UpdateNotesName, "Open the release notes"),
    (Key::UpdateWhatsNew, "What's new"),
    (Key::UpdateHideName, "Hide until Open Record starts again"),
    (Key::UpdateHide, "Hide"),
    // The question at startup.
    (Key::UpdateAskTitle, "Open Record {version} is available"),
    (
        Key::UpdateAskInstall,
        "Install it now? Open Record closes, then opens again by itself.",
    ),
    (
        Key::UpdateAskDownload,
        "This copy cannot replace itself: Yes opens the page to download the new version from.",
    ),
    (Key::UpdateYesInstall, "Yes, install"),
    (Key::UpdateYesDownload, "Yes, open the page"),
    (Key::UpdateNo, "No"),
    (Key::UpdateStepDownload, "Download"),
    (Key::UpdateDownloadTitle, "Downloading Open Record {version}"),
    (Key::UpdateDownloadHelp, "Open Record then closes and opens again by itself."),
    (Key::UpdatePercent, "{percent}%"),
    (Key::UpdateFailedTitle, "The update did not start"),
    // Settings > Virtual camera.
    (
        Key::CameraNameHelp,
        "Other apps list the camera under this name. A camera that is on restarts to take a \
         new one.",
    ),
    (Key::CameraChecking, "Checking the camera…"),
    (Key::CameraInstalled, "Installed."),
    (Key::CameraInstalledOn, "Installed. The camera is on."),
    (
        Key::CameraInstallHint,
        "Press Virtual camera in Production to install it.",
    ),
    (
        Key::CameraNoComponent,
        "This build of Open Record has no camera component.",
    ),
    (
        Key::CameraRemoveQuestion,
        "Remove the camera component? Apps lose the camera, and Windows will ask for \
         permission.",
    ),
    (Key::CameraRemoved, "The camera component was removed."),
    (Key::CameraSaved, "Saved."),
    (
        Key::CameraRestarted,
        "Saved. The camera restarted under the new name.",
    ),
    (Key::CameraNameField, "Camera name"),
    (Key::CameraNameSection, "Name"),
    (Key::CameraSaving, "Saving…"),
    (Key::CameraComponent, "Component"),
    (Key::CameraRemoving, "Removing…"),
    (Key::CameraRemove, "Remove the camera component"),
    (Key::CameraKeep, "Keep"),
    (Key::CameraRemoveConfirm, "Remove"),
    // Settings > Video.
    (Key::VideoNotPixels, "Type a whole number of pixels."),
    (Key::VideoTooSmall, "Use 128 px or more."),
    (Key::VideoTooLarge, "Use 8192 px or less."),
    (Key::VideoOdd, "Use an even number: video encoders need it."),
    (
        Key::VideoTooManyPixels,
        "Use at most 7680 × 4320 pixels in all.",
    ),
    (
        Key::VideoNotWide,
        "A PC canvas is wider than tall. Pick a shape for this size.",
    ),
    (
        Key::VideoNotTall,
        "A Mobile canvas is taller than wide. Pick a shape for this size.",
    ),
    (
        Key::VideoNotSquare,
        "A square canvas is as wide as tall. Pick a shape for this size.",
    ),
    (
        Key::VideoNotARate,
        "Type a rate such as 30, 59.94 or 30000/1001.",
    ),
    (Key::VideoRateOutOfRange, "Use 1 to 240 frames a second."),
    (
        Key::VideoRateDenominator,
        "Use a fraction over 1001 or less.",
    ),
    (Key::VideoSizeHelp, "From 128 to 8192 px, even."),
    (Key::VideoRateHelp, "Frames a second, such as 30 or 59.94."),
    (Key::VideoReading, "Reading the canvases…"),
    (
        Key::VideoCanvasesDrawnSmall,
        "Record and Go Live draw these canvases once the scene on air holds a source; a \
         change applies at their next start. The software encoder of this computer takes \
         them made smaller: 640×360 for a 1920×1080 canvas, at most 30 frames per second.",
    ),
    (
        Key::VideoCanvasesDrawn,
        "Record and Go Live draw these canvases once the scene on air holds a source; a \
         change applies at their next start.",
    ),
    (
        Key::VideoCanvasesNotDrawn,
        "On this computer Record and Go Live use the software encoder: they capture the \
         primary display and do not draw these canvases.",
    ),
    (
        Key::VideoUsedAtStart,
        "Record and Go Live draw these canvases, read each time they start; without \
         an H.264 encoder, the software AV1 encoder takes them made smaller.",
    ),
    (Key::VideoPcOnly, "PC only"),
    (Key::VideoMobileOnly, "Mobile only"),
    (Key::VideoDual, "PC and Mobile"),
    (Key::VideoCustom, "Custom"),
    (Key::VideoCustomSize, "Custom size"),
    (Key::VideoSummary, "{width} × {height}, {shape}, {rate} fps"),
    (
        Key::VideoSummaryCustom,
        "{width} × {height}, custom size, {rate} fps",
    ),
    (Key::VideoTooMany, "A profile has at most {count} canvases."),
    (Key::VideoNoneEnabled, "At least one canvas stays on."),
    (Key::VideoEmpty, "At least one canvas is needed."),
    (Key::VideoCanvasName, "Canvas {number}"),
    (Key::VideoCanvas, "Canvas"),
    (Key::VideoSaved, "Saved."),
    (Key::VideoNotSaved, "Could not save the canvases: {reason}."),
    (Key::VideoWidthName, "{name} width in pixels"),
    (Key::VideoHeightName, "{name} height in pixels"),
    (Key::VideoRateName, "{name} frame rate"),
    (
        Key::VideoColour,
        "Every canvas is drawn in SDR. Rec. 709 is the colour players and platforms expect; \
         choose another only for a tool that asks for it.",
    ),
    (Key::VideoColourChoice, "Colour"),
    (Key::VideoShapeChoice, "Shape"),
    (Key::VideoColourName, "{name} colour"),
    (Key::VideoRec709, "Rec. 709"),
    (Key::VideoRec709Full, "Rec. 709, full range"),
    (Key::VideoRec601, "Rec. 601"),
    (Key::VideoRec601Full, "Rec. 601, full range"),
    (Key::VideoCanvases, "Canvases"),
    (Key::VideoAdd, "Add canvas"),
    (Key::VideoUseDefaults, "Use defaults"),
    (
        Key::VideoCustomCaption,
        "Turn canvases on one by one, add or remove them.",
    ),
    (
        Key::VideoSetupCaption,
        "Which canvases run. A canvas that is off keeps its settings.",
    ),
    (Key::VideoApply, "Apply"),
    (Key::VideoWidth, "Width"),
    (Key::VideoHeight, "Height"),
    (Key::VideoRate, "Frame rate"),
    (Key::VideoOnName, "{name} on"),
    (Key::VideoRemove, "Remove"),
];
