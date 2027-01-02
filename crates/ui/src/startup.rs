//! What the interface is told of this start (ADR-0219, ADR-0265): whether
//! it is a safe one, whether crash logs are written, and the three
//! telemetry consents with the stores that keep them.

use std::sync::Arc;

use openrecord_application::ports::performance_reports::{
    InMemoryStatisticsChoices, StatisticsChoices, StatisticsLevel,
};
use openrecord_application::ports::second_start::SecondStarts;
use openrecord_application::ports::system_quit::SystemQuit;
use openrecord_application::ports::telemetry_consent::{
    InMemoryTelemetryConsent, TelemetryConsent, TelemetryConsentStore,
};
use openrecord_application::ports::welcome::WelcomeStore;
use openrecord_application::services::safe_mode::StartupMode;

use crate::native::BackgroundServices;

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
    /// The consent to usage statistics (ADR-0369), another question, as it
    /// was kept when the run started.
    pub usage: TelemetryConsent,
    /// Where that one is kept.
    pub usage_store: Arc<dyn TelemetryConsentStore>,
    /// How much is measured, as it was kept when the run started.
    pub statistics_level: StatisticsLevel,
    /// Where that is kept, and the last summary written.
    pub statistics_choices: Arc<dyn StatisticsChoices>,
    /// Whether one of the three consents was never answered: the first
    /// steps ask (ADR-0377).
    pub ask_telemetry: bool,
    /// Whether this version opens only while the three are allowed, as an
    /// alpha or a beta does (ADR-0380).
    pub needs_telemetry: bool,
    /// Whether the welcome was shown (ADR-0373). `None`: it never shows
    /// by itself.
    pub welcome: Option<Arc<dyn WelcomeStore>>,
    /// The starts of Open Record that come while this one runs, which the
    /// window answers by coming forward (ADR-0314). `None`: none is heard.
    pub second_starts: Option<Arc<SecondStarts>>,
    /// What keeps Open Record without its window (ADR-0391). `None` where
    /// the system has no notification area: closing the window ends it.
    pub background: Option<BackgroundServices>,
    /// The requests to quit that the window does not hear (ADR-0489).
    /// `None` where it hears them all.
    pub system_quit: Option<Arc<dyn SystemQuit>>,
    /// Called from the interface's thread about once a second, to say it
    /// answers (ADR-0470). `None`: nothing watches it.
    pub pulse: Option<Arc<dyn Fn() + Send + Sync>>,
    /// Called once when the application quits in order, before the
    /// process ends (ADR-0470). `None`: nobody is told.
    pub quitting: Option<Arc<dyn Fn() + Send + Sync>>,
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
            usage: TelemetryConsent::Off,
            usage_store: Arc::new(InMemoryTelemetryConsent::default()),
            statistics_level: StatisticsLevel::default(),
            statistics_choices: Arc::new(InMemoryStatisticsChoices::default()),
            ask_telemetry: false,
            needs_telemetry: false,
            welcome: None,
            second_starts: None,
            background: None,
            system_quit: None,
            pulse: None,
            quitting: None,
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
            .field("usage", &self.usage)
            .finish_non_exhaustive()
    }
}
