//! Tests of the OAuth service over fake ports. The end-to-end flow
//! against an in-process authorization server is in `openrecord-updates`.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use openrecord_domain::ids::DestinationId;

use super::pkce::base64url;
use super::*;
use crate::cancellation::CancellationToken;
use crate::errors::ApplicationError;
use crate::in_memory::InMemoryCredentialStore;
use crate::ports::oauth::{RedirectConfig, RedirectListener};

const ACCESS: &str = "sentinel-access-token-111";
const REFRESH: &str = "sentinel-refresh-token-222";
const ROTATED: &str = "sentinel-refresh-token-333";
const CODE: &str = "sentinel-code-444";

fn destination() -> DestinationId {
    DestinationId::from_raw(7)
}

fn provider() -> OAuthProviderConfig {
    OAuthProviderConfig {
        authorization_endpoint: "https://id.example.test/authorize?prompt=consent".into(),
        token_endpoint: "https://id.example.test/token".into(),
        revocation_endpoint: Some("https://id.example.test/revoke".into()),
        client_id: "client/id+1".into(),
        client_secret: None,
        scopes: vec!["stream:write".into(), "chat:read".into()],
        extra_authorization_parameters: vec![("access_type".into(), "offline".into())],
        redirect: RedirectConfig::default(),
    }
}

fn grant(access: &str, refresh: Option<&str>, lifetime: Option<u64>) -> TokenGrant {
    TokenGrant {
        access_token: Secret::new(access),
        refresh_token: refresh.map(Secret::new),
        expires_in: lifetime.map(Duration::from_secs),
        scope: Some("stream:write chat:read".into()),
    }
}

/// Counts up from 1 for the random bytes; the "hash" is the input's
/// first 32 bytes reversed, enough to see the challenge derived from the
/// verifier.
#[derive(Default)]
struct FakeEntropy {
    next: AtomicU8,
}

impl OAuthEntropy for FakeEntropy {
    fn fill(&self, out: &mut [u8]) -> Result<(), OAuthError> {
        for byte in out {
            *byte = self.next.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        }
        Ok(())
    }

    fn sha256(&self, data: &[u8]) -> [u8; 32] {
        let mut out = [0u8; 32];
        for (slot, byte) in out.iter_mut().zip(data.iter().rev()) {
            *slot = *byte;
        }
        out
    }
}

#[derive(Default)]
struct FakeTransport {
    exchange: Mutex<Option<Result<TokenGrant, OAuthError>>>,
    refreshes: Mutex<VecDeque<Result<TokenGrant, OAuthError>>>,
    revoke_result: Mutex<Option<OAuthError>>,
    /// (code, verifier, redirect URI) of each exchange.
    exchanged: Mutex<Vec<(String, String, String)>>,
    refreshed_with: Mutex<Vec<String>>,
    revoked: Mutex<Vec<(String, TokenHint)>>,
    refresh_delay: Mutex<Duration>,
    refresh_calls: AtomicUsize,
}

impl OAuthTransport for FakeTransport {
    fn exchange_code(
        &self,
        _: &OAuthProviderConfig,
        code: &Secret,
        verifier: &Secret,
        redirect_uri: &str,
    ) -> Result<TokenGrant, OAuthError> {
        self.exchanged.lock().unwrap().push((
            code.expose().into(),
            verifier.expose().into(),
            redirect_uri.into(),
        ));
        self.exchange.lock().unwrap().take().expect("one exchange")
    }

    fn refresh(
        &self,
        _: &OAuthProviderConfig,
        refresh_token: &Secret,
    ) -> Result<TokenGrant, OAuthError> {
        self.refresh_calls.fetch_add(1, Ordering::SeqCst);
        thread::sleep(*self.refresh_delay.lock().unwrap());
        self.refreshed_with
            .lock()
            .unwrap()
            .push(refresh_token.expose().into());
        self.refreshes
            .lock()
            .unwrap()
            .pop_front()
            .expect("a refresh reply")
    }

