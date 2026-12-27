//! The titles as the composition root wires them (ADR-0190), over a
//! platform played in memory: an account linked in Settings signs the
//! requests, a failure reaches the window's inbox, and a channel without
//! an account is contacted by nothing.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Duration;

use openrecord_application::ports::destinations::{CredentialKey, CredentialKind};
use openrecord_application::ports::oauth::{
    OAuthProviderConfig, OAuthTransport, RedirectConfig, TokenGrant, TokenHint,
};
use openrecord_application::services::destinations::{DestinationDraft, MetadataOutcome};
use openrecord_domain::stream::metadata::StreamMetadata;
use openrecord_domain::stream::Protocol;
use openrecord_updates::oauth::{LoopbackRedirectListener, RingOAuthEntropy};

use super::*;
use crate::accounts::{with_accounts_over, SignInPorts};
use crate::notices::hand_inbox;

/// A token endpoint that renews every token.
struct Tokens;

impl OAuthTransport for Tokens {
    fn exchange_code(
        &self,
        _: &OAuthProviderConfig,
        _: &Secret,
        _: &Secret,
        _: &str,
    ) -> Result<TokenGrant, OAuthError> {
        Err(OAuthError::Network)
    }

    fn refresh(&self, _: &OAuthProviderConfig, token: &Secret) -> Result<TokenGrant, OAuthError> {
        assert_eq!(token.expose(), "sample-refresh");
        Ok(TokenGrant {
            access_token: Secret::new("sample-access"),
            refresh_token: None,
            expires_in: Some(Duration::from_secs(3600)),
            scope: None,
        })
    }

    fn revoke(&self, _: &OAuthProviderConfig, _: &Secret, _: TokenHint) -> Result<(), OAuthError> {
        Ok(())
    }
}

