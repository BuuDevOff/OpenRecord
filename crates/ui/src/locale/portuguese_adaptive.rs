//! The Portuguese texts of `english_adaptive.rs`.

use super::Key;

/// The keys of the adaptive resource policy with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::AdaptiveSection, "Recursos adaptativos"),
    (Key::AdaptiveSwitch, "Adaptar-se à carga"),
    (
        Key::AdaptiveSwitchHelp,
        "Enquanto o computador está sobrecarregado, reduz o tamanho da prévia, depois \
         a taxa de bits da transmissão, e avisa você.",
    ),
    (
        Key::AdaptiveSwitchHelpPreview,
        "Enquanto o computador está sobrecarregado, reduz o tamanho da prévia e avisa \
         você. O codificador por software deste computador não consegue mudar a taxa \
         de bits durante a transmissão.",
    ),
    (Key::AdaptiveRecording, "Pode reduzir a gravação"),
    (
        Key::AdaptiveRecordingHelp,
        "As duas usam o mesmo codificador, então reduzir a taxa de bits da transmissão \
         também reduz a da gravação.",
    ),
    (Key::AdaptiveFloor, "Menor taxa de bits da transmissão"),
    (
        Key::AdaptiveFloorHelp,
        "A transmissão nunca é enviada abaixo desta porcentagem da taxa de bits dela.",
    ),
    (Key::AdaptiveFloorChoice, "{percent}%"),
    (
        Key::AdaptiveUnavailable,
        "Os recursos adaptativos não estão disponíveis nesta versão.",
    ),
    (
        Key::AdaptiveNotSaved,
        "A configuração dos recursos adaptativos não foi salva, mas vale até o Open \
         Record ser fechado: {reason}",
    ),
    (
        Key::AdaptivePreviewReduced,
        "A prévia é desenhada com três quartos do tamanho enquanto o computador está \
         sobrecarregado.",
    ),
    (
        Key::AdaptivePreviewLowest,
        "A prévia é desenhada com metade do tamanho enquanto o computador está \
         sobrecarregado.",
    ),
    (
        Key::AdaptivePreviewFull,
        "A prévia voltou a ser desenhada como você escolheu.",
    ),
    (
        Key::AdaptiveStreamLowered,
        "A transmissão é enviada a {percent}% da taxa de bits enquanto o computador \
         está sobrecarregado.",
    ),
    (
        Key::AdaptiveStreamFull,
        "A transmissão voltou à taxa de bits completa.",
    ),
    (
        Key::AdaptiveRecordingFollows,
        "A gravação usa o mesmo codificador da transmissão e a acompanha.",
    ),
];
