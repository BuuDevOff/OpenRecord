//! The titles and categories of the channels, set on their platforms when
//! the user goes live (TASK.md section 9, ADR-0190): the accounts of
//! Settings > Accounts (ADR-0253) sign each request, and the HTTPS client
//! of the sign-in sends it.
//!
//! Wiring it opens nothing: a request is sent at Go Live only, for an
//! enabled channel with a saved title or category whose account is
//! connected. No platform is set up for sign-in in a default install, so
//! none is contacted there. No token, title or address is logged.

use std::sync::{Arc, OnceLock};

use openrecord_application::ports::destinations::Secret;
use openrecord_application::services::destinations::MetadataPublisher;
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

/// What sets the titles of the channels of `services` at Go Live, telling
/// the window's inbox when one was not set; `None` without a sign-in.
pub(crate) fn publisher(services: &UiServices) -> Option<MetadataPublisher> {
    publisher_over(
        services,
        Arc::new(HttpsExchange::default()),
        ApiBases::official(),
    )
}

/// [`publisher`] sending through `exchange` to the APIs at `bases`.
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
    ) -> Option<ProviderSession> {
        match self.0.session(destination, platform) {
            Ok(session) => Some(ProviderSession {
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
                None
            }
        }
    }
}

/// The HTTPS client, built on its first use so startup sets up no TLS.
#[derive(Default)]
struct HttpsExchange(OnceLock<PlatformApiClient>);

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
mod tests;
