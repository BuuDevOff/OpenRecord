//! RTMP server URL and stream key (ADR-0023).
//!
//! A server URL has the form `scheme://host[:port]/app[?query]`. The RTMP
//! `connect` command carries the application name (`app`) and the
//! `tcUrl` (`scheme://host[:port]/app`); `publish` carries the stream
//! name, which is the stream key verbatim (a suffix such as Twitch's
//! `?bandwidthtest=true` included). Without a key, the last path segment
//! of the URL is the stream name.
//!
//! The URL is never printed: a key the user pasted into the path cannot be
//! told apart from the path (ADR-0014). `Debug` and every log line show
//! only `scheme://host:port`.

use std::fmt;

use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::streaming::{PublishError, StreamFailure};
use openrecord_domain::stream::Protocol;

/// Port of RTMP when the URL names none.
pub const RTMP_DEFAULT_PORT: u16 = 1935;

/// Port of RTMPS when the URL names none.
pub const RTMPS_DEFAULT_PORT: u16 = 443;

/// Longest accepted server URL, in bytes (the destination service uses
/// the same bound).
const MAX_URL_BYTES: usize = 2048;

/// Where an RTMP or RTMPS stream is published: server, application and
/// stream name. The stream name lives only in a [`Secret`].
pub struct Endpoint {
    tls: bool,
    host: String,
    port: u16,
    app: String,
    tc_url: String,
    stream_name: Secret,
}

impl Endpoint {
    /// Split `server_url` for `protocol` and attach `stream_key`.
    ///
    /// Fails with [`StreamFailure::UnsupportedProtocol`] for a protocol
    /// other than RTMP or RTMPS, and with
    /// [`StreamFailure::InvalidServerUrl`] when the URL does not have the
    /// form above or names no application. Both are never retried.
    pub fn parse(
        protocol: Protocol,
        server_url: &str,
        stream_key: Option<&Secret>,
    ) -> Result<Self, PublishError> {
        let tls = match protocol {
            Protocol::Rtmp => false,
            Protocol::Rtmps => true,
            Protocol::Srt | Protocol::Whip | Protocol::Plugin => {
                return Err(PublishError::fatal(StreamFailure::UnsupportedProtocol))
            }
        };
        let invalid = || PublishError::fatal(StreamFailure::InvalidServerUrl);
        let url = server_url.trim();
        if url.is_empty()
            || url.len() > MAX_URL_BYTES
            || url
                .bytes()
                .any(|b| !b.is_ascii() || b.is_ascii_whitespace() || b.is_ascii_control())
            || url.contains('#')
        {
            return Err(invalid());
        }
        let (scheme, rest) = url.split_once("://").ok_or_else(invalid)?;
        if !scheme.eq_ignore_ascii_case(protocol.scheme()) {
            return Err(invalid());
        }
        let authority_end = rest.find(['/', '?']).unwrap_or(rest.len());
        let (authority, path_and_query) = rest.split_at(authority_end);
        let default_port = if tls {
            RTMPS_DEFAULT_PORT
        } else {
            RTMP_DEFAULT_PORT
        };
        let (host, port) = parse_authority(authority, default_port).ok_or_else(invalid)?;
        let (path, query) = match path_and_query.split_once('?') {
            Some((path, query)) => (path, Some(query)),
            None => (path_and_query, None),
        };
        let key = stream_key
            .map(Secret::expose)
            .map(str::trim)
            .filter(|key| !key.is_empty());
        let (app, stream_name) = if let Some(key) = key {
            let mut app = path.trim_matches('/').to_owned();
            if let Some(query) = query {
                app.push('?');
                app.push_str(query);
            }
            (app, Secret::new(key))
        } else {
            // No key: the last path segment is the stream name.
            let (app, last) = path
                .trim_matches('/')
                .rsplit_once('/')
                .ok_or_else(invalid)?;
            let mut name = String::with_capacity(last.len() + query.map_or(0, str::len) + 1);
            name.push_str(last);
            if let Some(query) = query {
                name.push('?');
                name.push_str(query);
            }
            (app.trim_matches('/').to_owned(), Secret::new(name))
        };
        if app.is_empty()
            || app.starts_with('?')
            || app.contains("//")
            || stream_name.is_empty()
            || stream_name.expose().starts_with('?')
        {
            return Err(invalid());
        }
        let tc_url = format!("{}://{authority}/{app}", protocol.scheme());
        Ok(Self {
            tls,
            host,
            port,
            app,
            tc_url,
            stream_name,
        })
    }

