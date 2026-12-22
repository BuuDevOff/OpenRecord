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
         settings folder, with keys, paths and quoted names removed. The last ten are kept, \
         and none is ever sent.",
    ),
    (Key::PrivacyTelemetry, "Telemetry"),
    (Key::PrivacyTelemetryConsent, "Allow telemetry"),
    (
        Key::PrivacyTelemetryHelp,
        "Off unless you turn it on; your answer is kept in telemetry-consent.txt in your \
         settings folder. This build has nowhere to send telemetry, so nothing is sent \
         either way.",
    ),
    (
        Key::PrivacyTelemetryNotSaved,
        "Your telemetry answer could not be saved. {reason}",
    ),
];
