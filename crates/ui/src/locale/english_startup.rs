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
    (
        Key::PrivacyCrashLogs,
        "When Open Record crashes, it writes a crash log in the crash-logs folder of your \
         settings folder, with keys, paths and quoted names removed. The last ten are kept. \
         They are sent only if you allow it below.",
    ),
    (Key::PrivacyTelemetry, "Crash and error reports"),
    (Key::PrivacyTelemetryConsent, "Send crash and error reports"),
    (
        Key::PrivacyTelemetryHelp,
        "Off unless you turn it on. A report says what failed, your versions of Open Record and \
         Windows, and the last lines of the log, with keys, paths and your name removed. It \
         goes to api.openrecord.studio, which keeps it for 90 days without your address or \
         any identifier. Only what happens from now on is sent.",
    ),
    (
        Key::PrivacyTelemetryNotSaved,
        "Your answer about the reports could not be saved. {reason}",
    ),
    (Key::PrivacyStatistics, "Performance statistics"),
    (Key::PrivacyStatisticsConsent, "Send performance statistics"),
    (
        Key::PrivacyStatisticsHelp,
        "Off unless you turn it on. After each recording or stream longer than 30 seconds, \
         one summary says how it ran: processor, graphics card, driver, memory, versions of \
         Open Record and Windows, encoder, size, frame rate, bitrate, number of \
         destinations, how long it lasted, how much of the computer and connection it used, \
         the time each frame took, and the frames and sound lost. Nothing says what you \
         recorded, where you streamed or who you are. You can read the last \
         summary here. It goes to api.openrecord.studio, which keeps the day only, without \
         your address, for 25 months, to compare computers and encoders.",
    ),
    (
        Key::PrivacyStatisticsNotSaved,
        "Your answer about the statistics could not be saved. {reason}",
    ),
    (Key::PrivacyLevel, "What to measure"),
    (Key::PrivacyLevelStandard, "Standard"),
    (Key::PrivacyLevelAdvanced, "Advanced"),
    (Key::PrivacyLevelDiagnostic, "Diagnostic"),
    (Key::PrivacyLevelStandardHelp, "One summary for each recording or stream."),
    (Key::PrivacyLevelAdvancedHelp, "The same summary, with the averages of each minute."),
    (Key::PrivacyLevelDiagnosticHelp, "Measures every second to find a problem. Goes back to Standard after 24 hours."),
    (Key::PrivacySummaryShow, "Show the last summary"),
    (Key::PrivacySummaryHide, "Hide the summary"),
    (Key::PrivacySummaryCopy, "Copy the summary"),
    (Key::PrivacySummaryFields, "What each field means"),
    (Key::PrivacySummaryNone, "No summary yet. One is written after a recording or stream longer than 30 seconds."),
    (Key::PrivacyUsage, "Usage statistics"),
    (Key::PrivacyUsageConsent, "Send usage statistics"),
    (Key::PrivacyUsageHelp, "Off unless you turn it on. Open Record counts on this computer how often it starts, records, streams and saves a clip, for how long, and whether it ended normally. The totals are sent once a week, with your language and theme, your versions of Open Record and Windows, and nothing that says who you are. Turning this off deletes what was counted."),
    (Key::PrivacyFirstStart, "Nothing about you is sent"),
    (Key::PrivacyFirstStartHelp, "Open Record sends no report and no statistics unless you allow it. You can choose in Settings > Privacy."),
];
