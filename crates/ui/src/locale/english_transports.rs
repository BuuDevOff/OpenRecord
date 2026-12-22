//! The English table of what SRT and WHIP ask for in the destination form
//! (ADR-0312).

use super::Key;

/// The keys of SRT and WHIP with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::TransportLatency, "Latency (ms)"),
    (Key::TransportLatencyAutomatic, "Automatic"),
    (
        Key::TransportLatencyHelp,
        "How long the server waits for lost packets to be sent again. Leave it empty for \
         {default} ms; use about four times the ping on a poor connection.",
    ),
    (
        Key::TransportLatencyWrong,
        "Type a latency from {min} to {max} ms, or leave it out.",
    ),
    (
        Key::TransportSrtServer,
        "Write the address as srt://server:port. SRT has no usual port, and no path.",
    ),
    (
        Key::TransportSrtKeyLength,
        "Use 16, 24 or 32 for pbkeylen, or leave it out.",
    ),
    (
        Key::TransportSrtMode,
        "Open Record calls the server: use an address without another mode.",
    ),
    (
        Key::TransportSrtSecret,
        "Put the passphrase in its field and the stream ID in the key field, not here.",
    ),
    (
        Key::TransportSrtCarries,
        "SRT carries H.264 or HEVC video and AAC audio. AV1 does not go through.",
    ),
    (
        Key::TransportCodec,
        "{protocol} does not carry {codec} video. Choose another video codec.",
    ),
    (
        Key::TransportWhipCarries,
        "WHIP carries H.264 video and Opus audio. Keep B-frames at 0 in Settings > Output, \
         and turn this destination on before you start a recording: its sound is encoded \
         apart.",
    ),
];
