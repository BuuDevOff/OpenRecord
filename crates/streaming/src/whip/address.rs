//! The addresses WHIP uses: the endpoint, a redirection, and the session
//! the server names in its answer.

use std::fmt;
use std::net::IpAddr;

use openrecord_application::ports::streaming::{PublishError, StreamFailure};

use crate::endpoint::parse_authority;

/// Longest address, in bytes: the destination service's own bound.
const MAX_URL_BYTES: usize = 2048;

/// An HTTPS address, or a plain HTTP one of this computer. Only its
/// origin may be printed: a path may hold a key.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct WhipAddress {
    pub tls: bool,
    pub host: String,
    pub port: u16,
    /// `host[:port]` as written, for the `Host` header.
    pub authority: String,
    /// The path and the query, starting with a slash.
    pub path: String,
}

fn is_loopback(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

impl WhipAddress {
    /// Check `url`. RFC 9725 asks for HTTPS (section 5); plain HTTP is
    /// taken only to this computer, as the destination service does,
    /// because the bearer token would travel in clear. Never retried.
    pub(super) fn parse(url: &str) -> Result<Self, PublishError> {
        Self::read(url.trim()).ok_or(PublishError::fatal(StreamFailure::InvalidServerUrl))
    }

    fn read(url: &str) -> Option<Self> {
        if url.len() > MAX_URL_BYTES || !url.bytes().all(|byte| byte.is_ascii_graphic()) {
            return None;
        }
        let url = url.split('#').next()?;
        let (scheme, rest) = url.split_once("://")?;
        let tls = scheme.eq_ignore_ascii_case("https");
        if !tls && !scheme.eq_ignore_ascii_case("http") {
            return None;
        }
        let end = rest.find(['/', '?']).unwrap_or(rest.len());
        let (authority, path) = rest.split_at(end);
        let (host, port) = parse_authority(authority, if tls { 443 } else { 80 })?;
        if !tls && !is_loopback(&host) {
            return None;
        }
        let path = if path.starts_with('/') {
            path.to_owned()
        } else {
            format!("/{path}")
        };
        Some(Self {
            tls,
            host,
            port,
            authority: authority.to_owned(),
            path,
        })
    }

    /// Where `location`, from an answer of this address, points (RFC
    /// 3986, section 5.2, without dot segments). Never from HTTPS to
    /// plain HTTP: the token goes there too.
    pub(super) fn join(&self, location: &str) -> Option<Self> {
        let location = location.trim();
        let target = if location.contains("://") {
            Self::read(location)?
        } else {
            let own = self.path.split('?').next().unwrap_or_default();
            let path = if location.starts_with('/') {
                location.to_owned()
            } else if location.starts_with('?') {
                format!("{own}{location}")
            } else {
                let folder = own.rfind('/').map_or("/", |slash| &own[..=slash]);
                format!("{folder}{location}")
            };
            // `//host/path` names another host by the current scheme.
            let scheme = if self.tls { "https" } else { "http" };
            match path.strip_prefix("//") {
                Some(rest) => Self::read(&format!("{scheme}://{rest}"))?,
                None => Self::read(&format!("{scheme}://{}{path}", self.authority))?,
            }
        };
        (target.tls || !self.tls).then_some(target)
    }
}

impl fmt::Display for WhipAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let scheme = if self.tls { "https" } else { "http" };
        if self.host.contains(':') {
            write!(f, "{scheme}://[{}]:{}", self.host, self.port)
        } else {
            write!(f, "{scheme}://{}:{}", self.host, self.port)
        }
    }
}

impl fmt::Debug for WhipAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(url: &str) -> WhipAddress {
        WhipAddress::parse(url).unwrap()
    }

    #[test]
    fn addresses_split_into_what_a_request_needs() {
        let plain = read("https://global.whip.live-video.net");
        assert_eq!((plain.tls, plain.port), (true, 443));
        assert_eq!(plain.host, "global.whip.live-video.net");
        assert_eq!(plain.path, "/");
        let full = read(" HTTPS://ingest.example:8443/whip/room?quality=high#part ");
        assert_eq!(full.authority, "ingest.example:8443");
        assert_eq!(full.path, "/whip/room?quality=high");
        assert_eq!(read("https://ingest.example?a=b").path, "/?a=b");
        assert_eq!(read("http://127.0.0.1:81/x").port, 81);
        assert_eq!(read("http://[::1]/x").host, "::1");
        assert_eq!(read("http://localhost/x").port, 80);
        assert_eq!(read("https://my_server/x").host, "my_server");
    }

    #[test]
    fn a_token_never_goes_out_in_clear() {
        for url in [
            "http://ingest.example/whip",
            "http://192.168.1.2/whip",
            "ftp://ingest.example/whip",
            "ingest.example/whip",
            "https:///whip",
            "https://user@ingest.example/whip",
            "https://ingest.example/a b",
            "",
        ] {
            assert_eq!(
                WhipAddress::parse(url).unwrap_err(),
                PublishError::fatal(StreamFailure::InvalidServerUrl),
                "{url}"
            );
        }
        let base = read("https://ingest.example/whip");
        assert_eq!(base.join("http://127.0.0.1/whip"), None);
        assert_eq!(base.join("http://ingest.example/whip"), None);
    }

    #[test]
    fn locations_are_absolute_or_relative() {
        let base = read("https://ingest.example:8443/whip/room?x=1");
        for (location, expected) in [
            ("https://other.example/s/1", "https://other.example/s/1"),
            ("/s/1?k=v", "https://ingest.example:8443/s/1?k=v"),
            ("s/1", "https://ingest.example:8443/whip/s/1"),
            ("?y=2", "https://ingest.example:8443/whip/room?y=2"),
            ("//other.example/s", "https://other.example/s"),
        ] {
            assert_eq!(base.join(location), Some(read(expected)), "{location}");
        }
        assert_eq!(base.join("s/1 2"), None);
    }

    #[test]
    fn only_the_origin_is_printed() {
        let address = read("https://ingest.example/whip/SECRET?token=SECRET");
        for text in [format!("{address}"), format!("{address:?}")] {
            assert_eq!(text, "https://ingest.example:443");
        }
    }
}
