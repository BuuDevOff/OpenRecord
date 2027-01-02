//! The Russian texts of `english_import_report.rs`.

use super::Key;

/// The keys of the report with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::ImportReportTitle, "Отчёт об импорте"),
    (
        Key::ImportReportIntro,
        "Что стало с каждым элементом файла. Open Record только прочитал файл и не менял его.",
    ),
    (Key::ImportReportClose, "Закрыть отчёт об импорте"),
    (Key::ImportReportShow, "Показать по состоянию"),
    (
        Key::ImportReportAgain,
        "Показать последний отчёт об импорте",
    ),
    (Key::ImportReportCount, "{state} ({count})"),
    (Key::ImportReportAll, "Все"),
    (Key::ImportReportCompatible, "Совместимо"),
    (Key::ImportReportConverted, "Преобразовано"),
    (Key::ImportReportPartly, "Перенесено частично"),
    (Key::ImportReportPluginNeeded, "Нужен плагин"),
    (Key::ImportReportNotSupported, "Не поддерживается"),
    (Key::ImportReportNone, "В этом состоянии ничего нет."),
    (Key::ImportReportMore, "Показать ещё {count}"),
    (Key::ImportReportScene, "Сцена"),
    (Key::ImportReportGroup, "Группа"),
    (Key::ImportReportSource, "Источник"),
    (Key::ImportReportFilter, "Фильтр"),
    (Key::ImportReportFilterOf, "Фильтр источника {name}"),
    (Key::ImportReportShortcuts, "Сочетания клавиш"),
    (Key::ImportReportTransition, "Переход"),
    (Key::ImportReportScript, "Скрипт"),
    (Key::ImportReportRow, "{name}. {thing}. {state}. {why}"),
    (
        Key::ImportReportOffered,
        "Для этого создан плагин {plugin}. После установки добавьте его в сцены сами.",
    ),
    (Key::ImportReportOpen, "Посмотреть в Маркетплейсе"),
    (
        Key::ImportReportOpenName,
        "Посмотреть {plugin} в Маркетплейсе для {name}",
    ),
    (Key::ImportReportNotYet, "В Open Record пока нет аналога."),
    (
        Key::ImportReportNothing,
        "В Open Record нет ничего подобного.",
    ),
    (
        Key::ImportWhyTarget,
        "То, что он захватывает, здесь не найдено. Выберите это заново.",
    ),
    (
        Key::ImportWhyContent,
        "Не удалось использовать его файл, адрес или текст. Задайте заново.",
    ),
    (
        Key::ImportWhySound,
        "Звуки настраиваются в микшере. Добавьте его там.",
    ),
    (
        Key::ImportWhySoundEffect,
        "Эффекты звука настраиваются в микшере. Добавьте его там.",
    ),
    (
        Key::ImportWhyVolume,
        "Громкость, баланс, задержка звука, прослушивание или отключение звука не перенесены. \
         Задайте их в микшере.",
    ),
    (
        Key::ImportWhyUnused,
        "Ни одна перенесённая сцена его не показывает, поэтому он пропущен.",
    ),
    (
        Key::ImportWhyMissing,
        "Сцена его показывает, но в файле его нет.",
    ),
    (
        Key::ImportWhyOwnerLeftOut,
        "То, к чему он относился, пропущено.",
    ),
    (
        Key::ImportWhyNotOnSource,
        "Он был на сцене или группе. Здесь фильтры бывают только у источников.",
    ),
    (Key::ImportWhyBlend, "Режим наложения не перенесён."),
    (
        Key::ImportWhyScaling,
        "Фильтр масштабирования перенесён не полностью.",
    ),
    (
        Key::ImportWhyBounds,
        "Теперь он может отображаться крупнее своего размера.",
    ),
    (
        Key::ImportWhyGroupBox,
        "Обрезка или рамка группы не перенесена.",
    ),
    (
        Key::ImportWhyItemTransition,
        "Переход при показе или скрытии не перенесён.",
    ),
    (
        Key::ImportWhyNested,
        "Сцены, которые она показывала, убраны: они образовали петлю или слишком глубокую \
         вложенность.",
    ),
    (
        Key::ImportWhyFolders,
        "Папки не перенесены. Их содержимое перенесено.",
    ),
    (
        Key::ImportWhyTooMany,
        "В файле больше элементов, чем Open Record может хранить в одном месте.",
    ),
    (
        Key::ImportWhyFont,
        "Шрифт не перенесён. Open Record рисует текст своим шрифтом.",
    ),
    (
        Key::ImportWhyCropOff,
        "Эта обрезка была выключена, поэтому она пропущена.",
    ),
    (
        Key::ImportWhyCropBySize,
        "Эта обрезка задаёт размер и положение. Переносится только обрезка от краёв.",
    ),
    (
        Key::ImportWhyMaskKind,
        "Эта маска складывает или умножает изображение. Переносятся только маски, которые \
         скрывают.",
    ),
    (
        Key::ImportWhyStrength,
        "Значения перенесены, но изображение может немного отличаться.",
    ),
    (
        Key::ImportWhySettings,
        "Эти настройки не прочитаны: {names}.",
    ),
    (
        Key::ImportWhyNeverBrought,
        "Open Record не импортирует это. Настройте здесь заново.",
    ),
];
