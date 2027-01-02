//! The Russian texts of `english_plugin_actions.rs`.

use super::Key;

/// The keys with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::PluginsConsentMediaSession,
        "Видеть, что воспроизводит этот компьютер: название, исполнителя, альбом и его обложку",
    ),
    (
        Key::PluginsConsentHotkeys,
        "Предлагать действия, которым можно назначить горячие клавиши",
    ),
    (
        Key::NoticePlayingNotTold,
        "{name} не знает, что воспроизводится",
    ),
    (
        Key::NoticePlayingNotToldBody,
        "Система не сообщает Open Record, что играют другие приложения. Плагин работает без этого.",
    ),
    (Key::HotkeysPlugins, "Действия плагинов"),
    (
        Key::HotkeysPluginsHint,
        "Что позволяют запущенные плагины. Сочетание клавиш работает в любом приложении, как \
         только вы его выберете.",
    ),
    (Key::HotkeysPluginAction, "{name}: {action}"),
    (Key::HotkeysPluginRemove, "Убрать"),
    (
        Key::HotkeysPluginRemoveName,
        "Убрать сочетание клавиш для «{action}»",
    ),
    (
        Key::HotkeysPluginIdle,
        "{keys} здесь ничего не делает: эти клавиши теперь у другого сочетания. Выберите другие \
         клавиши.",
    ),
    (
        Key::HotkeysTakenByPlugin,
        "{keys} уже занято: «{action}» плагина {name}. Выберите другие клавиши или сначала \
         измените то сочетание.",
    ),
    (Key::RailPluginActions, "Действия"),
    (
        Key::RailPluginActionLost,
        "Не удалось обратиться к плагину. Возможно, он остановился.",
    ),
];
