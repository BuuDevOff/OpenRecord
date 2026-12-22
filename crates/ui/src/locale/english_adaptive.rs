//! The English table of the adaptive resource policy (ADR-0220,
//! ADR-0266): its section in Settings > Advanced and the steps it
//! announces.

use super::Key;

/// The keys of the adaptive resource policy with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // Settings > Advanced.
    (Key::AdaptiveSection, "Adaptive resources"),
    (Key::AdaptiveSwitch, "Adapt to the load"),
    (
        Key::AdaptiveSwitchHelp,
        "Off by default. While the computer stays loaded, Open Record lowers the preview's \
         size, then the stream's bitrate, one step at a time, and tells you each step. It \
         raises them again once the load eases.",
    ),
    (
        Key::AdaptiveSwitchHelpPreview,
        "Off by default. While the computer stays loaded, Open Record lowers the preview's \
         size, one step at a time, and tells you each step. It raises it again once the \
         load eases. The software encoder of this computer cannot change the stream's \
         bitrate while it runs.",
    ),
    (Key::AdaptiveRecording, "May lower the recording"),
    (
        Key::AdaptiveRecordingHelp,
        "A recording and a stream share one encoder, so a lower stream bitrate lowers the \
         recording too. Off: the stream is never lowered while a recording runs.",
    ),
    (Key::AdaptiveFloor, "Lowest stream bitrate"),
    (
        Key::AdaptiveFloorHelp,
        "The stream is never sent below this share of its bitrate.",
    ),
    (Key::AdaptiveFloorChoice, "{percent}%"),
    (
        Key::AdaptiveUnavailable,
        "Adaptive resources are not available in this build.",
    ),
    (
        Key::AdaptiveNotSaved,
        "The adaptive resources setting was not saved, but applies until Open Record \
         closes: {reason}",
    ),
    // The steps, announced as notifications.
    (
        Key::AdaptivePreviewReduced,
        "The preview is drawn at three quarters of its size while the computer is loaded.",
    ),
    (
        Key::AdaptivePreviewLowest,
        "The preview is drawn at half its size while the computer is loaded.",
    ),
    (
        Key::AdaptivePreviewFull,
        "The preview is drawn as you chose again.",
    ),
    (
        Key::AdaptiveStreamLowered,
        "The stream is sent at {percent}% of its bitrate while the computer is loaded.",
    ),
    (
        Key::AdaptiveStreamFull,
        "The stream is back at its full bitrate.",
    ),
    (
        Key::AdaptiveRecordingFollows,
        "The recording shares the stream's encoder and follows it.",
    ),
];
