//! The account links over fake ports: a platform offers a sign-in only
//! with a configuration, and a destination is linked, refreshed and
//! unlinked through the OAuth service.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use openrecord_domain::stream::Protocol;

use super::*;
use crate::in_memory::InMemoryCredentialStore;
use crate::ports::destinations::Secret;
use crate::ports::oauth::{
    OAuthEntropy, OAuthTransport, PendingRedirect, ProviderErrorCode, RedirectConfig,
    RedirectListener, SystemOAuthClock, TokenGrant, TokenHint,
};

fn provider() -> OAuthProviderConfig {
    OAuthProviderConfig {
        authorization_endpoint: "https://id.example.test/authorize".into(),
        token_endpoint: "https://id.example.test/token".into(),
        revocation_endpoint: Some("https://id.example.test/revoke".into()),
        client_id: "sample-client".into(),
        client_secret: None,
        scopes: vec!["stream:read".into()],
        extra_authorization_parameters: Vec::new(),
        redirect: RedirectConfig::default(),
    }
}

fn destination(id: u64, platform: &str) -> Destination {
    Destination {
        id: DestinationId::from_raw(id),
        platform: PlatformId::new(platform),
        channel: "sample".into(),
        protocol: Protocol::Rtmps,
        ingest_url: None,
        enabled: true,
    }
}

fn grant(refresh: Option<&str>) -> TokenGrant {
    TokenGrant {
        access_token: Secret::new("sample-access"),
        refresh_token: refresh.map(Secret::new),
        expires_in: Some(Duration::from_secs(3600)),
        scope: Some("stream:read".into()),
    }
}

#[derive(Default)]
struct Transport {
    refresh_reply: Mutex<Option<OAuthError>>,
    exchanges: AtomicUsize,
    refreshes: AtomicUsize,
    revoked: Mutex<Vec<TokenHint>>,
}

impl OAuthTransport for Transport {
    fn exchange_code(
        &self,
        _: &OAuthProviderConfig,
        _: &Secret,
        _: &Secret,
        _: &str,
    ) -> Result<TokenGrant, OAuthError> {
        self.exchanges.fetch_add(1, Ordering::SeqCst);
        Ok(grant(Some("sample-refresh")))
    }

    fn refresh(&self, _: &OAuthProviderConfig, _: &Secret) -> Result<TokenGrant, OAuthError> {
        self.refreshes.fetch_add(1, Ordering::SeqCst);
        match self.refresh_reply.lock().unwrap().clone() {
            Some(error) => Err(error),
            None => Ok(grant(None)),
        }
    }

    fn revoke(
        &self,
        _: &OAuthProviderConfig,
        _: &Secret,
        hint: TokenHint,
    ) -> Result<(), OAuthError> {
        self.revoked.lock().unwrap().push(hint);
        Ok(())
    }
}

/// A listener whose browser comes back at once with the state it is
/// told to expect.
#[derive(Default)]
struct Listener {
    opened: AtomicUsize,
}

/// The redirect URI it answers.
#[derive(Debug)]
struct Pending(String);

impl RedirectListener for Listener {
    fn open(&self, _: &RedirectConfig) -> Result<Box<dyn PendingRedirect>, OAuthError> {
        self.opened.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(Pending(
            "http://127.0.0.1:50000/oauth/callback".into(),
        )))
    }
}

impl PendingRedirect for Pending {
    fn redirect_uri(&self) -> &str {
        &self.0
    }

    fn wait(
        &mut self,
        _: &Secret,
        _: Duration,
        cancel: Option<&CancellationToken>,
    ) -> Result<Secret, OAuthError> {
        if cancel.is_some_and(CancellationToken::is_cancelled) {
            return Err(OAuthError::Cancelled);
        }
        Ok(Secret::new("sample-code"))
    }
}

struct Entropy;

impl OAuthEntropy for Entropy {
    fn fill(&self, out: &mut [u8]) -> Result<(), OAuthError> {
        out.fill(7);
        Ok(())
    }

