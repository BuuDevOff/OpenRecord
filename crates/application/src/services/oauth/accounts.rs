//! The platform accounts Settings > Accounts links to destinations
//! (TASK.md 9.3, ADR-0189, ADR-0253).
//!
//! [`AccountLinks`] holds the [`OAuthService`] and the sign-in
//! configuration of each platform the owner set one up for, so a view
//! names a destination and never handles a configuration. A platform
//! without one offers no sign-in. Every call but [`AccountLinks::offers`],
//! [`AccountLinks::adds_channels`] and [`AccountLinks::asks_for`] may block
//! on the network or the credential store: call them off the UI thread.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::{Destination, Protocol};
use thiserror::Error;

use super::{LinkedAccount, OAuthService, PendingAuthorization, Revocation};
use crate::cancellation::CancellationToken;
use crate::ports::destinations::channels::{ChannelReadError, PlatformChannels, SignedInChannel};
use crate::ports::destinations::Secret;
use crate::ports::oauth::{OAuthError, OAuthProviderConfig, RegisteredClients, TokenGrant};
use crate::services::destinations::{
    DestinationDraft, DestinationError, DestinationService, StreamKeyChange,
};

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

/// A channel [`AccountLinks::add_channel`] saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddedChannel {
    /// Its destination.
    pub destination: DestinationId,
    /// The channel's name on its platform.
    pub channel: String,
    /// Whether the user already had this channel: its key was brought up
    /// to date, and nothing was added.
    pub known: bool,
}

/// Why a sign-in added no channel. Each prints a fixed sentence.
#[derive(Debug, Error)]
pub enum AddChannelError {
    /// The sign-in did not finish.
    #[error(transparent)]
    SignIn(#[from] OAuthError),
    /// The platform did not give the channel.
    #[error(transparent)]
    Channel(#[from] ChannelReadError),
    /// The channel could not be saved.
    #[error(transparent)]
    Save(#[from] DestinationError),
}

/// The OAuth use cases by destination, over the configurations of the
/// platforms that offer a sign-in.
pub struct AccountLinks {
    oauth: Arc<OAuthService>,
    providers: BTreeMap<PlatformId, OAuthProviderConfig>,
    timeout: Duration,
    /// Reads the channel a sign-in belongs to.
    channels: Option<Arc<dyn PlatformChannels>>,
    /// Gives the registrations a new sign-in uses.
    registered: Option<(Arc<dyn RegisteredClients>, BTreeMap<PlatformId, Route>)>,
}

/// How a platform whose registration the app's server gives is reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// The app talks to the platform itself: without an answer of the
    /// server, the registration in the program serves.
    Direct,
    /// The server passes the sign-in on: without its answer, there is none.
    Relayed,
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
            channels: None,
            registered: None,
        }
    }

    /// The same links, starting each new sign-in on one of `platforms` with
    /// the registration `clients` gives (ADR-0379).
    #[must_use]
    pub fn with_registered(
        mut self,
        clients: Arc<dyn RegisteredClients>,
        platforms: BTreeMap<PlatformId, Route>,
    ) -> Self {
        self.registered = Some((clients, platforms));
        self
    }

    /// The same links, adding the channel of a sign-in as `channels`
    /// reads it.
    #[must_use]
    pub fn with_channels(mut self, channels: Arc<dyn PlatformChannels>) -> Self {
        self.channels = Some(channels);
        self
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
        let session = self.session(destination.id, &destination.platform)?;
        Ok((session.access_token, session.client_id))
    }

    /// Start linking `destination`: open the loopback listener and give
    /// the URL to open in the browser. Opens no browser itself. May ask the
    /// app's server which registration to use.
    pub fn begin(&self, destination: &Destination) -> Result<PendingAuthorization, OAuthError> {
        self.oauth
            .begin(destination.id, &self.for_sign_in(&destination.platform)?)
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
        let provider = &self.started_with(platform, &pending)?;
        self.oauth.complete(pending, provider, self.timeout, cancel)
    }

    /// Whether signing in on `platform` adds its channel, key included:
    /// the sign-in is set up and the platform's API gives the key.
    #[must_use]
    pub fn adds_channels(&self, platform: &PlatformId) -> bool {
        self.offers(platform) && self.channels.as_ref().is_some_and(|c| c.covers(platform))
    }

    /// Start a sign-in that adds the channel of an account on `platform`:
    /// open the loopback listener and give the URL to open in the browser.
    /// Opens no browser itself. May ask the app's server which
    /// registration to use.
    pub fn begin_channel(&self, platform: &PlatformId) -> Result<PendingAuthorization, OAuthError> {
        self.oauth.begin_unsaved(&self.for_sign_in(platform)?)
    }

