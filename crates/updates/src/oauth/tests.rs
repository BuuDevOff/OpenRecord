//! The sign-in, refresh and unlink against the in-process authorization
//! server, through the real transport, listener and random source.

use std::fmt::{self, Write as _};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::in_memory::InMemoryCredentialStore;
use openrecord_application::ports::destinations::{
    CredentialKey, CredentialKind, CredentialStore, Secret,
};
use openrecord_application::ports::oauth::{
    OAuthClock, OAuthEntropy, OAuthError, OAuthProviderConfig, OAuthTransport, ProviderErrorCode,
    RedirectConfig, RedirectHost, RedirectListener, TokenHint,
};
use openrecord_application::services::oauth::{OAuthService, Revocation};
use openrecord_domain::ids::DestinationId;
use tracing::field::{Field, Visit};
use tracing::span;

use super::fake_server::{self, FakeAuthorizationServer, CLIENT_ID};
use super::{HttpOAuthTransport, LoopbackRedirectListener, RingOAuthEntropy};

fn provider(server: &FakeAuthorizationServer) -> OAuthProviderConfig {
    OAuthProviderConfig {
        authorization_endpoint: server.url("/authorize"),
        token_endpoint: server.url("/token"),
        revocation_endpoint: Some(server.url("/revoke")),
        client_id: CLIENT_ID.into(),
        client_secret: None,
        scopes: vec!["channel:manage".into(), "chat:read".into()],
        extra_authorization_parameters: Vec::new(),
        redirect: RedirectConfig::default(),
    }
}

fn destination() -> DestinationId {
    DestinationId::from_raw(3)
}

fn key() -> CredentialKey {
    CredentialKey {
        destination: destination(),
        kind: CredentialKind::OAuthRefreshToken,
    }
}

struct ManualClock(Mutex<Instant>);

impl OAuthClock for ManualClock {
    fn now(&self) -> Instant {
        *self.0.lock().unwrap()
    }
}

/// One plain HTTP GET, as the browser would send it; the status, the
/// `Location` header and the body.
fn browser_get(url: &str) -> (u16, Option<String>, String) {
    let rest = url.strip_prefix("http://").expect("an http URL");
    let (authority, target) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let mut stream = TcpStream::connect(authority).expect("the server");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    write!(
        stream,
        "GET {target} HTTP/1.1\r\nHost: {authority}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    let (head, body) = answer.split_once("\r\n\r\n").unwrap_or((&answer, ""));
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    let location = head.lines().find_map(|line| {
        line.strip_prefix("Location: ")
            .map(|value| value.trim().to_owned())
    });
    (status, location, body.to_owned())
}

/// The browser: open the authorization URL, follow the server's
/// redirect to the loopback listener, and return the listener's answer.
fn approve_in_browser(authorization_url: String) -> thread::JoinHandle<(u16, String)> {
    thread::spawn(move || {
        let (status, location, _) = browser_get(&authorization_url);
        assert_eq!(status, 302);
        let (status, _, page) = browser_get(&location.expect("a redirect"));
        (status, page)
    })
}

/// Records every `tracing` event and span field as text.
#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Vec<String>>>);

struct Fields(String);

impl Visit for Fields {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        let _ = write!(self.0, "{}={value:?} ", field.name());
    }
}

impl tracing::Subscriber for Capture {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, span: &span::Attributes<'_>) -> span::Id {
        let mut fields = Fields(span.metadata().name().to_owned());
        span.record(&mut fields);
        self.0.lock().unwrap().push(fields.0);
        span::Id::from_u64(1)
    }

    fn record(&self, _: &span::Id, values: &span::Record<'_>) {
        let mut fields = Fields(String::new());
        values.record(&mut fields);
        self.0.lock().unwrap().push(fields.0);
    }

    fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        let mut fields = Fields(String::new());
        event.record(&mut fields);
        self.0.lock().unwrap().push(fields.0);
    }

    fn enter(&self, _: &span::Id) {}

    fn exit(&self, _: &span::Id) {}
}

