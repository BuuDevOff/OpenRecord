//! The Portuguese texts of `english_panels.rs`.

use super::Key;

/// The keys of the panels' windows with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::PanelWindowScenes, "Cenas e fontes"),
    (Key::PanelWindowTitle, "{panel} - Open Record"),
    (Key::PanelWindowOpen, "Abrir em janela própria"),
    (Key::PanelWindowOpenName, "{panel}: abrir em janela própria"),
    (Key::PanelWindowReturn, "Voltar para a janela principal"),
    (
        Key::PanelWindowChannelsAway,
        "Os canais estão em uma janela própria. Feche-a para trazê-los de volta para \
         cá.",
    ),
    (
        Key::PanelWindowChatWaits,
        "Os chats ainda não foram conectados: o Open Record não acessa nenhum servidor \
         ao iniciar.",
    ),
    (Key::PanelWindowChatJoin, "Entrar nos chats"),
    (
        Key::PanelWindowNotOpened,
        "Não foi possível abrir a janela de {panel}. O painel continua na janela \
         principal.",
    ),
    (
        Key::PanelWindowNotSaved,
        "Não foi possível salvar a posição das janelas dos painéis: {reason}. A \
         próxima mudança tenta de novo.",
    ),
];
