//! The Russian texts of `english_startup.rs`.

use super::Key;

/// The keys of safe mode and of the telemetry consent with their Russian
/// text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SafeModeTitle, "Безопасный режим"),
    (
        Key::SafeModeAsked,
        "Open Record запущен с параметром --safe-mode.",
    ),
    (
        Key::SafeModeFailedStarts,
        "Open Record запущен в безопасном режиме, потому что \
         {count:последний|последние|последние} {count} {count:запуск не завершился|запуска не \
         завершились|запусков не завершились}.",
    ),
    (
        Key::SafeModeClosed,
        "Сохранённые сцены и их источники, сохранённое расположение, маршрутизация звука и \
         плагины не открываются, и поверх них ничего не записывается.",
    ),
    (
        Key::SafeModeLeaveAsked,
        "Чтобы выйти из безопасного режима, закройте Open Record и запустите его снова без \
         --safe-mode.",
    ),
    (
        Key::SafeModeLeaveAgain,
        "Чтобы выйти из безопасного режима, закройте Open Record и запустите его снова.",
    ),
    (Key::SafeModeAlreadyOpen, "Open Record уже открыт"),
    (
        Key::SafeModeAlreadyOpenBody,
        "Чтобы запустить его в безопасном режиме, сначала выйдите из него, затем запустите снова \
         с параметром --safe-mode.",
    ),
    (Key::PrivacyTelemetry, "Отчёты о сбоях и ошибках"),
    (
        Key::PrivacyTelemetryConsent,
        "Отправлять отчёты о сбоях и ошибках",
    ),
    (
        Key::PrivacyTelemetryNotSaved,
        "Не удалось сохранить ваш ответ об отчётах. {reason}",
    ),
    (Key::PrivacyStatistics, "Статистика производительности"),
    (
        Key::PrivacyStatisticsConsent,
        "Отправлять статистику производительности",
    ),
    (
        Key::PrivacyStatisticsNotSaved,
        "Не удалось сохранить ваш ответ о статистике. {reason}",
    ),
    (Key::PrivacyLevel, "Что измерять"),
    (Key::PrivacyLevelStandard, "Стандартно"),
    (Key::PrivacyLevelAdvanced, "Расширенно"),
    (Key::PrivacyLevelDiagnostic, "Диагностика"),
    (
        Key::PrivacyLevelStandardHelp,
        "Одна сводка на каждую запись или трансляцию.",
    ),
    (
        Key::PrivacyLevelAdvancedHelp,
        "Та же сводка со средними значениями за каждую минуту.",
    ),
    (
        Key::PrivacyLevelDiagnosticHelp,
        "Измеряет каждую секунду, чтобы найти причину проблемы. Через 24 часа возвращается к \
         уровню «Стандартно».",
    ),
    (Key::PrivacySummaryShow, "Показать последнюю сводку"),
    (Key::PrivacySummaryHide, "Скрыть сводку"),
    (Key::PrivacySummaryCopy, "Копировать сводку"),
    (
        Key::PrivacySummaryNone,
        "Сводки пока нет. Она создаётся после записи или трансляции длиннее 30 секунд.",
    ),
    (Key::PrivacyUsage, "Статистика использования"),
    (
        Key::PrivacyUsageConsent,
        "Отправлять статистику использования",
    ),
];
