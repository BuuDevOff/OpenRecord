//! Destination and credential ports (TASK.md section 9).
//!
//! The user's configured channels ([`Destination`]) and their secrets are
//! stored separately: the repository holds what may be shown and written
//! to a settings file; the [`CredentialStore`] holds stream keys and tokens
//! and must be backed by the operating system's secure storage. Secrets
//! never appear in logs, errors or `Debug` output.

use std::fmt;

use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::Destination;

use crate::errors::ApplicationError;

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
}

/// What a stored secret is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CredentialKind {
    /// The stream key pasted from the platform's dashboard.
    StreamKey,
    /// An OAuth refresh token.
    OAuthRefreshToken,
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
}