    /// Whether the endpoint uses RTMPS.
    #[must_use]
    pub fn is_tls(&self) -> bool {
        self.tls
    }

    /// Host name or IP address, without IPv6 brackets.
    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    /// TCP port.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// `scheme://host:port`, the only part of the endpoint that may be
    /// logged.
    #[must_use]
    pub fn origin(&self) -> Origin<'_> {
        Origin(self)
    }

    /// Application name for the `connect` command. Never log it.
    pub(crate) fn app(&self) -> &str {
        &self.app
    }

    /// `tcUrl` for the `connect` command. Never log it.
    pub(crate) fn tc_url(&self) -> &str {
        &self.tc_url
    }

    /// Stream name for `publish`: the stream key.
    pub(crate) fn stream_name(&self) -> &Secret {
        &self.stream_name
    }
}

impl fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Endpoint")
            .field("origin", &format_args!("{}", self.origin()))
            .finish_non_exhaustive()
    }
}

/// Displays `scheme://host:port` of an [`Endpoint`].
#[derive(Clone, Copy)]
pub struct Origin<'a>(&'a Endpoint);

impl fmt::Display for Origin<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let scheme = if self.0.tls { "rtmps" } else { "rtmp" };
        if self.0.host.contains(':') {
            write!(f, "{scheme}://[{}]:{}", self.0.host, self.0.port)
        } else {
            write!(f, "{scheme}://{}:{}", self.0.host, self.0.port)
        }
    }
}

impl fmt::Debug for Origin<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// Host and port of `host`, `host:port`, `[v6]` or `[v6]:port`.
pub(crate) fn parse_authority(authority: &str, default_port: u16) -> Option<(String, u16)> {
    if authority.contains('@') {
        return None;
    }
    let (host, port) = if let Some(bracketed) = authority.strip_prefix('[') {
        let (host, after) = bracketed.split_once(']')?;
        let valid = host.contains(':')
            && host
                .bytes()
                .all(|b| b.is_ascii_hexdigit() || b == b':' || b == b'.');
        if !valid {
            return None;
        }
        let port = match after {
            "" => None,
            _ => Some(after.strip_prefix(':')?),
        };
        (host, port)
    } else {
        let (host, port) = match authority.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        };
        let valid = host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.' || b == b'_');
        if !valid {
            return None;
        }
        (host, port)
    };
    if host.is_empty() {
        return None;
    }
    let port = match port {
        None => default_port,
        Some(text) => {
            if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            text.parse::<u16>().ok().filter(|&port| port != 0)?
        }
    };
    Some((host.to_owned(), port))
}

#[cfg(test)]
mod tests {
    use openrecord_domain::platform::PLATFORMS;

    use super::*;

    const KEY: &str = "live_123456_abcdefSECRET";

    fn key() -> Secret {
        Secret::new(KEY)
    }

    fn parse(protocol: Protocol, url: &str) -> Endpoint {
        Endpoint::parse(protocol, url, Some(&key())).unwrap()
    }

    fn rejected(protocol: Protocol, url: &str, key: Option<&Secret>) -> StreamFailure {
        let error = Endpoint::parse(protocol, url, key).unwrap_err();
        assert_eq!(
            error.retry,
            openrecord_application::ports::streaming::Retry::Never
        );
        error.failure
    }

    #[test]
    fn twitch_app_url_composes_without_a_double_slash() {
        let endpoint = parse(
            Protocol::Rtmps,
            "rtmps://ingest.global-contribute.live-video.net/app/",
        );
        assert!(endpoint.is_tls());
        assert_eq!(endpoint.host(), "ingest.global-contribute.live-video.net");
        assert_eq!(endpoint.port(), 443);
        assert_eq!(endpoint.app(), "app");
        assert_eq!(
            endpoint.tc_url(),
            "rtmps://ingest.global-contribute.live-video.net/app"
        );
        assert_eq!(endpoint.stream_name().expose(), KEY);
        let composed = format!("{}/{}", endpoint.tc_url(), endpoint.stream_name().expose());
        assert_eq!(
            composed,
            format!("rtmps://ingest.global-contribute.live-video.net/app/{KEY}")
        );
        assert!(!composed["rtmps://".len()..].contains("//"));
    }

    #[test]
    fn a_host_name_may_hold_an_underscore() {
        for (protocol, url) in [
            (Protocol::Rtmp, "rtmp://my_server/live"),
            (Protocol::Rtmps, "rtmps://my_server/live"),
        ] {
            let endpoint = parse(protocol, url);
            assert_eq!((endpoint.host(), endpoint.tc_url()), ("my_server", url));
        }
    }

