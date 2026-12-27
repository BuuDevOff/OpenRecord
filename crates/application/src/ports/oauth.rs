//! Signing in to a platform with OAuth 2.0 (TASK.md 9.3, ADR-0189).
//!
//! The flow is the authorization code grant of RFC 6749 for a native app
//! (RFC 8252): the browser shows the platform's sign-in page, the platform
//! sends the browser back to a listener on the loopback interface, and the
//! code it carries is exchanged for tokens with a PKCE verifier (RFC 7636,
//! `S256` only). Nothing here names a platform: every endpoint, client
//! identifier and scope comes from an [`OAuthProviderConfig`] the owner
//! fills in.
//!
//! Every token, code, verifier and state travels as a [`Secret`], whose
//! `Debug` is redacted, and no [`OAuthError`] carries text from a server,
//! a URL or a request: each variant prints a fixed sentence.
//!
//! The ports block (network, sockets): call them from a background
//! executor, never from the UI thread.

use std::collections::BTreeMap;
use std::fmt;
use std::time::{Duration, Instant};

use openrecord_domain::platform::PlatformId;
use thiserror::Error;

use crate::cancellation::CancellationToken;
use crate::errors::ApplicationError;
use crate::ports::destinations::Secret;

/// The host name the redirect URI names. The listener always binds
/// `127.0.0.1`, whatever the name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RedirectHost {
    /// `http://127.0.0.1:<port>/…`, which RFC 8252 section 7.3 recommends.
    #[default]
    Ipv4Loopback,
    /// `http://localhost:<port>/…`, for a platform that only accepts that
    /// name for a desktop app. The browser may resolve it to `::1` first;
    /// browsers then fall back to `127.0.0.1`.
    Localhost,
}

impl RedirectHost {
    /// The host as written in the redirect URI.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ipv4Loopback => "127.0.0.1",
            Self::Localhost => "localhost",
        }
    }
}

/// Where the platform sends the browser back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedirectConfig {
    /// The host name of the redirect URI.
    pub host: RedirectHost,
    /// A fixed port, for a platform that compares the registered redirect
    /// URI with its port; `None` takes a port the system picks, which
    /// RFC 8252 section 7.3 asks platforms to accept.
    pub port: Option<u16>,
    /// The path the listener answers, starting with `/`.
    pub path: String,
}

impl Default for RedirectConfig {
    fn default() -> Self {
        Self {
            host: RedirectHost::default(),
            port: None,
            path: "/oauth/callback".to_owned(),
        }
    }
}

/// One platform's OAuth endpoints and the app's registration with it.
///
/// No value is built into the program: the owner registers the app with
/// each platform and fills these in (see `docs/accounts/oauth.md`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OAuthProviderConfig {
    /// The page the browser opens to sign in (RFC 6749 section 3.1).
    pub authorization_endpoint: String,
    /// Where codes and refresh tokens are exchanged (section 3.2).
    pub token_endpoint: String,
    /// Where tokens are revoked on unlink (RFC 7009), when the platform
    /// has one.
    pub revocation_endpoint: Option<String>,
    /// The app's client identifier at the platform.
    pub client_id: String,
    /// The client secret, for a platform that requires one even from a
    /// desktop app. A desktop app cannot keep it confidential (RFC 8252
    /// section 8.5); PKCE is what protects the code. Sent in the body of
    /// token and revocation requests (`client_secret_post`).
    pub client_secret: Option<Secret>,
    /// The scopes asked for, sent space-separated.
    pub scopes: Vec<String>,
    /// Further parameters of the authorization request a platform
    /// documents (for example one that asks for a refresh token). The
    /// parameters the flow sets itself are refused.
    pub extra_authorization_parameters: Vec<(String, String)>,
    /// The redirect URI's shape.
    pub redirect: RedirectConfig,
}

/// Parameters the flow sets itself, which a configuration may not set.
const RESERVED_PARAMETERS: [&str; 7] = [
    "response_type",
    "client_id",
    "redirect_uri",
    "scope",
    "state",
    "code_challenge",
    "code_challenge_method",
];

