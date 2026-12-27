//! Whether the user agreed to send telemetry (ADR-0377): nothing is sent
//! before a yes, in every version.
//!
//! With it, Open Record sends reports of its crashes and errors
//! ([`fault_reports`](super::fault_reports), ADR-0367), and nothing about
//! what the user does. The answer is kept apart from the other
//! preferences, so that importing settings never changes it.

use std::sync::{Mutex, PoisonError};

use crate::errors::ApplicationError;

/// Whether the user agreed to send telemetry.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum TelemetryConsent {
    /// Nothing may be sent: the user said no, was not asked yet, or the
    /// answer kept cannot be read.
    #[default]
    Off,
    /// It may be sent.
    On,
}

/// Where the reports go: the project's own server.
pub const TELEMETRY_ENDPOINT: &str = "https://api.openrecord.studio/telemetry";

impl TelemetryConsent {
    /// Whether a report may leave this computer.
    #[must_use]
    pub fn may_send(self) -> bool {
        self == Self::On
    }
}

/// Where the [`TelemetryConsent`] is kept between runs.
pub trait TelemetryConsentStore: Send + Sync {
    /// The kept answer; off without one.
    fn consent(&self) -> Result<TelemetryConsent, ApplicationError>;

    /// Whether the user answered. While they did not, the app asks.
    fn answered(&self) -> bool {
        true
    }

    /// Keep `consent`.
    fn save_consent(&self, consent: TelemetryConsent) -> Result<(), ApplicationError>;
}

/// A [`TelemetryConsentStore`] in memory, starting off.
#[derive(Debug, Default)]
pub struct InMemoryTelemetryConsent {
    consent: Mutex<TelemetryConsent>,
}

impl TelemetryConsentStore for InMemoryTelemetryConsent {
    fn consent(&self) -> Result<TelemetryConsent, ApplicationError> {
        Ok(*self.consent.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn save_consent(&self, consent: TelemetryConsent) -> Result<(), ApplicationError> {
        *self.consent.lock().unwrap_or_else(PoisonError::into_inner) = consent;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answer_in_memory_starts_off_and_reports_go_to_one_https_address() {
        let store = InMemoryTelemetryConsent::default();
        assert_eq!(store.consent().unwrap(), TelemetryConsent::Off);
        assert!(!TelemetryConsent::Off.may_send());

        store.save_consent(TelemetryConsent::On).unwrap();
        assert_eq!(store.consent().unwrap(), TelemetryConsent::On);
        assert!(TelemetryConsent::On.may_send());
        assert!(TELEMETRY_ENDPOINT.starts_with("https://"));
    }
}
