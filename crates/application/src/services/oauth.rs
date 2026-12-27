//! Linking a destination to a platform account with OAuth 2.0 and PKCE
//! (TASK.md 9.3, ADR-0189).
//!
//! [`OAuthService`] runs the sign-in in two steps so that the UI opens
//! the browser itself: [`OAuthService::begin`] opens the loopback
//! listener and returns the authorization URL, and
//! [`OAuthService::complete`] waits for the callback, exchanges the code
//! and stores the refresh token in the [`CredentialStore`] under
//! [`CredentialKind::OAuthRefreshToken`]. The access token stays in
//! memory; [`OAuthService::access_token`] refreshes it before it
//! expires, and [`OAuthService::unlink`] revokes the tokens at the
//! platform before it forgets them.
//!
//! The service logs no token, code, state or URL: its `tracing` events
//! name the destination and the error's fixed sentence only.

pub mod accounts;
mod pkce;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use openrecord_domain::ids::DestinationId;

use crate::cancellation::CancellationToken;
use crate::ports::destinations::{CredentialKey, CredentialKind, CredentialStore, Secret};
use crate::ports::oauth::{
    OAuthClock, OAuthEntropy, OAuthError, OAuthProviderConfig, OAuthTransport, PendingRedirect,
    ProviderErrorCode, RedirectListener, TokenGrant, TokenHint,
};

/// How long before its expiry an access token is refreshed, at most: a
/// token that lives less than twice this is refreshed at half its life.
pub const DEFAULT_REFRESH_MARGIN: Duration = Duration::from_secs(300);

/// How long a renewal that was refused is not tried again on its own: the
/// chat and the titles ask for a token often, and a server that says no
/// once says it again.
const RENEWAL_PAUSE: Duration = Duration::from_secs(60);

/// A sign-in waiting for the browser. Open [`Self::authorization_url`]
/// in the user's browser, then hand it to [`OAuthService::complete`].
pub struct PendingAuthorization {
    /// `None` for a sign-in that adds a channel not saved yet.
    destination: Option<DestinationId>,
    /// The registration the sign-in page was opened with.
    client_id: String,
    authorization_url: Secret,
    state: Secret,
    verifier: Secret,
    redirect: Box<dyn PendingRedirect>,
}

impl PendingAuthorization {
    /// The destination being linked; `None` when the sign-in adds one.
    #[must_use]
    pub fn destination(&self) -> Option<DestinationId> {
        self.destination
    }

    /// The URL to open in the browser. It carries the sign-in's state:
    /// hand it to the browser only, never to a log.
    #[must_use]
    pub fn authorization_url(&self) -> &str {
        self.authorization_url.expose()
    }

    /// The client identifier the sign-in was started with: the code it
    /// gives serves that one only.
    #[must_use]
    pub fn client_id(&self) -> &str {
        &self.client_id
    }

    /// The redirect URI the listener answers.
    #[must_use]
    pub fn redirect_uri(&self) -> &str {
        self.redirect.redirect_uri()
    }
}

impl fmt::Debug for PendingAuthorization {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PendingAuthorization")
            .field("destination", &self.destination)
            .field("authorization_url", &"<redacted>")
            .finish_non_exhaustive()
    }
}

/// What a completed sign-in gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkedAccount {
    /// The scopes the platform granted, space-separated, when it said.
    pub granted_scope: Option<String>,
    /// Whether a refresh token was stored: without one, the link lasts
    /// as long as the access token and this run of the app.
    pub refresh_token_stored: bool,
}

/// What an unlink did at the platform. The local tokens are forgotten in
/// every case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Revocation {
    /// The platform revoked the tokens.
    Revoked,
    /// The configuration names no revocation endpoint: the user revokes
    /// the app's access on the platform's own page.
    NotSupported,
    /// There was no token to revoke.
    NothingToRevoke,
    /// The revocation failed; the user revokes the app's access on the
    /// platform's own page.
    Failed(OAuthError),
}

/// An access token kept in memory.
struct CachedAccess {
    token: Secret,
    /// The client identifier it was given to.
    client_id: String,
    /// When to refresh it; `None` when the platform gave no lifetime.
    refresh_at: Option<Instant>,
    /// When it stops working; `None` when unknown.
    expires_at: Option<Instant>,
}

