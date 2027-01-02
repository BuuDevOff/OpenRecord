//! The Russian texts of `english_processing.rs`.

use super::Key;

/// The keys of the section with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::ProcessingSection, "Видеокарта и потоки"),
    (
        Key::ProcessingUnavailable,
        "Выбор видеокарты и потоков недоступен в этой сборке.",
    ),
    (Key::ProcessingReading, "Чтение списка видеокарт."),
    (
        Key::ProcessingNotRead,
        "Не удалось прочитать эти настройки: {reason}",
    ),
    (Key::ProcessingNotSaved, "Не сохранено: {reason}"),
    (
        Key::ProcessingApplies,
        "Подействует со следующей записи или трансляции.",
    ),
    (Key::ProcessingAutomatic, "Автоматически"),
    (Key::ProcessingCard, "Видеокарта для записи и трансляции"),
    (
        Key::ProcessingCardHelp,
        "Собирает и кодирует сцену. Если на карте не открывается ни один кодировщик, работу берёт \
         программный.",
    ),
    (Key::ProcessingCardNumbered, "{name} (№\u{a0}{number})"),
    (Key::ProcessingCardGone, "Выбранная карта отсутствует"),
    (
        Key::ProcessingCardGoneHelp,
        "Выбранной видеокарты сейчас нет в этом компьютере. Пока она не вернётся, действует \
         автоматический выбор.",
    ),
    (
        Key::ProcessingOneCard,
        "В этом компьютере одна видеокарта: {name}. Выбирать не из чего.",
    ),
    (
        Key::ProcessingNoCard,
        "Видеокарта не найдена: сцена собирается на процессоре.",
    ),
    (
        Key::ProcessingCardsNotListed,
        "Не удалось получить список видеокарт: {reason}",
    ),
    (Key::ProcessingThreads, "Потоки программного кодировщика"),
    (
        Key::ProcessingThreadsHelp,
        "Только когда кодирует процессор. Чем меньше потоков, тем больше остаётся игре, но кадры \
         могут теряться.",
    ),
];
