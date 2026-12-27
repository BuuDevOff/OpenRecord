//! Reads the client identifiers the app is registered with today from its
//! server (ADR-0379). The request says nothing about the user.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::OnceLock;
use std::time::Duration;

use openrecord_application::ports::oauth::{OAuthError, RegisteredClients};
use openrecord_domain::platform::PlatformId;
use ureq::Agent;

use super::https_agent;

/// The largest answer read.
const MAX_BODY: u64 = 16 * 1024;

/// How long the user waits for the answer before the browser opens.
const PATIENCE: Duration = Duration::from_secs(8);

/// [`RegisteredClients`] read over HTTPS at one address, asked again at
/// each sign-in and kept nowhere.
pub struct HttpRegisteredClients {
    url: String,
    https_only: bool,
    agent: OnceLock<Agent>,
}

impl fmt::Debug for HttpRegisteredClients {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("HttpRegisteredClients")
    }
}

impl HttpRegisteredClients {
    /// A reader of `url`. Nothing is sent before the first sign-in.
    #[must_use]
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            https_only: true,
            agent: OnceLock::new(),
        }
    }

    /// A reader that also speaks plain HTTP, for the tests' server.
    #[cfg(test)]
    pub(crate) fn plain_http_for_tests(url: String) -> Self {
        Self {
            https_only: false,
            ..Self::new(url)
        }
    }
}

impl RegisteredClients for HttpRegisteredClients {
    fn client_ids(&self) -> Result<BTreeMap<PlatformId, String>, OAuthError> {
        let mut response = self
            .agent
            .get_or_init(|| https_agent(self.https_only))
            .get(&self.url)
            .config()
            .timeout_global(Some(PATIENCE))
            .build()
            .header("Accept", "application/json")
            .call()
            .map_err(|_| OAuthError::Network)?;
        let status = response.status().as_u16();
        if status != 200 {
            return Err(OAuthError::Server(status));
        }
        let body = response
            .body_mut()
            .with_config()
            .limit(MAX_BODY)
            .read_to_string()
            .map_err(|_| OAuthError::MalformedResponse)?;
        parse(&body)
    }
}

/// The identifiers of `body`; one that cannot be an identifier is left
/// out, as if the platform had none.
fn parse(body: &str) -> Result<BTreeMap<PlatformId, String>, OAuthError> {
    let ids: BTreeMap<String, serde_json::Value> =
        serde_json::from_str(body).map_err(|_| OAuthError::MalformedResponse)?;
    Ok(ids
        .into_iter()
        .filter_map(|(platform, id)| Some((PlatformId::new(platform), id.as_str()?.to_owned())))
        .filter(|(_, id)| {
            !id.is_empty() && id.len() <= 512 && id.bytes().all(|b| b.is_ascii_graphic())
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::super::fake_server::FakeAuthorizationServer;
    use super::*;

    #[test]
    fn the_identifiers_are_read_and_bad_ones_left_out() {
        let ids = parse(r#"{"twitch":"abc","youtube":"","kick":"a b","x":4,"new":"n"}"#).unwrap();
        let expected = [("twitch", "abc"), ("new", "n")];
        assert_eq!(
            ids,
            expected
                .map(|(platform, id)| (PlatformId::new(platform), id.to_owned()))
                .into()
        );
        assert!(parse("{}").unwrap().is_empty());
        for bad in ["", "[]", "<html>", "null"] {
            assert_eq!(parse(bad), Err(OAuthError::MalformedResponse), "{bad}");
        }
    }

    #[test]
    fn they_come_from_the_server_at_each_sign_in() {
        let server = FakeAuthorizationServer::start();
        let read = |path| HttpRegisteredClients::plain_http_for_tests(server.url(path));
        let ids = read("/apps").client_ids().unwrap();
        assert_eq!(ids[&PlatformId::new("youtube")], "fake-client");
        assert_eq!(read("/none").client_ids(), Err(OAuthError::Server(404)));
        // A redirect is not followed: only this server is believed.
        assert_eq!(
            read("/apps-moved").client_ids(),
            Err(OAuthError::Server(302))
        );
        let plain = HttpRegisteredClients::new(server.url("/apps"));
        assert_eq!(plain.client_ids(), Err(OAuthError::Network), "HTTPS only");
    }
}
