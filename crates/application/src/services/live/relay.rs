//! The upload settings and the optional relay (ADR-0179).
//!
//! [`UploadService`] keeps what the user set about the upload: the speed
//! their connection uploads at, and the relay, one RTMP or RTMPS server of
//! theirs that receives the stream once and forwards it to the platforms.
//! Go Live then sends to the relay alone instead of to every channel
//! ([`super::LiveService`]).
//!
//! # Secrets
//!
//! The relay's stream key goes to the same credential store as the
//! channels' keys, under [`RELAY_CREDENTIAL`]: the reserved identifier 0
//! no channel gets. A hand-edited destinations file could still give a
//! channel that identifier; the relay then refuses to store or use a key,
//! so the two never share one. The key enters as a [`Secret`] and leaves
//! only in the [`PublishTarget`] a stream start resolves. Errors never
//! repeat the URL or the key.
//!
//! # Write order
//!
//! A new key is stored after the settings that name the relay, and the
//! settings are put back when the key cannot be stored; a relay is
//! forgotten by deleting its key first. A failure therefore never leaves
//! a key behind without its relay.
//!
//! # Threading
//!
//! Every method calls the ports synchronously, and they may block (a file
//! synced to disk, an unlock prompt of the credential store, a measure of
//! the upload): call the service from a background executor.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use openrecord_domain::errors::DomainError;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Protocol;
use thiserror::Error;
use tracing::warn;

use crate::errors::ApplicationError;
use crate::ports::destinations::CredentialStore;
use crate::ports::live::upload::{
    RelaySettings, UploadCapacity, UploadMeter, UploadSettings, UploadSettingsStore,
    MAX_UPLOAD_KBPS, RELAY_CREDENTIAL, RELAY_DESTINATION,
};
use crate::services::destinations::{
    validate_ingest_url, validate_stream_key, DestinationError, DestinationService, KeyProblem,
    PublishTarget, StreamKeyChange, UrlProblem,
};
use crate::services::live::upload::capacity;

/// Why a relay or upload setting was refused. No variant carries a URL or
/// a key.
#[derive(Debug, Error)]
pub enum RelayError {
    /// The relay's URL was rejected.
    #[error("invalid relay URL: {0}")]
    InvalidUrl(UrlProblem),
    /// The relay's stream key was rejected.
    #[error("invalid relay stream key: {0}")]
    InvalidKey(KeyProblem),
    /// No relay is set.
    #[error("no relay is set")]
    NoRelay,
    /// A channel holds the identifier the relay's key is kept under; only a
    /// hand-edited destinations file can do that.
    #[error("a channel uses the identifier reserved for the relay's key; remove it first")]
    IdentifierTaken,
    /// The upload is not within `1..=MAX_UPLOAD_KBPS`.
    #[error("the upload must be from 1 to {MAX_UPLOAD_KBPS} kb/s")]
    UploadOutOfRange,
    /// The settings or the credential store failed.
    #[error("storage failed: {0}")]
    Storage(#[source] ApplicationError),
}

/// Check a relay URL: RTMP or RTMPS, with the same rules as a channel's
/// server URL ([`validate_ingest_url`]). Returns the protocol its scheme
/// names.
///
/// # Errors
///
/// Why the URL was rejected.
pub fn validate_relay_url(url: &str) -> Result<Protocol, UrlProblem> {
    let scheme = url
        .split_once("://")
        .map(|(scheme, _)| scheme.to_ascii_lowercase());
    // Anything but RTMPS is checked as RTMP: the ingest rules then say
    // what is wrong with it, scheme included.
    let protocol = if scheme.as_deref() == Some("rtmps") {
        Protocol::Rtmps
    } else {
        Protocol::Rtmp
    };
    validate_ingest_url(url, protocol)?;
    Ok(protocol)
}

/// Keeps the upload settings and the relay, and measures the upload.
pub struct UploadService {
    settings: Arc<dyn UploadSettingsStore>,
    credentials: Arc<dyn CredentialStore>,
    destinations: Arc<DestinationService>,
    meter: Option<Arc<dyn UploadMeter>>,
    /// Serialises every read-modify-write of the settings and the key.
    write: Mutex<()>,
}

impl fmt::Debug for UploadService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UploadService")
            .field("meter", &self.meter.is_some())
            .finish_non_exhaustive()
    }
}

