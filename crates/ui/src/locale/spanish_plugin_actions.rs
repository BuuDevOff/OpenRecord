//! The Spanish texts of `english_plugin_actions.rs`.

use super::Key;

/// The keys with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::PluginsConsentMediaSession,
        "Ver lo que reproduce este equipo: el título, el artista, el álbum y su imagen",
    ),
    (
        Key::PluginsConsentHotkeys,
        "Ofrecer acciones a las que puedes dar un atajo",
    ),
    (
        Key::NoticePlayingNotTold,
        "{name} no recibe lo que se reproduce",
    ),
    (
        Key::NoticePlayingNotToldBody,
        "Este sistema no comunica a Open Record lo que reproducen otros programas. El plugin \
         funciona sin ello.",
    ),
    (Key::HotkeysPlugins, "Acciones de los plugins"),
    (
        Key::HotkeysPluginsHint,
        "Lo que te permiten hacer los plugins en marcha. Un atajo funciona en todos los programas \
         en cuanto lo eliges.",
    ),
    (Key::HotkeysPluginAction, "{name}: {action}"),
    (Key::HotkeysPluginRemove, "Quitar"),
    (
        Key::HotkeysPluginRemoveName,
        "Quitar el atajo de «{action}»",
    ),
    (
        Key::HotkeysPluginIdle,
        "{keys} no hace nada aquí: otro atajo tiene ahora estas teclas. Elige otras teclas.",
    ),
    (
        Key::HotkeysTakenByPlugin,
        "{keys} ya se usa en «{action}» del plugin {name}. Elige otras teclas o cambia antes ese \
         atajo.",
    ),
    (Key::RailPluginActions, "Acciones"),
    (
        Key::RailPluginActionLost,
        "No se pudo avisar al plugin. Puede que se haya detenido.",
    ),
];