impl OAuthProviderConfig {
    /// Check every field. Endpoints must be `https`, or `http` to a
    /// loopback host (`127.0.0.1`, `localhost`, `[::1]`) for a local test
    /// server; they must be ASCII without whitespace, credentials or
    /// fragment.
    pub fn validate(&self) -> Result<(), OAuthError> {
        endpoint(&self.authorization_endpoint)?;
        endpoint(&self.token_endpoint)?;
        if let Some(revocation) = &self.revocation_endpoint {
            endpoint(revocation)?;
        }
        if self.client_id.is_empty()
            || self.client_id.len() > 512
            || !self.client_id.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err(OAuthError::InvalidConfiguration(
                "the client identifier is empty or not printable ASCII",
            ));
        }
        if let Some(secret) = &self.client_secret {
            if secret.is_empty() || !secret.expose().bytes().all(|b| b.is_ascii_graphic()) {
                return Err(OAuthError::InvalidConfiguration(
                    "the client secret is empty or not printable ASCII",
                ));
            }
        }
        // RFC 6749 section 3.3: scope-token = 1*( %x21 / %x23-5B / %x5D-7E ).
        if self.scopes.iter().any(|scope| {
            scope.is_empty()
                || !scope
                    .bytes()
                    .all(|b| b == 0x21 || (0x23..=0x5B).contains(&b) || (0x5D..=0x7E).contains(&b))
        }) {
            return Err(OAuthError::InvalidConfiguration(
                "a scope is not a valid scope token",
            ));
        }
        for (name, value) in &self.extra_authorization_parameters {
            if name.is_empty()
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
            {
                return Err(OAuthError::InvalidConfiguration(
                    "an extra parameter has an invalid name",
                ));
            }
            if RESERVED_PARAMETERS.contains(&name.as_str()) {
                return Err(OAuthError::InvalidConfiguration(
                    "an extra parameter replaces one the flow sets",
                ));
            }
            if value.chars().any(char::is_control) {
                return Err(OAuthError::InvalidConfiguration(
                    "an extra parameter has a control character",
                ));
            }
        }
        let path = &self.redirect.path;
        if !path.starts_with('/')
            || path.len() > 128
            || !path
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-' | b'.'))
        {
            return Err(OAuthError::InvalidConfiguration(
                "the redirect path must start with / and use only letters, digits, /, _, - and .",
            ));
        }
        if self.redirect.port == Some(0) {
            return Err(OAuthError::InvalidConfiguration("the redirect port is 0"));
        }
        Ok(())
    }
}

/// Check one endpoint URL.
fn endpoint(url: &str) -> Result<(), OAuthError> {
    const BAD: OAuthError = OAuthError::InvalidConfiguration(
        "an endpoint must be an https URL, or http to a loopback host",
    );
    if url.len() > 2048
        || !url.is_ascii()
        || url
            .bytes()
            .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
    {
        return Err(BAD);
    }
    let (scheme, rest) = url.split_once("://").ok_or(BAD)?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err(BAD);
    }
    if rest.contains('#') {
        return Err(OAuthError::InvalidConfiguration(
            "an endpoint has a fragment",
        ));
    }
    match scheme.to_ascii_lowercase().as_str() {
        "https" => Ok(()),
        "http" if is_loopback_authority(authority) => Ok(()),
        _ => Err(BAD),
    }
}

/// Whether `authority` (host and optional port) is a loopback host.
fn is_loopback_authority(authority: &str) -> bool {
    let host = if let Some(rest) = authority.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or("")
    };
    host.eq_ignore_ascii_case("localhost")
        || host == "::1"
        || host
            .parse::<std::net::Ipv4Addr>()
            .is_ok_and(|address| address.is_loopback())
}

/// An error code a platform returned (RFC 6749 sections 4.1.2.1 and
/// 5.2, RFC 7009 section 2.2.1). Any other code is [`Self::Other`], so
/// nothing a server wrote is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderErrorCode {
    /// `invalid_request`.
    InvalidRequest,
    /// `invalid_client`.
    InvalidClient,
    /// `invalid_grant`: the code or refresh token is no longer valid.
    InvalidGrant,
    /// `unauthorized_client`.
    UnauthorizedClient,
    /// `unsupported_grant_type`.
    UnsupportedGrantType,
    /// `unsupported_response_type`.
    UnsupportedResponseType,
    /// `unsupported_token_type` (revocation).
    UnsupportedTokenType,
    /// `invalid_scope`.
    InvalidScope,
    /// `access_denied`: the user declined.
    AccessDenied,
    /// `server_error`.
    ServerError,
    /// `temporarily_unavailable`.
    TemporarilyUnavailable,
    /// A code not listed above, or none.
    Other,
}

