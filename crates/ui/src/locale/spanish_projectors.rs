//! The Spanish texts of `english_projectors.rs`.

use super::Key;

/// The keys of the projectors with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::ProjectorButton, "Proyector a pantalla completa"),
    (Key::ProjectorWindowTitle, "Proyector - Open Record"),
    (Key::ProjectorPreview, "Vista previa"),
    (Key::ProjectorProgram, "Programa: {canvas}"),
    (
        Key::ProjectorDisplay,
        "Pantalla {number} ({width} × {height})",
    ),
    (Key::ProjectorMainDisplay, "Principal"),
    (Key::ProjectorShowing, "En pantalla"),
    (Key::ProjectorCloseAll, "Cerrar todos los proyectores"),
    (Key::ProjectorEscape, "Escape cierra un proyector."),
    (
        Key::ProjectorClosedDisplay,
        "El proyector se cerró: su pantalla ya no está conectada.",
    ),
    (
        Key::ProjectorClosedCanvas,
        "El proyector se cerró: su lienzo se desactivó.",
    ),
    (
        Key::ProjectorClosedScene,
        "El proyector se cerró: su escena ya no está en la colección abierta.",
    ),
    (
        Key::ProjectorNotOpened,
        "No se pudo abrir la ventana del proyector. Vuelve a intentarlo o elige otra pantalla.",
    ),
    (
        Key::ProjectorNoDisplay,
        "El proyector no se abrió: esa pantalla no está conectada.",
    ),
    (
        Key::ProjectorNoCanvas,
        "El proyector no se abrió: ese lienzo está desactivado.",
    ),
    (
        Key::ProjectorNoScene,
        "El proyector no se abrió: esa escena ya no existe.",
    ),
    (
        Key::ProjectorUnavailable,
        "Los proyectores no están disponibles en esta versión.",
    ),
];
