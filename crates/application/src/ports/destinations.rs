//! Destination and credential ports (TASK.md section 9).
//!
//! The user's configured channels ([`Destination`]) and their secrets are
//! stored separately: the repository holds what may be shown and written
//! to a settings file; the [`CredentialStore`] holds stream keys and tokens
//! and must be backed by the operating system's secure storage. Secrets
//! never appear in logs, errors or `Debug` output.

use std::fmt;

use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::metadata::StreamMetadata;
use openrecord_domain::stream::profile::DestinationProfile;
use openrecord_domain::stream::Destination;

use crate::errors::ApplicationError;

pub mod channels;
pub mod metadata;

/// The user's configured destinations.
pub trait DestinationRepository: Send + Sync {
    /// Every destination, in the order the user arranged them.
    fn list(&self) -> Result<Vec<Destination>, ApplicationError>;

    /// Insert `destination`, or replace the one with the same identifier
    /// in place.
    fn upsert(&self, destination: Destination) -> Result<(), ApplicationError>;

    /// Remove the destination `id`; removing an unknown one is not an
    /// error.
    fn remove(&self, id: DestinationId) -> Result<(), ApplicationError>;

    /// Save the list as it is, an empty one too. A store that names its
    /// credentials by something kept with the list writes it then, so that
    /// a secret stored beside no destination, the relay's key, is found
    /// again at the next start. A store with nothing of the kind does
    /// nothing.
    fn keep(&self) -> Result<(), ApplicationError> {
        Ok(())
    }

    /// The stream profile saved with destination `id` (ADR-0178), or
    /// `None` when none is saved: every choice is then automatic. A
    /// store that keeps no profile answers `None`.
    fn profile(&self, id: DestinationId) -> Result<Option<DestinationProfile>, ApplicationError> {
        let _ = id;
        Ok(None)
    }

    /// Save `profile` with destination `id`, or forget it with `None`.
    /// [`Self::upsert`] keeps the profile of a destination it replaces,
    /// and [`Self::remove`] forgets it, so an identifier used again never
    /// inherits one. A store that keeps no profile refuses, changing
    /// nothing; so does an unknown `id`.
    fn set_profile(
        &self,
        id: DestinationId,
        profile: Option<DestinationProfile>,
    ) -> Result<(), ApplicationError> {
        let _ = (id, profile);
        Err(ApplicationError::Adapter(
            "this destination store keeps no stream profile".into(),
        ))
    }

    /// The stream title and category saved with destination `id`
    /// (ADR-0190), or `None` when none is saved. A store that keeps none
    /// answers `None`.
    fn metadata(&self, id: DestinationId) -> Result<Option<StreamMetadata>, ApplicationError> {
        let _ = id;
        Ok(None)
    }

    /// Save `metadata` with destination `id`, or forget it with `None`.
    /// Like a profile, it stays through [`Self::upsert`] and goes with
    /// [`Self::remove`]. A store that keeps none refuses, changing
    /// nothing; so does an unknown `id`.
    fn set_metadata(
        &self,
        id: DestinationId,
        metadata: Option<StreamMetadata>,
    ) -> Result<(), ApplicationError> {
        let _ = (id, metadata);
        Err(ApplicationError::Adapter(
            "this destination store keeps no stream title".into(),
        ))
    }
}

/// The destinations removed while the audio routing was closed: their
/// mixes could not be removed with them, and a destination added later
/// can get the same identifier. The next start that opens the routing
/// drops those mixes and empties this list.
pub trait RemovedDestinations: Send + Sync {
    /// The destinations removed, empty when there are none.
    fn list(&self) -> Result<Vec<DestinationId>, ApplicationError>;

    /// Keep `removed` in place of the list.
    fn save(&self, removed: &[DestinationId]) -> Result<(), ApplicationError>;
}

/// What a stored secret is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CredentialKind {
    /// The stream key pasted from the platform's dashboard.
    StreamKey,
    /// An OAuth refresh token.
    OAuthRefreshToken,
    /// The passphrase an SRT ingest encrypts the stream with (Restream,
    /// Amazon IVS). Only an SRT destination has one.
    SrtPassphrase,
    /// The client identifier the refresh token was given to, which alone
    /// can renew it. Public, but it lives and goes with that token.
    OAuthClientId,
}

impl CredentialKind {
    /// Every kind, in a fixed order.
    pub const ALL: [Self; 4] = [
        Self::StreamKey,
        Self::OAuthRefreshToken,
        Self::SrtPassphrase,
        Self::OAuthClientId,
    ];
}

/// Address of one secret: a destination and what the secret is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CredentialKey {
    /// Destination the secret belongs to.
    pub destination: DestinationId,
    /// What the secret is for.
    pub kind: CredentialKind,
}

/// A secret value. Its `Debug` output is redacted. When it is dropped its
/// bytes are overwritten on a best-effort basis: the compiler may elide
/// the writes, and copies made by `clone` or by the allocator when the
/// string grew are not covered.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    /// Wrap `value`.
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The secret itself. Call only where it is sent to its destination.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// Whether the secret is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(<redacted>)")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        // Overwrite the bytes in place before the allocation is freed.
        // Safe code cannot get a mutable byte view of a `String`, so the
        // string is rebuilt as zeros of the same length and capacity.
        let len = self.0.len();
        self.0.clear();
        self.0.extend(std::iter::repeat_n('\0', len));
    }
}

/// Secure storage for secrets.
pub trait CredentialStore: Send + Sync {
    /// Store `secret` under `key`, replacing any previous value.
    fn store(&self, key: CredentialKey, secret: &Secret) -> Result<(), ApplicationError>;

    /// The secret under `key`, if any.
    fn load(&self, key: CredentialKey) -> Result<Option<Secret>, ApplicationError>;

    /// Delete the secret under `key`; deleting a missing one is not an
    /// error.
    fn delete(&self, key: CredentialKey) -> Result<(), ApplicationError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_never_print() {
        let secret = Secret::new("live_123456_abcdef");
        assert_eq!(format!("{secret:?}"), "Secret(<redacted>)");
        assert_eq!(secret.expose(), "live_123456_abcdef");
    }

    #[test]
    fn every_kind_is_listed_once() {
        for kind in CredentialKind::ALL {
            let count = CredentialKind::ALL.iter().filter(|k| **k == kind).count();
            assert_eq!(count, 1);
            // Adding a kind breaks this match, a reminder to list it.
            match kind {
                CredentialKind::StreamKey
                | CredentialKind::OAuthRefreshToken
                | CredentialKind::SrtPassphrase
                | CredentialKind::OAuthClientId => {}
            }
        }
    }
}
