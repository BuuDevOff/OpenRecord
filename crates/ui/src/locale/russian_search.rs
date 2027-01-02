//! The Russian texts of `english_search.rs`.

use super::Key;

/// The keys of the Settings search with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SearchField, "Поиск в настройках"),
    (Key::SearchResults, "Результаты поиска"),
    (
        Key::SearchNone,
        "В настройках ничего не найдено по запросу «{query}». Попробуйте другое слово.",
    ),
    (
        Key::SearchKeys,
        "Вверх и Вниз выбирают результат, Enter открывает его, а Esc очищает поиск.",
    ),
    (Key::SearchWordsTheme, "Тема, тёмная, светлая, цвета"),
    (
        Key::SearchWordsGlass,
        "Стекло, прозрачность, полупрозрачность, матовое",
    ),
    (
        Key::SearchWordsDisplay,
        "Отображение, экран, размер, масштаб, анимация",
    ),
    (
        Key::SearchWordsOpacity,
        "Непрозрачность окна, прозрачность, просвечивание",
    ),
    (Key::SearchWordsBlur, "Размытие фона, матовое, за окном"),
    (
        Key::SearchWordsMaterial,
        "Материал размытия, акрил, Mica, обои",
    ),
    (Key::SearchWordsLight, "Рассеянный свет, цвет, блики, края"),
    (
        Key::SearchWordsGlow,
        "Ореол, свечение, сияние, активные элементы",
    ),
    (
        Key::SearchWordsOpaque,
        "Непрозрачный режим, сплошной, без стекла, прозрачность",
    ),
    (
        Key::SearchWordsOpaqueCanvases,
        "Непрозрачные холсты, предпросмотр, сплошной, фон",
    ),
    (
        Key::SearchWordsPointer,
        "Свет указателя, мышь, курсор, блик",
    ),
    (
        Key::SearchWordsScale,
        "Масштаб интерфейса, размер, крупнее, мельче, текст",
    ),
    (
        Key::SearchWordsMotion,
        "Анимация, движение, меньше анимации",
    ),
    (
        Key::SearchWordsPreviewQuality,
        "Качество предпросмотра, разрешение, производительность, пиксели",
    ),
    (
        Key::SearchWordsLayout,
        "Расположение, панели, фокус, микшер, пресеты",
    ),
    (
        Key::SearchWordsSelection,
        "Дорожки, холсты, что записывается",
    ),
    (
        Key::SearchWordsClips,
        "Повтор, последние моменты, игра, длина, звук, автозапуск",
    ),
    (
        Key::SearchWordsEncoder,
        "Кодировщик, кодек, битрейт, качество, H.264, HEVC, AV1, видеокарта",
    ),
    (
        Key::SearchWordsSources,
        "Источники, микрофон, вход, приложение, игра, добавить, задержка, синхронизация, буфер",
    ),
    (
        Key::SearchWordsSystem,
        "Система, компьютер, видеокарта, ГП, возможности, драйверы",
    ),
    (
        Key::SearchWordsOther,
        "OBS Studio, Streamlabs, Medal, импорт, профиль, коллекция сцен, клипы",
    ),
    (
        Key::SearchWordsNotifications,
        "Уведомления, оповещения, система, Windows, фон",
    ),
    (
        Key::SearchWordsBackground,
        "Глобальные, сочетания клавиш, горячие клавиши, игра, в фоне",
    ),
];
