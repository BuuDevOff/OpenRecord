//! The French table of the fullscreen projectors (ADR-0166, ADR-0334).

use super::Key;

/// The keys of the projectors with their French text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::ProjectorButton, "Projecteur plein écran"),
    (Key::ProjectorWindowTitle, "Projecteur - Open Record"),
    (Key::ProjectorPreview, "Aperçu"),
    (Key::ProjectorProgram, "Programme\u{a0}: {canvas}"),
    (Key::ProjectorDisplay, "Écran {number} ({width} × {height})"),
    (Key::ProjectorMainDisplay, "Principal"),
    (Key::ProjectorShowing, "Affiché"),
    (Key::ProjectorCloseAll, "Fermer tous les projecteurs"),
    (Key::ProjectorEscape, "Échap ferme un projecteur."),
    (
        Key::ProjectorClosedDisplay,
        "Le projecteur s’est fermé\u{a0}: son écran n’est plus connecté.",
    ),
    (
        Key::ProjectorClosedCanvas,
        "Le projecteur s’est fermé\u{a0}: son canevas a été désactivé.",
    ),
    (
        Key::ProjectorClosedScene,
        "Le projecteur s’est fermé\u{a0}: sa scène n’est plus dans la collection ouverte.",
    ),
    (
        Key::ProjectorNotOpened,
        "La fenêtre du projecteur n’a pas pu s’ouvrir. Réessayez, ou choisissez un autre écran.",
    ),
    (
        Key::ProjectorNoDisplay,
        "Le projecteur ne s’est pas ouvert\u{a0}: cet écran n’est pas connecté.",
    ),
    (
        Key::ProjectorNoCanvas,
        "Le projecteur ne s’est pas ouvert\u{a0}: ce canevas est désactivé.",
    ),
    (
        Key::ProjectorNoScene,
        "Le projecteur ne s’est pas ouvert\u{a0}: cette scène n’existe plus.",
    ),
    (
        Key::ProjectorUnavailable,
        "Les projecteurs ne sont pas disponibles dans cette version.",
    ),
];
