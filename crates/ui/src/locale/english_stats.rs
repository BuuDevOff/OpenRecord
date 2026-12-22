//! The English table of the media figures of the Performance panel
//! (ADR-0240).

use super::Key;

/// The keys of the media figures with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // Sections.
    (Key::StatsRender, "Render, p50 / p95 / p99"),
    (Key::StatsDropped, "Dropped frames"),
    (Key::StatsAudioUpload, "Audio and upload"),
    (Key::StatsUploadByChannel, "Upload by channel"),
    // Rows.
    (Key::StatsFrameTime, "Frame time"),
    (Key::StatsCaptureToOutput, "Capture to output"),
    (Key::StatsCaptureToPreview, "Capture to preview"),
    (Key::StatsEncode, "Encode"),
    (Key::StatsLostCapture, "Capture"),
    (Key::StatsLostCanvas, "Canvas"),
    (Key::StatsLostEncoder, "Encoder"),
    (Key::StatsLostNetwork, "Network"),
    (Key::StatsAudioUnderruns, "Audio underruns"),
    (Key::StatsUpload, "Upload"),
    // Figures.
    (Key::StatsQuantiles, "{p50} / {p95} / {p99} ms"),
    (Key::StatsKilobits, "{rate} kbit/s"),
    (Key::StatsMegabits, "{rate} Mbit/s"),
    (Key::StatsNoneLost, "None lost"),
    (Key::StatsLostOne, "One lost"),
    (Key::StatsLostMany, "{count} lost"),
];
