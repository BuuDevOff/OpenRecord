//! The French table of the source inspector's panel (ADR-0294).

use super::Key;

/// The keys whose French text is the English one.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[Key::InspectAlpha, Key::InspectMagenta];

/// The keys of the source inspector's panel with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::InspectCloseName, "Fermer l’inspecteur"),
    (Key::InspectClose, "Fermer"),
    (
        Key::InspectInstances,
        "Cette source est utilisée à {count}\u{a0}endroits. Les réglages d’ici ne concernent \
         que celui-ci.",
    ),
    (Key::InspectItemOpacity, "Opacité de l’élément"),
    (Key::InspectBlend, "Mode de fusion"),
    (Key::InspectBlendName, "Mode de fusion {mode}"),
    (Key::InspectFilterOn, "{filter} {number} activé"),
    (Key::InspectUp, "Monter"),
    (Key::InspectDown, "Descendre"),
    (Key::InspectRemove, "Retirer"),
    (Key::InspectUpName, "Monter {filter} {number}"),
    (Key::InspectDownName, "Descendre {filter} {number}"),
    (Key::InspectRemoveName, "Retirer {filter} {number}"),
    (Key::InspectKeyColor, "Couleur de clé"),
    (Key::InspectKeyColorName, "Couleur de clé {name}"),
    (Key::InspectChooseName, "Choisir l’image du masque"),
    (Key::InspectChoose, "Choisir…"),
    (
        Key::InspectNoImage,
        "Aucune image\u{a0}: rien n’est masqué.",
    ),
    (Key::InspectClearName, "Retirer l’image du masque"),
    (Key::InspectClear, "Effacer"),
    (Key::InspectMaskChannel, "Canal du masque"),
    (Key::InspectChannel, "Canal"),
    (Key::InspectAlpha, "Alpha"),
    (Key::InspectLuma, "Luminance"),
    (Key::InspectMaskChannelName, "Canal du masque {name}"),
    (Key::InspectInvertName, "Inverser le masque"),
    (Key::InspectInvert, "Inverser"),
    (Key::InspectTitle, "Effets de {name}"),
    (
        Key::InspectFilters,
        "Filtres, dans l’ordre où ils s’appliquent",
    ),
    (Key::InspectNoFilter, "Aucun filtre pour l’instant."),
    (
        Key::InspectNoSource,
        "Seul un élément qui affiche une source accepte une opacité, un mode de fusion ou des filtres.",
    ),
    (
        Key::InspectNotApplied,
        "La modification n’a pas été appliquée\u{a0}: {error}.",
    ),
    (Key::InspectMagenta, "Magenta"),
    (Key::InspectReconnectName, "Reconnecter la source"),
];
