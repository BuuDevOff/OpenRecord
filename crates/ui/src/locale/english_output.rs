//! The English table of the Output page's video encoder section
//! (ADR-0245).

use super::Key;

/// The keys of the encoder section with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // The codec of recordings, on the Recording page (ADR-0343).
    (Key::OutputCodecLabel, "Recording codec"),
    (Key::OutputCodecUsual, "Usual"),
    (
        Key::OutputCodecAv1Help,
        "AV1 is encoded on the graphics card, apart from what Go Live streams, at the size \
         and frame rate of the canvas. The bitrate is the one chosen in Settings, Output; \
         B-frames are not used. Go Live keeps its usual codec.",
    ),
    (
        Key::OutputCodecNoAv1,
        "This graphics card does not encode AV1: choose another codec. A GeForce RTX 40 or \
         later encodes it.",
    ),
    (
        Key::OutputCodecVp9Help,
        "VP9 is encoded on the processor, apart from what Go Live streams, so the recording \
         is 1280×720 at 30 frames per second at most. The bitrate is the one chosen in \
         Settings, Output. Go Live keeps its usual codec.",
    ),
    (
        Key::OutputCodecNoVp9,
        "VP9 is not offered: this computer has no encoder for it. It comes with VP9 Video \
         Extensions, from the Microsoft Store; start Open Record again once they are installed.",
    ),
    (
        Key::RemuxNotVp9,
        "Recordings in VP9 are not converted: Open Record does not write VP9 in a classic MP4.",
    ),
    (Key::OutputEncoderSection, "Video encoder"),
    (
        Key::OutputEncoderUnknown,
        "This build does not say which encoder records, so its settings cannot be set here.",
    ),
    (Key::OutputEncoderReading, "Reading the encoder settings…"),
    (Key::OutputEncoderBackend, "Settings for {name}."),
    // Which encoder is used, and why the ones before it are not (ADR-0330).
    (
        Key::EncoderWhyNvenc,
        "Videos are encoded in H.264 by the NVIDIA graphics card, with NVENC.",
    ),
    (
        Key::EncoderWhyCard,
        "Videos are encoded in H.264 by the {vendor} graphics card.",
    ),
    (
        Key::EncoderWhyOtherCard,
        "Videos are encoded in H.264 by the graphics card.",
    ),
    (
        Key::EncoderWhyMicrosoft,
        "Videos are encoded in H.264 on the processor, by Microsoft's encoder.",
    ),
    (
        Key::EncoderWhyAv1,
        "Videos are encoded in AV1 on the processor, at a small size.",
    ),
    (
        Key::EncoderWhyNoNvidia,
        "NVENC is not used: no NVIDIA graphics card was found.",
    ),
    (
        Key::EncoderWhyNvencNotOffered,
        "NVENC is not used: the NVIDIA graphics card or its driver does not offer it.",
    ),
    (
        Key::EncoderWhyNoHardware,
        "No other graphics card offers an H.264 encoder.",
    ),
    (
        Key::EncoderWhyCardNoDevice,
        "The encoder of the {vendor} graphics card is not used: the card could not be opened.",
    ),
    (
        Key::EncoderWhyOtherCardNoDevice,
        "The encoder of the graphics card is not used: the card could not be opened.",
    ),
    (
        Key::EncoderWhyCardNotOpened,
        "The encoder of the {vendor} graphics card is not used: it did not open.",
    ),
    (
        Key::EncoderWhyOtherCardNotOpened,
        "The encoder of the graphics card is not used: it did not open.",
    ),
    (
        Key::EncoderWhyNoMicrosoft,
        "Microsoft's H.264 encoder is not installed on this Windows.",
    ),
    (
        Key::EncoderWhyMicrosoftNotOpened,
        "Microsoft's H.264 encoder is not used: it did not open.",
    ),
    (Key::EncoderWhyChosenCardMissing, "The graphics card chosen in Settings > Advanced is not there: the automatic choice is used."),
    (Key::EncoderWhyChosenCardNotNvidia, "NVENC is not used: the graphics card chosen in Settings > Advanced is not an NVIDIA one."),
    (Key::EncoderWhyChosenCardNoEncoder, "The graphics card chosen in Settings > Advanced offers no H.264 encoder."),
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
