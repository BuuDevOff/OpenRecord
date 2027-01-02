//! The German texts of `english_stats.rs`.

use super::Key;

/// The keys of the media figures with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::StatsRender, "Rendern, p50 / p95 / p99"),
    (Key::StatsDropped, "Verlorene Frames"),
    (Key::StatsAudioUpload, "Audio und Upload"),
    (Key::StatsUploadByChannel, "Upload pro Kanal"),
    (Key::StatsFrameTime, "Zeit pro Bild"),
    (Key::StatsCaptureToOutput, "Capture bis Ausgabe"),
    (Key::StatsCaptureToPreview, "Capture bis Vorschau"),
    (Key::StatsEncode, "Encodieren"),
    (Key::StatsLostCapture, "Capture"),
    (Key::StatsLostCanvas, "Leinwand"),
    (Key::StatsLostEncoder, "Encoder"),
    (Key::StatsLostNetwork, "Netzwerk"),
    (Key::StatsAudioUnderruns, "Fehlende Audioblöcke"),
    (Key::StatsUpload, "Upload"),
    (Key::StatsQuantiles, "{p50} / {p95} / {p99}\u{a0}ms"),
    (Key::StatsMegabits, "{rate}\u{a0}Mbit/s"),
    (Key::StatsNoneLost, "Nichts verloren"),
    (Key::StatsLostOne, "1 verloren"),
    (Key::StatsLostMany, "{count} verloren"),
];
