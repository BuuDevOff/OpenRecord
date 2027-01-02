//! The German texts of `english_startup.rs`.

use super::Key;

/// The keys of safe mode and of the telemetry consent with their German
/// text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SafeModeTitle, "Abgesicherter Modus"),
    (
        Key::SafeModeAsked,
        "Open Record wurde mit --safe-mode gestartet.",
    ),
    (
        Key::SafeModeFailedStarts,
        "Open Record ist im abgesicherten Modus gestartet, weil die letzten {count} Starts \
         nicht abgeschlossen wurden.",
    ),
    (
        Key::SafeModeClosed,
        "Gespeicherte Szenen und ihre Quellen, die gespeicherte Anordnung, das \
         Audio-Routing und Plugins werden nicht geöffnet, und nichts wird darüber \
         gespeichert.",
    ),
    (
        Key::SafeModeLeaveAsked,
        "Um den abgesicherten Modus zu verlassen, schließen Sie Open Record und starten \
         Sie es ohne --safe-mode neu.",
    ),
    (
        Key::SafeModeLeaveAgain,
        "Um den abgesicherten Modus zu verlassen, schließen Sie Open Record und starten \
         Sie es neu.",
    ),
    (Key::SafeModeAlreadyOpen, "Open Record ist schon geöffnet"),
    (
        Key::SafeModeAlreadyOpenBody,
        "Um es im abgesicherten Modus zu starten, beenden Sie es zuerst und starten Sie es \
         dann mit --safe-mode neu.",
    ),
    (Key::PrivacyTelemetry, "Absturz- und Fehlerberichte"),
    (
        Key::PrivacyTelemetryConsent,
        "Absturz- und Fehlerberichte senden",
    ),
    (
        Key::PrivacyTelemetryNotSaved,
        "Ihre Antwort zu den Berichten konnte nicht gespeichert werden. {reason}",
    ),
    (Key::PrivacyStatistics, "Leistungsstatistiken"),
    (Key::PrivacyStatisticsConsent, "Leistungsstatistiken senden"),
    (
        Key::PrivacyStatisticsNotSaved,
        "Ihre Antwort zu den Statistiken konnte nicht gespeichert werden. {reason}",
    ),
    (Key::PrivacyLevel, "Messumfang"),
    (Key::PrivacyLevelStandard, "Standard"),
    (Key::PrivacyLevelAdvanced, "Erweitert"),
    (Key::PrivacyLevelDiagnostic, "Diagnose"),
    (
        Key::PrivacyLevelStandardHelp,
        "Eine Übersicht pro Aufnahme oder Stream.",
    ),
    (
        Key::PrivacyLevelAdvancedHelp,
        "Dieselbe Übersicht, mit den Durchschnitten jeder Minute.",
    ),
    (
        Key::PrivacyLevelDiagnosticHelp,
        "Misst jede Sekunde, um ein Problem zu finden. Geht nach 24\u{a0}Stunden zu \
         „Standard“ zurück.",
    ),
    (Key::PrivacySummaryShow, "Letzte Übersicht zeigen"),
    (Key::PrivacySummaryHide, "Übersicht ausblenden"),
    (Key::PrivacySummaryCopy, "Übersicht kopieren"),
    (
        Key::PrivacySummaryNone,
        "Noch keine Übersicht. Sie entsteht nach einer Aufnahme oder einem Stream von mehr \
         als 30\u{a0}Sekunden.",
    ),
    (Key::PrivacyUsage, "Nutzungsstatistiken"),
    (Key::PrivacyUsageConsent, "Nutzungsstatistiken senden"),
];
