//! Platform sign-in as the composition root wires it, over fakes and the
//! real loopback listener: the browser is played by a request to the
//! listener on `127.0.0.1`, and the platform by a fake transport. No real
//! platform, browser or credential store is reached.

use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use openrecord_application::errors::ApplicationError;
use openrecord_application::in_memory::InMemoryCredentialStore;
use openrecord_application::ports::destinations::{CredentialKey, CredentialKind};
use openrecord_application::ports::oauth::{PendingRedirect, RedirectConfig};
use openrecord_application::services::oauth::Revocation;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::{Destination, Protocol};

use super::*;

/// A platform's token endpoint that counts its calls.
#[derive(Default)]
struct Platform {
    calls: AtomicUsize,
    revoked: Mutex<Vec<TokenHint>>,
}

impl OAuthTransport for Platform {
    fn exchange_code(
        &self,
        _: &OAuthProviderConfig,
        code: &Secret,
        _: &Secret,
        redirect_uri: &str,
    ) -> Result<TokenGrant, OAuthError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        assert_eq!(code.expose(), "sample-code");
        assert!(redirect_uri.starts_with("http://127.0.0.1:"));
        Ok(TokenGrant {
            access_token: Secret::new("sample-access"),
            refresh_token: Some(Secret::new("sample-refresh")),
            expires_in: Some(Duration::from_secs(3600)),
            scope: Some("channel:read:stream_key".into()),
        })
    }

    fn refresh(&self, _: &OAuthProviderConfig, token: &Secret) -> Result<TokenGrant, OAuthError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        assert_eq!(token.expose(), "sample-refresh");
        Ok(TokenGrant {
            access_token: Secret::new("sample-access-2"),
            refresh_token: None,
            expires_in: Some(Duration::from_secs(3600)),
            scope: None,
        })
    }

    fn revoke(
        &self,
        _: &OAuthProviderConfig,
        _: &Secret,
        hint: TokenHint,
    ) -> Result<(), OAuthError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.revoked.lock().unwrap().push(hint);
        Ok(())
    }
}

/// A listener that counts the times it is opened.
#[derive(Default)]
struct CountingListener {
    opened: AtomicUsize,
}

impl RedirectListener for CountingListener {
    fn open(&self, redirect: &RedirectConfig) -> Result<Box<dyn PendingRedirect>, OAuthError> {
        self.opened.fetch_add(1, Ordering::SeqCst);
        LoopbackRedirectListener.open(redirect)
    }
}

/// A credential store that counts every call.
#[derive(Default)]
struct CountingStore {
    inner: InMemoryCredentialStore,
    calls: AtomicUsize,
}

impl CredentialStore for CountingStore {
    fn store(&self, key: CredentialKey, secret: &Secret) -> Result<(), ApplicationError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.inner.store(key, secret)
    }

    fn load(&self, key: CredentialKey) -> Result<Option<Secret>, ApplicationError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.inner.load(key)
    }

    fn delete(&self, key: CredentialKey) -> Result<(), ApplicationError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.inner.delete(key)
    }
}

fn provider() -> OAuthProviderConfig {
    OAuthProviderConfig {
        authorization_endpoint: "https://id.example.test/authorize".into(),
        token_endpoint: "https://id.example.test/token".into(),
        revocation_endpoint: Some("https://id.example.test/revoke".into()),
        client_id: "sample-client".into(),
        client_secret: None,
        scopes: vec!["channel:read:stream_key".into()],
        extra_authorization_parameters: Vec::new(),
        redirect: RedirectConfig::default(),
    }
}

fn twitch(id: u64) -> Destination {
    Destination {
        id: DestinationId::from_raw(id),
        platform: PlatformId::new("twitch"),
        channel: "sample".into(),
        protocol: Protocol::Rtmps,
        ingest_url: None,
        enabled: true,
    }
}

struct Rig {
    platform: Arc<Platform>,
    listener: Arc<CountingListener>,
    store: Arc<CountingStore>,
    services: UiServices,
}

fn rig() -> Rig {
    let platform = Arc::new(Platform::default());
    let listener = Arc::new(CountingListener::default());
    let store = Arc::new(CountingStore::default());
    let services = UiServices {
        credentials: Arc::clone(&store) as _,
        ..UiServices::in_memory()
    }
    .with_destination_service();
    let services = with_accounts_over(
        services,
        BTreeMap::from([(PlatformId::new("twitch"), provider())]),
        &BTreeSet::new(),
        SignInPorts {
            transport: Arc::clone(&platform) as _,
            listener: Arc::clone(&listener) as _,
            entropy: Arc::new(RingOAuthEntropy::new()),
            channels: SignInPorts::system().channels,
            registered: SignInPorts::system().registered,
        },
    );
    Rig {
        platform,
        listener,
        store,
        services,
    }
}

