//! Platform sign-in for Settings > Accounts (TASK.md 9.3e, ADR-0189,
//! ADR-0253): the OAuth service over the saved destinations' credential
//! store, the platforms this build is registered with (ADR-0370) and those
//! set up in `oauth-providers.json`, the HTTPS
//! transport, the loopback listener and the system's random source.
//!
//! Wiring it opens nothing: the provider file is read, and the transport
//! builds its HTTPS client the first time a token is asked for. The
//! listener opens when the user clicks Connect, and the Accounts page
//! opens the browser itself. No token, URL or file content is logged.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, OnceLock};

use openrecord_application::ports::destinations::channels::PlatformChannels;
use openrecord_application::ports::destinations::{CredentialStore, Secret};
use openrecord_application::ports::oauth::{
    OAuthEntropy, OAuthError, OAuthProviderConfig, OAuthTransport, RedirectListener,
    RegisteredClients, SystemOAuthClock, TokenGrant, TokenHint,
};
use openrecord_application::services::oauth::accounts::AccountLinks;
use openrecord_application::services::oauth::OAuthService;
use openrecord_domain::platform::PlatformId;
use openrecord_storage::{load_oauth_providers, OAUTH_PROVIDERS_FILE};
use openrecord_streaming::provider_metadata::channels::HttpPlatformChannels;
use openrecord_streaming::provider_metadata::ApiBases;
use openrecord_ui::UiServices;
use openrecord_updates::oauth::{
    HttpOAuthTransport, HttpRegisteredClients, LoopbackRedirectListener, RingOAuthEntropy,
};
use tracing::{info, warn};

use crate::sign_in_apps::{route, Registrations, REGISTERED_CLIENTS};
use crate::stream_titles::HttpsExchange;

/// The ports a sign-in goes through.
pub(crate) struct SignInPorts {
    /// Talks to the platforms' token and revocation endpoints.
    pub transport: Arc<dyn OAuthTransport>,
    /// Receives the browser's callback.
    pub listener: Arc<dyn RedirectListener>,
    /// Draws the PKCE verifier and the state.
    pub entropy: Arc<dyn OAuthEntropy>,
    /// Reads the channel and the key of a new sign-in.
    pub channels: Arc<dyn PlatformChannels>,
    /// Gives the app's registrations of today.
    pub registered: Arc<dyn RegisteredClients>,
}

impl SignInPorts {
    /// The adapters of this system.
    pub(crate) fn system() -> Self {
        Self {
            transport: Arc::new(OnDemandTransport::default()),
            listener: Arc::new(LoopbackRedirectListener),
            entropy: Arc::new(RingOAuthEntropy::new()),
            channels: Arc::new(HttpPlatformChannels::new(
                Arc::new(HttpsExchange::default()),
                ApiBases::official(),
            )),
            registered: Arc::new(HttpRegisteredClients::new(REGISTERED_CLIENTS)),
        }
    }
}

/// `services` with platform sign-in for the destinations saved in `dir`,
/// whose refresh tokens go into the credential store `services` already
/// holds: the platforms this build is registered with, and those of the
/// provider file, which come first. A file that cannot be used is left
/// out, said in the log by its rule.
pub(crate) fn with_accounts(services: UiServices, dir: &Path) -> UiServices {
    let mut providers = Registrations::BUILT_IN.providers();
    let mut ours: BTreeSet<PlatformId> = providers.keys().cloned().collect();
    match load_oauth_providers(&dir.join(OAUTH_PROVIDERS_FILE)) {
        Ok(saved) => {
            // The user's own registration is never replaced by ours.
            ours.retain(|platform| !saved.contains_key(platform));
            providers.extend(saved);
        }
        Err(error) => warn!(%error, "the sign-ins of the provider file are left out"),
    }
    info!(platforms = providers.len(), "platform sign-in wired");
    with_accounts_over(services, providers, &ours, SignInPorts::system())
}

/// `services` with platform sign-in through `ports` for the platforms of
/// `providers`, keeping refresh tokens in the credential store of
/// `services`. A sign-in on one of `ours` uses the registration the app's
/// server gives.
pub(crate) fn with_accounts_over(
    services: UiServices,
    providers: BTreeMap<PlatformId, OAuthProviderConfig>,
    ours: &BTreeSet<PlatformId>,
    ports: SignInPorts,
) -> UiServices {
    let credentials: Arc<dyn CredentialStore> = Arc::clone(&services.credentials);
    let oauth = OAuthService::new(
        ports.transport,
        ports.listener,
        ports.entropy,
        credentials,
        Arc::new(SystemOAuthClock),
    );
    let routes = ours
        .iter()
        .map(|platform| (platform.clone(), route(platform)))
        .collect();
    UiServices {
        accounts: Some(Arc::new(
            AccountLinks::new(Arc::new(oauth), providers)
                .with_channels(ports.channels)
                .with_registered(ports.registered, routes),
        )),
        ..services
    }
}

/// [`HttpOAuthTransport`] built on its first use, so startup sets up no
/// TLS client for a sign-in the user may never make.
#[derive(Default)]
struct OnDemandTransport {
    inner: OnceLock<HttpOAuthTransport>,
}

impl OnDemandTransport {
    fn get(&self) -> &HttpOAuthTransport {
        self.inner.get_or_init(HttpOAuthTransport::new)
    }
}

impl OAuthTransport for OnDemandTransport {
    fn exchange_code(
        &self,
        provider: &OAuthProviderConfig,
        code: &Secret,
        verifier: &Secret,
        redirect_uri: &str,
    ) -> Result<TokenGrant, OAuthError> {
        self.get()
            .exchange_code(provider, code, verifier, redirect_uri)
    }

    fn refresh(
        &self,
        provider: &OAuthProviderConfig,
        refresh_token: &Secret,
    ) -> Result<TokenGrant, OAuthError> {
        self.get().refresh(provider, refresh_token)
    }

    fn revoke(
        &self,
        provider: &OAuthProviderConfig,
        token: &Secret,
        hint: TokenHint,
    ) -> Result<(), OAuthError> {
        self.get().revoke(provider, token, hint)
    }
}

#[cfg(test)]
#[path = "accounts_tests.rs"]
mod tests;