    /// Wait for the browser to come back to `pending`, a sign-in on
    /// `platform`, read the account's channel and save it in
    /// `destinations` with its key, linked to the account (ADR-0370). A
    /// channel of the same name on that platform is brought up to date
    /// instead of added twice. A sign-in that ends in no channel leaves
    /// nothing here and is revoked at the platform, best effort.
    ///
    /// # Errors
    ///
    /// [`AddChannelError`].
    pub fn add_channel(
        &self,
        pending: PendingAuthorization,
        platform: &PlatformId,
        destinations: &DestinationService,
        cancel: Option<&CancellationToken>,
    ) -> Result<AddedChannel, AddChannelError> {
        let provider = &self.started_with(platform, &pending)?;
        let channels = self.channels.as_ref().ok_or(ChannelReadError::NoApi)?;
        let grant = self
            .oauth
            .authorize(pending, provider, self.timeout, cancel)?;
        let saved = channels
            .read(platform, &grant.access_token, &provider.client_id)
            .map_err(AddChannelError::from)
            .and_then(|channel| {
                if cancel.is_some_and(CancellationToken::is_cancelled) {
                    return Err(OAuthError::Cancelled.into());
                }
                save_channel(platform, channel, destinations).map_err(AddChannelError::from)
            });
        match saved {
            Ok(added) => self.keep_channel(added, provider, grant, destinations),
            Err(error) => {
                self.oauth.discard(provider, &grant);
                Err(error)
            }
        }
    }

    /// Link the channel just saved to its account; one that was added for
    /// it is removed again when that fails.
    fn keep_channel(
        &self,
        added: AddedChannel,
        provider: &OAuthProviderConfig,
        grant: TokenGrant,
        destinations: &DestinationService,
    ) -> Result<AddedChannel, AddChannelError> {
        match self.oauth.keep(added.destination, provider, grant) {
            Ok(_) => Ok(added),
            Err(error) => {
                if !added.known {
                    if let Err(error) = destinations.remove(added.destination) {
                        tracing::warn!(%error, "a channel without its account stays in the list");
                    }
                }
                Err(error.into())
            }
        }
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
            client_id: self.oauth.of_session(destination, provider)?.client_id,
        })
    }

    /// The configuration of a new sign-in on `platform`, with the
    /// registration of today where the server gives it.
    fn for_sign_in(&self, platform: &PlatformId) -> Result<OAuthProviderConfig, OAuthError> {
        let mut provider = self.provider(platform)?.clone();
        let Some((clients, route)) = self
            .registered
            .as_ref()
            .and_then(|(clients, platforms)| Some((clients, platforms.get(platform)?)))
        else {
            return Ok(provider);
        };
        let given = clients
            .client_ids()
            .inspect_err(|error| tracing::warn!(%error, "the app's registrations were not read"))
            .ok()
            .and_then(|mut ids| ids.remove(platform));
        match (given, route) {
            (Some(id), _) => provider.client_id = id,
            (None, Route::Direct) => {}
            (None, Route::Relayed) => return Err(OAuthError::Unavailable),
        }
        Ok(provider)
    }

    /// The configuration `pending` was started with.
    fn started_with(
        &self,
        platform: &PlatformId,
        pending: &PendingAuthorization,
    ) -> Result<OAuthProviderConfig, OAuthError> {
        Ok(OAuthProviderConfig {
            client_id: pending.client_id().to_owned(),
            ..self.provider(platform)?.clone()
        })
    }

    fn provider(&self, platform: &PlatformId) -> Result<&OAuthProviderConfig, OAuthError> {
        self.providers
            .get(platform)
            .ok_or(OAuthError::InvalidConfiguration(NOT_SET_UP))
    }
}

/// Save `channel` of `platform` with its key: in the destination that
/// already names it, or in a new one that goes live with the next stream.
fn save_channel(
    platform: &PlatformId,
    channel: SignedInChannel,
    destinations: &DestinationService,
) -> Result<AddedChannel, DestinationError> {
    let known = destinations.list()?.into_iter().find(|destination| {
        destination.platform == *platform
            && destination.channel.to_lowercase() == channel.name.to_lowercase()
    });
    let plain = channel
        .server_url
        .as_deref()
        .is_some_and(|url| url.starts_with("rtmp://"));
    let draft = DestinationDraft {
        platform: platform.clone(),
        channel: channel.name.clone(),
        protocol: if plain {
            Protocol::Rtmp
        } else {
            Protocol::Rtmps
        },
        ingest_url: channel.server_url,
        enabled: known.as_ref().is_none_or(|known| known.enabled),
    };
    let destination = match &known {
        Some(known) => {
            let key = StreamKeyChange::Replace(channel.stream_key);
            destinations.edit(known.id, &draft, key)?;
            known.id
        }
        None => destinations.add(&draft, Some(channel.stream_key))?,
    };
    Ok(AddedChannel {
        destination,
        channel: channel.name,
        known: known.is_some(),
    })
}

#[cfg(test)]
#[path = "accounts_tests.rs"]
mod tests;
