//! The Portuguese texts of `english_plugin_actions.rs`.

use super::Key;

/// The keys with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::PluginsConsentMediaSession,
        "Ver o que este computador está tocando: o título, o artista, o álbum e a capa",
    ),
    (
        Key::PluginsConsentHotkeys,
        "Oferecer ações às quais você pode dar atalhos",
    ),
    (
        Key::NoticePlayingNotTold,
        "{name} não recebe o que está tocando",
    ),
    (
        Key::NoticePlayingNotToldBody,
        "Este sistema não informa ao Open Record o que os outros programas tocam. O \
         plugin funciona sem isso.",
    ),
    (Key::HotkeysPlugins, "Ações de plugins"),
    (
        Key::HotkeysPluginsHint,
        "O que os plugins em execução permitem que você faça. Um atalho funciona em \
         todos os programas assim que você o escolhe.",
    ),
    (Key::HotkeysPluginAction, "{name}: {action}"),
    (Key::HotkeysPluginRemove, "Remover"),
    (Key::HotkeysPluginRemoveName, "Remover o atalho de {action}"),
    (
        Key::HotkeysPluginIdle,
        "{keys} não faz nada aqui: outro atalho usa essas teclas agora. Escolha outras \
         teclas.",
    ),
    (
        Key::HotkeysTakenByPlugin,
        "{keys} já está em uso por “{action}” do plugin {name}. Escolha outras teclas \
         ou altere esse atalho primeiro.",
    ),
    (Key::RailPluginActions, "Ações"),
    (
        Key::RailPluginActionLost,
        "Não foi possível enviar o pedido ao plugin. Ele pode ter parado.",
    ),
];
