//! The English table of the resource indicators of the transport bar
//! (ADR-0207).

use super::Key;

/// The keys of the indicators that are clauses joined into a sentence by
/// the code that says them, so they start with a small letter in every
/// language.
#[cfg(test)]
pub(super) const FRAGMENTS: &[Key] = &[
    Key::IndicatorNameEncoder,
    Key::IndicatorNameMemory,
    Key::IndicatorNameVram,
    Key::IndicatorNameDropped,
    Key::IndicatorNameDisk,
    Key::IndicatorProcessor,
    Key::IndicatorBusiestEngine,
    Key::IndicatorNoFrame,
];

/// The keys of the indicators with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // Names in a sentence, and the readout's accessible name.
    (Key::IndicatorNameEncoder, "encoder"),
    (Key::IndicatorNameMemory, "memory"),
    (Key::IndicatorNameVram, "video memory"),
    (Key::IndicatorNameDropped, "dropped frames"),
    (Key::IndicatorNameDisk, "disk"),
    (Key::IndicatorSpoken, "{name} {value}"),
    (Key::IndicatorSpokenHigh, "{name} {value}, high"),
    (Key::IndicatorSpokenVeryHigh, "{name} {value}, very high"),
    (Key::IndicatorJoin, "{first}; {second}"),
    (
        Key::IndicatorReadout,
        "Open Record uses {figures}. Shows details.",
    ),
    (Key::IndicatorAlsoHigh, "Also high: {figures}."),
    // Captions.
    (Key::IndicatorCaptionEncoder, "Enc"),
    (Key::IndicatorCaptionDropped, "Drop"),
    (Key::IndicatorCaptionDisk, "Disk"),
    // CPU and GPU.
    (Key::IndicatorProcessor, "the processor"),
    (Key::IndicatorBusiestEngine, "its busiest engine"),
    (
        Key::IndicatorBusyVeryHigh,
        "{label}: {what} is {system} busy in all; frames are likely lost. Close other apps or \
         lower the output settings.",
    ),
    (
        Key::IndicatorBusyHigh,
        "{label}: {what} is {system} busy in all; frames may be lost. Close other apps or \
         lower the output settings.",
    ),
    (
        Key::IndicatorBusyBoth,
        "{label}: Open Record uses {value}; {what} is {system} busy in all.",
    ),
    (Key::IndicatorBusyOwn, "{label}: Open Record uses {value}."),
    (
        Key::IndicatorBusySystem,
        "{label}: {what} is {system} busy in all.",
    ),
    (Key::IndicatorUnmeasured, "{label}: not measured."),
    // Memory and video memory.
    (
        Key::IndicatorMemoryInUse,
        "{used} of {total} in use on this computer",
    ),
    (
        Key::IndicatorMemoryFull,
        "Memory: {in_use}, nearly all; the system may slow down. Close other apps.",
    ),
    (
        Key::IndicatorMemoryBoth,
        "Memory: Open Record uses {value}; {in_use}.",
    ),
    (Key::IndicatorMemoryOwn, "Memory: Open Record uses {value}."),
    (Key::IndicatorMemorySystem, "Memory: {in_use}."),
    (Key::IndicatorMemoryUnmeasured, "Memory: not measured."),
    (
        Key::IndicatorVramUses,
        "Video memory: Open Record uses {value}.",
    ),
    (Key::IndicatorVramUnmeasured, "Video memory: not measured."),
    // The encoder.
    (Key::IndicatorEncoder, "Encoder: {value} busy."),
    (
        Key::IndicatorEncoderHigh,
        "Encoder: {value} busy; frames may be lost. Lower the resolution, the frame rate or \
         the encoder preset.",
    ),
    // Dropped frames.
    (Key::IndicatorNoFrame, "no frame"),
    (Key::IndicatorOneFrame, "{count} frame"),
    (Key::IndicatorFrames, "{count} frames"),
    (
        Key::IndicatorDropped,
        "Dropped: {counted} lost since the outputs started{share}.",
    ),
    (
        Key::IndicatorDroppedRising,
        "Dropped: {counted} lost since the outputs started{share}, and still losing. Close \
         other apps or lower the output settings.",
    ),
    (
        Key::IndicatorDroppedMany,
        "Dropped: {counted} lost since the outputs started{share}, many just now. Close \
         other apps or lower the output settings.",
    ),
    // Disk space.
    (
        Key::IndicatorDiskAmple,
        "Disk: {value} free where the recording is written.",
    ),
    (
        Key::IndicatorDiskLow,
        "Disk: {value} free where the recording is written, which is low; the recording \
         stops before the disk is full.",
    ),
    (
        Key::IndicatorDiskCritical,
        "Disk: {value} free, under the stop level; the recording stops and keeps its file.",
    ),
];
