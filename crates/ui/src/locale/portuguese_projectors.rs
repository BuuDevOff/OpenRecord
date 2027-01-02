//! The Portuguese texts of `english_projectors.rs`.

use super::Key;

/// The keys of the projectors with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::ProjectorButton, "Projetor em tela cheia"),
    (Key::ProjectorWindowTitle, "Projetor - Open Record"),
    (Key::ProjectorPreview, "Prévia"),
    (Key::ProjectorProgram, "Programa: {canvas}"),
    (
        Key::ProjectorDisplay,
        "Monitor {number} ({width} × {height})",
    ),
    (Key::ProjectorMainDisplay, "Principal"),
    (Key::ProjectorShowing, "Em exibição"),
    (Key::ProjectorCloseAll, "Fechar todos os projetores"),
    (Key::ProjectorEscape, "Esc fecha um projetor."),
    (
        Key::ProjectorClosedDisplay,
        "O projetor fechou: o monitor dele não está mais conectado.",
    ),
    (
        Key::ProjectorClosedCanvas,
        "O projetor fechou: a tela dele foi desativada.",
    ),
    (
        Key::ProjectorClosedScene,
        "O projetor fechou: a cena dele não está mais na coleção aberta.",
    ),
    (
        Key::ProjectorNotOpened,
        "Não foi possível abrir a janela do projetor. Tente de novo ou escolha outro \
         monitor.",
    ),
    (
        Key::ProjectorNoDisplay,
        "O projetor não abriu: esse monitor não está conectado.",
    ),
    (
        Key::ProjectorNoCanvas,
        "O projetor não abriu: essa tela está desativada.",
    ),
    (
        Key::ProjectorNoScene,
        "O projetor não abriu: essa cena não existe mais.",
    ),
    (
        Key::ProjectorUnavailable,
        "Os projetores não estão disponíveis nesta versão.",
    ),
];
