//! The French table of the media figures of the Performance panel
//! (ADR-0240).

use super::Key;

/// The keys of the media figures whose French text is the English one.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[
    Key::StatsLostCapture,
    Key::StatsQuantiles,
    Key::StatsKilobits,
    Key::StatsMegabits,
];

/// The keys of the media figures with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // Sections.
    (Key::StatsRender, "Rendu, p50 / p95 / p99"),
    (Key::StatsDropped, "Images perdues"),
    (Key::StatsAudioUpload, "Audio et envoi"),
    (Key::StatsUploadByChannel, "Envoi par chaîne"),
    // Rows.
    (Key::StatsFrameTime, "Temps par image"),
    (Key::StatsCaptureToOutput, "De la capture à la sortie"),
    (Key::StatsCaptureToPreview, "De la capture à l’aperçu"),
    (Key::StatsEncode, "Encodage"),
    (Key::StatsLostCapture, "Capture"),
    (Key::StatsLostCanvas, "Canevas"),
    (Key::StatsLostEncoder, "Encodeur"),
    (Key::StatsLostNetwork, "Réseau"),
    (Key::StatsAudioUnderruns, "Blocs audio manquants"),
    (Key::StatsUpload, "Envoi"),
    // Figures.
    (Key::StatsQuantiles, "{p50} / {p95} / {p99} ms"),
    (Key::StatsKilobits, "{rate} kbit/s"),
    (Key::StatsMegabits, "{rate} Mbit/s"),
    (Key::StatsNoneLost, "Aucune perdue"),
    (Key::StatsLostOne, "Une perdue"),
    (Key::StatsLostMany, "{count} perdues"),
];