    fn revoke(
        &self,
        _: &OAuthProviderConfig,
        token: &Secret,
        hint: TokenHint,
    ) -> Result<(), OAuthError> {
        self.revoked
            .lock()
            .unwrap()
            .push((token.expose().into(), hint));
        match self.revoke_result.lock().unwrap().clone() {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

#[derive(Default)]
struct FakeListener {
    reply: Mutex<Option<Result<Secret, OAuthError>>>,
    expected_state: Arc<Mutex<Option<String>>>,
}

#[derive(Debug)]
struct FakePending {
    uri: String,
    reply: Option<Result<Secret, OAuthError>>,
    expected_state: Arc<Mutex<Option<String>>>,
}

impl RedirectListener for FakeListener {
    fn open(&self, redirect: &RedirectConfig) -> Result<Box<dyn PendingRedirect>, OAuthError> {
        Ok(Box::new(FakePending {
            uri: format!("http://127.0.0.1:50000{}", redirect.path),
            reply: self.reply.lock().unwrap().take(),
            expected_state: Arc::clone(&self.expected_state),
        }))
    }
}

impl PendingRedirect for FakePending {
    fn redirect_uri(&self) -> &str {
        &self.uri
    }

    fn wait(
        &mut self,
        expected_state: &Secret,
        _: Duration,
        _: Option<&CancellationToken>,
    ) -> Result<Secret, OAuthError> {
        *self.expected_state.lock().unwrap() = Some(expected_state.expose().into());
        self.reply.take().expect("one wait")
    }
}

struct ManualClock(Mutex<Instant>);

impl ManualClock {
    fn advance(&self, by: Duration) {
        *self.0.lock().unwrap() += by;
    }
}

impl OAuthClock for ManualClock {
    fn now(&self) -> Instant {
        *self.0.lock().unwrap()
    }
}

/// A store whose writes fail.
#[derive(Default)]
struct BrokenStore;

impl CredentialStore for BrokenStore {
    fn store(&self, _: CredentialKey, _: &Secret) -> Result<(), ApplicationError> {
        Err(ApplicationError::Adapter("store failed".into()))
    }
    fn load(&self, _: CredentialKey) -> Result<Option<Secret>, ApplicationError> {
        Ok(None)
    }
    fn delete(&self, _: CredentialKey) -> Result<(), ApplicationError> {
        Ok(())
    }
}

struct Rig {
    service: OAuthService,
    transport: Arc<FakeTransport>,
    listener: Arc<FakeListener>,
    store: Arc<InMemoryCredentialStore>,
    clock: Arc<ManualClock>,
}

fn rig() -> Rig {
    rig_with(None)
}

fn rig_with(store: Option<Arc<dyn CredentialStore>>) -> Rig {
    let transport = Arc::new(FakeTransport::default());
    let listener = Arc::new(FakeListener::default());
    let memory = Arc::new(InMemoryCredentialStore::default());
    let clock = Arc::new(ManualClock(Mutex::new(Instant::now())));
    let credentials: Arc<dyn CredentialStore> =
        store.unwrap_or_else(|| Arc::clone(&memory) as Arc<dyn CredentialStore>);
    let service = OAuthService::new(
        Arc::clone(&transport) as Arc<dyn OAuthTransport>,
        Arc::clone(&listener) as Arc<dyn RedirectListener>,
        Arc::new(FakeEntropy::default()),
        credentials,
        Arc::clone(&clock) as Arc<dyn OAuthClock>,
    );
    Rig {
        service,
        transport,
        listener,
        store: memory,
        clock,
    }
}

fn stored(rig: &Rig) -> Option<String> {
    rig.store
        .load(key(destination()))
        .unwrap()
        .map(|secret| secret.expose().to_owned())
}

fn link(rig: &Rig, lifetime: Option<u64>, refresh: Option<&str>) -> LinkedAccount {
    *rig.listener.reply.lock().unwrap() = Some(Ok(Secret::new(CODE)));
    *rig.transport.exchange.lock().unwrap() = Some(Ok(grant(ACCESS, refresh, lifetime)));
    let pending = rig.service.begin(destination(), &provider()).unwrap();
    rig.service
        .complete(pending, &provider(), Duration::from_secs(60), None)
        .unwrap()
}

/// Split the query of `url` into decoded pairs (enough for the values
/// the service writes).
fn query(url: &str) -> Vec<(String, String)> {
    let decode = |value: &str| {
        let bytes = value.as_bytes();
        let mut out = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'%' {
                out.push(u8::from_str_radix(&value[i + 1..i + 3], 16).unwrap());
                i += 3;
            } else {
                out.push(bytes[i]);
                i += 1;
            }
        }
        String::from_utf8(out).unwrap()
    };
    url.split_once('?')
        .unwrap()
        .1
        .split('&')
        .map(|pair| {
            let (name, value) = pair.split_once('=').unwrap();
            (decode(name), decode(value))
        })
        .collect()
}

#[test]
fn begin_builds_an_s256_authorization_request_for_the_bound_redirect() {
    let rig = rig();
    let pending = rig.service.begin(destination(), &provider()).unwrap();
    let url = pending.authorization_url().to_owned();
    assert!(url.starts_with("https://id.example.test/authorize?prompt=consent&"));
    let parameters = query(&url);
    let get = |name: &str| {
        parameters
            .iter()
            .find(|(n, _)| n == name)
            .map_or_else(|| panic!("{name} missing"), |(_, v)| v.clone())
    };
    assert_eq!(get("response_type"), "code");
    assert_eq!(get("client_id"), "client/id+1");
    assert!(url.contains("client_id=client%2Fid%2B1&"));
    assert_eq!(get("redirect_uri"), "http://127.0.0.1:50000/oauth/callback");
    assert_eq!(
        pending.redirect_uri(),
        "http://127.0.0.1:50000/oauth/callback"
    );
    assert_eq!(get("scope"), "stream:write chat:read");
    assert_eq!(get("code_challenge_method"), "S256");
    assert_eq!(get("access_type"), "offline");
    // The verifier is 43 base64url characters, and the challenge is the
    // base64url of its hash.
    assert_eq!(pending.verifier.expose().len(), 43);
    let hashed = FakeEntropy::default().sha256(pending.verifier.expose().as_bytes());
    assert_eq!(get("code_challenge"), base64url(&hashed));
    assert_eq!(get("state"), pending.state.expose());
    assert_ne!(pending.state.expose(), pending.verifier.expose());
    let printed = format!("{pending:?}");
    assert!(!printed.contains(pending.state.expose()));
    assert!(!printed.contains("code_challenge"));
}

#[test]
fn an_invalid_configuration_opens_no_listener() {
    let rig = rig();
    let mut bad = provider();
    bad.token_endpoint = "http://id.example.test/token".into();
    assert!(matches!(
        rig.service.begin(destination(), &bad),
        Err(OAuthError::InvalidConfiguration(_))
    ));
}

#[test]
fn completing_exchanges_the_code_with_the_verifier_and_stores_the_refresh_token() {
    let rig = rig();
    *rig.listener.reply.lock().unwrap() = Some(Ok(Secret::new(CODE)));
    *rig.transport.exchange.lock().unwrap() = Some(Ok(grant(ACCESS, Some(REFRESH), Some(3600))));
    let pending = rig.service.begin(destination(), &provider()).unwrap();
    let state = pending.state.expose().to_owned();
    let verifier = pending.verifier.expose().to_owned();
    let linked = rig
        .service
        .complete(pending, &provider(), Duration::from_secs(60), None)
        .unwrap();
    assert!(linked.refresh_token_stored);
    assert_eq!(
        linked.granted_scope.as_deref(),
        Some("stream:write chat:read")
    );
    // The listener was asked to check the sign-in's own state.
    assert_eq!(
        rig.listener.expected_state.lock().unwrap().as_deref(),
        Some(state.as_str())
    );
    let exchanged = rig.transport.exchanged.lock().unwrap().clone();
    assert_eq!(
        exchanged,
        vec![(
            CODE.to_owned(),
            verifier,
            "http://127.0.0.1:50000/oauth/callback".to_owned()
        )]
    );
    assert_eq!(stored(&rig).as_deref(), Some(REFRESH));
    assert!(rig.service.is_linked(destination()).unwrap());
    assert_eq!(
        rig.service
            .access_token(destination(), &provider())
            .unwrap()
            .expose(),
        ACCESS
    );
    assert_eq!(rig.transport.refresh_calls.load(Ordering::SeqCst), 0);
}

#[test]
fn a_callback_that_fails_its_check_exchanges_nothing() {
    for error in [
        OAuthError::StateMismatch,
        OAuthError::AuthorizationRefused(ProviderErrorCode::AccessDenied),
        OAuthError::TimedOut,
        OAuthError::Cancelled,
    ] {
        let rig = rig();
        *rig.listener.reply.lock().unwrap() = Some(Err(error.clone()));
        let pending = rig.service.begin(destination(), &provider()).unwrap();
        assert_eq!(
            rig.service
                .complete(pending, &provider(), Duration::from_secs(1), None)
                .unwrap_err(),
            error
        );
        assert!(rig.transport.exchanged.lock().unwrap().is_empty());
        assert_eq!(stored(&rig), None);
    }
}

#[test]
fn the_token_is_refreshed_before_it_expires_and_a_rotated_one_is_stored() {
    let rig = rig();
    link(&rig, Some(3600), Some(REFRESH));
    // Due 300 s before the hour is up.
    let due = rig.service.refresh_due(destination()).unwrap();
    assert_eq!(due - rig.clock.now(), Duration::from_mins(55));
    rig.clock.advance(Duration::from_secs(3299));
    assert_eq!(
        rig.service
            .access_token(destination(), &provider())
            .unwrap()
            .expose(),
        ACCESS
    );
    assert_eq!(rig.transport.refresh_calls.load(Ordering::SeqCst), 0);

    rig.clock.advance(Duration::from_secs(1));
    rig.transport.refreshes.lock().unwrap().push_back(Ok(grant(
        "sentinel-access-2",
        Some(ROTATED),
        Some(3600),
    )));
    assert_eq!(
        rig.service
            .access_token(destination(), &provider())
            .unwrap()
            .expose(),
        "sentinel-access-2"
    );
    assert_eq!(
        rig.transport.refreshed_with.lock().unwrap().clone(),
        vec![REFRESH.to_owned()]
    );
    assert_eq!(stored(&rig).as_deref(), Some(ROTATED));

    // A refresh that gives no new refresh token keeps the stored one.
    rig.clock.advance(Duration::from_mins(55));
    rig.transport.refreshes.lock().unwrap().push_back(Ok(grant(
        "sentinel-access-3",
        None,
        Some(3600),
    )));
    assert_eq!(
        rig.service
            .access_token(destination(), &provider())
            .unwrap()
            .expose(),
        "sentinel-access-3"
    );
    assert_eq!(stored(&rig).as_deref(), Some(ROTATED));
}

#[test]
fn a_short_lived_token_is_refreshed_at_half_its_life() {
    let rig = rig();
    link(&rig, Some(60), Some(REFRESH));
    let due = rig.service.refresh_due(destination()).unwrap();
    assert_eq!(due - rig.clock.now(), Duration::from_secs(30));
}

#[test]
fn a_stored_refresh_token_serves_after_a_restart() {
    let rig = rig();
    rig.store
        .store(key(destination()), &Secret::new(REFRESH))
        .unwrap();
    rig.transport
        .refreshes
        .lock()
        .unwrap()
        .push_back(Ok(grant(ACCESS, None, Some(3600))));
    assert_eq!(
        rig.service
            .access_token(destination(), &provider())
            .unwrap()
            .expose(),
        ACCESS
    );
}

#[test]
fn a_refused_refresh_token_is_forgotten_and_asks_for_a_new_sign_in() {
    let rig = rig();
    link(&rig, Some(60), Some(REFRESH));
    rig.clock.advance(Duration::from_secs(31));
    rig.transport
        .refreshes
        .lock()
        .unwrap()
        .push_back(Err(OAuthError::Rejected(ProviderErrorCode::InvalidGrant)));
    assert_eq!(
        rig.service
            .access_token(destination(), &provider())
            .unwrap_err(),
        OAuthError::RelinkRequired
    );
    assert_eq!(stored(&rig), None);
    assert!(!rig.service.is_linked(destination()).unwrap());
    assert_eq!(
        rig.service
            .access_token(destination(), &provider())
            .unwrap_err(),
        OAuthError::NotLinked
    );
}

#[test]
fn a_failed_refresh_keeps_the_token_for_the_next_try() {
    let rig = rig();
    link(&rig, Some(3600), Some(REFRESH));
    let errors = [
        OAuthError::Network,
        OAuthError::Server(503),
        OAuthError::Rejected(ProviderErrorCode::InvalidClient),
    ];
    // Due but not expired: the cached token still serves.
    rig.clock.advance(Duration::from_secs(3301));
    for error in &errors {
        rig.transport
            .refreshes
            .lock()
            .unwrap()
            .push_back(Err(error.clone()));
        assert_eq!(
            rig.service
                .access_token(destination(), &provider())
                .unwrap()
                .expose(),
            ACCESS
        );
        rig.clock.advance(RENEWAL_PAUSE);
    }
    // Expired: the error is reported, and the stored token kept.
    rig.clock.advance(Duration::from_secs(300));
    for error in errors {
        rig.transport
            .refreshes
            .lock()
            .unwrap()
            .push_back(Err(error.clone()));
        assert_eq!(
            rig.service
                .access_token(destination(), &provider())
                .unwrap_err(),
            needs_sign_in(error)
        );
        assert_eq!(stored(&rig).as_deref(), Some(REFRESH));
        rig.clock.advance(RENEWAL_PAUSE);
    }
    assert_eq!(rig.transport.refresh_calls.load(Ordering::SeqCst), 6);
    rig.transport.refreshes.lock().unwrap().push_back(Ok(grant(
        "sentinel-access-2",
        None,
        Some(60),
    )));
    assert_eq!(
        rig.service
            .access_token(destination(), &provider())
            .unwrap()
            .expose(),
        "sentinel-access-2"
    );
}

#[test]
fn a_refused_renewal_waits_before_the_next_and_a_lost_network_does_not() {
    let rig = rig();
    link(&rig, Some(600), Some(REFRESH));
    rig.clock.advance(Duration::from_secs(600));
    let ask = |answer: OAuthError| {
        rig.transport
            .refreshes
            .lock()
            .unwrap()
            .push_back(Err(answer));
        rig.service
            .access_token(destination(), &provider())
            .unwrap_err()
    };
    let calls = || rig.transport.refresh_calls.load(Ordering::SeqCst);
    assert_eq!(ask(OAuthError::Network), OAuthError::Network);
    assert_eq!(ask(OAuthError::Server(503)), OAuthError::Server(503));
    assert_eq!(calls(), 2);
    for _ in 0..20 {
        let again = rig.service.access_token(destination(), &provider());
        assert_eq!(again, Err(OAuthError::Server(503)));
    }
    assert_eq!(calls(), 2);
    // The user's own Refresh does not wait.
    let fresh = grant("sentinel-access-2", None, Some(60));
    rig.transport.refreshes.lock().unwrap().push_back(Ok(fresh));
    assert_eq!(rig.service.refresh(destination(), &provider()), Ok(()));
    assert_eq!(calls(), 3);
}

#[test]
fn without_a_refresh_token_the_link_lasts_as_long_as_the_access_token() {
    let rig = rig();
    let linked = link(&rig, Some(600), None);
    assert!(!linked.refresh_token_stored);
    assert_eq!(stored(&rig), None);
    // Past the refresh point but before expiry: still served.
    rig.clock.advance(Duration::from_secs(400));
    assert_eq!(
        rig.service
            .access_token(destination(), &provider())
            .unwrap()
            .expose(),
        ACCESS
    );
    rig.clock.advance(Duration::from_secs(200));
    assert_eq!(
        rig.service
            .access_token(destination(), &provider())
            .unwrap_err(),
        OAuthError::RelinkRequired
    );
    assert_eq!(rig.transport.refresh_calls.load(Ordering::SeqCst), 0);
}

#[test]
fn asking_for_a_refresh_keeps_a_sign_in_nothing_can_renew() {
    let rig = rig();
    link(&rig, Some(600), None);
    assert_eq!(
        rig.service.refresh(destination(), &provider()),
        Err(OAuthError::NotRenewable)
    );
    assert_eq!(rig.service.is_linked(destination()), Ok(true));
    assert_eq!(
        rig.service
            .access_token(destination(), &provider())
            .unwrap()
            .expose(),
        ACCESS
    );
    // Once it has expired, only a new sign-in helps.
    rig.clock.advance(Duration::from_secs(600));
    assert_eq!(
        rig.service.refresh(destination(), &provider()),
        Err(OAuthError::RelinkRequired)
    );
    assert_eq!(rig.service.is_linked(destination()), Ok(false));
    assert_eq!(rig.transport.refresh_calls.load(Ordering::SeqCst), 0);
}

#[test]
fn a_refresh_the_network_fails_keeps_the_token_in_use() {
    let rig = rig();
    link(&rig, Some(3600), Some(REFRESH));
    rig.transport
        .refreshes
        .lock()
        .unwrap()
        .push_back(Err(OAuthError::Network));
    assert_eq!(
        rig.service.refresh(destination(), &provider()),
        Err(OAuthError::Network)
    );
    assert_eq!(
        rig.service
            .access_token(destination(), &provider())
            .unwrap()
            .expose(),
        ACCESS
    );
    assert_eq!(rig.transport.refresh_calls.load(Ordering::SeqCst), 1);
}

#[test]
fn a_forgotten_access_token_is_refreshed_on_next_use() {
    let rig = rig();
    link(&rig, None, Some(REFRESH));
    assert_eq!(rig.service.refresh_due(destination()), None);
    rig.service.forget_access_token(destination());
    rig.transport
        .refreshes
        .lock()
        .unwrap()
        .push_back(Ok(grant("sentinel-access-2", None, None)));
    assert_eq!(
        rig.service
            .access_token(destination(), &provider())
            .unwrap()
            .expose(),
        "sentinel-access-2"
    );
}

#[test]
fn concurrent_callers_refresh_once() {
    let rig = Arc::new(rig());
    link(&rig, Some(60), Some(REFRESH));
    rig.clock.advance(Duration::from_secs(31));
    *rig.transport.refresh_delay.lock().unwrap() = Duration::from_millis(100);
    rig.transport.refreshes.lock().unwrap().push_back(Ok(grant(
        "sentinel-access-2",
        Some(ROTATED),
        Some(60),
    )));
    let handles: Vec<_> = (0..4)
        .map(|_| {
            let rig = Arc::clone(&rig);
            thread::spawn(move || {
                rig.service
                    .access_token(destination(), &provider())
                    .unwrap()
                    .expose()
                    .to_owned()
            })
        })
        .collect();
    for handle in handles {
        assert_eq!(handle.join().unwrap(), "sentinel-access-2");
    }
    assert_eq!(rig.transport.refresh_calls.load(Ordering::SeqCst), 1);
}

#[test]
fn unlink_revokes_both_tokens_then_forgets_them() {
    let rig = rig();
    link(&rig, Some(3600), Some(REFRESH));
    assert_eq!(
        rig.service.unlink(destination(), &provider()).unwrap(),
        Revocation::Revoked
    );
    assert_eq!(
        rig.transport.revoked.lock().unwrap().clone(),
        vec![
            (REFRESH.to_owned(), TokenHint::RefreshToken),
            (ACCESS.to_owned(), TokenHint::AccessToken)
        ]
    );
    assert_eq!(stored(&rig), None);
    assert!(!rig.service.is_linked(destination()).unwrap());
    assert_eq!(
        rig.service.unlink(destination(), &provider()).unwrap(),
        Revocation::NothingToRevoke
    );
}

#[test]
fn unlink_forgets_the_tokens_when_the_platform_cannot_revoke_them() {
    let rig = rig();
    link(&rig, Some(3600), Some(REFRESH));
    *rig.transport.revoke_result.lock().unwrap() = Some(OAuthError::Network);
    assert_eq!(
        rig.service.unlink(destination(), &provider()).unwrap(),
        Revocation::Failed(OAuthError::Network)
    );
    assert_eq!(stored(&rig), None);

    let rig = super::tests::rig();
    link(&rig, Some(3600), Some(REFRESH));
    let mut no_endpoint = provider();
    no_endpoint.revocation_endpoint = None;
    assert_eq!(
        rig.service.unlink(destination(), &no_endpoint).unwrap(),
        Revocation::NotSupported
    );
    assert!(rig.transport.revoked.lock().unwrap().is_empty());
    assert_eq!(stored(&rig), None);
}

#[test]
fn a_token_that_cannot_be_stored_is_revoked() {
    let rig = rig_with(Some(Arc::new(BrokenStore)));
    *rig.listener.reply.lock().unwrap() = Some(Ok(Secret::new(CODE)));
    *rig.transport.exchange.lock().unwrap() = Some(Ok(grant(ACCESS, Some(REFRESH), Some(3600))));
    let pending = rig.service.begin(destination(), &provider()).unwrap();
    assert_eq!(
        rig.service
            .complete(pending, &provider(), Duration::from_secs(1), None)
            .unwrap_err(),
        OAuthError::Storage
    );
    let revoked: Vec<String> = rig
        .transport
        .revoked
        .lock()
        .unwrap()
        .iter()
        .map(|(token, _)| token.clone())
        .collect();
    assert_eq!(revoked, vec![REFRESH.to_owned(), ACCESS.to_owned()]);
    assert!(!rig.service.is_linked(destination()).unwrap());
}

#[test]
fn nothing_printed_carries_a_token() {
    let rig = rig();
    link(&rig, Some(3600), Some(REFRESH));
    let mut printed = vec![format!("{:?}", rig.service)];
    printed.push(format!("{:?}", grant(ACCESS, Some(REFRESH), Some(1))));
    printed.push(format!(
        "{:?}",
        rig.service
            .access_token(destination(), &provider())
            .unwrap()
    ));
    let errors = [
        OAuthError::InvalidConfiguration("x"),
        OAuthError::ListenerUnavailable,
        OAuthError::TimedOut,
        OAuthError::Cancelled,
        OAuthError::StateMismatch,
        OAuthError::MissingCode,
        OAuthError::AuthorizationRefused(ProviderErrorCode::AccessDenied),
        OAuthError::Rejected(ProviderErrorCode::InvalidGrant),
        OAuthError::Server(500),
        OAuthError::MalformedResponse,
        OAuthError::Network,
        OAuthError::NotLinked,
        OAuthError::RelinkRequired,
        OAuthError::Storage,
        OAuthError::Entropy,
    ];
    for error in errors {
        printed.push(error.to_string());
        printed.push(format!("{error:?}"));
        printed.push(ApplicationError::from(error).to_string());
    }
    for text in printed {
        for secret in [ACCESS, REFRESH, CODE] {
            assert!(!text.contains(secret), "{text}");
        }
    }
}

/// A token endpoint that says when it is asked about `slow`, and answers
/// once the test lets it.
struct OneHangs {
    asked: crossbeam_channel::Sender<()>,
    answers: crossbeam_channel::Receiver<()>,
}

impl OAuthTransport for OneHangs {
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
        if token.expose() == "slow" {
            self.asked.send(()).map_err(|_| OAuthError::Network)?;
            self.answers
                .recv_timeout(Duration::from_secs(60))
                .map_err(|_| OAuthError::TimedOut)?;
        }
        Ok(grant(ACCESS, None, Some(3600)))
    }

    fn revoke(&self, _: &OAuthProviderConfig, _: &Secret, _: TokenHint) -> Result<(), OAuthError> {
        Ok(())
    }
}

/// Five channels, one platform that does not answer: the accounts of the
/// others serve, and the page reads every link, meanwhile.
#[test]
fn a_platform_that_does_not_answer_holds_up_no_other_account() {
    let rig = rig();
    let (asked_tx, asked) = crossbeam_channel::bounded(1);
    let (answer, answers) = crossbeam_channel::bounded(1);
    let service = OAuthService::new(
        Arc::new(OneHangs {
            asked: asked_tx,
            answers,
        }),
        Arc::new(FakeListener::default()),
        Arc::new(FakeEntropy::default()),
        Arc::clone(&rig.store) as Arc<dyn CredentialStore>,
        Arc::clone(&rig.clock) as Arc<dyn OAuthClock>,
    );
    let (slow, other) = (DestinationId::from_raw(1), DestinationId::from_raw(2));
    for (id, token) in [(slow, "slow"), (other, "quick")] {
        rig.store.store(key(id), &Secret::new(token)).unwrap();
    }
    thread::scope(|scope| {
        let waiting = scope.spawn(|| service.access_token(slow, &provider()));
        asked.recv_timeout(Duration::from_secs(60)).unwrap();
        assert!(service.access_token(other, &provider()).is_ok());
        assert_eq!(service.is_linked(slow), Ok(true));
        // Still not answered: nothing above waited for it.
        answer.send(()).unwrap();
        assert!(waiting.join().unwrap().is_ok());
    });
}
