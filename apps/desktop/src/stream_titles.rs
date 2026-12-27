//! The titles and categories of the channels, set on their platforms when
//! the user goes live (TASK.md section 9, ADR-0190): the accounts of
//! Settings > Accounts (ADR-0253) sign each request, and the HTTPS client
//! of the sign-in sends it.
//!
//! Wiring it opens nothing: a request is sent once a stream runs only
//! (ADR-0348), for an enabled channel with a saved title or category whose account is
//! connected. No platform is set up for sign-in in a default install, so
//! none is contacted there. No token, title or address is logged.

use std::sync::{Arc, OnceLock};

use openrecord_application::ports::destinations::metadata::MetadataError;
use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::oauth::{OAuthError, ProviderErrorCode};
use openrecord_application::services::destinations::MetadataPublisher;
use openrecord_application::services::live::LiveService;
use openrecord_application::services::oauth::accounts::AccountLinks;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_streaming::provider_metadata::{
    ApiBases, ExchangeFailed, HttpExchange, HttpProviderMetadata, HttpReply, MetadataRequest,
    ProviderSession, ProviderSessions,
};
use openrecord_ui::UiServices;
use openrecord_updates::platform_api::PlatformApiClient;
use tracing::info;

use crate::notices::title_notice;

/// `live`, setting the titles of the channels of `services` once each
/// stream runs and telling the window's inbox which one was not set; as
/// it is without a sign-in.
pub(crate) fn with_titles(live: LiveService, services: &UiServices) -> LiveService {
    with_titles_over(
        live,
        services,
        Arc::new(HttpsExchange::default()),
        ApiBases::official(),
    )
}

/// [`with_titles`] sending through `exchange` to the APIs at `bases`.
pub(crate) fn with_titles_over(
    live: LiveService,
    services: &UiServices,
    exchange: Arc<dyn HttpExchange>,
    bases: ApiBases,
) -> LiveService {
    match publisher_over(services, exchange, bases) {
        Some(titles) => live.with_metadata(Arc::new(titles)),
        None => live,
    }
}

/// What sets the titles of the channels of `services`, sending through
/// `exchange` to the APIs at `bases`; `None` without a sign-in.
fn publisher_over(
    services: &UiServices,
    exchange: Arc<dyn HttpExchange>,
    bases: ApiBases,
) -> Option<MetadataPublisher> {
    let accounts = Arc::clone(services.accounts.as_ref()?);
    let port = HttpProviderMetadata::new(Arc::new(LinkedSessions(accounts)), exchange, bases);
    let publisher =
        MetadataPublisher::new(Arc::clone(&services.destination_service), Arc::new(port));
    Some(match &services.notifications {
        Some(inbox) => publisher.when_failed(title_notice(Arc::clone(inbox))),
        None => publisher,
    })
}

/// The sign-ins of the accounts linked in Settings > Accounts. What a
/// request changes is left for the platform to say: the user signed in.
struct LinkedSessions(Arc<AccountLinks>);

impl ProviderSessions for LinkedSessions {
    fn session(
        &self,
        destination: DestinationId,
        platform: &PlatformId,
    ) -> Result<ProviderSession, MetadataError> {
        match self.0.session(destination, platform) {
            Ok(session) => Ok(ProviderSession {
                access_token: session.access_token,
                client_id: Some(session.client_id),
                target: None,
            }),
            Err(error) => {
                info!(
                    destination = destination.get(),
                    %error,
                    "this channel's account signs no request"
                );
                Err(unsigned(&error))
            }
        }
    }

    fn refused(&self, destination: DestinationId, _: &PlatformId) {
        self.0.forget(destination);
    }
}

/// What a title comes to when its channel's account signs no request for
/// `error`: signing in again helps only where the sign-in is the trouble.
const fn unsigned(error: &OAuthError) -> MetadataError {
    match error {
        OAuthError::RelinkRequired => MetadataError::SignInExpired,
        OAuthError::Network
        | OAuthError::TimedOut
        | OAuthError::Server(_)
        | OAuthError::MalformedResponse
        | OAuthError::Rejected(
            ProviderErrorCode::ServerError | ProviderErrorCode::TemporarilyUnavailable,
        ) => MetadataError::Unreachable,
        _ => MetadataError::NotSignedIn,
    }
}

/// The HTTPS client, built on its first use so startup sets up no TLS.
#[derive(Default)]
pub(crate) struct HttpsExchange(OnceLock<PlatformApiClient>);

impl HttpExchange for HttpsExchange {
    fn send(&self, request: &MetadataRequest, token: &Secret) -> Result<HttpReply, ExchangeFailed> {
        self.0
            .get_or_init(PlatformApiClient::new)
            .send(
                request.method.as_str(),
                &request.url,
                &request.headers,
                request.body.as_deref(),
                token,
            )
            .map(|(status, body)| HttpReply { status, body })
            .map_err(|_| ExchangeFailed)
    }
}

#[cfg(test)]
#[path = "stream_titles_tests.rs"]
pub(crate) mod tests;
