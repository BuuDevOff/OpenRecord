//! The English table of the safe mode notice and of the crash logs and
//! telemetry consent on the Privacy page (ADR-0219, ADR-0265).

use super::Key;

/// The keys of safe mode and of the telemetry consent with their English
/// text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SafeModeTitle, "Safe mode"),
    (
        Key::SafeModeAsked,
        "Open Record was started with --safe-mode.",
    ),
    (
        Key::SafeModeFailedStarts,
        "Open Record started in safe mode because the last {count} starts did not finish.",
    ),
    (
        Key::SafeModeClosed,
        "The saved scenes and their sources, the saved layout, the audio routing and \
         plugins are not opened, and nothing is saved over them.",
    ),
    (
        Key::SafeModeLeaveAsked,
        "To leave safe mode, close Open Record and start it again without --safe-mode.",
    ),
    (
        Key::SafeModeLeaveAgain,
        "To leave safe mode, close Open Record and start it again.",
    ),
    (Key::SafeModeAlreadyOpen, "Open Record is already open"),
    (
        Key::SafeModeAlreadyOpenBody,
        "To start it in safe mode, close it first, then start it again with --safe-mode.",
    ),
    (Key::PrivacyTelemetry, "Crash and error reports"),
    (Key::PrivacyTelemetryConsent, "Send crash and error reports"),
    (
        Key::PrivacyTelemetryNotSaved,
        "Your answer about the reports could not be saved. {reason}",
    ),
    (Key::PrivacyStatistics, "Performance statistics"),
    (Key::PrivacyStatisticsConsent, "Send performance statistics"),
    (
        Key::PrivacyStatisticsNotSaved,
        "Your answer about the statistics could not be saved. {reason}",
    ),
    (Key::PrivacyLevel, "What to measure"),
    (Key::PrivacyLevelStandard, "Standard"),
    (Key::PrivacyLevelAdvanced, "Advanced"),
    (Key::PrivacyLevelDiagnostic, "Diagnostic"),
    (
        Key::PrivacyLevelStandardHelp,
        "One summary for each recording or stream.",
    ),
    (
        Key::PrivacyLevelAdvancedHelp,
        "The same summary, with the averages of each minute.",
    ),
    (
        Key::PrivacyLevelDiagnosticHelp,
        "Measures every second to find a problem. Goes back to Standard after 24 hours.",
    ),
    (Key::PrivacySummaryShow, "Show the last summary"),
    (Key::PrivacySummaryHide, "Hide the summary"),
    (Key::PrivacySummaryCopy, "Copy the summary"),
    (
        Key::PrivacySummaryNone,
        "No summary yet. One is written after a recording or stream longer than 30 seconds.",
    ),
    (Key::PrivacyUsage, "Usage statistics"),
    (Key::PrivacyUsageConsent, "Send usage statistics"),
];
