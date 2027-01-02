//! The Russian texts of `english_panels.rs`.

use super::Key;

/// The keys of the panels' windows with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::PanelWindowScenes, "Сцены и источники"),
    (Key::PanelWindowTitle, "{panel} — Open Record"),
    (Key::PanelWindowOpen, "Открыть в отдельном окне"),
    (
        Key::PanelWindowOpenName,
        "{panel}: открыть в отдельном окне",
    ),
    (Key::PanelWindowReturn, "Вернуть в главное окно"),
    (
        Key::PanelWindowChannelsAway,
        "Каналы вынесены в отдельное окно. Закройте его, чтобы вернуть их сюда.",
    ),
    (
        Key::PanelWindowChatWaits,
        "Чаты ещё не подключены: при запуске Open Record не обращается ни к одному серверу.",
    ),
    (Key::PanelWindowChatJoin, "Подключить чаты"),
    (
        Key::PanelWindowNotOpened,
        "Не удалось открыть окно «{panel}». Панель остаётся в главном окне.",
    ),
    (
        Key::PanelWindowNotSaved,
        "Не удалось сохранить расположение окон панелей: {reason}. Следующее изменение повторит \
         попытку.",
    ),
];
