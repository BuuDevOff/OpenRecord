//! The German texts of `english_adaptive.rs`.

use super::Key;

/// The keys of the adaptive resource policy with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::AdaptiveSection, "Adaptive Ressourcen"),
    (Key::AdaptiveSwitch, "An die Last anpassen"),
    (
        Key::AdaptiveSwitchHelp,
        "Verkleinert bei überlastetem Computer die Vorschau, senkt dann die Bitrate des \
         Streams und sagt es Ihnen.",
    ),
    (
        Key::AdaptiveSwitchHelpPreview,
        "Verkleinert bei überlastetem Computer die Vorschau und sagt es Ihnen. Der \
         Software-Encoder dieses Computers kann die Bitrate eines laufenden Streams nicht \
         ändern.",
    ),
    (Key::AdaptiveRecording, "Darf die Aufnahme senken"),
    (
        Key::AdaptiveRecordingHelp,
        "Beide teilen sich einen Encoder: Sinkt die Bitrate des Streams, sinkt auch die \
         der Aufnahme.",
    ),
    (Key::AdaptiveFloor, "Niedrigste Stream-Bitrate"),
    (
        Key::AdaptiveFloorHelp,
        "Der Stream wird nie unter diesem Anteil seiner Bitrate gesendet.",
    ),
    (Key::AdaptiveFloorChoice, "{percent}\u{a0}%"),
    (
        Key::AdaptiveUnavailable,
        "In dieser Version gibt es keine adaptiven Ressourcen.",
    ),
    (
        Key::AdaptiveNotSaved,
        "Die Einstellung zu adaptiven Ressourcen wurde nicht gespeichert, gilt aber, bis \
         Open Record geschlossen wird: {reason}",
    ),
    (
        Key::AdaptivePreviewReduced,
        "Die Vorschau wird in drei Vierteln ihrer Größe gezeichnet, solange der Computer \
         ausgelastet ist.",
    ),
    (
        Key::AdaptivePreviewLowest,
        "Die Vorschau wird in halber Größe gezeichnet, solange der Computer ausgelastet \
         ist.",
    ),
    (
        Key::AdaptivePreviewFull,
        "Die Vorschau wird wieder so gezeichnet, wie Sie es gewählt haben.",
    ),
    (
        Key::AdaptiveStreamLowered,
        "Der Stream wird mit {percent}\u{a0}% seiner Bitrate gesendet, solange der \
         Computer ausgelastet ist.",
    ),
    (
        Key::AdaptiveStreamFull,
        "Der Stream hat wieder seine volle Bitrate.",
    ),
    (
        Key::AdaptiveRecordingFollows,
        "Die Aufnahme nutzt den Encoder des Streams mit und folgt ihm.",
    ),
];
