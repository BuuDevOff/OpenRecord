//! Chat pictures over HTTPS (ADR-0280), here because this crate already
//! has the HTTPS client, as for the sign-in.
//!
//! [`HttpsPictureFetcher`] reads a picture only from the hosts it was
//! built with, over HTTPS, verified with the operating system's trust
//! store. It follows no redirect, so a picture cannot send it to another
//! host; it sends no cookie, no token and a fixed user agent; and it
//! stops reading past the size it is given, whatever the server says of
//! the length. References and answers are never logged.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::chat::{PictureFetchError, PictureFetcher};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::Agent;

/// The user agent: the program's name, not its version or the user.
const USER_AGENT: &str = "OpenRecord";

/// Most bytes of a reference read.
const MAX_REFERENCE_BYTES: usize = 2048;

/// [`PictureFetcher`] over HTTPS, for a fixed list of hosts.
pub struct HttpsPictureFetcher {
    agent: Agent,
    scheme: &'static str,
    hosts: Vec<String>,
}

impl fmt::Debug for HttpsPictureFetcher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpsPictureFetcher")
            .field("hosts", &self.hosts.len())
            .finish_non_exhaustive()
    }
}

impl HttpsPictureFetcher {
    /// A fetcher that reads from `hosts` only (names such as
    /// `static-cdn.jtvnw.net`, compared without case; a reference naming
    /// a port or a user is refused).
    #[must_use]
    pub fn new<S: AsRef<str>>(hosts: impl IntoIterator<Item = S>) -> Self {
        Self {
            agent: agent(true),
            scheme: "https://",
            hosts: hosts
                .into_iter()
                .map(|host| host.as_ref().to_ascii_lowercase())
                .collect(),
        }
    }

    /// A fetcher that speaks plain HTTP to `authority` (such as
    /// `127.0.0.1:8080`), for the tests' server on the loopback
    /// interface.
    #[cfg(test)]
    fn plain_http_for_tests(authority: &str) -> Self {
        Self {
            agent: agent(false),
            scheme: "http://",
            hosts: vec![authority.to_owned()],
        }
    }

    /// Whether `reference` names one of the hosts, with this fetcher's
    /// scheme, and nothing a URL could hide another host in.
    fn allows(&self, reference: &str) -> bool {
        if reference.len() > MAX_REFERENCE_BYTES
            || reference
                .chars()
                .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
        {
            return false;
        }
        let Some(rest) = strip_prefix_ignore_case(reference, self.scheme) else {
            return false;
        };
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        if authority.contains('@') {
            return false;
        }
        let authority = authority.to_ascii_lowercase();
        self.hosts.contains(&authority)
    }
}

impl PictureFetcher for HttpsPictureFetcher {
    fn fetch(&self, reference: &str, max_bytes: u64) -> Result<Vec<u8>, PictureFetchError> {
        if !self.allows(reference) {
            return Err(PictureFetchError::NotAllowed);
        }
        let mut response = self
            .agent
            .get(reference)
            .header("Accept", "image/png")
            .call()
            .map_err(|_| PictureFetchError::Network)?;
        if response.status().as_u16() != 200 {
            return Err(PictureFetchError::Refused);
        }
        response
            .body_mut()
            .with_config()
            .limit(max_bytes)
            .read_to_vec()
            .map_err(|error| match error {
                ureq::Error::BodyExceedsLimit(_) => PictureFetchError::TooLarge,
                _ => PictureFetchError::Network,
            })
    }
}

fn strip_prefix_ignore_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

