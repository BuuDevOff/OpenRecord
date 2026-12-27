//! What decides whether telemetry is sent (ADR-0375): always in an alpha
//! or a beta, and in the others unless the user turns it off.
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
    /// Nothing may be sent: the user said no, or the answer kept cannot be
    /// read.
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

/// What a version of Open Record does about telemetry (ADR-0375).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TelemetryRule {
    /// An alpha or a beta: always sent. An answer kept from another version
    /// is left as it is, for the versions that ask.
    Required,
    /// Sent unless the user turns it off.
    UnlessRefused,
}

impl TelemetryRule {
    /// The rule of `version`, as `Cargo.toml` writes it.
    #[must_use]
    pub fn of(version: &str) -> Self {
        // What follows `+` names a build, not a version.
        let version = version.split('+').next().unwrap_or_default();
        let stage = version.split_once('-').map_or("", |(_, stage)| stage);
        if stage.starts_with("alpha") || stage.starts_with("beta") {
            Self::Required
        } else {
            Self::UnlessRefused
        }
    }
}

/// Where the [`TelemetryConsent`] is kept between runs.
pub trait TelemetryConsentStore: Send + Sync {
    /// The kept answer, or what the version's [`TelemetryRule`] says.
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
    fn only_an_alpha_and_a_beta_always_send() {
        for version in ["0.1.0-alpha.3", "1.0.0-beta.1", "1.0.0-beta+x"] {
            assert_eq!(TelemetryRule::of(version), TelemetryRule::Required);
        }
        for version in ["1.0.0", "1.2.3-rc.1", "1.0.0+alpha", ""] {
            assert_eq!(TelemetryRule::of(version), TelemetryRule::UnlessRefused);
        }
    }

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