    #[test]
    fn documented_server_shapes_split_into_app_and_tc_url() {
        let cases = [
            (
                Protocol::Rtmp,
                "rtmp://a.rtmp.youtube.com/live2",
                "a.rtmp.youtube.com",
                1935,
                "live2",
                "rtmp://a.rtmp.youtube.com/live2",
            ),
            (
                Protocol::Rtmp,
                "rtmp://rtmp.mixcloud.com/broadcast",
                "rtmp.mixcloud.com",
                1935,
                "broadcast",
                "rtmp://rtmp.mixcloud.com/broadcast",
            ),
            (
                Protocol::Rtmps,
                "rtmps://live.cloudflare.com:443/live/",
                "live.cloudflare.com",
                443,
                "live",
                "rtmps://live.cloudflare.com:443/live",
            ),
            (
                Protocol::Rtmp,
                "RTMP://127.0.0.1:19350/live/instance",
                "127.0.0.1",
                19350,
                "live/instance",
                "rtmp://127.0.0.1:19350/live/instance",
            ),
            (
                Protocol::Rtmp,
                "rtmp://[::1]:1936/live",
                "::1",
                1936,
                "live",
                "rtmp://[::1]:1936/live",
            ),
            (
                Protocol::Rtmps,
                "rtmps://[2001:db8::7]/app",
                "2001:db8::7",
                443,
                "app",
                "rtmps://[2001:db8::7]/app",
            ),
            (
                Protocol::Rtmp,
                "rtmp://host.example/app?token=abc",
                "host.example",
                1935,
                "app?token=abc",
                "rtmp://host.example/app?token=abc",
            ),
        ];
        for (protocol, url, host, port, app, tc_url) in cases {
            let endpoint = parse(protocol, url);
            assert_eq!(endpoint.host(), host, "{url}");
            assert_eq!(endpoint.port(), port, "{url}");
            assert_eq!(endpoint.app(), app, "{url}");
            assert_eq!(endpoint.tc_url(), tc_url, "{url}");
            assert_eq!(endpoint.stream_name().expose(), KEY, "{url}");
        }
    }

    #[test]
    fn the_key_is_kept_verbatim_with_its_query_suffix() {
        let with_suffix = Secret::new("live_1_abc?bandwidthtest=true");
        let endpoint = Endpoint::parse(
            Protocol::Rtmp,
            "rtmp://ingest.global-contribute.live-video.net/app/",
            Some(&with_suffix),
        )
        .unwrap();
        assert_eq!(
            endpoint.stream_name().expose(),
            "live_1_abc?bandwidthtest=true"
        );
        assert_eq!(endpoint.app(), "app");
    }

    #[test]
    fn without_a_key_the_last_segment_is_the_stream_name() {
        let endpoint =
            Endpoint::parse(Protocol::Rtmp, "rtmp://127.0.0.1/live/my-stream", None).unwrap();
        assert_eq!(endpoint.app(), "live");
        assert_eq!(endpoint.tc_url(), "rtmp://127.0.0.1/live");
        assert_eq!(endpoint.stream_name().expose(), "my-stream");

        let nested = Endpoint::parse(Protocol::Rtmp, "rtmp://h/app/inst/name?x=1", None).unwrap();
        assert_eq!(nested.app(), "app/inst");
        assert_eq!(nested.stream_name().expose(), "name?x=1");

        let blank = Secret::new("   ");
        let endpoint =
            Endpoint::parse(Protocol::Rtmp, "rtmp://h/live/name/", Some(&blank)).unwrap();
        assert_eq!(endpoint.app(), "live");
        assert_eq!(endpoint.stream_name().expose(), "name");
    }

    #[test]
    fn urls_without_an_app_or_a_stream_name_are_rejected() {
        let k = key();
        for url in [
            "rtmp://host",
            "rtmp://host/",
            "rtmp://host//",
            "rtmp://host?x=1",
        ] {
            assert_eq!(
                rejected(Protocol::Rtmp, url, Some(&k)),
                StreamFailure::InvalidServerUrl,
                "{url}"
            );
        }
        for url in ["rtmp://host/live", "rtmp://host/live/", "rtmp://host/"] {
            assert_eq!(
                rejected(Protocol::Rtmp, url, None),
                StreamFailure::InvalidServerUrl,
                "{url}"
            );
        }
    }

