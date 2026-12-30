//! The English table of the Production tab's strings on the catalog: the
//! stream's status beside Go Live and on the channels' rows. Same rules
//! as `english.rs`.

use super::Key;

/// The keys of the Production tab with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // Production: the stream's status, beside Go Live and on each channel's row.
    (Key::StreamNoServer, "No server or key"),
    (Key::StreamNoProtocol, "Protocol not supported"),
    (Key::StreamNoCodec, "Codec not accepted"),
    (Key::StreamNoAac, "No AAC encoder"),
    (Key::StreamBadUrl, "Server URL not usable"),
    (Key::StreamNoHost, "Server not found"),
    (Key::StreamRefused, "Connection refused"),
    (Key::StreamTimedOut, "Timed out"),
    (Key::StreamLost, "Connection lost"),
    (Key::StreamStalled, "Network stalled"),
    (Key::StreamCertificate, "Certificate rejected"),
    (Key::StreamTls, "No secure connection"),
    (Key::StreamHandshake, "Handshake not completed"),
    (Key::StreamRejected, "Stream key rejected"),
    (Key::StreamProtocolError, "Bad data from server"),
    (Key::StreamPluginOff, "Plugin not running"),
    (Key::StreamPluginBehind, "Plugin too slow"),
    (Key::StreamPluginRefused, "Plugin not available"),
    (Key::StreamInternal, "Fault in Open Record"),
    (
        Key::StreamWhyNotConfigured,
        "the destination has no usable server URL or stream key",
    ),
    (
        Key::StreamWhyUnsupportedProtocol,
        "this protocol is not supported yet",
    ),
    (
        Key::StreamWhyUnsupportedCodec,
        "the protocol cannot carry the stream's codecs",
    ),
    (
        Key::StreamWhyNoAac,
        "this computer has no AAC encoder for the sound",
    ),
    (
        Key::StreamWhyInvalidServerUrl,
        "the server URL is not valid for this protocol",
    ),
    (
        Key::StreamWhyHostNotFound,
        "the server name could not be resolved",
    ),
    (
        Key::StreamWhyConnectionRefused,
        "the server refused the connection or could not be reached",
    ),
    (Key::StreamWhyTimedOut, "the server did not answer in time"),
    (Key::StreamWhyConnectionLost, "the connection was lost"),
    (Key::StreamWhyStalled, "the network stopped accepting data"),
    (
        Key::StreamWhyCertificate,
        "the server certificate could not be verified",
    ),
    (Key::StreamWhyTls, "the secure connection failed"),
    (
        Key::StreamWhyHandshake,
        "the server did not complete the protocol handshake",
    ),
    (
        Key::StreamWhyRejected,
        "the server rejected the stream; check the stream key",
    ),
    (
        Key::StreamWhyProtocol,
        "the server sent data that breaks the protocol",
    ),
    (Key::StreamWhyPluginOff, "the plugin is not running"),
    (
        Key::StreamWhyPluginBehind,
        "the plugin does not keep up with the stream",
    ),
    (
        Key::StreamWhyPluginRefused,
        "the plugin may not take the stream, or already takes another channel's",
    ),
    (
        Key::StreamWhyInternal,
        "an internal error stopped the stream",
    ),
    (
        Key::StreamDoKey,
        "Copy the server and the stream key again from the platform into Settings > Destinations, then press Retry on the channel's row.",
    ),
    (
        Key::StreamDoSetup,
        "In Settings > Destinations, check the channel's server and stream key. If it streams a canvas of its own, check in Settings > Video that this canvas is on. Then press Retry on the channel's row.",
    ),
    (
        Key::StreamDoCodec,
        "In Settings > Destinations, give the channel another codec or protocol. Over WHIP, set B-frames to 0 in Settings > Output, and if you turned the channel on while recording, stop the recording. Then end the stream and go live again.",
    ),
    (
        Key::StreamDoAac,
        "On Linux, install FFmpeg with your package manager; on a Windows N edition, install the Media Feature Pack. Then start Open Record again.",
    ),
    (
        Key::StreamDoAddress,
        "Check the server address in Settings > Destinations and this computer's internet connection, then press Retry on the channel's row.",
    ),
    (
        Key::StreamDoServer,
        "Check the server address in Settings > Destinations and that the server is running, then press Retry on the channel's row.",
    ),
    (
        Key::StreamDoNetwork,
        "Check this computer's internet connection, then press Retry on the channel's row. If it is lost again at once, check the stream key: some platforms close the connection of a wrong one.",
    ),
    (
        Key::StreamDoCertificate,
        "Check the server address in Settings > Destinations and this computer's date and time. If both are right, tell whoever runs the server that its certificate is not trusted.",
    ),
    (
        Key::StreamDoPlugin,
        "In Settings > Plugins, check that the plugin is on, and in Settings > Destinations that no other channel uses it. Then press Retry on the channel's row.",
    ),
    (
        Key::StreamDoAgain,
        "Press Retry on the channel's row. If that does not bring it back, end the stream and go live again.",
    ),
    (Key::StreamFailedShort, "Failed: {reason}"),
    (Key::StreamFailedSentence, "Failed: {reason}."),
    (Key::StreamKbps, "{kbps} kbps"),
    (Key::StreamMbps, "{whole}.{tenth} Mbps"),
    (Key::StreamLiveFor, "Live {time}"),
    (Key::StreamLiveForAt, "Live {time} · {bitrate}"),
    (Key::StreamLive, "Live"),
    (Key::StreamLiveAt, "Live · {bitrate}"),
    (Key::StreamDroppedOne, "{count} dropped"),
    (Key::StreamDroppedMany, "{count} dropped"),
    (
        Key::StreamDroppedSentenceOne,
        "{count} video frame dropped so far ({share}).",
    ),
    (
        Key::StreamDroppedSentenceMany,
        "{count} video frames dropped so far ({share}).",
    ),
    (Key::StreamShare, "{whole}.{tenth}%"),
    (Key::StreamShareUnder, "under 0.1%"),
    (Key::StreamCongested, "Congested"),
    (
        Key::StreamCongestedSentence,
        "Congested: the connection is not keeping up, so video frames are being dropped.",
    ),
    (Key::StreamReconnecting, "Reconnecting (attempt {attempt})"),
    (
        Key::StreamReconnectingWhy,
        "Reconnecting (attempt {attempt}): {reason}.",
    ),
    (Key::StreamChannelsOne, "{count} channel"),
    (Key::StreamChannelsMany, "{count} channels"),
    (Key::StreamOnOf, "{summary}, on {live} of {channels}"),
    (Key::StreamCongestedOn, "{summary}, congested on {channels}"),
    (Key::StreamConnecting, "Connecting…"),
    (Key::StreamStopping, "Stopping…"),
    (Key::StreamFailedOn, "{summary}, on {channels}"),
    (Key::StreamFailedOnMany, "Failed on {channels}"),
    (Key::StreamOnAir, "On air for {time}"),
    (Key::StreamNoteJoin, "{first}; {second}"),
    (Key::StreamLostFramesOne, "the program lost {count} frame"),
    (Key::StreamLostFramesMany, "the program lost {count} frames"),
    (
        Key::StreamLeftOutOne,
        "{count} packet was left out for their timestamps",
    ),
    (
        Key::StreamLeftOutMany,
        "{count} packets were left out for their timestamps",
    ),
    (
        Key::StreamJumpedOne,
        "the stream's time jumped {count} time",
    ),
    (
        Key::StreamJumpedMany,
        "the stream's time jumped {count} times",
    ),
    (
        Key::StreamDriftedOne,
        "the sound drifted from the picture {count} time",
    ),
    (
        Key::StreamDriftedMany,
        "the sound drifted from the picture {count} times",
    ),
    // A channel's row in the Channels panel.
    (Key::ChannelOffline, "Offline"),
    (Key::ChannelStopped, "Stopped"),
    (Key::ChannelConnecting, "Connecting"),
    (Key::ChannelReconnecting, "Reconnecting"),
    (Key::ChannelStopping, "Stopping"),
    (Key::ChannelFailed, "Failed"),
    (Key::ChannelDetail, "{status} · {platform} · {protocol}"),
    (Key::ChannelUnnamed, "Unnamed channel"),
    (Key::PlatformUnknown, "Unknown platform"),
    (Key::ChannelRetryName, "Retry {channel}"),
    (Key::ChannelSwitchName, "Go live on {channel}"),
    // The notifications of a channel that dropped (ADR-0206).
    (Key::NotifyDroppedOne, "A channel dropped: {reason}."),
    (
        Key::NotifyDroppedNamed,
        "{channel} dropped: {reason}.",
    ),
    (
        Key::NotifyStoppedNamed,
        "{channel} stopped streaming: {reason}.",
    ),
    (
        Key::NotifyDroppedMany,
        "{count} channels dropped: {reason}.",
    ),
    (
        Key::NotifyDroppedBody,
        "Open Record connects it again on its own.",
    ),
    (
        Key::NotifyStoppedOne,
        "A channel stopped streaming: {reason}.",
    ),
    (
        Key::NotifyStoppedMany,
        "{count} channels stopped streaming: {reason}.",
    ),
    // Production: the Go Live and Record controls.
    (Key::GoLiveLabel, "Go Live"),
    (Key::GoLiveEnd, "End Live"),
    (Key::GoLiveStartingLabel, "Starting…"),
    (Key::GoLiveEndingLabel, "Ending…"),
    (Key::GoLiveChecking, "Checking the stream…"),
    (Key::GoLiveNoChannel, "Turn on a channel first."),
    (Key::GoLiveNoScene, "Add a scene first."),
    (Key::GoLiveAskTitle, "End the stream?"),
    (Key::GoLiveAskPlain, "It stops on every channel."),
    (Key::GoLiveAskDelayed, "Viewers are {left} behind. They see the rest, then the stream ends."),
    (Key::GoLiveCutTitle, "Cut the stream now?"),
    (Key::GoLiveCutBody, "Viewers still have {left} to see. It will be lost."),
    (Key::GoLiveCutNow, "Cut now"),
    (Key::GoLiveCutKeep, "Let it finish"),
    (Key::GoLiveEndsIn, "Ends in {left}"),
    (Key::GoLiveCutHint, "End the stream now instead of letting it finish."),
    (Key::GoLiveStart, "Go live on the channels that are on."),
    (Key::GoLiveStop, "End the stream on every channel."),
    (Key::GoLiveStarting, "Going live…"),
    (Key::GoLiveStopping, "Ending the stream…"),
    (
        Key::GoLiveUploadWarning,
        "The stream needs about {need} kb/s of upload, more than the {usable} kb/s it should \
         use of {capacity} kb/s ({margin} % kept free for peaks and other traffic). Turn a channel \
         off or lower the bitrate, or press Go Live again to start anyway.",
    ),
    (
        Key::GoLiveTermsTitle,
        "On several platforms at the same time:",
    ),
    (Key::GoLiveTermsForbidden, "Forbidden by {platforms}."),
    (
        Key::GoLiveTermsConditions,
        "Allowed under conditions by {platforms}.",
    ),
    (Key::GoLiveTermsUnknown, "Rule not known for {platforms}."),
    (
        Key::GoLiveTermsMore,
        "This stops nothing. The details are in Settings > Destinations.",
    ),
    (Key::RecordLabel, "Record"),
    (Key::RecordStopLabel, "Stop"),
    (Key::RecordStopName, "Stop recording"),
    (Key::RecordStartingLabel, "Starting…"),
    (Key::RecordStoppingLabel, "Stopping…"),
    (Key::RecordChecking, "Checking the recorder…"),
    (Key::RecordStarting, "Starting the recording…"),
    (Key::RecordStopping, "Stopping the recording…"),
    (Key::RecordStartHint, "Start recording ({shortcut})."),
    (Key::RecordStopHint, "Stop recording ({shortcut})."),
    (Key::RecordPauseLabel, "Pause"),
    (Key::RecordResumeLabel, "Resume"),
    (Key::RecordPauseName, "Pause recording"),
    (Key::RecordResumeName, "Resume recording"),
    (
        Key::RecordPauseHint,
        "Pause the recording; it goes on in the same file.",
    ),
    (
        Key::RecordResumeHint,
        "Resume the recording in the same file.",
    ),
    (Key::RecordSaved, "Saved {file}"),
    (Key::RecordSavedLostOne, "One frame lost in {file}"),
    (Key::RecordSavedLost, "{count} frames lost in {file}"),
    (Key::RecordPaused, "Paused: {file}"),
    (Key::RecordRecordingTo, "Recording to {file}"),
    (Key::RecordSaving, "Saving {file}…"),
    (
        Key::RecordMissing,
        "The last recording was moved or deleted.",
    ),
];