/// The OAuth use cases.
pub struct OAuthService {
    transport: Arc<dyn OAuthTransport>,
    listener: Arc<dyn RedirectListener>,
    entropy: Arc<dyn OAuthEntropy>,
    credentials: Arc<dyn CredentialStore>,
    clock: Arc<dyn OAuthClock>,
    refresh_margin: Duration,
    /// Access tokens by destination, never held while a platform is asked.
    access: Mutex<HashMap<DestinationId, CachedAccess>>,
    /// The renewals that failed, and when.
    failed: Mutex<HashMap<DestinationId, (Instant, OAuthError)>>,
    /// Held by destination across a refresh and an unlink, so a refresh
    /// token is never used twice at once: a platform that rotates refresh
    /// tokens would refuse the second use. A platform that does not answer
    /// holds up the accounts of no other destination.
    turns: Mutex<HashMap<DestinationId, Arc<Mutex<()>>>>,
}

impl fmt::Debug for OAuthService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OAuthService")
            .field("refresh_margin", &self.refresh_margin)
            .finish_non_exhaustive()
    }
}

/// `mutex`, whose content every writer leaves whole.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl OAuthService {
    /// A service over the given ports, refreshing tokens
    /// [`DEFAULT_REFRESH_MARGIN`] before they expire.
    #[must_use]
    pub fn new(
        transport: Arc<dyn OAuthTransport>,
        listener: Arc<dyn RedirectListener>,
        entropy: Arc<dyn OAuthEntropy>,
        credentials: Arc<dyn CredentialStore>,
        clock: Arc<dyn OAuthClock>,
    ) -> Self {
        Self {
            transport,
            listener,
            entropy,
            credentials,
            clock,
            refresh_margin: DEFAULT_REFRESH_MARGIN,
            access: Mutex::new(HashMap::new()),
            failed: Mutex::new(HashMap::new()),
            turns: Mutex::new(HashMap::new()),
        }
    }

    /// The same service with another refresh margin.
    #[must_use]
    pub fn with_refresh_margin(mut self, margin: Duration) -> Self {
        self.refresh_margin = margin;
        self
    }

    /// Start linking `destination`: open the loopback listener and build
    /// the authorization URL with a fresh state and PKCE verifier.
    pub fn begin(
        &self,
        destination: DestinationId,
        provider: &OAuthProviderConfig,
    ) -> Result<PendingAuthorization, OAuthError> {
        Ok(PendingAuthorization {
            destination: Some(destination),
            ..self.begin_unsaved(provider)?
        })
    }

    /// Start a sign-in that no destination is saved for yet: hand it to
    /// [`Self::authorize`], then [`Self::keep`] what it gave under the
    /// destination made of it, or [`Self::discard`] it (ADR-0370).
    pub fn begin_unsaved(
        &self,
        provider: &OAuthProviderConfig,
    ) -> Result<PendingAuthorization, OAuthError> {
        provider.validate()?;
        let pkce = pkce::Pkce::generate(self.entropy.as_ref())?;
        let state = pkce::random_token(self.entropy.as_ref())?;
        let redirect = self.listener.open(&provider.redirect)?;
        let authorization_url =
            pkce::authorization_url(provider, redirect.redirect_uri(), &state, &pkce.challenge);
        Ok(PendingAuthorization {
            destination: None,
            client_id: provider.client_id.clone(),
            authorization_url,
            state,
            verifier: pkce.verifier,
            redirect,
        })
    }

    /// Wait up to `timeout` for the browser to come back, exchange the
    /// code and store the refresh token. A refresh token stored earlier
    /// for the destination is replaced.
    pub fn complete(
        &self,
        pending: PendingAuthorization,
        provider: &OAuthProviderConfig,
        timeout: Duration,
        cancel: Option<&CancellationToken>,
    ) -> Result<LinkedAccount, OAuthError> {
        let destination = pending.destination.ok_or(OAuthError::NotLinked)?;
        let grant = self.authorize(pending, provider, timeout, cancel)?;
        self.keep(destination, provider, grant)
    }

    /// Wait up to `timeout` for the browser to come back and exchange the
    /// code. Nothing is stored: the caller keeps or discards the grant.
    pub fn authorize(
        &self,
        mut pending: PendingAuthorization,
        provider: &OAuthProviderConfig,
        timeout: Duration,
        cancel: Option<&CancellationToken>,
    ) -> Result<TokenGrant, OAuthError> {
        provider.validate()?;
        let code = pending.redirect.wait(&pending.state, timeout, cancel)?;
        let redirect_uri = pending.redirect.redirect_uri().to_owned();
        // The listener is closed before the network exchange.
        drop(pending.redirect);
        self.transport
            .exchange_code(provider, &code, &pending.verifier, &redirect_uri)
    }

    /// Link `destination` to the account of `grant`: its refresh token is
    /// stored, replacing one stored earlier. A grant that cannot be
    /// stored is revoked.
    pub fn keep(
        &self,
        destination: DestinationId,
        provider: &OAuthProviderConfig,
        grant: TokenGrant,
    ) -> Result<LinkedAccount, OAuthError> {
        let turn = self.turn(destination);
        let _held = lock(&turn);
        let refresh_token_stored = if let Some(refresh) = &grant.refresh_token {
            let stored = self
                .store(destination, refresh)
                .and_then(|()| self.store_client(destination, &provider.client_id));
            if let Err(error) = stored {
                // A token without the client it was given to is of no use.
                let _ = self.delete(destination);
                // Nothing keeps a token that cannot be stored: revoke it
                // at the platform, best effort.
                self.discard(provider, &grant);
                return Err(error);
            }
            true
        } else {
            // A refresh token of an earlier link must not outlive it.
            self.delete(destination)?;
            false
        };
        lock(&self.failed).remove(&destination);
        self.hold(destination, self.cache(&grant, provider));
        tracing::info!(destination = destination.get(), "account linked");
        Ok(LinkedAccount {
            granted_scope: grant.scope,
            refresh_token_stored,
        })
    }

    /// A valid access token for `destination`, refreshed first when it
    /// expires within the refresh margin. A refresh the platform refuses
    /// as `invalid_grant` forgets the stored token and answers
    /// [`OAuthError::RelinkRequired`]; any other failure keeps it, so a
    /// later call can try again, and answers with the cached token while
    /// that has not expired.
    pub fn access_token(
        &self,
        destination: DestinationId,
        provider: &OAuthProviderConfig,
    ) -> Result<Secret, OAuthError> {
        let turn = self.turn(destination);
        let _held = lock(&turn);
        let now = self.clock.now();
        if let Some(cached) = lock(&self.access).get(&destination) {
            if cached.refresh_at.is_none_or(|at| now < at) {
                return Ok(cached.token.clone());
            }
        }
        let Some(refresh_token) = self.load(destination)? else {
            // No refresh token: the cached token serves until it expires.
            return self.held(destination, now);
        };
        let recent = lock(&self.failed)
            .get(&destination)
            .filter(|(at, _)| now < *at + RENEWAL_PAUSE)
            .map(|(_, error)| error.clone());
        let renewed = match recent {
            Some(error) => Err(error),
            None => self.renew(destination, provider, &refresh_token),
        };
        match renewed {
            Err(error) if error != OAuthError::RelinkRequired => {
                // The refresh is early: a token that has not expired yet
                // still serves, and the next call tries again.
                match lock(&self.access).get(&destination) {
                    Some(cached) if cached.expires_at.is_some_and(|at| now < at) => {
                        Ok(cached.token.clone())
                    }
                    _ => Err(needs_sign_in(error)),
                }
            }
            renewed => renewed,
        }
    }

    /// Ask the platform for a fresh access token for `destination` now,
    /// however long the cached one still serves. The cached token is
    /// dropped only when the platform refuses the refresh token
    /// ([`OAuthError::RelinkRequired`]). Without a refresh token nothing
    /// is asked: [`OAuthError::NotRenewable`] while the cached token
    /// serves.
    pub fn refresh(
        &self,
        destination: DestinationId,
        provider: &OAuthProviderConfig,
    ) -> Result<(), OAuthError> {
        let turn = self.turn(destination);
        let _held = lock(&turn);
        match self.load(destination)? {
            Some(refresh_token) => self
                .renew(destination, provider, &refresh_token)
                .map(drop)
                .map_err(needs_sign_in),
            None => self
                .held(destination, self.clock.now())
                .and(Err(OAuthError::NotRenewable)),
        }
    }

    /// The cached token of `destination`, which has no refresh token,
    /// while it has not expired.
    fn held(&self, destination: DestinationId, now: Instant) -> Result<Secret, OAuthError> {
        let mut access = lock(&self.access);
        match access.get(&destination) {
            Some(cached) if cached.expires_at.is_none_or(|at| now < at) => Ok(cached.token.clone()),
            Some(_) => {
                access.remove(&destination);
                Err(OAuthError::RelinkRequired)
            }
            None => Err(OAuthError::NotLinked),
        }
    }

    /// Exchange `refresh_token` for a fresh access token, kept from then
    /// on. One the platform refuses as `invalid_grant` is forgotten with
    /// the cached token; any other failure keeps both. The caller has the
    /// destination's turn.
    fn renew(
        &self,
        destination: DestinationId,
        provider: &OAuthProviderConfig,
        refresh_token: &Secret,
    ) -> Result<Secret, OAuthError> {
        let provider = &self.of_session(destination, provider)?;
        provider.validate()?;
        match self.transport.refresh(provider, refresh_token) {
            Ok(grant) => {
                lock(&self.failed).remove(&destination);
                let cached = self.cache(&grant, provider);
                let token = cached.token.clone();
                self.hold(destination, cached);
                // A rotated refresh token replaces the old one; none
                // means the old one stays valid.
                if let Some(rotated) = &grant.refresh_token {
                    self.store(destination, rotated)?;
                }
                tracing::debug!(destination = destination.get(), "access token refreshed");
                Ok(token)
            }
            Err(OAuthError::Rejected(ProviderErrorCode::InvalidGrant)) => {
                lock(&self.access).remove(&destination);
                self.delete(destination)?;
                tracing::warn!(
                    destination = destination.get(),
                    "the platform refused the refresh token; sign in again"
                );
                Err(OAuthError::RelinkRequired)
            }
            Err(error) => {
                tracing::warn!(destination = destination.get(), %error, "token refresh failed");
                // A network that comes back is used at once.
                if error != OAuthError::Network {
                    let failed = (self.clock.now(), error.clone());
                    lock(&self.failed).insert(destination, failed);
                }
                Err(error)
            }
        }
    }

    /// `provider` as the sign-in of `destination` was made with it: a
    /// token serves the client identifier it was given to only, and the
    /// app's registration may have changed since.
    pub fn of_session(
        &self,
        destination: DestinationId,
        provider: &OAuthProviderConfig,
    ) -> Result<OAuthProviderConfig, OAuthError> {
        let held = lock(&self.access)
            .get(&destination)
            .map(|cached| cached.client_id.clone());
        let client_id = match held {
            Some(held) => Some(held),
            None => self
                .credentials
                .load(client_key(destination))
                .map_err(|_| OAuthError::Storage)?
                .map(|id| id.expose().to_owned()),
        };
        Ok(OAuthProviderConfig {
            client_id: client_id.unwrap_or_else(|| provider.client_id.clone()),
            ..provider.clone()
        })
    }

    /// When the access token of `destination` is next due for a refresh,
    /// for a caller that refreshes ahead of use. `None` when no token is
    /// cached or the platform gave no lifetime.
    #[must_use]
    pub fn refresh_due(&self, destination: DestinationId) -> Option<Instant> {
        lock(&self.access)
            .get(&destination)
            .and_then(|cached| cached.refresh_at)
    }

    /// Forget the cached access token of `destination`, for example after
    /// a platform API refused it: the next [`Self::access_token`]
    /// refreshes.
    pub fn forget_access_token(&self, destination: DestinationId) {
        lock(&self.access).remove(&destination);
        lock(&self.failed).remove(&destination);
    }

    /// Whether a refresh token is stored for `destination`, or an access
    /// token is held for it.
    pub fn is_linked(&self, destination: DestinationId) -> Result<bool, OAuthError> {
        let held = lock(&self.access).contains_key(&destination);
        Ok(held || self.load(destination)?.is_some())
    }

    /// Unlink `destination`: revoke its tokens at the platform when the
    /// configuration names a revocation endpoint, then forget them here
    /// whatever the platform answered. Fails only when the credential
    /// store cannot delete the token.
    pub fn unlink(
        &self,
        destination: DestinationId,
        provider: &OAuthProviderConfig,
    ) -> Result<Revocation, OAuthError> {
        let turn = self.turn(destination);
        let _held = lock(&turn);
        let of_session = self.of_session(destination, provider);
        let provider = of_session.as_ref().unwrap_or(provider);
        let cached = lock(&self.access).remove(&destination);
        lock(&self.failed).remove(&destination);
        let stored = self.load(destination);
        let revocation = if provider.revocation_endpoint.is_none() {
            Revocation::NotSupported
        } else if let Err(error) = provider.validate() {
            Revocation::Failed(error)
        } else {
            match &stored {
                Err(error) => Revocation::Failed(error.clone()),
                Ok(refresh) => {
                    let mut tokens = Vec::new();
                    if let Some(refresh) = refresh {
                        tokens.push((refresh, TokenHint::RefreshToken));
                    }
                    if let Some(cached) = &cached {
                        tokens.push((&cached.token, TokenHint::AccessToken));
                    }
                    let mut outcome = if tokens.is_empty() {
                        Revocation::NothingToRevoke
                    } else {
                        Revocation::Revoked
                    };
                    for (token, hint) in tokens {
                        if let Err(error) = self.transport.revoke(provider, token, hint) {
                            outcome = Revocation::Failed(error);
                        }
                    }
                    outcome
                }
            }
        };
        self.delete(destination)?;
        if let Revocation::Failed(error) = &revocation {
            tracing::warn!(
                destination = destination.get(),
                %error,
                "account unlinked here; the platform did not confirm the revocation"
            );
        } else {
            tracing::info!(destination = destination.get(), "account unlinked");
        }
        Ok(revocation)
    }

    /// What is held while the platform is asked about `destination`.
    fn turn(&self, destination: DestinationId) -> Arc<Mutex<()>> {
        Arc::clone(lock(&self.turns).entry(destination).or_default())
    }

    fn hold(&self, destination: DestinationId, cached: CachedAccess) {
        lock(&self.access).insert(destination, cached);
    }

    fn cache(&self, grant: &TokenGrant, provider: &OAuthProviderConfig) -> CachedAccess {
        let now = self.clock.now();
        let (refresh_at, expires_at) = match grant.expires_in {
            Some(lifetime) => {
                // At most half the lifetime, so never more than it.
                let margin = self.refresh_margin.min(lifetime / 2);
                let refresh_after = lifetime.saturating_sub(margin);
                (Some(now + refresh_after), Some(now + lifetime))
            }
            None => (None, None),
        };
        CachedAccess {
            token: grant.access_token.clone(),
            client_id: provider.client_id.clone(),
            refresh_at,
            expires_at,
        }
    }

    /// Revoke `grant`, which nothing keeps, at the platform when it has a
    /// revocation endpoint; best effort.
    pub fn discard(&self, provider: &OAuthProviderConfig, grant: &TokenGrant) {
        if provider.revocation_endpoint.is_none() {
            return;
        }
        if let Some(refresh) = &grant.refresh_token {
            let _ = self
                .transport
                .revoke(provider, refresh, TokenHint::RefreshToken);
        }
        let _ = self
            .transport
            .revoke(provider, &grant.access_token, TokenHint::AccessToken);
    }

    fn store(&self, destination: DestinationId, token: &Secret) -> Result<(), OAuthError> {
        self.credentials
            .store(key(destination), token)
            .map_err(|_| OAuthError::Storage)
    }

    fn load(&self, destination: DestinationId) -> Result<Option<Secret>, OAuthError> {
        self.credentials
            .load(key(destination))
            .map_err(|_| OAuthError::Storage)
    }

    fn store_client(&self, destination: DestinationId, id: &str) -> Result<(), OAuthError> {
        self.credentials
            .store(client_key(destination), &Secret::new(id))
            .map_err(|_| OAuthError::Storage)
    }

    /// Forget the refresh token of `destination` and the client identifier
    /// it was given to.
    fn delete(&self, destination: DestinationId) -> Result<(), OAuthError> {
        self.credentials
            .delete(key(destination))
            .and_then(|()| self.credentials.delete(client_key(destination)))
            .map_err(|_| OAuthError::Storage)
    }
}

/// What the user is told when a renewal fails for good: a client the
/// platform or the relay no longer knows renews nothing, so only a new
/// sign-in helps. The token is kept, should the registration come back.
fn needs_sign_in(error: OAuthError) -> OAuthError {
    match error {
        OAuthError::Rejected(ProviderErrorCode::InvalidClient) => OAuthError::RelinkRequired,
        other => other,
    }
}

fn client_key(destination: DestinationId) -> CredentialKey {
    CredentialKey {
        destination,
        kind: CredentialKind::OAuthClientId,
    }
}

fn key(destination: DestinationId) -> CredentialKey {
    CredentialKey {
        destination,
        kind: CredentialKind::OAuthRefreshToken,
    }
}