    #[test]
    fn malformed_urls_are_rejected() {
        let k = key();
        let cases = [
            (Protocol::Rtmp, "rtmps://host/app"),
            (Protocol::Rtmps, "rtmp://host/app"),
            (Protocol::Rtmp, "host/app"),
            (Protocol::Rtmp, "rtmp:///app"),
            (Protocol::Rtmp, "rtmp://user:pass@host/app"),
            (Protocol::Rtmp, "rtmp://host:0/app"),
            (Protocol::Rtmp, "rtmp://host:65536/app"),
            (Protocol::Rtmp, "rtmp://host:+5/app"),
            (Protocol::Rtmp, "rtmp://host:/app"),
            (Protocol::Rtmp, "rtmp://ho st/app"),
            (Protocol::Rtmp, "rtmp://host/a//b"),
            (Protocol::Rtmp, "rtmp://host/app#frag"),
            (Protocol::Rtmp, "rtmp://[::1/app"),
            (Protocol::Rtmp, "rtmp://[zz]/app"),
            (Protocol::Rtmp, "rtmp://[::1]x/app"),
            (Protocol::Rtmp, "rtmp://h:1:2/app"),
            (Protocol::Rtmp, "rtmp://hôst/app"),
            (Protocol::Rtmp, ""),
        ];
        for (protocol, url) in cases {
            assert_eq!(
                rejected(protocol, url, Some(&k)),
                StreamFailure::InvalidServerUrl,
                "{url}"
            );
        }
        let long = format!("rtmp://host/{}", "a".repeat(MAX_URL_BYTES));
        assert_eq!(
            rejected(Protocol::Rtmp, &long, Some(&k)),
            StreamFailure::InvalidServerUrl
        );
    }

    #[test]
    fn other_protocols_are_unsupported() {
        let k = key();
        assert_eq!(
            rejected(Protocol::Srt, "srt://host:9000", Some(&k)),
            StreamFailure::UnsupportedProtocol
        );
        assert_eq!(
            rejected(Protocol::Whip, "https://host/whip", Some(&k)),
            StreamFailure::UnsupportedProtocol
        );
    }

    #[test]
    fn every_fixed_rtmp_url_of_the_catalog_parses() {
        let mut visited = Vec::new();
        for platform in PLATFORMS {
            for endpoint in platform.ingest {
                if !matches!(endpoint.protocol, Protocol::Rtmp | Protocol::Rtmps)
                    || endpoint.url.is_empty()
                {
                    continue;
                }
                let parsed = Endpoint::parse(endpoint.protocol, endpoint.url, Some(&key()))
                    .unwrap_or_else(|e| panic!("{} {}: {e}", platform.id, endpoint.url));
                let app = parsed.app();
                assert!(!app.is_empty(), "{}", endpoint.url);
                assert!(
                    !app.starts_with('/') && !app.ends_with('/'),
                    "{}",
                    endpoint.url
                );
                let after_scheme = parsed.tc_url().split_once("://").unwrap().1;
                assert!(!after_scheme.contains("//"), "{}", endpoint.url);
                assert_eq!(parsed.stream_name().expose(), KEY);
                visited.push(endpoint.url);
            }
        }
        // The catalog prints fixed RTMP servers for Twitch at least; the
        // loop must not pass by visiting nothing.
        assert!(
            visited.contains(&"rtmps://ingest.global-contribute.live-video.net/app/"),
            "visited {visited:?}"
        );
        assert!(visited.len() >= 2, "visited {visited:?}");
    }

    #[test]
    fn debug_and_origin_show_only_scheme_host_and_port() {
        let endpoint = parse(
            Protocol::Rtmps,
            "rtmps://ingest.global-contribute.live-video.net/app/",
        );
        let debug = format!("{endpoint:?}");
        assert_eq!(
            debug,
            "Endpoint { origin: rtmps://ingest.global-contribute.live-video.net:443, .. }"
        );
        assert!(!debug.contains(KEY));
        assert!(!debug.contains("/app"));
        let v6 = parse(Protocol::Rtmp, "rtmp://[::1]/live");
        assert_eq!(v6.origin().to_string(), "rtmp://[::1]:1935");

        // A key pasted into the path is not printed either.
        let pasted =
            Endpoint::parse(Protocol::Rtmp, &format!("rtmp://h/live/{KEY}"), None).unwrap();
        assert!(!format!("{pasted:?}").contains(KEY));
        assert_eq!(pasted.stream_name().expose(), KEY);
    }
}
