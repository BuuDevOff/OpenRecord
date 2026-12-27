//! The token and revocation requests (RFC 6749 sections 4.1.3, 5 and 6;
//! RFC 7636 section 4.5; RFC 7009).

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::oauth::{
    OAuthError, OAuthProviderConfig, OAuthTransport, ProviderErrorCode, TokenGrant, TokenHint,
};
use serde::Deserialize;
use serde_json::Value;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::Agent;

/// The user agent: the program's name, not its version or the user.
const USER_AGENT: &str = "OpenRecord";

/// The largest answer read from a token endpoint.
const MAX_BODY: u64 = 64 * 1024;

/// The longest lifetime taken from `expires_in`: ten years. A larger
/// value is read as "no known lifetime".
const MAX_LIFETIME: u64 = 10 * 365 * 24 * 3600;

/// [`OAuthTransport`] over HTTPS. Servers are verified with the operating
/// system's trust store; redirects are never followed, so a code or a
/// token is sent to the configured endpoint only; nothing a server
/// writes reaches an error.
pub struct HttpOAuthTransport {
    agent: Agent,
}

impl fmt::Debug for HttpOAuthTransport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("HttpOAuthTransport")
    }
}

impl Default for HttpOAuthTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl HttpOAuthTransport {
    /// A transport that speaks HTTPS only.
    #[must_use]
    pub fn new() -> Self {
        Self {
            agent: https_agent(true),
        }
    }

    /// A transport that also speaks plain HTTP, for the tests' server on
    /// the loopback interface.
    #[cfg(test)]
    pub(crate) fn plain_http_for_tests() -> Self {
        Self {
            agent: https_agent(false),
        }
    }

    /// POST `form` to `url`; the status and the body.
    fn post(&self, url: &str, form: &[(&str, &str)]) -> Result<(u16, Secret), OAuthError> {
        let mut response = self
            .agent
            .post(url)
            .header("Accept", "application/json")
            .send_form(form.iter().copied())
            .map_err(|_| OAuthError::Network)?;
        let status = response.status().as_u16();
        let body = response
            .body_mut()
            .with_config()
            .limit(MAX_BODY)
            .read_to_string()
            .map_err(|_| OAuthError::MalformedResponse)?;
        Ok((status, Secret::new(body)))
    }

    /// Request tokens with `form` plus the client's credentials.
    fn token_request<'a>(
        &self,
        provider: &'a OAuthProviderConfig,
        mut form: Vec<(&'a str, &'a str)>,
    ) -> Result<TokenGrant, OAuthError> {
        provider.validate()?;
        form.push(("client_id", &provider.client_id));
        if let Some(secret) = &provider.client_secret {
            form.push(("client_secret", secret.expose()));
        }
        let (status, body) = self.post(&provider.token_endpoint, &form)?;
        match status {
            200 => parse_grant(&body),
            400 | 401 => Err(rejection(status, &body)),
            other => Err(OAuthError::Server(other)),
        }
    }
}

/// The agent: rustls with the *ring* provider and the platform verifier,
/// as for the update check and RTMPS (ADR-0023, ADR-0036), no redirects,
/// and error statuses returned as answers so their OAuth error code can
/// be read.
#[allow(deprecated)]
pub(crate) fn https_agent(https_only: bool) -> Agent {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .build();
    let config = Agent::config_builder()
        .tls_config(tls)
        .https_only(https_only)
        .user_agent(USER_AGENT)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(30)))
        .build();
    Agent::new_with_config(config)
}

/// A token endpoint's answer. Neither `Debug` nor `Display`: it holds
/// tokens until they are moved into [`Secret`]s.
#[derive(Deserialize)]
struct TokenReply {
    access_token: Option<String>,
    token_type: Option<String>,
    expires_in: Option<Value>,
    refresh_token: Option<String>,
    scope: Option<Value>,
}

/// What Twitch answers for a refresh token that no longer serves, where
/// RFC 6749 has `invalid_grant`
/// (<https://dev.twitch.tv/docs/authentication/refresh-tokens/>).
const TWITCH_ENDED: &str = "Invalid refresh token";

/// An OAuth error answer; only the code, and Twitch's words in its place,
/// are read.
#[derive(Deserialize)]
struct ErrorReply {
    error: Option<String>,
    message: Option<String>,
}

