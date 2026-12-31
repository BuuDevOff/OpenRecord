//! Sending what is known of a crash or an error to the project (ADR-0367),
//! with the user's consent only
//! ([`TelemetryConsent`](super::telemetry_consent::TelemetryConsent)).

/// The most of a report's message, in UTF-16 units, as the server counts.
pub const MAX_MESSAGE: usize = 1000;
/// The most of a report's trace and of its log, counted the same way.
pub const MAX_TEXT: usize = 32_000;

/// What happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FaultKind {
    /// A run before this one ended by itself: a panic, a native crash, or
    /// an end without closing (ADR-0470).
    Crash,
    /// Something the app logged as a warning or an error.
    Error,
}

/// The part of the app a fault comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FaultPart {
    /// Screens, windows and cameras.
    Capture,
    /// Sound, from the devices to the tracks.
    Audio,
    /// Video encoders.
    Encoder,
    /// Files and streams.
    Output,
    /// The window.
    Interface,
    /// Anything else.
    Other,
}

impl FaultPart {
    /// The part named by the first crate of the app in `text`, a log
    /// target or a backtrace.
    #[must_use]
    pub fn of(text: &str) -> Self {
        text.split("openrecord_")
            .skip(1)
            .map(|rest| {
                let end = rest
                    .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                    .unwrap_or(rest.len());
                &rest[..end]
            })
            // The hook that writes the crash log is on top of every one.
            .find(|name| *name != "telemetry")
            .map_or(Self::Other, |name| match name {
                "capture" => Self::Capture,
                "audio" | "audio_codecs" | "audio_devices" => Self::Audio,
                "encoding" | "nvenc" => Self::Encoder,
                "muxing" | "streaming" | "recovery" | "storage" => Self::Output,
                "ui" => Self::Interface,
                _ => Self::Other,
            })
    }
}

/// One report. Its texts were redacted by whoever wrote them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FaultReport {
    /// A crash or an error.
    pub kind: FaultKind,
    /// The version of Open Record it happened in.
    pub version: String,
    /// The part it comes from.
    pub part: FaultPart,
    /// What went wrong.
    pub message: String,
    /// Where: the backtrace of a crash, the module of an error.
    pub trace: String,
    /// The last lines of the log.
    pub log: String,
}

/// Why a report was not received.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NotReceived {
    /// The server will never take this one.
    Refused,
    /// No answer, or a server that asks to come back later.
    Later,
}

/// Sends reports.
pub trait FaultReports: Send + Sync {
    /// Send `report`. Blocks: call it off the UI thread.
    ///
    /// # Errors
    ///
    /// See [`NotReceived`].
    fn send(&self, report: &FaultReport) -> Result<(), NotReceived>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fault_belongs_to_the_first_crate_that_is_not_the_crash_log() {
        let trace = "0: openrecord_telemetry::crash_log::from_panic\n   \
                     1: std::panicking::panic\n   2: openrecord_nvenc::session::open";
        assert_eq!(FaultPart::of(trace), FaultPart::Encoder);
        assert_eq!(FaultPart::of("openrecord_ui::app"), FaultPart::Interface);
        assert_eq!(FaultPart::of("openrecord_audio_devices"), FaultPart::Audio);
        assert_eq!(FaultPart::of("openrecord::main"), FaultPart::Other);
        assert_eq!(FaultPart::of(""), FaultPart::Other);
    }
}