/// The agent: rustls with the *ring* provider and the platform verifier,
/// as for the update check and the sign-in (ADR-0036, ADR-0189), no
/// redirects, error statuses returned as answers, and short timeouts:
/// a picture that is slow to come is not worth waiting for.
#[allow(deprecated)]
fn agent(https_only: bool) -> Agent {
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
        .timeout_global(Some(Duration::from_secs(20)))
        .build();
    Agent::new_with_config(config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_server::{Reply, TestServer};

    const PICTURE: &[u8] = b"\x89PNG\r\n\x1a\n picture bytes";

    fn fetcher(server: &TestServer) -> HttpsPictureFetcher {
        let url = server.url("");
        let authority = url.trim_start_matches("http://").to_owned();
        HttpsPictureFetcher::plain_http_for_tests(&authority)
    }

    #[test]
    fn a_picture_of_an_allowed_host_is_read() {
        let server = TestServer::start(vec![Reply::ok("/e.png", PICTURE)]);
        let fetcher = fetcher(&server);
        assert_eq!(
            fetcher.fetch(&server.url("/e.png"), 1024),
            Ok(PICTURE.to_vec())
        );
        let requests = server.requests();
        assert_eq!(requests.len(), 1);
        let head = requests[0].to_ascii_lowercase();
        assert!(head.contains("user-agent: openrecord\r\n"), "{head}");
        assert!(!head.contains("cookie"), "{head}");
        assert!(!head.contains("authorization"), "{head}");
    }

    #[test]
    fn a_picture_past_the_cap_is_not_kept() {
        let big = vec![7u8; 4096];
        let server = TestServer::start(vec![Reply::ok("/big.png", &big)]);
        assert_eq!(
            fetcher(&server).fetch(&server.url("/big.png"), 1024),
            Err(PictureFetchError::TooLarge)
        );
        assert_eq!(
            fetcher(&server).fetch(&server.url("/big.png"), 4096),
            Ok(big)
        );
    }

    #[test]
    fn redirects_and_errors_are_not_followed() {
        let server = TestServer::start(vec![
            Reply::redirect("/moved.png", "/e.png"),
            Reply::ok("/e.png", PICTURE),
            Reply::status("/gone.png", 404),
        ]);
        let fetcher = fetcher(&server);
        assert_eq!(
            fetcher.fetch(&server.url("/moved.png"), 1024),
            Err(PictureFetchError::Refused)
        );
        assert_eq!(
            fetcher.fetch(&server.url("/gone.png"), 1024),
            Err(PictureFetchError::Refused)
        );
        let paths: Vec<String> = server
            .requests()
            .iter()
            .filter_map(|head| head.split(' ').nth(1).map(str::to_owned))
            .collect();
        assert_eq!(
            paths,
            ["/moved.png", "/gone.png"],
            "the redirect was not taken"
        );
    }

    #[test]
    fn other_hosts_and_hidden_hosts_are_refused_before_any_request() {
        let server = TestServer::start(vec![Reply::ok("/e.png", PICTURE)]);
        let fetcher = fetcher(&server);
        let allowed = server.url("/e.png");
        let authority = allowed
            .trim_start_matches("http://")
            .split('/')
            .next()
            .unwrap()
            .to_owned();
        for reference in [
            "http://localhost:1/e.png".to_owned(),
            format!("https://{authority}/e.png"),
            format!("http://user@{authority}/e.png"),
            format!("http://{authority}@evil.example/e.png"),
            format!("http://{authority}.evil.example/e.png"),
            format!("http://{authority}\\@evil.example/e.png"),
            format!("http://{authority}/e.png\nHost: evil"),
            format!("http://{authority}/{}", "a".repeat(MAX_REFERENCE_BYTES)),
            "file:///C:/Windows/win.ini".to_owned(),
            String::new(),
        ] {
            assert_eq!(
                fetcher.fetch(&reference, 1024),
                Err(PictureFetchError::NotAllowed),
                "{reference:?}"
            );
        }
        assert_eq!(server.requests(), Vec::<String>::new());
        assert_eq!(fetcher.fetch(&allowed, 1024), Ok(PICTURE.to_vec()));
    }

    #[test]
    fn the_https_fetcher_takes_its_hosts_without_case_and_refuses_http() {
        let fetcher = HttpsPictureFetcher::new(["Static-CDN.jtvnw.net"]);
        assert!(fetcher.allows("https://static-cdn.jtvnw.net/emoticons/v2/25/static/dark/1.0"));
        assert!(fetcher.allows("HTTPS://STATIC-CDN.JTVNW.NET/x"));
        assert!(!fetcher.allows("http://static-cdn.jtvnw.net/x"));
        assert!(!fetcher.allows("https://static-cdn.jtvnw.net:8443/x"));
        assert!(!fetcher.allows("https://cdn.example/x"));
        assert!(!format!("{fetcher:?}").contains("jtvnw"));
    }
}