/// A Twitch that answers who is signed in, then `status` to the title.
struct Twitch {
    status: u16,
    /// Method, address and body of each request.
    seen: Mutex<Vec<(&'static str, String, String)>>,
}

impl HttpExchange for Twitch {
    fn send(&self, request: &MetadataRequest, token: &Secret) -> Result<HttpReply, ExchangeFailed> {
        assert_eq!(token.expose(), "sample-access");
        assert!(request
            .headers
            .contains(&("Client-Id", "sampleclient".to_owned())));
        self.seen.lock().unwrap().push((
            request.method.as_str(),
            request.url.clone(),
            request.body.clone().unwrap_or_default(),
        ));
        Ok(if request.method.as_str() == "GET" {
            HttpReply {
                status: 200,
                body: br#"{"data":[{"id":"42"}]}"#.to_vec(),
            }
        } else {
            HttpReply {
                status: self.status,
                body: Vec::new(),
            }
        })
    }
}

/// The app's services with a sign-in for Twitch.
pub(crate) fn services() -> UiServices {
    services_renewing(Arc::new(Tokens))
}

/// [`services`], whose tokens `transport` renews.
fn services_renewing(transport: Arc<dyn OAuthTransport>) -> UiServices {
    let provider = OAuthProviderConfig {
        authorization_endpoint: "https://id.example.test/authorize".into(),
        token_endpoint: "https://id.example.test/token".into(),
        revocation_endpoint: None,
        client_id: "sampleclient".into(),
        client_secret: None,
        scopes: Vec::new(),
        extra_authorization_parameters: Vec::new(),
        redirect: RedirectConfig::default(),
    };
    with_accounts_over(
        UiServices::in_memory().with_destination_service(),
        BTreeMap::from([(PlatformId::new("twitch"), provider)]),
        &std::collections::BTreeSet::new(),
        SignInPorts {
            transport,
            listener: Arc::new(LoopbackRedirectListener),
            entropy: Arc::new(RingOAuthEntropy::new()),
            channels: SignInPorts::system().channels,
            registered: SignInPorts::system().registered,
        },
    )
}

/// An enabled Twitch channel titled "Late", its account linked or not.
pub(crate) fn channel(services: &UiServices, linked: bool) -> DestinationId {
    let destinations = &services.destination_service;
    let id = destinations
        .add(
            &DestinationDraft {
                platform: PlatformId::new("twitch"),
                channel: "sample".into(),
                protocol: Protocol::Rtmps,
                ingest_url: None,
                enabled: true,
            },
            Some(Secret::new("sample-key")),
        )
        .unwrap();
    destinations
        .set_metadata(id, &StreamMetadata::new("Late", "509658").unwrap())
        .unwrap();
    if linked {
        let key = CredentialKey {
            destination: id,
            kind: CredentialKind::OAuthRefreshToken,
        };
        let token = Secret::new("sample-refresh");
        services.credentials.store(key, &token).unwrap();
    }
    id
}

/// What `titles` come to over a stream that runs.
fn published(titles: &MetadataPublisher) -> Vec<MetadataOutcome> {
    let mut outcomes = Vec::new();
    titles
        .publish_enabled(&|| true, |outcome| outcomes.push(outcome))
        .unwrap();
    outcomes
}

#[test]
fn a_linked_channels_title_is_sent_with_its_account() {
    let mut services = services();
    let inbox = hand_inbox(&mut services);
    let id = channel(&services, true);
    let twitch = Arc::new(Twitch {
        status: 204,
        seen: Mutex::default(),
    });
    let titles = publisher_over(
        &services,
        Arc::clone(&twitch) as _,
        ApiBases::all_at("https://api.example.test"),
    )
    .expect("a sign-in is wired");
    assert!(twitch.seen.lock().unwrap().is_empty(), "nothing at startup");
    assert_eq!(published(&titles), [(id, Ok(()))]);
    assert_eq!(
        *twitch.seen.lock().unwrap(),
        [
            (
                "GET",
                "https://api.example.test/helix/users".to_owned(),
                String::new()
            ),
            (
                "PATCH",
                "https://api.example.test/helix/channels?broadcaster_id=42".to_owned(),
                r#"{"title":"Late","game_id":"509658"}"#.to_owned()
            ),
        ]
    );
    assert!(!format!("{inbox:?}").contains("TitleNotSet"));
}

#[test]
fn a_title_that_was_not_set_is_told_and_no_account_means_no_request() {
    for (linked, status, error, requests) in [
        (true, 403, MetadataError::NotAllowed, 2),
        (false, 204, MetadataError::NotSignedIn, 0),
    ] {
        let mut services = services();
        let inbox = hand_inbox(&mut services);
        let id = channel(&services, linked);
        let twitch = Arc::new(Twitch {
            status,
            seen: Mutex::default(),
        });
        let titles = publisher_over(
            &services,
            Arc::clone(&twitch) as _,
            ApiBases::all_at("https://api.example.test"),
        )
        .unwrap();
        assert_eq!(published(&titles), [(id, Err(error))]);
        assert_eq!(twitch.seen.lock().unwrap().len(), requests);
        let waiting = format!("{inbox:?}");
        assert!(waiting.contains("problem: Account"), "{waiting}");
        // Which channel it is about, as the user named it.
        assert!(waiting.contains(r#"channel: "sample""#), "{waiting}");
    }
}

#[test]
fn services_without_a_sign_in_publish_nothing() {
    let unasked = Arc::new(Twitch {
        status: 204,
        seen: Mutex::default(),
    });
    let services = UiServices::in_memory();
    assert!(publisher_over(&services, unasked, ApiBases::official()).is_none());
}

/// A token endpoint that gives `token-1`, `token-2` and so on, then
/// answers `last` once `good` of them were given.
struct Renewals {
    good: usize,
    last: OAuthError,
    given: Mutex<usize>,
}

impl OAuthTransport for Renewals {
    fn exchange_code(
        &self,
        _: &OAuthProviderConfig,
        _: &Secret,
        _: &Secret,
        _: &str,
    ) -> Result<TokenGrant, OAuthError> {
        Err(OAuthError::Network)
    }

    fn refresh(&self, _: &OAuthProviderConfig, _: &Secret) -> Result<TokenGrant, OAuthError> {
        let mut given = self.given.lock().unwrap();
        if *given == self.good {
            return Err(self.last.clone());
        }
        *given += 1;
        Ok(TokenGrant {
            access_token: Secret::new(format!("token-{given}")),
            refresh_token: None,
            expires_in: Some(Duration::from_hours(4)),
            scope: None,
        })
    }

    fn revoke(&self, _: &OAuthProviderConfig, _: &Secret, _: TokenHint) -> Result<(), OAuthError> {
        Ok(())
    }
}

/// A Twitch that ended the first token before its time.
#[derive(Default)]
struct FirstTokenEnded(Mutex<Vec<String>>);

impl HttpExchange for FirstTokenEnded {
    fn send(&self, _: &MetadataRequest, token: &Secret) -> Result<HttpReply, ExchangeFailed> {
        self.0.lock().unwrap().push(token.expose().to_owned());
        Ok(HttpReply {
            status: if token.expose() == "token-1" {
                401
            } else {
                200
            },
            body: br#"{"data":[{"id":"42"}]}"#.to_vec(),
        })
    }
}

#[test]
fn a_token_the_platform_ended_early_is_renewed_and_what_cannot_be_is_said_as_it_is() {
    let invalid = || OAuthError::Rejected(ProviderErrorCode::InvalidGrant);
    for (good, last, comes_to, tokens, told) in [
        // Renewed once: the title is set and nothing is told.
        (2, OAuthError::Network, Ok(()), 3, None),
        // The app's access was revoked on the platform: sign in again.
        (
            1,
            invalid(),
            Err(MetadataError::SignInExpired),
            1,
            Some("problem: Account"),
        ),
        // Or it was revoked before the stream.
        (
            0,
            invalid(),
            Err(MetadataError::SignInExpired),
            0,
            Some("problem: Account"),
        ),
        // The network is down: signing in again would not help.
        (
            0,
            OAuthError::Network,
            Err(MetadataError::Unreachable),
            0,
            Some("problem: Unreachable"),
        ),
    ] {
        let mut services = services_renewing(Arc::new(Renewals {
            good,
            last: last.clone(),
            given: Mutex::default(),
        }));
        let inbox = hand_inbox(&mut services);
        let id = channel(&services, true);
        let twitch = Arc::new(FirstTokenEnded::default());
        let titles = publisher_over(
            &services,
            Arc::clone(&twitch) as _,
            ApiBases::all_at("https://api.example.test"),
        )
        .unwrap();
        assert_eq!(published(&titles), [(id, comes_to)], "{good} {last:?}");
        assert_eq!(twitch.0.lock().unwrap().len(), tokens, "{good} {last:?}");
        let waiting = format!("{inbox:?}");
        match told {
            Some(told) => assert!(waiting.contains(told), "{waiting}"),
            None => assert!(!waiting.contains("TitleNotSet"), "{waiting}"),
        }
        // An account the platform revoked is no longer shown as connected.
        let linked = services.accounts.as_ref().unwrap().is_linked(id);
        assert_eq!(linked, Ok(last != invalid()), "{good} {last:?}");
        assert!(!waiting.contains("token-"), "{waiting}");
    }
}