    fn sha256(&self, _: &[u8]) -> [u8; 32] {
        [1; 32]
    }
}

struct Rig {
    transport: Arc<Transport>,
    listener: Arc<Listener>,
    links: AccountLinks,
}

fn rig() -> Rig {
    let transport = Arc::new(Transport::default());
    let listener = Arc::new(Listener::default());
    let oauth = OAuthService::new(
        Arc::clone(&transport) as _,
        Arc::clone(&listener) as _,
        Arc::new(Entropy),
        Arc::new(InMemoryCredentialStore::default()),
        Arc::new(SystemOAuthClock),
    );
    let providers = BTreeMap::from([(PlatformId::new("twitch"), provider())]);
    Rig {
        transport,
        listener,
        links: AccountLinks::new(Arc::new(oauth), providers),
    }
}

#[test]
fn only_a_configured_platform_offers_a_sign_in() {
    let rig = rig();
    assert!(rig.links.offers(&PlatformId::new("twitch")));
    assert!(!rig.links.offers(&PlatformId::new("youtube")));
    let refused = rig.links.begin(&destination(2, "youtube"));
    assert!(matches!(refused, Err(OAuthError::InvalidConfiguration(_))));
    assert_eq!(rig.listener.opened.load(Ordering::SeqCst), 0);
    // The configuration is never printed.
    let debug = format!("{:?}", rig.links);
    assert!(
        debug.contains("twitch") && !debug.contains("sample-client"),
        "{debug}"
    );
}

#[test]
fn a_destination_is_linked_refreshed_and_unlinked() {
    let rig = rig();
    let twitch = destination(1, "twitch");
    assert_eq!(rig.links.is_linked(twitch.id), Ok(false));

    let pending = rig.links.begin(&twitch).unwrap();
    assert!(pending
        .authorization_url()
        .starts_with("https://id.example.test/authorize?"));
    let account = rig.links.complete(pending, &twitch.platform, None).unwrap();
    assert!(account.refresh_token_stored);
    assert_eq!(account.granted_scope.as_deref(), Some("stream:read"));
    assert_eq!(rig.links.is_linked(twitch.id), Ok(true));

    // A refresh always asks the platform, even with a fresh token.
    rig.links.refresh(&twitch).unwrap();
    assert_eq!(rig.transport.refreshes.load(Ordering::SeqCst), 1);

    assert_eq!(rig.links.unlink(&twitch), Ok(Revocation::Revoked));
    assert_eq!(
        *rig.transport.revoked.lock().unwrap(),
        [TokenHint::RefreshToken, TokenHint::AccessToken]
    );
    assert_eq!(rig.links.is_linked(twitch.id), Ok(false));
}

#[test]
fn a_refused_refresh_asks_for_a_new_sign_in() {
    let rig = rig();
    let twitch = destination(1, "twitch");
    let pending = rig.links.begin(&twitch).unwrap();
    rig.links.complete(pending, &twitch.platform, None).unwrap();
    *rig.transport.refresh_reply.lock().unwrap() =
        Some(OAuthError::Rejected(ProviderErrorCode::InvalidGrant));

    assert_eq!(rig.links.refresh(&twitch), Err(OAuthError::RelinkRequired));
    assert_eq!(rig.links.is_linked(twitch.id), Ok(false));
}

#[test]
fn a_cancelled_sign_in_links_nothing() {
    let rig = rig().links.with_timeout(Duration::from_secs(1));
    let twitch = destination(1, "twitch");
    let pending = rig.begin(&twitch).unwrap();
    let (canceller, token) = crate::cancellation::cancellation_pair();
    canceller.cancel();
    assert_eq!(
        rig.complete(pending, &twitch.platform, Some(&token)),
        Err(OAuthError::Cancelled)
    );
    assert_eq!(rig.is_linked(twitch.id), Ok(false));
}
