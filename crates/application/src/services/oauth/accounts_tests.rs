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
    /// The client identifier of each request, in order.
    clients: Mutex<Vec<String>>,
}

impl Transport {
    fn saw(&self, provider: &OAuthProviderConfig) {
        self.clients
            .lock()
            .unwrap()
            .push(provider.client_id.clone());
    }
}

impl OAuthTransport for Transport {
    fn exchange_code(
        &self,
        provider: &OAuthProviderConfig,
        _: &Secret,
        _: &Secret,
        _: &str,
    ) -> Result<TokenGrant, OAuthError> {
        self.saw(provider);
        self.exchanges.fetch_add(1, Ordering::SeqCst);
        Ok(grant(Some("sample-refresh")))
    }

    fn refresh(
        &self,
        provider: &OAuthProviderConfig,
        _: &Secret,
    ) -> Result<TokenGrant, OAuthError> {
        self.saw(provider);
        self.refreshes.fetch_add(1, Ordering::SeqCst);
        match self.refresh_reply.lock().unwrap().clone() {
            Some(error) => Err(error),
            None => Ok(grant(None)),
        }
    }

    fn revoke(
        &self,
        provider: &OAuthProviderConfig,
        _: &Secret,
        hint: TokenHint,
    ) -> Result<(), OAuthError> {
        self.saw(provider);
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

/// What the app's server answers, changed by the test.
#[derive(Default)]
struct Registered(Mutex<Option<&'static str>>);

impl RegisteredClients for Registered {
    fn client_ids(&self) -> Result<BTreeMap<PlatformId, String>, OAuthError> {
        let id = self.0.lock().unwrap().ok_or(OAuthError::Network)?;
        Ok(BTreeMap::from([(PlatformId::new("twitch"), id.to_owned())]))
    }
}

fn registered_rig(route: Route) -> (Rig, Arc<Registered>) {
    let server = Arc::new(Registered::default());
    let mut rig = rig();
    let routes = BTreeMap::from([(PlatformId::new("twitch"), route)]);
    rig.links = rig.links.with_registered(Arc::clone(&server) as _, routes);
    (rig, server)
}

#[test]
fn a_session_keeps_the_registration_it_was_opened_with() {
    let (rig, server) = registered_rig(Route::Direct);
    let twitch = destination(1, "twitch");
    *server.0.lock().unwrap() = Some("first");
    let pending = rig.links.begin(&twitch).unwrap();
    assert!(pending.authorization_url().contains("client_id=first"));
    // Changed while the browser is open, and again later.
    *server.0.lock().unwrap() = Some("second");
    rig.links.complete(pending, &twitch.platform, None).unwrap();
    rig.links.refresh(&twitch).unwrap();
    let session = rig.links.session(twitch.id, &twitch.platform).unwrap();
    assert_eq!(session.client_id, "first");
    // After a restart, which holds no access token, too.
    rig.links.forget(twitch.id);
    rig.links.refresh(&twitch).unwrap();
    assert_eq!(rig.links.unlink(&twitch), Ok(Revocation::Revoked));
    let used = rig.transport.clients.lock().unwrap().clone();
    assert_eq!(used, ["first"; 5]);
    // The next sign-in takes the new one.
    let pending = rig.links.begin(&twitch).unwrap();
    assert_eq!(pending.client_id(), "second");
}

#[test]
fn without_the_server_only_a_direct_platform_signs_in() {
    let twitch = destination(1, "twitch");
    let (direct, _) = registered_rig(Route::Direct);
    let pending = direct.links.begin(&twitch).unwrap();
    assert_eq!(pending.client_id(), "sample-client");

    let (relayed, server) = registered_rig(Route::Relayed);
    let refused = relayed.links.begin(&twitch);
    assert!(matches!(refused, Err(OAuthError::Unavailable)));
    assert_eq!(relayed.listener.opened.load(Ordering::SeqCst), 0);
    *server.0.lock().unwrap() = Some("first");
    assert!(relayed.links.begin_channel(&twitch.platform).is_ok());
}

#[test]
fn a_registration_no_longer_known_asks_for_a_new_sign_in() {
    let rig = rig();
    let twitch = destination(1, "twitch");
    let pending = rig.links.begin(&twitch).unwrap();
    rig.links.complete(pending, &twitch.platform, None).unwrap();
    *rig.transport.refresh_reply.lock().unwrap() =
        Some(OAuthError::Rejected(ProviderErrorCode::InvalidClient));
    assert_eq!(rig.links.refresh(&twitch), Err(OAuthError::RelinkRequired));
    // The registration comes back: the account still serves.
    *rig.transport.refresh_reply.lock().unwrap() = None;
    assert_eq!(rig.links.refresh(&twitch), Ok(()));
}

/// The chat adapters' sign-ins (ADR-0305) come from the enabled
/// destination of the channel whose account is linked, and only for the
/// scopes the platform's sign-in asks for.
#[test]
fn a_chat_signs_in_with_the_account_of_its_destination() {
    use crate::in_memory::InMemoryDestinationRepository;
    use crate::ports::chat::ChatSignIns;
    use crate::ports::destinations::DestinationRepository;
    use crate::services::chat::DestinationSignIns;

    let Rig {
        transport, links, ..
    } = rig();
    let links = Arc::new(links);
    let destinations = Arc::new(InMemoryDestinationRepository::default());
    let sign_ins = DestinationSignIns::new(Arc::clone(&destinations) as _, Arc::clone(&links));
    let platform = PlatformId::new("twitch");
    let mut twitch = destination(1, "twitch");
    twitch.channel = "Sample".into();
    destinations.upsert(twitch.clone()).unwrap();
    assert!(!sign_ins.linked(&platform, "sample", &["stream:read"]));
    assert!(sign_ins.sign_in(&platform, "sample").is_none());

    let pending = links.begin(&twitch).unwrap();
    links.complete(pending, &platform, None).unwrap();
    // The channel is named without case; the scopes are the configured
    // ones; another platform and another channel have no account.
    assert!(sign_ins.linked(&platform, "sample", &["stream:read"]));
    assert!(!sign_ins.linked(&platform, "sample", &["stream:read", "chat:edit"]));
    assert!(!sign_ins.linked(&platform, "other", &["stream:read"]));
    assert!(!sign_ins.linked(&PlatformId::new("kick"), "sample", &[]));
    let sign_in = sign_ins.sign_in(&platform, "SAMPLE").expect("linked");
    assert_eq!(sign_in.token.expose(), "sample-access");
    assert_eq!(sign_in.client_id, "sample-client");
    assert_eq!(transport.refreshes.load(Ordering::SeqCst), 0);

    // A token the platform refused is asked for afresh.
    sign_ins.refused(&platform, "sample");
    assert!(sign_ins.sign_in(&platform, "sample").is_some());
    assert_eq!(transport.refreshes.load(Ordering::SeqCst), 1);

    twitch.enabled = false;
    destinations.upsert(twitch).unwrap();
    assert!(!sign_ins.linked(&platform, "sample", &["stream:read"]));
}

/// Reads the channel it holds, for Twitch only.
struct Channels(Result<SignedInChannel, ChannelReadError>);

impl PlatformChannels for Channels {
    fn covers(&self, platform: &PlatformId) -> bool {
        platform.as_str() == "twitch"
    }

    fn read(
        &self,
        _: &PlatformId,
        access_token: &Secret,
        client_id: &str,
    ) -> Result<SignedInChannel, ChannelReadError> {
        assert_eq!(access_token.expose(), "sample-access");
        assert_eq!(client_id, "sample-client");
        self.0.clone()
    }
}

fn channel(key: &str) -> SignedInChannel {
    SignedInChannel {
        name: "Nova".into(),
        server_url: None,
        stream_key: Secret::new(key),
    }
}

/// The links of a rig that reads `channel`, over an empty destination
/// list.
fn adding(
    channel: Result<SignedInChannel, ChannelReadError>,
) -> (Arc<Transport>, AccountLinks, DestinationService) {
    let Rig {
        transport, links, ..
    } = rig();
    let destinations = DestinationService::new(
        Arc::new(crate::in_memory::InMemoryDestinationRepository::default()),
        Arc::new(InMemoryCredentialStore::default()),
    );
    let links = links.with_channels(Arc::new(Channels(channel)));
    (transport, links, destinations)
}

fn add(
    links: &AccountLinks,
    destinations: &DestinationService,
) -> Result<AddedChannel, AddChannelError> {
    let twitch = PlatformId::new("twitch");
    let pending = links.begin_channel(&twitch).unwrap();
    assert_eq!(pending.destination(), None);
    links.add_channel(pending, &twitch, destinations, None)
}

#[test]
fn a_sign_in_adds_its_channel_with_its_key_and_its_account() {
    let (transport, links, destinations) = adding(Ok(channel("live_1")));
    assert!(links.adds_channels(&PlatformId::new("twitch")));
    assert!(!links.adds_channels(&PlatformId::new("youtube")));
    let added = add(&links, &destinations).unwrap();
    assert!(!added.known);
    assert_eq!(added.channel, "Nova");
    let target = destinations
        .resolve_publish_target(added.destination)
        .unwrap();
    assert_eq!(target.stream_key, Some(Secret::new("live_1")));
    assert_eq!(target.protocol, Protocol::Rtmps);
    assert_eq!(links.is_linked(added.destination), Ok(true));
    assert!(destinations.list().unwrap()[0].enabled);

    // Signing in again brings the key up to date and keeps the rest.
    destinations.set_enabled(added.destination, false).unwrap();
    let links = links.with_channels(Arc::new(Channels(Ok(SignedInChannel {
        name: "nova".into(),
        ..channel("live_2")
    }))));
    let again = add(&links, &destinations).unwrap();
    assert!(again.known);
    assert_eq!(again.destination, added.destination);
    let listed = destinations.list().unwrap();
    assert_eq!(listed.len(), 1);
    assert!(!listed[0].enabled);
    let target = destinations
        .resolve_publish_target(added.destination)
        .unwrap();
    assert_eq!(target.stream_key, Some(Secret::new("live_2")));
    assert!(transport.revoked.lock().unwrap().is_empty());
}

#[test]
fn a_sign_in_without_a_channel_leaves_nothing_and_is_revoked() {
    for channel in [Err(ChannelReadError::NotAllowed), Ok(channel(" "))] {
        let (transport, links, destinations) = adding(channel);
        add(&links, &destinations).unwrap_err();
        assert_eq!(destinations.list().unwrap().len(), 0);
        assert_eq!(
            *transport.revoked.lock().unwrap(),
            [TokenHint::RefreshToken, TokenHint::AccessToken]
        );
    }
}