#[test]
fn the_s256_challenge_of_rfc_7636_appendix_b() {
    let entropy = RingOAuthEntropy::new();
    let hash = entropy.sha256(b"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk");
    assert_eq!(
        fake_server::base64url(&hash),
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    );
    let mut first = [0u8; 32];
    let mut second = [0u8; 32];
    entropy.fill(&mut first).unwrap();
    entropy.fill(&mut second).unwrap();
    assert_ne!(first, second);
}

#[test]
fn sign_in_refresh_and_unlink_against_an_authorization_server() {
    let capture = Capture::default();
    let logs = Arc::clone(&capture.0);
    let server = FakeAuthorizationServer::start();
    let provider = provider(&server);
    let store = Arc::new(InMemoryCredentialStore::default());
    let clock = Arc::new(ManualClock(Mutex::new(Instant::now())));
    let service = OAuthService::new(
        Arc::new(HttpOAuthTransport::plain_http_for_tests()),
        Arc::new(LoopbackRedirectListener),
        Arc::new(RingOAuthEntropy::new()),
        Arc::clone(&store) as Arc<dyn CredentialStore>,
        Arc::clone(&clock) as Arc<dyn OAuthClock>,
    );

    tracing::subscriber::with_default(capture, || {
        // Sign in: the browser approves and comes back to the listener.
        let pending = service.begin(destination(), &provider).unwrap();
        assert!(pending.redirect_uri().starts_with("http://127.0.0.1:"));
        let browser = approve_in_browser(pending.authorization_url().to_owned());
        let linked = service
            .complete(pending, &provider, Duration::from_secs(20), None)
            .unwrap();
        let (status, page) = browser.join().unwrap();
        assert_eq!(status, 200);
        assert!(page.contains("received the platform's answer"));
        assert!(linked.refresh_token_stored);
        assert_eq!(
            linked.granted_scope.as_deref(),
            Some("channel:manage chat:read")
        );

        // The server accepted the verifier against its challenge and
        // handed out its first tokens; the refresh token is stored.
        let (first_access, first_refresh) = {
            let state = server.state.lock().unwrap();
            (
                state.access_tokens[0].clone(),
                state.refresh_tokens[0].clone(),
            )
        };
        assert_eq!(store.load(key()).unwrap().unwrap().expose(), first_refresh);
        assert_eq!(
            service
                .access_token(destination(), &provider)
                .unwrap()
                .expose(),
            first_access
        );

        // Five minutes before the hour, the token is refreshed and the
        // rotated refresh token replaces the spent one.
        *clock.0.lock().unwrap() += Duration::from_mins(55);
        let second_access = service.access_token(destination(), &provider).unwrap();
        assert_ne!(second_access.expose(), first_access);
        let second_refresh = {
            let state = server.state.lock().unwrap();
            assert!(!state.refresh_tokens.contains(&first_refresh));
            assert_eq!(state.grants, vec!["authorization_code", "refresh_token"]);
            state.refresh_tokens[0].clone()
        };
        assert_eq!(store.load(key()).unwrap().unwrap().expose(), second_refresh);

        // Unlink revokes both at the server and forgets them here.
        assert_eq!(
            service.unlink(destination(), &provider).unwrap(),
            Revocation::Revoked
        );
        let state = server.state.lock().unwrap();
        assert_eq!(
            state.revoked,
            vec![
                (second_refresh.clone(), "refresh_token".to_owned()),
                (second_access.expose().to_owned(), "access_token".to_owned()),
            ]
        );
        assert_eq!(state.refresh_tokens, Vec::<String>::new());
        drop(state);
        assert!(store.load(key()).unwrap().is_none());
        assert_eq!(
            service.access_token(destination(), &provider).unwrap_err(),
            OAuthError::NotLinked
        );
    });

    // Something was logged, and none of it holds a code, a state, a
    // verifier or a token.
    let logs = logs.lock().unwrap().clone();
    assert!(logs.iter().any(|line| line.contains("account linked")));
    let secrets = server.state.lock().unwrap().secrets.clone();
    assert!(secrets.len() >= 6);
    for line in &logs {
        for secret in &secrets {
            assert!(!line.contains(secret.as_str()), "a log line holds a secret");
        }
    }
}