impl UploadService {
    /// A service over `settings`, keeping the relay's key in
    /// `credentials`: the store the `destinations` keep their keys in.
    #[must_use]
    pub fn new(
        settings: Arc<dyn UploadSettingsStore>,
        credentials: Arc<dyn CredentialStore>,
        destinations: Arc<DestinationService>,
    ) -> Self {
        Self {
            settings,
            credentials,
            destinations,
            meter: None,
            write: Mutex::new(()),
        }
    }

    /// Measure the upload with `meter` before each check, besides the
    /// upload the user entered.
    #[must_use]
    pub fn with_meter(mut self, meter: Arc<dyn UploadMeter>) -> Self {
        self.meter = Some(meter);
        self
    }

    fn lock(&self) -> MutexGuard<'_, ()> {
        // The guarded value is `()`: a panic while it was held broke no
        // invariant of the lock itself.
        self.write.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The settings as saved.
    ///
    /// # Errors
    ///
    /// [`RelayError::Storage`] when they cannot be read.
    pub fn settings(&self) -> Result<UploadSettings, RelayError> {
        self.settings.load().map_err(RelayError::Storage)
    }

    /// Set the upload the user's connection has, or forget it with `None`.
    ///
    /// # Errors
    ///
    /// [`RelayError::UploadOutOfRange`], or a storage failure.
    pub fn set_upload(&self, upload_kbps: Option<u32>) -> Result<(), RelayError> {
        if upload_kbps.is_some_and(|kbps| !(1..=MAX_UPLOAD_KBPS).contains(&kbps)) {
            return Err(RelayError::UploadOutOfRange);
        }
        let _guard = self.lock();
        let mut settings = self.settings()?;
        settings.upload_kbps = upload_kbps;
        self.settings.save(&settings).map_err(RelayError::Storage)
    }

    /// Set the relay to `url`, on or off, and change its key as `key` says.
    ///
    /// # Errors
    ///
    /// Why the URL or the key was refused, [`RelayError::IdentifierTaken`]
    /// when a new key would share a channel's identifier, or a storage
    /// failure. Nothing is changed then.
    pub fn set_relay(
        &self,
        url: &str,
        enabled: bool,
        key: StreamKeyChange,
    ) -> Result<(), RelayError> {
        validate_relay_url(url).map_err(RelayError::InvalidUrl)?;
        let key = match key {
            StreamKeyChange::Replace(secret) => StreamKeyChange::Replace(
                validate_stream_key(secret).map_err(RelayError::InvalidKey)?,
            ),
            other => other,
        };
        let _guard = self.lock();
        if !matches!(key, StreamKeyChange::Keep) {
            self.check_identifier()?;
        }
        let before = self.settings()?;
        let mut after = before.clone();
        after.relay = Some(RelaySettings {
            enabled,
            url: url.to_owned(),
        });
        match key {
            StreamKeyChange::Keep => self.save(&after),
            StreamKeyChange::Replace(secret) => {
                // The credential store is named by the destination list: a
                // list never saved would have another name next time, and
                // the key would be lost.
                self.destinations
                    .keep()
                    .map_err(|error| RelayError::Storage(error.into()))?;
                self.save(&after)?;
                self.credentials
                    .store(RELAY_CREDENTIAL, &secret)
                    .map_err(|error| self.put_back(&before, error))
            }
            StreamKeyChange::Remove => {
                self.credentials
                    .delete(RELAY_CREDENTIAL)
                    .map_err(RelayError::Storage)?;
                self.save(&after)
            }
        }
    }

    /// Turn the relay on or off, keeping its URL and key.
    ///
    /// # Errors
    ///
    /// [`RelayError::NoRelay`] when none is set, or a storage failure.
    pub fn set_relay_enabled(&self, enabled: bool) -> Result<(), RelayError> {
        let _guard = self.lock();
        let mut settings = self.settings()?;
        let relay = settings.relay.as_mut().ok_or(RelayError::NoRelay)?;
        relay.enabled = enabled;
        self.save(&settings)
    }

