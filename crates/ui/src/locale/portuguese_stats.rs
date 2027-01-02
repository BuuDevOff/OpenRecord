//! The Portuguese texts of `english_stats.rs`.

use super::Key;

/// The keys of the media figures with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::StatsRender, "Renderização, p50 / p95 / p99"),
    (Key::StatsDropped, "Quadros perdidos"),
    (Key::StatsAudioUpload, "Áudio e upload"),
    (Key::StatsUploadByChannel, "Upload por canal"),
    (Key::StatsFrameTime, "Tempo por quadro"),
    (Key::StatsCaptureToOutput, "Da captura à saída"),
    (Key::StatsCaptureToPreview, "Da captura à prévia"),
    (Key::StatsEncode, "Codificação"),
    (Key::StatsLostCapture, "Captura"),
    (Key::StatsLostCanvas, "Tela"),
    (Key::StatsLostEncoder, "Codificador"),
    (Key::StatsLostNetwork, "Rede"),
    (Key::StatsAudioUnderruns, "Falhas de áudio (underruns)"),
    (Key::StatsUpload, "Upload"),
    (Key::StatsQuantiles, "{p50} / {p95} / {p99} ms"),
    (Key::StatsMegabits, "{rate} Mbit/s"),
    (Key::StatsNoneLost, "Nenhum perdido"),
    (Key::StatsLostOne, "Um perdido"),
    (Key::StatsLostMany, "{count} perdidos"),
];
