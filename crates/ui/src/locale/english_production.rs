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
    (Key::StreamBadUrl, "Invalid server URL"),
    (Key::StreamNoHost, "Server not found"),
    (Key::StreamRefused, "Connection refused"),
    (Key::StreamTimedOut, "Timed out"),
    (Key::StreamLost, "Connection lost"),
    (Key::StreamStalled, "Network stalled"),
    (Key::StreamCertificate, "Certificate rejected"),
    (Key::StreamTls, "Secure connection failed"),
    (Key::StreamHandshake, "Handshake failed"),
    (Key::StreamRejected, "Stream key rejected"),
    (Key::StreamProtocolError, "Protocol error"),
    (Key::StreamInternal, "Internal error"),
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
    (
        Key::StreamWhyInternal,
        "an internal error stopped the stream",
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
];