pub(super) fn parse_grant(body: &Secret) -> Result<TokenGrant, OAuthError> {
    let reply: TokenReply =
        serde_json::from_str(body.expose()).map_err(|_| OAuthError::MalformedResponse)?;
    let access_token = Secret::new(reply.access_token.unwrap_or_default());
    let refresh_token = reply.refresh_token.map(Secret::new);
    if access_token.is_empty() || refresh_token.as_ref().is_some_and(Secret::is_empty) {
        return Err(OAuthError::MalformedResponse);
    }
    // RFC 6749 section 7.1: only bearer tokens are used here.
    if let Some(kind) = reply.token_type {
        if !kind.eq_ignore_ascii_case("bearer") {
            return Err(OAuthError::MalformedResponse);
        }
    }
    let expires_in = match reply.expires_in {
        None | Some(Value::Null) => None,
        // Some platforms send the number as a string.
        Some(Value::Number(n)) => n.as_u64(),
        Some(Value::String(s)) => s.trim().parse::<u64>().ok(),
        Some(_) => return Err(OAuthError::MalformedResponse),
    }
    .filter(|seconds| *seconds <= MAX_LIFETIME)
    .map(Duration::from_secs);
    let scope = match reply.scope {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s),
        // Some platforms list the scopes as an array.
        Some(Value::Array(items)) => Some(
            items
                .iter()
                .map(|item| item.as_str().ok_or(OAuthError::MalformedResponse))
                .collect::<Result<Vec<_>, _>>()?
                .join(" "),
        ),
        Some(_) => return Err(OAuthError::MalformedResponse),
    };
    Ok(TokenGrant {
        access_token,
        refresh_token,
        expires_in,
        scope,
    })
}

/// The OAuth error of a 400 or 401 answer; an answer without a readable
/// code is reported by its status.
pub(super) fn rejection(status: u16, body: &Secret) -> OAuthError {
    match serde_json::from_str::<ErrorReply>(body.expose()) {
        // Twitch says it in words of its own beside, or instead of, a code.
        Ok(ErrorReply {
            message: Some(message),
            ..
        }) if message.eq_ignore_ascii_case(TWITCH_ENDED) => {
            OAuthError::Rejected(ProviderErrorCode::InvalidGrant)
        }
        Ok(ErrorReply {
            error: Some(code), ..
        }) => OAuthError::Rejected(ProviderErrorCode::from_code(&code)),
        _ => OAuthError::Server(status),
    }
}

impl OAuthTransport for HttpOAuthTransport {
    fn exchange_code(
        &self,
        provider: &OAuthProviderConfig,
        code: &Secret,
        verifier: &Secret,
        redirect_uri: &str,
    ) -> Result<TokenGrant, OAuthError> {
        self.token_request(
            provider,
            vec![
                ("grant_type", "authorization_code"),
                ("code", code.expose()),
                ("redirect_uri", redirect_uri),
                ("code_verifier", verifier.expose()),
            ],
        )
    }

    fn refresh(
        &self,
        provider: &OAuthProviderConfig,
        refresh_token: &Secret,
    ) -> Result<TokenGrant, OAuthError> {
        self.token_request(
            provider,
            vec![
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh_token.expose()),
            ],
        )
    }

    fn revoke(
        &self,
        provider: &OAuthProviderConfig,
        token: &Secret,
        hint: TokenHint,
    ) -> Result<(), OAuthError> {
        provider.validate()?;
        let Some(endpoint) = &provider.revocation_endpoint else {
            return Err(OAuthError::InvalidConfiguration(
                "the platform has no revocation endpoint",
            ));
        };
        let mut form = vec![
            ("token", token.expose()),
            ("token_type_hint", hint.as_str()),
            ("client_id", provider.client_id.as_str()),
        ];
        if let Some(secret) = &provider.client_secret {
            form.push(("client_secret", secret.expose()));
        }
        let (status, body) = self.post(endpoint, &form)?;
        match status {
            // RFC 7009 section 2.2: 200 also for a token already invalid.
            200 => Ok(()),
            400 | 401 => Err(rejection(status, &body)),
            other => Err(OAuthError::Server(other)),
        }
    }
}
