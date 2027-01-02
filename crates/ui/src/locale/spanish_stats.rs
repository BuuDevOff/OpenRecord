//! The Spanish texts of `english_stats.rs`.

use super::Key;

/// The keys of the media figures with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::StatsRender, "Renderizado, p50 / p95 / p99"),
    (Key::StatsDropped, "Fotogramas perdidos"),
    (Key::StatsAudioUpload, "Audio y subida"),
    (Key::StatsUploadByChannel, "Subida por canal"),
    (Key::StatsFrameTime, "Tiempo por fotograma"),
    (Key::StatsCaptureToOutput, "De la captura a la salida"),
    (
        Key::StatsCaptureToPreview,
        "De la captura a la vista previa",
    ),
    (Key::StatsEncode, "Codificación"),
    (Key::StatsLostCapture, "Captura"),
    (Key::StatsLostCanvas, "Lienzo"),
    (Key::StatsLostEncoder, "Codificador"),
    (Key::StatsLostNetwork, "Red"),
    (Key::StatsAudioUnderruns, "Cortes de audio"),
    (Key::StatsUpload, "Subida"),
    (Key::StatsQuantiles, "{p50} / {p95} / {p99}\u{a0}ms"),
    (Key::StatsMegabits, "{rate}\u{a0}Mbit/s"),
    (Key::StatsNoneLost, "Ninguno perdido"),
    (Key::StatsLostOne, "Uno perdido"),
    (Key::StatsLostMany, "{count} perdidos"),
];