#[test]
fn a_spent_refresh_token_asks_for_a_new_sign_in() {
    let server = FakeAuthorizationServer::start();
    let provider = provider(&server);
    let store = Arc::new(InMemoryCredentialStore::default());
    store
        .store(key(), &Secret::new("fake-refresh-unknown"))
        .unwrap();
    let service = OAuthService::new(
        Arc::new(HttpOAuthTransport::plain_http_for_tests()),
        Arc::new(LoopbackRedirectListener),
        Arc::new(RingOAuthEntropy::new()),
        Arc::clone(&store) as Arc<dyn CredentialStore>,
        Arc::new(ManualClock(Mutex::new(Instant::now()))),
    );
    assert_eq!(
        service.access_token(destination(), &provider).unwrap_err(),
        OAuthError::RelinkRequired
    );
    assert!(store.load(key()).unwrap().is_none());
}

#[test]
fn the_browser_is_not_told_the_account_is_linked_when_the_exchange_fails() {
    let server = FakeAuthorizationServer::start();
    let provider = provider(&server);
    let service = OAuthService::new(
        Arc::new(HttpOAuthTransport::plain_http_for_tests()),
        Arc::new(LoopbackRedirectListener),
        Arc::new(RingOAuthEntropy::new()),
        Arc::new(InMemoryCredentialStore::default()),
        Arc::new(ManualClock(Mutex::new(Instant::now()))),
    );
    server.state.lock().unwrap().token_status = Some(503);
    let pending = service.begin(destination(), &provider).unwrap();
    let browser = approve_in_browser(pending.authorization_url().to_owned());
    assert_eq!(
        service
            .complete(pending, &provider, Duration::from_secs(20), None)
            .unwrap_err(),
        OAuthError::Server(503)
    );
    let (status, page) = browser.join().unwrap();
    assert_eq!(status, 200);
    assert!(!page.contains("account is linked"), "{page}");
    assert!(page.contains("it shows whether your account is connected"));
    assert_eq!(service.is_linked(destination()), Ok(false));
}

#[test]
fn a_code_is_exchanged_once_and_only_with_its_verifier() {
    let server = FakeAuthorizationServer::start();
    let provider = provider(&server);
    let transport = HttpOAuthTransport::plain_http_for_tests();
    let listener = LoopbackRedirectListener;
    let verifier = Secret::new("a".repeat(43));
    let challenge = fake_server::s256(verifier.expose());
    let mut pending = listener.open(&provider.redirect).unwrap();
    let url = format!(
        "{}?response_type=code&client_id={CLIENT_ID}&redirect_uri={}&state=s1&code_challenge={challenge}&code_challenge_method=S256",
        provider.authorization_endpoint,
        pending.redirect_uri()
    );
    let browser = approve_in_browser(url);
    let code = pending
        .wait(&Secret::new("s1"), Duration::from_secs(20), None)
        .unwrap();
    browser.join().unwrap();
    let uri = pending.redirect_uri().to_owned();

    let wrong = Secret::new("b".repeat(43));
    assert_eq!(
        transport
            .exchange_code(&provider, &code, &wrong, &uri)
            .unwrap_err(),
        OAuthError::Rejected(ProviderErrorCode::InvalidGrant)
    );
    // The failed attempt spent the code, as a careful server does.
    assert_eq!(
        transport
            .exchange_code(&provider, &code, &verifier, &uri)
            .unwrap_err(),
        OAuthError::Rejected(ProviderErrorCode::InvalidGrant)
    );
}

