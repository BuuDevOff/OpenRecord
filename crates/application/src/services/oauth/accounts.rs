//! The platform accounts Settings > Accounts links to destinations
//! (TASK.md 9.3, ADR-0189, ADR-0253).
//!
//! [`AccountLinks`] holds the [`OAuthService`] and the sign-in
//! configuration of each platform the owner set one up for, so a view
//! names a destination and never handles a configuration. A platform
//! without one offers no sign-in. Every call but [`AccountLinks::begin`]
//! and [`AccountLinks::offers`] may block on the network or the
//! credential store: call them off the UI thread.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Destination;

use super::{LinkedAccount, OAuthService, PendingAuthorization, Revocation};
use crate::cancellation::CancellationToken;
use crate::ports::destinations::Secret;
use crate::ports::oauth::{OAuthError, OAuthProviderConfig};

/// How long a sign-in waits for the browser to come back.
pub const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(300);

/// Why a platform without a configuration is refused.
const NOT_SET_UP: &str = "no sign-in is set up for this platform";

/// An account's sign-in for one request to its platform's API. `Debug`
/// shows no token.
#[derive(Debug, Clone)]
pub struct AccountSession {
    /// The access token.
    pub access_token: Secret,
    /// The client identifier of the app's registration.
    pub client_id: String,
}

/// The OAuth use cases by destination, over the configurations of the
/// platforms that offer a sign-in.
pub struct AccountLinks {
    oauth: Arc<OAuthService>,
    providers: BTreeMap<PlatformId, OAuthProviderConfig>,
    timeout: Duration,
}

impl fmt::Debug for AccountLinks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The configurations may hold a client secret: only their names.
        f.debug_struct("AccountLinks")
            .field("platforms", &self.providers.keys().collect::<Vec<_>>())
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

impl AccountLinks {
    /// Links through `oauth` for the platforms `providers` configures,
    /// waiting [`SIGN_IN_TIMEOUT`] for the browser.
    #[must_use]
    pub fn new(
        oauth: Arc<OAuthService>,
        providers: BTreeMap<PlatformId, OAuthProviderConfig>,
    ) -> Self {
        Self {
            oauth,
            providers,
            timeout: SIGN_IN_TIMEOUT,
        }
    }

    /// The same links, waiting `timeout` for the browser.
    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Whether `platform` offers a sign-in here: a configuration names it.
    #[must_use]
    pub fn offers(&self, platform: &PlatformId) -> bool {
        self.providers.contains_key(platform)
    }

    /// Whether the sign-in of `platform` asks for every scope of
    /// `scopes`. What the platform granted may be less.
    #[must_use]
    pub fn asks_for(&self, platform: &PlatformId, scopes: &[&str]) -> bool {
        self.providers.get(platform).is_some_and(|provider| {
            scopes
                .iter()
                .all(|scope| provider.scopes.iter().any(|asked| asked == scope))
        })
    }

    /// A valid access token of the account linked to `destination`,
    /// refreshed first when it is about to expire, and the app's client
    /// identifier, for a call to the platform's own API.
    pub fn access(&self, destination: &Destination) -> Result<(Secret, String), OAuthError> {
        let provider = self.provider(&destination.platform)?;
        let token = self.oauth.access_token(destination.id, provider)?;
        Ok((token, provider.client_id.clone()))
    }

    /// Start linking `destination`: open the loopback listener and give
    /// the URL to open in the browser. Opens no browser itself.
    pub fn begin(&self, destination: &Destination) -> Result<PendingAuthorization, OAuthError> {
        self.oauth
            .begin(destination.id, self.provider(&destination.platform)?)
    }

    /// Wait for the browser to come back to `pending`, a sign-in on
    /// `platform`, until the timeout passes or `cancel` fires; then
    /// store the account's refresh token.
    pub fn complete(
        &self,
        pending: PendingAuthorization,
        platform: &PlatformId,
        cancel: Option<&CancellationToken>,
    ) -> Result<LinkedAccount, OAuthError> {
        let provider = self.provider(platform)?;
        self.oauth.complete(pending, provider, self.timeout, cancel)
    }

    /// Whether an account is linked to `destination`.
    pub fn is_linked(&self, destination: DestinationId) -> Result<bool, OAuthError> {
        self.oauth.is_linked(destination)
    }

    /// Forget the access token held for `destination`, which was removed
    /// with its stored secrets: its identifier may name another
    /// destination next (ADR-0014).
    pub fn forget(&self, destination: DestinationId) {
        self.oauth.forget_access_token(destination);
    }

    /// Unlink the account of `destination`: revoked at the platform when
    /// it can be, forgotten here in any case.
    pub fn unlink(&self, destination: &Destination) -> Result<Revocation, OAuthError> {
        let provider = self.provider(&destination.platform)?;
        self.oauth.unlink(destination.id, provider)
    }

    /// Get a fresh access token for `destination` with its stored
    /// refresh token, which shows the platform still honours the link.
    /// [`OAuthError::RelinkRequired`] when it no longer does;
    /// [`OAuthError::NotRenewable`] when the platform gave no refresh
    /// token, and the account stays linked.
    pub fn refresh(&self, destination: &Destination) -> Result<(), OAuthError> {
        let provider = self.provider(&destination.platform)?;
        self.oauth.refresh(destination.id, provider)
    }

    /// What a request to the API of `platform` for `destination` is signed
    /// with: a valid access token, refreshed first when it is due, and the
    /// client identifier it was given to. Blocks on the network when it
    /// refreshes.
    ///
    /// # Errors
    ///
    /// [`OAuthError::NotLinked`] without an account, or why its token is
    /// not valid any more.
    pub fn session(
        &self,
        destination: DestinationId,
        platform: &PlatformId,
    ) -> Result<AccountSession, OAuthError> {
        let provider = self.provider(platform)?;
        Ok(AccountSession {
            access_token: self.oauth.access_token(destination, provider)?,
            client_id: provider.client_id.clone(),
        })
    }

    fn provider(&self, platform: &PlatformId) -> Result<&OAuthProviderConfig, OAuthError> {
        self.providers
            .get(platform)
            .ok_or(OAuthError::InvalidConfiguration(NOT_SET_UP))
    }
}

#[cfg(test)]
#[path = "accounts_tests.rs"]
mod tests;
