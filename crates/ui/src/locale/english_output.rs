//! The English table of the Output page's video encoder section
//! (ADR-0245).

use super::Key;

/// The keys of the encoder section with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::OutputEncoderSection, "Video encoder"),
    (
        Key::OutputEncoderUnknown,
        "This build does not say which encoder records, so its settings cannot be set here.",
    ),
    (Key::OutputEncoderReading, "Reading the encoder settings…"),
    (Key::OutputEncoderBackend, "Settings for {name}."),
    (Key::OutputEncoderRate, "Rate control"),
    (Key::OutputEncoderRateCbr, "Constant bitrate"),
    (Key::OutputEncoderRateVbr, "Variable bitrate"),
    (Key::OutputEncoderRateCq, "Constant quality"),
    (Key::OutputEncoderRateCqp, "Constant QP"),
    (
        Key::OutputEncoderRateHelp,
        "A constant bitrate suits streaming; a constant quality suits recording.",
    ),
    (Key::OutputEncoderBitrate, "Bitrate (kbit/s)"),
    (
        Key::OutputEncoderBitrateHelp,
        "The rate of a constant bitrate, or the average of a variable one.",
    ),
    (Key::OutputEncoderPeak, "Peak (kbit/s)"),
    (
        Key::OutputEncoderPeakHelp,
        "The highest rate of a variable bitrate.",
    ),
    (
        Key::OutputEncoderPeakNotHeld,
        "This encoder follows the average only; it does not hold the peak.",
    ),
    (Key::OutputEncoderQuality, "Quality"),
    (
        Key::OutputEncoderQualityHelp,
        "From 0 to 51: lower is better and larger.",
    ),
    (Key::OutputEncoderKeyframe, "Keyframe interval (s)"),
    (
        Key::OutputEncoderKeyframeHelp,
        "Streaming platforms ask for a keyframe every 2 seconds.",
    ),
    (Key::OutputEncoderBFrames, "B-frames"),
    (
        Key::OutputEncoderBFramesHelp,
        "Pictures stored out of order, up to {max}; 0 turns them off.",
    ),
    (
        Key::OutputEncoderNoBFrames,
        "This encoder makes no B-frames.",
    ),
    (Key::OutputEncoderPreset, "Preset"),
    (Key::OutputEncoderPresetFastest, "Fastest"),
    (Key::OutputEncoderPresetFast, "Fast"),
    (Key::OutputEncoderPresetBalanced, "Balanced"),
    (Key::OutputEncoderPresetQuality, "Quality"),
    (Key::OutputEncoderPresetBest, "Best"),
    (
        Key::OutputEncoderPresetHelp,
        "On this encoder: {parameters}.",
    ),
    (Key::OutputEncoderLowLatency, "Low latency"),
    (
        Key::OutputEncoderLowLatencyHelp,
        "The encoder looks ahead as little as it can, so each picture leaves sooner.",
    ),
    (Key::OutputEncoderEmpty, "Type a value."),
    (Key::OutputEncoderNotANumber, "Type a whole number."),
    (
        Key::OutputEncoderRange,
        "Type a number from {min} to {max}.",
    ),
    (
        Key::OutputEncoderNotOffered,
        "This encoder does not offer this rate control.",
    ),
    (
        Key::OutputEncoderPeakBelow,
        "The peak must be at least the average.",
    ),
    (Key::OutputEncoderSaved, "The encoder settings were saved."),
    (
        Key::OutputEncoderNotSaved,
        "Could not save the encoder settings: {reason}.",
    ),
];