    /// Forget the relay and delete its key. Forgetting none is not an
    /// error.
    ///
    /// # Errors
    ///
    /// [`RelayError::IdentifierTaken`] when a channel holds the key's
    /// identifier (the key may be that channel's), or a storage failure;
    /// the key is deleted first.
    pub fn remove_relay(&self) -> Result<(), RelayError> {
        let _guard = self.lock();
        self.check_identifier()?;
        self.credentials
            .delete(RELAY_CREDENTIAL)
            .map_err(RelayError::Storage)?;
        let mut settings = self.settings()?;
        if settings.relay.take().is_some() {
            self.save(&settings)?;
        }
        Ok(())
    }

    /// Whether a key is stored for the relay.
    ///
    /// # Errors
    ///
    /// A storage failure.
    pub fn has_relay_key(&self) -> Result<bool, RelayError> {
        let _guard = self.lock();
        Ok(self
            .credentials
            .load(RELAY_CREDENTIAL)
            .map_err(RelayError::Storage)?
            .is_some())
    }

    /// The relay's server URL and key, for a stream that is starting;
    /// `Ok(None)` when no relay is on. The stored URL is checked again, so
    /// a hand-edited settings file cannot slip an unchecked one through.
    /// No key is not an error: a relay may take none, as a custom server.
    ///
    /// # Errors
    ///
    /// [`RelayError::Storage`] when the settings cannot be read: whether a
    /// relay is on is not known then.
    pub fn resolve(&self) -> Result<Option<Result<PublishTarget, DestinationError>>, RelayError> {
        let _guard = self.lock();
        let settings = self.settings()?;
        let Some(relay) = settings.active_relay() else {
            return Ok(None);
        };
        Ok(Some(self.target(relay)))
    }

    fn target(&self, relay: &RelaySettings) -> Result<PublishTarget, DestinationError> {
        let protocol =
            validate_relay_url(&relay.url).map_err(DestinationError::InvalidIngestUrl)?;
        self.check_identifier().map_err(|error| match error {
            RelayError::Storage(error) => DestinationError::Storage(error),
            other => DestinationError::Storage(ApplicationError::Domain(
                DomainError::InvariantViolated(other.to_string()),
            )),
        })?;
        let stream_key = self
            .credentials
            .load(RELAY_CREDENTIAL)
            .map_err(DestinationError::Storage)?;
        Ok(PublishTarget {
            destination: RELAY_DESTINATION,
            platform: PlatformId::custom(),
            protocol,
            server_url: relay.url.clone(),
            stream_key,
            srt_passphrase: None,
        })
    }

    /// The upload to compare a stream with: measured now when a meter is
    /// set, and `entered`; the lower when both are known
    /// ([`capacity`]). A failed measure counts as none.
    #[must_use]
    pub fn capacity(&self, entered: Option<u32>) -> Option<UploadCapacity> {
        let measured = self.meter.as_ref().and_then(|meter| {
            let measured = meter.measure();
            if measured.is_err() {
                // The meter's sentence may name the server it measured
                // against: not logged.
                warn!("the upload could not be measured");
            }
            measured.ok()
        });
        capacity(measured, entered)
    }

    fn check_identifier(&self) -> Result<(), RelayError> {
        let destinations = self
            .destinations
            .list()
            .map_err(|error| RelayError::Storage(error.into()))?;
        if destinations
            .iter()
            .any(|destination| destination.id == RELAY_DESTINATION)
        {
            return Err(RelayError::IdentifierTaken);
        }
        Ok(())
    }

    fn save(&self, settings: &UploadSettings) -> Result<(), RelayError> {
        self.settings.save(settings).map_err(RelayError::Storage)
    }

    /// Put `before` back after the key could not be stored; the key's
    /// failure is the one reported.
    fn put_back(&self, before: &UploadSettings, error: ApplicationError) -> RelayError {
        if self.settings.save(before).is_err() {
            warn!("the relay settings could not be put back after its key failed");
        }
        RelayError::Storage(error)
    }
}

#[cfg(test)]
mod tests;
