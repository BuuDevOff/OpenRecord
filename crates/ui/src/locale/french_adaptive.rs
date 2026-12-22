//! The French table of the adaptive resource policy (ADR-0220,
//! ADR-0266): its section in Settings > Advanced and the steps it
//! announces.

use super::Key;

/// The keys of the adaptive resource policy with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // Réglages > Avancé.
    (Key::AdaptiveSection, "Ressources adaptatives"),
    (Key::AdaptiveSwitch, "S’adapter à la charge"),
    (
        Key::AdaptiveSwitchHelp,
        "Désactivé par défaut. Tant que l’ordinateur reste chargé, Open Record réduit la \
         taille de l’aperçu, puis le débit du direct, un palier à la fois, et vous prévient \
         à chaque palier. Il les remonte quand la charge baisse.",
    ),
    (
        Key::AdaptiveSwitchHelpPreview,
        "Désactivé par défaut. Tant que l’ordinateur reste chargé, Open Record réduit la \
         taille de l’aperçu, un palier à la fois, et vous prévient à chaque palier. Il la \
         remonte quand la charge baisse. L’encodeur logiciel de cet ordinateur ne peut pas \
         changer le débit du direct en cours de route.",
    ),
    (Key::AdaptiveRecording, "Peut réduire l’enregistrement"),
    (
        Key::AdaptiveRecordingHelp,
        "Un enregistrement et un direct partagent un encodeur\u{a0}: réduire le débit du \
         direct réduit aussi celui de l’enregistrement. Désactivé\u{a0}: le direct n’est \
         jamais réduit pendant un enregistrement.",
    ),
    (Key::AdaptiveFloor, "Débit minimal du direct"),
    (
        Key::AdaptiveFloorHelp,
        "Le direct n’est jamais envoyé sous cette part de son débit.",
    ),
    (Key::AdaptiveFloorChoice, "{percent}\u{a0}%"),
    (
        Key::AdaptiveUnavailable,
        "Les ressources adaptatives ne sont pas disponibles dans cette version.",
    ),
    (
        Key::AdaptiveNotSaved,
        "Le réglage des ressources adaptatives n’a pas été enregistré, mais s’applique \
         jusqu’à la fermeture d’Open Record\u{a0}: {reason}",
    ),
    // Les paliers, annoncés en notifications.
    (
        Key::AdaptivePreviewReduced,
        "L’aperçu est dessiné aux trois quarts de sa taille tant que l’ordinateur est chargé.",
    ),
    (
        Key::AdaptivePreviewLowest,
        "L’aperçu est dessiné à la moitié de sa taille tant que l’ordinateur est chargé.",
    ),
    (
        Key::AdaptivePreviewFull,
        "L’aperçu est de nouveau dessiné comme vous l’avez choisi.",
    ),
    (
        Key::AdaptiveStreamLowered,
        "Le direct est envoyé à {percent}\u{a0}% de son débit tant que l’ordinateur est \
         chargé.",
    ),
    (
        Key::AdaptiveStreamFull,
        "Le direct a retrouvé tout son débit.",
    ),
    (
        Key::AdaptiveRecordingFollows,
        "L’enregistrement partage l’encodeur du direct et le suit.",
    ),
];