#[test]
fn server_answers_never_reach_an_error() {
    let server = FakeAuthorizationServer::start();
    let provider = provider(&server);
    let transport = HttpOAuthTransport::plain_http_for_tests();
    let refresh = Secret::new("sentinel-refresh-token-xyz");
    let mut printed = Vec::new();

    // An unknown refresh token: the server echoes it in its description.
    let error = transport.refresh(&provider, &refresh).unwrap_err();
    assert_eq!(error, OAuthError::Rejected(ProviderErrorCode::InvalidGrant));
    printed.push(format!("{error} {error:?}"));

    // A 503 and a 400 whose bodies carry a secret.
    for status in [503, 400] {
        server.state.lock().unwrap().token_status = Some(status);
        let error = transport.refresh(&provider, &refresh).unwrap_err();
        printed.push(format!("{error} {error:?}"));
    }
    assert_eq!(
        printed[1],
        format!("{} {:?}", OAuthError::Server(503), OAuthError::Server(503))
    );
    server.state.lock().unwrap().token_status = None;

    // A wrong client.
    let mut other = provider.clone();
    other.client_id = "someone-else".into();
    assert_eq!(
        transport.refresh(&other, &refresh).unwrap_err(),
        OAuthError::Rejected(ProviderErrorCode::InvalidClient)
    );

    // A redirect is not followed: the token is sent nowhere else.
    let mut moved = provider.clone();
    moved.token_endpoint = server.url("/moved");
    assert_eq!(
        transport.refresh(&moved, &refresh).unwrap_err(),
        OAuthError::Server(302)
    );

    // Nothing listens: a network error.
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = closed.local_addr().unwrap().port();
    drop(closed);
    let mut unreachable = provider.clone();
    unreachable.token_endpoint = format!("http://127.0.0.1:{port}/token");
    assert_eq!(
        transport.refresh(&unreachable, &refresh).unwrap_err(),
        OAuthError::Network
    );

    let secrets = server.state.lock().unwrap().secrets.clone();
    for text in printed {
        assert!(!text.contains(refresh.expose()));
        for secret in &secrets {
            assert!(!text.contains(secret.as_str()));
        }
    }
}

#[test]
fn the_https_only_transport_refuses_plain_http() {
    let server = FakeAuthorizationServer::start();
    let transport = HttpOAuthTransport::new();
    assert_eq!(
        transport
            .refresh(&provider(&server), &Secret::new("x"))
            .unwrap_err(),
        OAuthError::Network
    );
    assert_eq!(server.state.lock().unwrap().grants, Vec::<String>::new());
}

#[test]
fn a_required_client_secret_is_sent() {
    let server = FakeAuthorizationServer::start();
    server.state.lock().unwrap().client_secret = Some("fake-client-secret".into());
    let transport = HttpOAuthTransport::plain_http_for_tests();
    let mut provider = provider(&server);
    assert_eq!(
        transport.refresh(&provider, &Secret::new("x")).unwrap_err(),
        OAuthError::Rejected(ProviderErrorCode::InvalidClient)
    );
    provider.client_secret = Some(Secret::new("fake-client-secret"));
    assert_eq!(
        transport.refresh(&provider, &Secret::new("x")).unwrap_err(),
        OAuthError::Rejected(ProviderErrorCode::InvalidGrant)
    );
    assert!(!format!("{provider:?}").contains("fake-client-secret"));
}

#[test]
fn revocation_needs_an_endpoint_and_names_the_token_type() {
    let server = FakeAuthorizationServer::start();
    let transport = HttpOAuthTransport::plain_http_for_tests();
    let mut provider = provider(&server);
    transport
        .revoke(&provider, &Secret::new("t1"), TokenHint::AccessToken)
        .unwrap();
    assert_eq!(
        server.state.lock().unwrap().revoked,
        vec![("t1".to_owned(), "access_token".to_owned())]
    );
    provider.revocation_endpoint = None;
    assert!(matches!(
        transport.revoke(&provider, &Secret::new("t1"), TokenHint::AccessToken),
        Err(OAuthError::InvalidConfiguration(_))
    ));
}