impl ProviderErrorCode {
    /// The code `value` names.
    #[must_use]
    pub fn from_code(value: &str) -> Self {
        match value {
            "invalid_request" => Self::InvalidRequest,
            "invalid_client" => Self::InvalidClient,
            "invalid_grant" => Self::InvalidGrant,
            "unauthorized_client" => Self::UnauthorizedClient,
            "unsupported_grant_type" => Self::UnsupportedGrantType,
            "unsupported_response_type" => Self::UnsupportedResponseType,
            "unsupported_token_type" => Self::UnsupportedTokenType,
            "invalid_scope" => Self::InvalidScope,
            "access_denied" => Self::AccessDenied,
            "server_error" => Self::ServerError,
            "temporarily_unavailable" => Self::TemporarilyUnavailable,
            _ => Self::Other,
        }
    }

    /// The code as the RFCs spell it, `other` for [`Self::Other`].
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InvalidRequest => "invalid_request",
            Self::InvalidClient => "invalid_client",
            Self::InvalidGrant => "invalid_grant",
            Self::UnauthorizedClient => "unauthorized_client",
            Self::UnsupportedGrantType => "unsupported_grant_type",
            Self::UnsupportedResponseType => "unsupported_response_type",
            Self::UnsupportedTokenType => "unsupported_token_type",
            Self::InvalidScope => "invalid_scope",
            Self::AccessDenied => "access_denied",
            Self::ServerError => "server_error",
            Self::TemporarilyUnavailable => "temporarily_unavailable",
            Self::Other => "other",
        }
    }
}

impl fmt::Display for ProviderErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Why a sign-in, a refresh or an unlink failed. Each variant prints a
/// fixed sentence: no token, code, URL or server text.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum OAuthError {
    /// The provider configuration is not usable.
    #[error("the sign-in configuration is invalid: {0}")]
    InvalidConfiguration(&'static str),
    /// The loopback listener could not be opened.
    #[error("the sign-in listener could not be opened on the loopback interface")]
    ListenerUnavailable,
    /// The browser did not come back in time.
    #[error("the sign-in timed out")]
    TimedOut,
    /// The sign-in was cancelled.
    #[error("the sign-in was cancelled")]
    Cancelled,
    /// The callback's state did not match: it may not come from this
    /// sign-in.
    #[error("the sign-in reply could not be verified")]
    StateMismatch,
    /// The callback carried no code.
    #[error("the sign-in reply carried no authorization code")]
    MissingCode,
    /// The user declined, or the platform refused, at the sign-in page.
    #[error("the platform refused the sign-in ({0})")]
    AuthorizationRefused(ProviderErrorCode),
    /// The token or revocation endpoint answered with an OAuth error.
    #[error("the platform refused the request ({0})")]
    Rejected(ProviderErrorCode),
    /// The platform answered with an unexpected HTTP status.
    #[error("the platform answered with HTTP status {0}")]
    Server(u16),
    /// The platform's answer could not be read.
    #[error("the platform's answer could not be read")]
    MalformedResponse,
    /// The platform could not be reached.
    #[error("the platform could not be reached")]
    Network,
    /// The server that says which registration to sign in with, or that
    /// passes the sign-in on, does not answer or has none for the platform.
    #[error("signing in to this platform is not available right now; try again later")]
    Unavailable,
    /// No account is linked to this destination.
    #[error("no account is linked to this destination")]
    NotLinked,
    /// The stored sign-in is no longer valid: the user signs in again.
    #[error("the sign-in has expired or was revoked; sign in again")]
    RelinkRequired,
    /// The platform gave no refresh token: the sign-in is held, and lasts
    /// until it expires.
    #[error("the platform gave no way to renew this sign-in; it lasts until it expires")]
    NotRenewable,
    /// The secure credential store failed.
    #[error("secure credential storage failed")]
    Storage,
    /// The system's random source failed.
    #[error("the system's random source failed")]
    Entropy,
}

