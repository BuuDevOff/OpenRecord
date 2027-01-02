//! The German texts of `english_projectors.rs`.

use super::Key;

/// The keys of the projectors with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::ProjectorButton, "Vollbildprojektor"),
    (Key::ProjectorWindowTitle, "Projektor - Open Record"),
    (Key::ProjectorPreview, "Vorschau"),
    (Key::ProjectorProgram, "Programm: {canvas}"),
    (
        Key::ProjectorDisplay,
        "Bildschirm {number} ({width} × {height})",
    ),
    (Key::ProjectorMainDisplay, "Haupt"),
    (Key::ProjectorShowing, "Aktiv"),
    (Key::ProjectorCloseAll, "Alle Projektoren schließen"),
    (Key::ProjectorEscape, "Esc schließt einen Projektor."),
    (
        Key::ProjectorClosedDisplay,
        "Projektor geschlossen: Sein Bildschirm ist nicht mehr angeschlossen.",
    ),
    (
        Key::ProjectorClosedCanvas,
        "Projektor geschlossen: Seine Leinwand wurde ausgeschaltet.",
    ),
    (
        Key::ProjectorClosedScene,
        "Projektor geschlossen: Seine Szene ist nicht mehr in der offenen Sammlung.",
    ),
    (
        Key::ProjectorNotOpened,
        "Das Projektorfenster ging nicht auf. Erneut versuchen oder anderen Bildschirm \
         wählen.",
    ),
    (
        Key::ProjectorNoDisplay,
        "Der Projektor wurde nicht geöffnet: Dieser Bildschirm ist nicht angeschlossen.",
    ),
    (
        Key::ProjectorNoCanvas,
        "Der Projektor wurde nicht geöffnet: Diese Leinwand ist ausgeschaltet.",
    ),
    (
        Key::ProjectorNoScene,
        "Der Projektor wurde nicht geöffnet: Diese Szene gibt es nicht mehr.",
    ),
    (
        Key::ProjectorUnavailable,
        "In dieser Version gibt es keine Projektoren.",
    ),
];
