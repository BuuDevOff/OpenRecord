//! The Russian texts of `english_projectors.rs`.

use super::Key;

/// The keys of the projectors with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::ProjectorButton, "Полноэкранный проектор"),
    (Key::ProjectorWindowTitle, "Проектор — Open Record"),
    (Key::ProjectorPreview, "Предпросмотр"),
    (Key::ProjectorProgram, "Программа: {canvas}"),
    (Key::ProjectorDisplay, "Экран {number} ({width} × {height})"),
    (Key::ProjectorMainDisplay, "Основной"),
    (Key::ProjectorShowing, "Показан"),
    (Key::ProjectorCloseAll, "Закрыть все проекторы"),
    (Key::ProjectorEscape, "Клавиша Esc закрывает проектор."),
    (
        Key::ProjectorClosedDisplay,
        "Проектор закрыт: его экран больше не подключён.",
    ),
    (
        Key::ProjectorClosedCanvas,
        "Проектор закрыт: его холст выключен.",
    ),
    (
        Key::ProjectorClosedScene,
        "Проектор закрыт: его сцены больше нет в открытой коллекции.",
    ),
    (
        Key::ProjectorNotOpened,
        "Не удалось открыть окно проектора. Повторите попытку или выберите другой экран.",
    ),
    (
        Key::ProjectorNoDisplay,
        "Проектор не открылся: этот экран не подключён.",
    ),
    (
        Key::ProjectorNoCanvas,
        "Проектор не открылся: этот холст выключен.",
    ),
    (
        Key::ProjectorNoScene,
        "Проектор не открылся: этой сцены больше нет.",
    ),
    (
        Key::ProjectorUnavailable,
        "Проекторы недоступны в этой сборке.",
    ),
];