impl From<OAuthError> for ApplicationError {
    fn from(error: OAuthError) -> Self {
        ApplicationError::Adapter(error.to_string())
    }
}

/// Tokens a token endpoint handed out. `Debug` is redacted through
/// [`Secret`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenGrant {
    /// The access token.
    pub access_token: Secret,
    /// A refresh token, when the platform gave one (a refresh may rotate
    /// it, or give none and keep the old one valid).
    pub refresh_token: Option<Secret>,
    /// How long the access token is valid, when the platform said.
    pub expires_in: Option<Duration>,
    /// The scopes granted, space-separated, when the platform said.
    pub scope: Option<String>,
}

/// Which token a revocation names (RFC 7009 `token_type_hint`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenHint {
    /// `access_token`.
    AccessToken,
    /// `refresh_token`.
    RefreshToken,
}

impl TokenHint {
    /// The hint as RFC 7009 spells it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AccessToken => "access_token",
            Self::RefreshToken => "refresh_token",
        }
    }
}

/// The client identifiers the app is registered with today, which its
/// server gives so that a registration can change without a new version.
pub trait RegisteredClients: Send + Sync {
    /// The identifier of each platform that has one. Blocks on the network.
    fn client_ids(&self) -> Result<BTreeMap<PlatformId, String>, OAuthError>;
}

/// Talks to a platform's token and revocation endpoints. Blocks on the
/// network.
pub trait OAuthTransport: Send + Sync {
    /// Exchange an authorization `code` with its PKCE `verifier`
    /// (RFC 6749 section 4.1.3, RFC 7636 section 4.5).
    fn exchange_code(
        &self,
        provider: &OAuthProviderConfig,
        code: &Secret,
        verifier: &Secret,
        redirect_uri: &str,
    ) -> Result<TokenGrant, OAuthError>;

    /// Get a new access token with `refresh_token` (RFC 6749 section 6).
    fn refresh(
        &self,
        provider: &OAuthProviderConfig,
        refresh_token: &Secret,
    ) -> Result<TokenGrant, OAuthError>;

    /// Revoke `token` at the provider's revocation endpoint (RFC 7009).
    /// Called only when [`OAuthProviderConfig::revocation_endpoint`] is
    /// set; without one, the adapter refuses with
    /// [`OAuthError::InvalidConfiguration`].
    fn revoke(
        &self,
        provider: &OAuthProviderConfig,
        token: &Secret,
        hint: TokenHint,
    ) -> Result<(), OAuthError>;
}

/// Opens the loopback listener the platform sends the browser back to.
pub trait RedirectListener: Send + Sync {
    /// Bind a listener for `redirect`. It listens until the returned
    /// [`PendingRedirect`] is dropped.
    fn open(&self, redirect: &RedirectConfig) -> Result<Box<dyn PendingRedirect>, OAuthError>;
}

/// A listener waiting for the browser's callback.
pub trait PendingRedirect: Send + fmt::Debug {
    /// The redirect URI to send in the authorization request, with the
    /// port actually bound.
    fn redirect_uri(&self) -> &str;

    /// Wait for the callback on the redirect path until `timeout` has
    /// passed or `cancel` fires. Requests to other paths are answered
    /// 404 and ignored. The first callback ends the wait: its `state`
    /// must equal `expected_state` ([`StateMismatch`] otherwise), an
    /// `error` parameter gives [`AuthorizationRefused`], and the code is
    /// returned.
    ///
    /// [`StateMismatch`]: OAuthError::StateMismatch
    /// [`AuthorizationRefused`]: OAuthError::AuthorizationRefused
    fn wait(
        &mut self,
        expected_state: &Secret,
        timeout: Duration,
        cancel: Option<&CancellationToken>,
    ) -> Result<Secret, OAuthError>;
}

/// Randomness and hashing for PKCE and the state.
pub trait OAuthEntropy: Send + Sync {
    /// Fill `out` from a cryptographically secure random source.
    fn fill(&self, out: &mut [u8]) -> Result<(), OAuthError>;

    /// SHA-256 of `data`.
    fn sha256(&self, data: &[u8]) -> [u8; 32];
}

