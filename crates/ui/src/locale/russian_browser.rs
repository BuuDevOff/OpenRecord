//! The Russian texts of `english_browser.rs`.

use super::Key;

/// The keys of the browser sources with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SourceKindBrowser, "Браузер"),
    (Key::BrowserNoPage, "Страница не выбрана."),
    (Key::BrowserAddress, "Веб-адрес…"),
    (Key::BrowserFile, "Выбрать локальную страницу…"),
    (Key::BrowserSize, "Размер…"),
    (Key::BrowserFps, "Кадров в секунду"),
    (Key::BrowserCss, "Своя таблица стилей…"),
    (
        Key::BrowserMuted,
        "Страница воспроизводится без звука: он не записывается, не транслируется и не слышен.",
    ),
    (Key::BrowserReload, "Перезагрузить страницу"),
    (Key::BrowserSwitch, "Все браузерные источники"),
    (Key::BrowserAddressField, "Веб-адрес, http или https"),
    (
        Key::BrowserSizeField,
        "Ширина и высота в пикселях, например 1920×1080",
    ),
    (Key::BrowserCssField, "Таблица стилей, \\n — новая строка"),
    (Key::BrowserNotChanged, "Настройка не изменена. {reason}"),
    (
        Key::BrowserRefusedScheme,
        "Открывать можно только адреса http и https. Для файла выберите локальную страницу.",
    ),
    (
        Key::BrowserRefusedAddress,
        "Это не веб-адрес: проверьте имя сайта и уберите пробелы и имя пользователя.",
    ),
    (Key::BrowserRefusedLong, "Адрес длиннее 2048 байт."),
    (
        Key::BrowserRefusedFile,
        "Путь к этому файлу использовать нельзя.",
    ),
    (
        Key::BrowserRefusedSize,
        "Введите две стороны от 16 до 4096 пикселей, например 1920×1080.",
    ),
    (
        Key::BrowserRefusedFps,
        "Выберите от 1 до 60 кадров в секунду.",
    ),
    (
        Key::BrowserRefusedCss,
        "Таблица стилей длиннее 8192 байт или содержит управляющий символ.",
    ),
    (Key::PageNoPage, "Выберите веб-страницу или локальный файл."),
    (
        Key::PageNotInThisBuild,
        "Эта сборка не может отображать веб-страницы.",
    ),
    (Key::PageTurnedOff, "Браузерные источники выключены."),
    (
        Key::PageRuntimeMissing,
        "Microsoft Edge WebView2 Runtime не установлен или слишком старый. Open Record его не \
         устанавливает.",
    ),
    (
        Key::PageBrowserMissing,
        "Не найден браузер, способный отображать веб-страницы. Установите Chromium, Google \
         Chrome, Microsoft Edge, Brave или Vivaldi и перезагрузите страницу.",
    ),
    (
        Key::PageNotLoaded,
        "Не удалось загрузить страницу. Время от времени попытка повторяется.",
    ),
    (
        Key::PageFileMissing,
        "Файл страницы не найден. Время от времени поиск повторяется.",
    ),
    (
        Key::PageStopped,
        "Страница остановилась; она открывается снова.",
    ),
    (
        Key::PageStoppedTooOften,
        "Страница остановилась несколько раз. Перезагрузите её, чтобы повторить попытку.",
    ),
    (
        Key::PageTooMuchMemory,
        "Страница заняла больше памяти, чем разрешено, и была закрыта. Перезагрузите её, чтобы \
         повторить попытку.",
    ),
    (
        Key::PageNotOpened,
        "Не удалось открыть страницу. Перезагрузите её, чтобы повторить попытку.",
    ),
];
