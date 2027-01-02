//! The Spanish texts of `english_panels.rs`.

use super::Key;

/// The keys of the panels' windows with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::PanelWindowScenes, "Escenas y fuentes"),
    (Key::PanelWindowTitle, "{panel} - Open Record"),
    (Key::PanelWindowOpen, "Abrir en su propia ventana"),
    (
        Key::PanelWindowOpenName,
        "{panel}: abrir en su propia ventana",
    ),
    (Key::PanelWindowReturn, "Devolver a la ventana principal"),
    (
        Key::PanelWindowChannelsAway,
        "Los canales están en su propia ventana. Ciérrala para traerlos de vuelta aquí.",
    ),
    (
        Key::PanelWindowChatWaits,
        "Aún no se ha entrado en los chats: Open Record no contacta con ningún servidor al \
         iniciarse.",
    ),
    (Key::PanelWindowChatJoin, "Entrar en los chats"),
    (
        Key::PanelWindowNotOpened,
        "No se pudo abrir la ventana de {panel}. El panel se queda en la ventana principal.",
    ),
    (
        Key::PanelWindowNotSaved,
        "No se pudo guardar la posición de las ventanas de los paneles: {reason}. El próximo \
         cambio lo intentará de nuevo.",
    ),
];