/// The time the service measures token lifetimes with.
pub trait OAuthClock: Send + Sync {
    /// Now.
    fn now(&self) -> Instant;
}

/// [`OAuthClock`] on [`Instant::now`].
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemOAuthClock;

impl OAuthClock for SystemOAuthClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}

/// Compare two secrets in time that depends on their lengths only, not on
/// where they first differ.
#[must_use]
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut difference = 0u8;
    for (x, y) in a.iter().zip(b) {
        difference |= x ^ y;
    }
    // `black_box` keeps the compiler from ending the loop early.
    std::hint::black_box(difference) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> OAuthProviderConfig {
        OAuthProviderConfig {
            authorization_endpoint: "https://id.example.test/authorize".into(),
            token_endpoint: "https://id.example.test/token".into(),
            revocation_endpoint: Some("https://id.example.test/revoke".into()),
            client_id: "client-123".into(),
            client_secret: None,
            scopes: vec!["stream:write".into(), "chat:read".into()],
            extra_authorization_parameters: vec![("access_type".into(), "offline".into())],
            redirect: RedirectConfig::default(),
        }
    }

    #[test]
    fn a_complete_configuration_is_accepted() {
        assert_eq!(config().validate(), Ok(()));
        let mut local = config();
        local.token_endpoint = "http://127.0.0.1:8080/token".into();
        local.authorization_endpoint = "http://localhost/authorize".into();
        local.revocation_endpoint = Some("http://[::1]:9/revoke".into());
        assert_eq!(local.validate(), Ok(()));
    }

    #[test]
    fn plain_http_is_refused_outside_the_loopback_interface() {
        for url in [
            "http://id.example.test/token",
            "http://127.evil.example/token",
            "http://127.0.0.1.evil.example/token",
            "http://localhost.evil.example/token",
            "ftp://id.example.test/token",
            "https://user:pass@id.example.test/token",
            "https:///token",
            "https://id.example.test/to ken",
            "https://id.example.test/token#frag",
            "id.example.test/token",
        ] {
            let mut bad = config();
            bad.token_endpoint = url.into();
            assert!(bad.validate().is_err(), "{url}");
        }
    }

    #[test]
    fn fields_the_flow_sets_cannot_be_overridden() {
        for name in RESERVED_PARAMETERS {
            let mut bad = config();
            bad.extra_authorization_parameters = vec![(name.into(), "x".into())];
            assert!(bad.validate().is_err(), "{name}");
        }
    }

    #[test]
    fn identifiers_scopes_and_paths_are_checked() {
        let mut bad = config();
        bad.client_id = String::new();
        assert!(bad.validate().is_err());
        let mut bad = config();
        bad.scopes = vec!["has space".into()];
        assert!(bad.validate().is_err());
        let mut bad = config();
        bad.scopes = vec!["quote\"".into()];
        assert!(bad.validate().is_err());
        let mut bad = config();
        bad.redirect.path = "callback".into();
        assert!(bad.validate().is_err());
        let mut bad = config();
        bad.redirect.path = "/call?x=1".into();
        assert!(bad.validate().is_err());
        let mut bad = config();
        bad.redirect.port = Some(0);
        assert!(bad.validate().is_err());
        let mut bad = config();
        bad.client_secret = Some(Secret::new(""));
        assert!(bad.validate().is_err());
    }

    #[test]
    fn the_client_secret_never_prints() {
        let mut with_secret = config();
        with_secret.client_secret = Some(Secret::new("very-secret-client-value"));
        assert!(!format!("{with_secret:?}").contains("very-secret-client-value"));
    }

    #[test]
    fn provider_codes_keep_only_known_values() {
        assert_eq!(
            ProviderErrorCode::from_code("invalid_grant"),
            ProviderErrorCode::InvalidGrant
        );
        assert_eq!(
            ProviderErrorCode::from_code("<script>"),
            ProviderErrorCode::Other
        );
        assert_eq!(
            OAuthError::Rejected(ProviderErrorCode::from_code("token=abc")).to_string(),
            "the platform refused the request (other)"
        );
    }

    #[test]
    fn equal_secrets_compare_equal_only() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
        assert!(constant_time_eq(b"", b""));
    }
}