/// The browser coming back to `redirect_uri` with the state of
/// `authorization_url`.
fn browser_returns(authorization_url: &str, redirect_uri: &str) -> thread::JoinHandle<String> {
    let state = authorization_url
        .split(['?', '&'])
        .find_map(|pair| pair.strip_prefix("state="))
        .expect("a state")
        .to_owned();
    let rest = redirect_uri.strip_prefix("http://").unwrap();
    let (authority, path) = rest.split_once('/').unwrap();
    let request =
        format!("GET /{path}?code=sample-code&state={state} HTTP/1.1\r\nHost: {authority}\r\n\r\n");
    let authority = authority.to_owned();
    thread::spawn(move || {
        let mut stream = TcpStream::connect(authority).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut answer = String::new();
        let _ = stream.read_to_string(&mut answer);
        answer.lines().next().unwrap_or_default().to_owned()
    })
}

#[test]
fn wiring_the_sign_in_reaches_no_platform_listener_or_store() {
    let rig = rig();
    let accounts = rig.services.accounts.as_ref().expect("sign-in is wired");
    assert!(accounts.offers(&PlatformId::new("twitch")));
    assert!(!accounts.offers(&PlatformId::new("youtube")));
    assert_eq!(rig.platform.calls.load(Ordering::SeqCst), 0);
    assert_eq!(rig.listener.opened.load(Ordering::SeqCst), 0);
    assert_eq!(rig.store.calls.load(Ordering::SeqCst), 0);
    // The in-memory services offer none.
    assert!(UiServices::in_memory().accounts.is_none());
}

#[test]
fn a_destination_links_through_the_loopback_listener_into_the_shared_store() {
    let rig = rig();
    let accounts = Arc::clone(rig.services.accounts.as_ref().unwrap());
    let destination = twitch(5);

    let pending = accounts.begin(&destination).unwrap();
    assert_eq!(rig.listener.opened.load(Ordering::SeqCst), 1);
    let browser = browser_returns(pending.authorization_url(), pending.redirect_uri());
    let account = accounts
        .complete(pending, &destination.platform, None)
        .unwrap();
    assert!(browser.join().unwrap().starts_with("HTTP/1.1 200"));
    assert_eq!(
        account.granted_scope.as_deref(),
        Some("channel:read:stream_key")
    );
    assert_eq!(accounts.is_linked(destination.id), Ok(true));
    // The refresh token is in the destinations' credential store.
    let key = CredentialKey {
        destination: destination.id,
        kind: CredentialKind::OAuthRefreshToken,
    };
    assert_eq!(
        rig.services
            .credentials
            .load(key)
            .unwrap()
            .map(|secret| secret.expose().to_owned())
            .as_deref(),
        Some("sample-refresh")
    );

    accounts.refresh(&destination).unwrap();
    assert_eq!(accounts.unlink(&destination), Ok(Revocation::Revoked));
    assert_eq!(rig.services.credentials.load(key).unwrap(), None);
    assert_eq!(
        *rig.platform.revoked.lock().unwrap(),
        [TokenHint::RefreshToken, TokenHint::AccessToken]
    );
}

/// A folder under the system's temporary directory, removed on drop.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "openrecord-desktop-accounts-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_platforms_offered_are_those_of_the_provider_file() {
    let folder = Folder::new("providers");
    // No file: sign-in is wired, and no platform offers it.
    let services = with_accounts(UiServices::in_memory(), &folder.0);
    let accounts = services.accounts.expect("wired");
    assert!(!accounts.offers(&PlatformId::new("twitch")));

    fs::write(
        folder.0.join(OAUTH_PROVIDERS_FILE),
        r#"{"format":"openrecord.oauth-providers","version":1,"providers":{"twitch":{
            "authorization_endpoint":"http://127.0.0.1:9/authorize",
            "token_endpoint":"http://127.0.0.1:9/token",
            "client_id":"sample-client"}}}"#,
    )
    .unwrap();
    let services = with_accounts(UiServices::in_memory(), &folder.0);
    assert!(services
        .accounts
        .expect("wired")
        .offers(&PlatformId::new("twitch")));

    // A file that cannot be used offers none.
    fs::write(folder.0.join(OAUTH_PROVIDERS_FILE), "{").unwrap();
    let services = with_accounts(UiServices::in_memory(), &folder.0);
    assert!(!services
        .accounts
        .expect("wired")
        .offers(&PlatformId::new("twitch")));
}
