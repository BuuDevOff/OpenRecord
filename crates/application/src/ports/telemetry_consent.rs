//! The user's answer about telemetry, off unless they say otherwise
//! (ADR-0219).
//!
//! Open Record has no telemetry endpoint: no build sends usage data, crash
//! logs or any other report. The consent exists so that a later version
//! cannot send anything without an answer the user gave, and so that the
//! answer is kept apart from the other preferences.

use std::sync::{Mutex, PoisonError};

use crate::errors::ApplicationError;

/// Whether the user agreed to send telemetry.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum TelemetryConsent {
    /// Nothing may be sent: the default, and the answer when none was
    /// kept or the kept one cannot be read.
    #[default]
    Off,
    /// The user agreed. Nothing is sent all the same while no endpoint
    /// exists ([`TELEMETRY_ENDPOINT`]).
    On,
}

/// Where telemetry would be sent. There is none, so nothing is sent
/// whatever the consent.
pub const TELEMETRY_ENDPOINT: Option<&str> = None;

impl TelemetryConsent {
    /// Whether a report may leave this computer: only with consent and an
    /// endpoint, and no endpoint exists.
    #[must_use]
    pub fn may_send(self) -> bool {
        self == Self::On && TELEMETRY_ENDPOINT.is_some()
    }
}

/// Where the [`TelemetryConsent`] is kept between runs.
pub trait TelemetryConsentStore: Send + Sync {
    /// The kept answer; [`TelemetryConsent::Off`] when there is none.
    fn consent(&self) -> Result<TelemetryConsent, ApplicationError>;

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
    fn telemetry_is_off_by_default_and_nothing_is_sent_even_with_consent() {
        let store = InMemoryTelemetryConsent::default();
        assert_eq!(store.consent().unwrap(), TelemetryConsent::Off);
        assert!(!TelemetryConsent::Off.may_send());

        store.save_consent(TelemetryConsent::On).unwrap();
        assert_eq!(store.consent().unwrap(), TelemetryConsent::On);
        // No endpoint exists, so consent alone sends nothing.
        assert_eq!(TELEMETRY_ENDPOINT, None);
        assert!(!TelemetryConsent::On.may_send());
    }
}
