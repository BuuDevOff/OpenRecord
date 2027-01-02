//! The Spanish texts of `english_startup.rs`.

use super::Key;

/// The keys of safe mode and of the telemetry consent with their Spanish
/// text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SafeModeTitle, "Modo seguro"),
    (Key::SafeModeAsked, "Open Record se inició con --safe-mode."),
    (
        Key::SafeModeFailedStarts,
        "Open Record se inició en modo seguro porque los últimos {count} inicios no terminaron.",
    ),
    (
        Key::SafeModeClosed,
        "Las escenas guardadas y sus fuentes, la disposición guardada, el enrutamiento de audio y \
         los plugins no se abren, y no se guarda nada encima de ellos.",
    ),
    (
        Key::SafeModeLeaveAsked,
        "Para salir del modo seguro, cierra Open Record y vuelve a abrirlo sin --safe-mode.",
    ),
    (
        Key::SafeModeLeaveAgain,
        "Para salir del modo seguro, cierra Open Record y vuelve a abrirlo.",
    ),
    (Key::SafeModeAlreadyOpen, "Open Record ya está abierto"),
    (
        Key::SafeModeAlreadyOpenBody,
        "Para iniciarlo en modo seguro, primero sal de él y vuelve a abrirlo con --safe-mode.",
    ),
    (
        Key::PrivacyTelemetry,
        "Informes de cierres inesperados y fallos",
    ),
    (
        Key::PrivacyTelemetryConsent,
        "Enviar informes de cierres inesperados y fallos",
    ),
    (
        Key::PrivacyTelemetryNotSaved,
        "No se pudo guardar tu respuesta sobre los informes. {reason}",
    ),
    (Key::PrivacyStatistics, "Estadísticas de rendimiento"),
    (
        Key::PrivacyStatisticsConsent,
        "Enviar estadísticas de rendimiento",
    ),
    (
        Key::PrivacyStatisticsNotSaved,
        "No se pudo guardar tu respuesta sobre las estadísticas. {reason}",
    ),
    (Key::PrivacyLevel, "Qué medir"),
    (Key::PrivacyLevelStandard, "Estándar"),
    (Key::PrivacyLevelAdvanced, "Avanzado"),
    (Key::PrivacyLevelDiagnostic, "Diagnóstico"),
    (
        Key::PrivacyLevelStandardHelp,
        "Un resumen de cada grabación o transmisión.",
    ),
    (
        Key::PrivacyLevelAdvancedHelp,
        "El mismo resumen, con las medias de cada minuto.",
    ),
    (
        Key::PrivacyLevelDiagnosticHelp,
        "Mide cada segundo para encontrar un problema. Vuelve a Estándar después de 24 horas.",
    ),
    (Key::PrivacySummaryShow, "Ver el último resumen"),
    (Key::PrivacySummaryHide, "Ocultar el resumen"),
    (Key::PrivacySummaryCopy, "Copiar el resumen"),
    (
        Key::PrivacySummaryNone,
        "Aún no hay ningún resumen. Se escribe uno después de una grabación o transmisión de más \
         de 30 segundos.",
    ),
    (Key::PrivacyUsage, "Estadísticas de uso"),
    (Key::PrivacyUsageConsent, "Enviar estadísticas de uso"),
];
