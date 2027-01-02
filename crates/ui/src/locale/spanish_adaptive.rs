//! The Spanish texts of `english_adaptive.rs`.

use super::Key;

/// The keys of the adaptive resource policy with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::AdaptiveSection, "Recursos adaptativos"),
    (Key::AdaptiveSwitch, "Adaptarse a la carga"),
    (
        Key::AdaptiveSwitchHelp,
        "Cuando el equipo está sobrecargado, reduce el tamaño de la vista previa, luego la tasa de \
         bits de la transmisión, y te avisa.",
    ),
    (
        Key::AdaptiveSwitchHelpPreview,
        "Cuando el equipo está sobrecargado, reduce el tamaño de la vista previa y te avisa. El \
         codificador por software de este equipo no puede cambiar la tasa de bits de la \
         transmisión en marcha.",
    ),
    (Key::AdaptiveRecording, "Puede reducir la grabación"),
    (
        Key::AdaptiveRecordingHelp,
        "Comparten un codificador: si baja la tasa de bits de la transmisión, baja también la de \
         la grabación.",
    ),
    (Key::AdaptiveFloor, "Tasa de bits mínima de la transmisión"),
    (Key::AdaptiveFloorHelp, "La transmisión nunca baja de esta parte de su tasa de bits."),
    (Key::AdaptiveFloorChoice, "{percent}\u{a0}%"),
    (Key::AdaptiveUnavailable, "Los recursos adaptativos no están disponibles en esta versión."),
    (
        Key::AdaptiveNotSaved,
        "El ajuste de recursos adaptativos no se guardó, pero se aplica hasta que se cierre Open \
         Record: {reason}",
    ),
    (
        Key::AdaptivePreviewReduced,
        "La vista previa se dibuja a tres cuartos de su tamaño mientras el equipo esté \
         sobrecargado.",
    ),
    (
        Key::AdaptivePreviewLowest,
        "La vista previa se dibuja a la mitad de su tamaño mientras el equipo esté sobrecargado.",
    ),
    (Key::AdaptivePreviewFull, "La vista previa vuelve a dibujarse como elegiste."),
    (
        Key::AdaptiveStreamLowered,
        "La transmisión se envía al {percent}\u{a0}% de su tasa de bits mientras el equipo esté \
         sobrecargado.",
    ),
    (Key::AdaptiveStreamFull, "La transmisión recuperó toda su tasa de bits."),
    (
        Key::AdaptiveRecordingFollows,
        "La grabación comparte el codificador de la transmisión y la sigue.",
    ),
];
