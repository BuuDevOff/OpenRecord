//! The Portuguese texts of `english_inspector.rs`.

use super::Key;

/// The keys of the source inspector with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::InspectorColorCorrection, "Correção de cor"),
    (Key::InspectorChroma, "Chroma key"),
    (Key::InspectorImageMask, "Máscara de imagem"),
    (
        Key::InspectorAddColorCorrection,
        "Adicionar correção de cor",
    ),
    (Key::InspectorAddChroma, "Adicionar chroma key"),
    (Key::InspectorAddImageMask, "Adicionar máscara de imagem"),
    (Key::InspectorBlendNormal, "Normal"),
    (Key::InspectorBlendAdd, "Adição"),
    (Key::InspectorBlendMultiply, "Multiplicação"),
    (Key::InspectorBlendScreen, "Divisão"),
    (Key::InspectorBrightness, "Brilho"),
    (Key::InspectorContrast, "Contraste"),
    (Key::InspectorSaturation, "Saturação"),
    (Key::InspectorGamma, "Gama"),
    (Key::InspectorHueShift, "Mudança de matiz"),
    (Key::InspectorOpacity, "Opacidade"),
    (Key::InspectorSimilarity, "Similaridade"),
    (Key::InspectorSmoothness, "Suavidade"),
    (Key::InspectorSpill, "Redução de vazamento"),
    (Key::InspectorKeyRed, "Vermelho do chroma"),
    (Key::InspectorKeyGreen, "Verde do chroma"),
    (Key::InspectorKeyBlue, "Azul do chroma"),
    (Key::InspectorSource, "Fonte"),
    (Key::InspectorScene, "Cena"),
    (Key::InspectorKnobName, "{filter} {knob}"),
    (Key::InspectorFilterName, "{filter} {place} de {count}"),
    (
        Key::InspectorFilterNameOff,
        "{filter} {place} de {count}, filtro desativado",
    ),
    (Key::InspectPluginFilters, "Filtros feitos por plugins"),
    (Key::InspectPluginAdd, "Adicionar {name}"),
    (
        Key::InspectPluginRunning,
        "Feito por um plugin. É aplicado antes dos filtros do próprio Open Record.",
    ),
    (
        Key::InspectPluginStarting,
        "O plugin está iniciando. Até lá, a fonte aparece sem este filtro.",
    ),
    (
        Key::InspectPluginOff,
        "O plugin está desativado, então a fonte aparece sem este filtro. Ative-o em \
         Configurações > Plugins.",
    ),
    (
        Key::InspectPluginStopped,
        "O plugin parou inesperadamente, então a fonte aparece sem este filtro. \
         Configurações > Plugins informa se ele vai iniciar de novo.",
    ),
    (
        Key::InspectPluginMissing,
        "O plugin não está instalado, então a fonte aparece sem este filtro.",
    ),
    (
        Key::InspectPluginLate,
        "O plugin demora demais, então a fonte aparece sem este filtro até ele \
         responder.",
    ),
    (
        Key::InspectPluginUnreadable,
        "A imagem desta fonte fica na placa de vídeo, onde os plugins não podem \
         filtrá-la, então ela aparece sem este filtro.",
    ),
    (
        Key::InspectPluginLateCount,
        "Vezes em que uma fonte apareceu sem ele desde que o Open Record iniciou, \
         porque o plugin demorou demais: {count}.",
    ),
];
