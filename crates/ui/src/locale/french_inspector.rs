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
    // Filters made by plugins (ADR-0451).
    (
        Key::InspectPluginFilters,
        "Filtres produits par des extensions",
    ),
    (Key::InspectPluginAdd, "Ajouter {name}"),
    (
        Key::InspectPluginRunning,
        "Produit par une extension. Il s’applique avant les filtres d’Open Record.",
    ),
    (
        Key::InspectPluginStarting,
        "L’extension démarre. D’ici là, la source s’affiche sans ce filtre.",
    ),
    (
        Key::InspectPluginOff,
        "L’extension est désactivée\u{a0}: la source s’affiche sans ce filtre. Activez-la dans Paramètres > Extensions.",
    ),
    (
        Key::InspectPluginStopped,
        "L’extension s’est arrêtée de façon inattendue\u{a0}: la source s’affiche sans ce filtre. Paramètres > Extensions indique si elle redémarre.",
    ),
    (
        Key::InspectPluginMissing,
        "L’extension n’est pas installée\u{a0}: la source s’affiche sans ce filtre.",
    ),
    (
        Key::InspectPluginLate,
        "L’extension est trop lente\u{a0}: la source s’affiche sans ce filtre tant qu’elle ne répond pas.",
    ),
    (
        Key::InspectPluginUnreadable,
        "L’image de cette source reste sur la carte graphique, où les extensions ne peuvent pas la filtrer\u{a0}: elle s’affiche sans ce filtre.",
    ),
    (
        Key::InspectPluginLateCount,
        "Nombre de fois où une source s’est affichée sans lui depuis le démarrage d’Open Record, l’extension étant trop lente\u{a0}: {count}.",
    ),
];
