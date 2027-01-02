//! The Spanish texts of `english_inspector.rs`.

use super::Key;

/// The keys of the source inspector with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::InspectorColorCorrection, "Corrección de color"),
    (Key::InspectorChroma, "Croma"),
    (Key::InspectorImageMask, "Máscara de imagen"),
    (
        Key::InspectorAddColorCorrection,
        "Añadir corrección de color",
    ),
    (Key::InspectorAddChroma, "Añadir croma"),
    (Key::InspectorAddImageMask, "Añadir máscara de imagen"),
    (Key::InspectorBlendNormal, "Normal"),
    (Key::InspectorBlendAdd, "Sumar"),
    (Key::InspectorBlendMultiply, "Multiplicar"),
    (Key::InspectorBlendScreen, "Trama"),
    (Key::InspectorBrightness, "Brillo"),
    (Key::InspectorContrast, "Contraste"),
    (Key::InspectorSaturation, "Saturación"),
    (Key::InspectorGamma, "Gamma"),
    (Key::InspectorHueShift, "Cambio de tono"),
    (Key::InspectorOpacity, "Opacidad"),
    (Key::InspectorSimilarity, "Similitud"),
    (Key::InspectorSmoothness, "Suavidad"),
    (Key::InspectorSpill, "Reducción del derrame"),
    (Key::InspectorKeyRed, "Rojo del croma"),
    (Key::InspectorKeyGreen, "Verde del croma"),
    (Key::InspectorKeyBlue, "Azul del croma"),
    (Key::InspectorSource, "Fuente"),
    (Key::InspectorScene, "Escena"),
    (Key::InspectorKnobName, "{filter} {knob}"),
    (Key::InspectorFilterName, "{filter} {place} de {count}"),
    (
        Key::InspectorFilterNameOff,
        "{filter} {place} de {count}, desactivado",
    ),
    (Key::InspectPluginFilters, "Filtros creados por plugins"),
    (Key::InspectPluginAdd, "Añadir {name}"),
    (
        Key::InspectPluginRunning,
        "Creado por un plugin. Se aplica antes que los filtros propios de Open Record.",
    ),
    (
        Key::InspectPluginStarting,
        "El plugin se está iniciando. Hasta entonces, la fuente se muestra sin este filtro.",
    ),
    (
        Key::InspectPluginOff,
        "El plugin está desactivado, así que la fuente se muestra sin este filtro. Actívalo en \
         Ajustes > Plugins.",
    ),
    (
        Key::InspectPluginStopped,
        "El plugin se detuvo de forma inesperada, así que la fuente se muestra sin este filtro. \
         Ajustes > Plugins indica si vuelve a iniciarse.",
    ),
    (
        Key::InspectPluginMissing,
        "El plugin no está instalado, así que la fuente se muestra sin este filtro.",
    ),
    (
        Key::InspectPluginLate,
        "El plugin tarda demasiado, así que la fuente se muestra sin este filtro hasta que \
         responda.",
    ),
    (
        Key::InspectPluginUnreadable,
        "La imagen de esta fuente se queda en la tarjeta gráfica, donde los plugins no pueden \
         filtrarla, así que se muestra sin este filtro.",
    ),
    (
        Key::InspectPluginLateCount,
        "Veces que una fuente se mostró sin él desde que se inició Open Record, porque el plugin \
         tardó demasiado: {count}.",
    ),
];
