//! What the interface is told of this start (ADR-0219, ADR-0265): whether
//! it is a safe one, whether crash logs are written, and the two
//! telemetry consents with the stores that keep them.

use std::sync::Arc;

use openrecord_application::ports::second_start::SecondStarts;
use openrecord_application::ports::telemetry_consent::{
    InMemoryTelemetryConsent, TelemetryConsent, TelemetryConsentStore,
};
use openrecord_application::services::safe_mode::StartupMode;

/// This start, as the composition root decided it.
#[derive(Clone)]
pub struct StartupServices {
    /// A normal start, or a safe one and why. A safe start opens no
    /// saved scene, layout, audio routing or plugin; the window says so
    /// and how to leave it.
    pub mode: StartupMode,
    /// Whether a redacted crash log is written for each panic.
    pub crash_logs: bool,
    /// The telemetry consent as it was kept when the run started.
    pub consent: TelemetryConsent,
    /// Where the consent is kept; the Privacy page saves a change there.
    pub consent_store: Arc<dyn TelemetryConsentStore>,
    /// The consent to performance statistics (ADR-0368), a question of its
    /// own, as it was kept when the run started.
    pub statistics: TelemetryConsent,
    /// Where that one is kept.
    pub statistics_store: Arc<dyn TelemetryConsentStore>,
    /// The starts of Open Record that come while this one runs, which the
    /// window answers by coming forward (ADR-0314). `None`: none is heard.
    pub second_starts: Option<Arc<SecondStarts>>,
}

impl StartupServices {
    /// A normal start that writes no crash log, with the consents off and
    /// kept in memory.
    #[must_use]
    pub fn in_memory() -> Self {
        Self {
            mode: StartupMode::NORMAL,
            crash_logs: false,
            consent: TelemetryConsent::Off,
            consent_store: Arc::new(InMemoryTelemetryConsent::default()),
            statistics: TelemetryConsent::Off,
            statistics_store: Arc::new(InMemoryTelemetryConsent::default()),
            second_starts: None,
        }
    }
}

impl std::fmt::Debug for StartupServices {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StartupServices")
            .field("mode", &self.mode)
            .field("crash_logs", &self.crash_logs)
            .field("consent", &self.consent)
            .field("statistics", &self.statistics)
            .finish_non_exhaustive()
    }
}
