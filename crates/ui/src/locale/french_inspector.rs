//! The French table of the source inspector (ADR-0207).

use super::Key;

/// The keys of the source inspector whose French text is the English
/// one.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[
    Key::InspectorBlendNormal,
    Key::InspectorSaturation,
    Key::InspectorGamma,
    Key::InspectorSource,
    Key::InspectorKnobName,
];

/// The keys of the source inspector with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::InspectorColorCorrection, "Correction colorimétrique"),
    (Key::InspectorChroma, "Incrustation chromatique"),
    (Key::InspectorImageMask, "Masque d’image"),
    (
        Key::InspectorAddColorCorrection,
        "Ajouter une correction colorimétrique",
    ),
    (
        Key::InspectorAddChroma,
        "Ajouter une incrustation chromatique",
    ),
    (Key::InspectorAddImageMask, "Ajouter un masque d’image"),
    (Key::InspectorBlendNormal, "Normal"),
    (Key::InspectorBlendAdd, "Addition"),
    (Key::InspectorBlendMultiply, "Produit"),
    (Key::InspectorBlendScreen, "Superposition"),
    (Key::InspectorBrightness, "Luminosité"),
    (Key::InspectorContrast, "Contraste"),
    (Key::InspectorSaturation, "Saturation"),
    (Key::InspectorGamma, "Gamma"),
    (Key::InspectorHueShift, "Décalage de teinte"),
    (Key::InspectorOpacity, "Opacité"),
    (Key::InspectorSimilarity, "Similarité"),
    (Key::InspectorSmoothness, "Lissage"),
    (Key::InspectorSpill, "Réduction du débordement"),
    (Key::InspectorKeyRed, "Rouge de la clé"),
    (Key::InspectorKeyGreen, "Vert de la clé"),
    (Key::InspectorKeyBlue, "Bleu de la clé"),
    (Key::InspectorSource, "Source"),
    (Key::InspectorScene, "Scène"),
    (Key::InspectorKnobName, "{filter} {knob}"),
    (Key::InspectorFilterName, "{filter} {place} sur {count}"),
    (
        Key::InspectorFilterNameOff,
        "{filter} {place} sur {count}, désactivé",
    ),
];