/// Send `request` to the listener's port and return the status line.
fn send_raw(uri: &str, request: &[u8]) -> String {
    let authority = uri
        .strip_prefix("http://")
        .unwrap()
        .split('/')
        .next()
        .unwrap()
        .replace("localhost", "127.0.0.1");
    let mut stream = TcpStream::connect(authority).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let _ = stream.write_all(request);
    let mut answer = String::new();
    let _ = stream.read_to_string(&mut answer);
    answer.lines().next().unwrap_or("").to_owned()
}

#[test]
fn the_listener_ignores_other_requests_and_checks_the_state() {
    let listener = LoopbackRedirectListener;
    let mut pending = listener.open(&RedirectConfig::default()).unwrap();
    let uri = pending.redirect_uri().to_owned();
    assert!(uri.starts_with("http://127.0.0.1:"));
    assert!(uri.ends_with("/oauth/callback"));
    let target = uri
        .trim_start_matches("http://")
        .split_once('/')
        .unwrap()
        .1
        .to_owned();
    let client = thread::spawn(move || {
        let favicon = send_raw(&uri, b"GET /favicon.ico HTTP/1.1\r\nHost: x\r\n\r\n");
        let oversized = send_raw(&uri, &[b'A'; 9000]);
        let post = send_raw(
            &uri,
            format!("POST /{target}?code=c&state=s HTTP/1.1\r\nHost: x\r\n\r\n").as_bytes(),
        );
        let wrong = send_raw(
            &uri,
            format!("GET /{target}?code=sentinel-code&state=other HTTP/1.1\r\nHost: x\r\n\r\n")
                .as_bytes(),
        );
        (favicon, oversized, post, wrong)
    });
    assert_eq!(
        pending
            .wait(&Secret::new("expected"), Duration::from_secs(20), None)
            .unwrap_err(),
        OAuthError::StateMismatch
    );
    let (favicon, oversized, post, wrong) = client.join().unwrap();
    assert_eq!(favicon, "HTTP/1.1 404 Not Found");
    // Answered 400, unless the system reset the connection over the
    // bytes left unread; either way the wait went on.
    assert!(
        oversized.is_empty() || oversized == "HTTP/1.1 400 Bad Request",
        "{oversized}"
    );
    assert_eq!(post, "HTTP/1.1 405 Method Not Allowed");
    assert_eq!(wrong, "HTTP/1.1 400 Bad Request");
}

#[test]
fn the_listener_reports_a_refusal_with_its_own_state() {
    let mut pending = LoopbackRedirectListener
        .open(&RedirectConfig::default())
        .unwrap();
    let uri = pending.redirect_uri().to_owned();
    let client = thread::spawn(move || browser_get(&format!("{uri}?error=access_denied&state=s1")));
    assert_eq!(
        pending
            .wait(&Secret::new("s1"), Duration::from_secs(20), None)
            .unwrap_err(),
        OAuthError::AuthorizationRefused(ProviderErrorCode::AccessDenied)
    );
    let (status, _, page) = client.join().unwrap();
    assert_eq!(status, 400);
    assert!(!page.contains("access_denied"));
}

#[test]
fn the_listener_times_out_and_can_be_cancelled() {
    let mut pending = LoopbackRedirectListener
        .open(&RedirectConfig::default())
        .unwrap();
    let start = Instant::now();
    assert_eq!(
        pending
            .wait(&Secret::new("s"), Duration::from_millis(200), None)
            .unwrap_err(),
        OAuthError::TimedOut
    );
    assert!(start.elapsed() < Duration::from_secs(5));

    let (canceller, token) = cancellation_pair();
    let waiter = thread::spawn(move || {
        pending
            .wait(&Secret::new("s"), Duration::from_secs(60), Some(&token))
            .unwrap_err()
    });
    thread::sleep(Duration::from_millis(100));
    canceller.cancel();
    assert_eq!(waiter.join().unwrap(), OAuthError::Cancelled);
}

