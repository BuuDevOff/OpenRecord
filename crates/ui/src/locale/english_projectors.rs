//! The English table of the fullscreen projectors (ADR-0166, ADR-0334).

use super::Key;

/// The keys of the projectors with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::ProjectorButton, "Fullscreen projector"),
    (Key::ProjectorWindowTitle, "Projector - Open Record"),
    (Key::ProjectorPreview, "Preview"),
    (Key::ProjectorProgram, "Program: {canvas}"),
    (
        Key::ProjectorDisplay,
        "Display {number} ({width} × {height})",
    ),
    (Key::ProjectorMainDisplay, "Main"),
    (Key::ProjectorShowing, "Showing"),
    (Key::ProjectorCloseAll, "Close every projector"),
    (Key::ProjectorEscape, "Escape closes a projector."),
    (
        Key::ProjectorClosedDisplay,
        "The projector closed: its display is no longer connected.",
    ),
    (
        Key::ProjectorClosedCanvas,
        "The projector closed: its canvas was turned off.",
    ),
    (
        Key::ProjectorClosedScene,
        "The projector closed: its scene is no longer in the open collection.",
    ),
    (
        Key::ProjectorNotOpened,
        "The projector's window could not be opened. Try again, or pick another display.",
    ),
    (
        Key::ProjectorNoDisplay,
        "The projector did not open: that display is not connected.",
    ),
    (
        Key::ProjectorNoCanvas,
        "The projector did not open: that canvas is turned off.",
    ),
    (
        Key::ProjectorNoScene,
        "The projector did not open: that scene no longer exists.",
    ),
    (
        Key::ProjectorUnavailable,
        "Projectors are not available in this build.",
    ),
];