/// A program that connects to the listener and sends a byte now and then,
/// never a whole request, until [`Trickle::stop`].
struct Trickle {
    over: Arc<AtomicBool>,
    client: thread::JoinHandle<bool>,
}

impl Trickle {
    /// Most bytes sent: over ten seconds of them.
    const MOST: usize = 1_000;

    /// Send to the listener at `uri`; `after` is called once a few bytes
    /// are gone.
    fn start(uri: &str, after: impl FnOnce() + Send + 'static) -> Self {
        let port: u16 = uri
            .rsplit(':')
            .next()
            .unwrap()
            .split('/')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let over = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&over);
        let client = thread::spawn(move || {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
            let mut after = Some(after);
            for sent in 0..Self::MOST {
                if stop.load(Ordering::Acquire) {
                    return true;
                }
                // Refused once the listener has closed the connection.
                let _ = stream.write_all(b"A");
                if sent == 5 {
                    after.take().unwrap()();
                }
                thread::sleep(Duration::from_millis(10));
            }
            false
        });
        Self { over, client }
    }

    /// Whether the listener was done before the last byte.
    fn stop(self) -> bool {
        self.over.store(true, Ordering::Release);
        self.client.join().unwrap()
    }
}

#[test]
fn a_request_that_comes_a_byte_at_a_time_holds_neither_the_deadline_nor_a_cancel() {
    let mut pending = LoopbackRedirectListener
        .open(&RedirectConfig::default())
        .unwrap();
    let client = Trickle::start(pending.redirect_uri(), || {});
    let outcome = pending.wait(&Secret::new("s"), Duration::from_millis(500), None);
    assert!(client.stop(), "the wait lasted as long as the request");
    assert_eq!(outcome.unwrap_err(), OAuthError::TimedOut);

    let (canceller, token) = cancellation_pair();
    let client = Trickle::start(pending.redirect_uri(), move || canceller.cancel());
    let outcome = pending.wait(&Secret::new("s"), Duration::from_secs(60), Some(&token));
    assert!(client.stop(), "the wait lasted as long as the request");
    assert_eq!(outcome.unwrap_err(), OAuthError::Cancelled);
}

#[test]
fn the_listener_takes_a_fixed_port_and_the_localhost_name() {
    // A port that was free a moment ago: another test may have taken it
    // since, so more than one is tried.
    let (port, redirect, mut pending) = (0..20)
        .find_map(|_| {
            let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = free.local_addr().unwrap().port();
            drop(free);
            let redirect = RedirectConfig {
                host: RedirectHost::Localhost,
                port: Some(port),
                path: "/cb".into(),
            };
            let pending = LoopbackRedirectListener.open(&redirect).ok()?;
            Some((port, redirect, pending))
        })
        .expect("a free port is listened on");
    assert_eq!(
        pending.redirect_uri(),
        format!("http://localhost:{port}/cb")
    );
    // The port is taken: a second listener on it fails.
    assert_eq!(
        LoopbackRedirectListener.open(&redirect).unwrap_err(),
        OAuthError::ListenerUnavailable
    );
    let uri = pending.redirect_uri().to_owned();
    let client = thread::spawn(move || {
        send_raw(
            &uri,
            b"GET /cb?code=c%2B1&state=s HTTP/1.1\r\nHost: x\r\n\r\n",
        )
    });
    let code = pending
        .wait(&Secret::new("s"), Duration::from_secs(20), None)
        .unwrap();
    assert_eq!(code.expose(), "c+1");
    assert_eq!(client.join().unwrap(), "HTTP/1.1 200 OK");
}
