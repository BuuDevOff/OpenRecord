//! Where an SRT stream goes and what it is encrypted with.

use std::fmt;
use std::time::Duration;

use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::streaming::{PublishError, StreamFailure};
use openrecord_domain::stream::srt::{SrtKeyLength, SrtOptions, DEFAULT_LATENCY_MS};
use srt_protocol::options::{KeySize, Passphrase};

use crate::endpoint::parse_authority;

/// Longest server URL, in bytes: the destination service's own bound.
const MAX_URL_BYTES: usize = 2048;
/// Longest stream ID, in bytes (libsrt's `SRTO_STREAMID`).
const MAX_STREAM_ID_BYTES: usize = 512;

/// The server, stream ID and encryption of one destination. Its `Debug`
/// output shows the server only.
pub(super) struct SrtAddress {
    pub host: String,
    pub port: u16,
    pub latency: Duration,
    pub key_size: KeySize,
    pub stream_id: Option<Secret>,
    pub passphrase: Option<Passphrase>,
}

impl SrtAddress {
    /// Check `server_url` (`srt://host:port[?options]`), and attach the
    /// stream ID kept as the stream key and the passphrase. The options
    /// are [`SrtOptions`]. Nothing here is worth trying twice.
    pub(super) fn new(
        server_url: &str,
        stream_id: Option<&Secret>,
        passphrase: Option<&Secret>,
    ) -> Result<Self, PublishError> {
        let invalid = || PublishError::fatal(StreamFailure::InvalidServerUrl);
        let unusable = || PublishError::fatal(StreamFailure::NotConfigured);
        let url = server_url.trim();
        if url.len() > MAX_URL_BYTES || !url.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err(invalid());
        }
        let (scheme, rest) = url.split_once("://").ok_or_else(invalid)?;
        if !scheme.eq_ignore_ascii_case("srt") {
            return Err(invalid());
        }
        let end = rest.find(['/', '?']).unwrap_or(rest.len());
        let (authority, tail) = rest.split_at(end);
        // SRT has no default port, and no path: only a lone slash.
        let (host, port) = parse_authority(authority, 0)
            .filter(|(_, port)| *port != 0)
            .ok_or_else(invalid)?;
        let path = tail.split('?').next().unwrap_or_default();
        if !matches!(path, "" | "/") || tail.contains('#') {
            return Err(invalid());
        }
        let options = SrtOptions::of_url(url).map_err(|_| invalid())?;
        let latency = options.latency_ms.unwrap_or(DEFAULT_LATENCY_MS);

        let stream_id = stream_id
            .map(|id| Secret::new(id.expose().trim()))
            .filter(|id| !id.is_empty());
        if stream_id
            .as_ref()
            .is_some_and(|id| id.expose().len() > MAX_STREAM_ID_BYTES)
        {
            return Err(unusable());
        }
        let passphrase = passphrase
            .map(|value| Passphrase::try_from(value.expose().to_owned()))
            .transpose()
            .map_err(|_| unusable())?;
        Ok(Self {
            host,
            port,
            latency: Duration::from_millis(latency.into()),
            key_size: match options.key_length {
                None => KeySize::Unspecified,
                Some(SrtKeyLength::Aes128) => KeySize::AES128,
                Some(SrtKeyLength::Aes192) => KeySize::AES192,
                Some(SrtKeyLength::Aes256) => KeySize::AES256,
            },
            stream_id,
            passphrase,
        })
    }
}

/// `srt://host:port`, the only part that may be logged.
impl fmt::Display for SrtAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.host.contains(':') {
            write!(f, "srt://[{}]:{}", self.host, self.port)
        } else {
            write!(f, "srt://{}:{}", self.host, self.port)
        }
    }
}

impl fmt::Debug for SrtAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SrtAddress")
            .field("server", &format_args!("{self}"))
            .field("latency", &self.latency)
            .field("encrypted", &self.passphrase.is_some())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn address(url: &str) -> Result<SrtAddress, PublishError> {
        SrtAddress::new(url, None, None)
    }

    #[test]
    fn a_server_is_a_host_a_port_and_options() {
        let plain = address(" SRT://ingest.example:9000 ").unwrap();
        assert_eq!((plain.host.as_str(), plain.port), ("ingest.example", 9000));
        assert_eq!(plain.latency, Duration::from_millis(120));
        assert_eq!(plain.key_size, KeySize::Unspecified);
        assert!(plain.stream_id.is_none() && plain.passphrase.is_none());
        assert_eq!(address("srt://my_server:9000").unwrap().host, "my_server");

        let asked = address("srt://[2001:db8::1]:9000/?latency=400&pbkeylen=32").unwrap();
        assert_eq!(asked.to_string(), "srt://[2001:db8::1]:9000");
        assert_eq!(asked.latency, Duration::from_millis(400));
        assert_eq!(asked.key_size, KeySize::AES256);
    }

    #[test]
    fn other_addresses_are_refused_for_good() {
        for url in [
            "",
            "ingest.example:9000",
            "rtmp://ingest.example:9000",
            "srt://ingest.example",
            "srt://:9000",
            "srt://ingest.example:0",
            "srt://user@ingest.example:9000",
            "srt://ingest.example:9000/app",
            "srt://ingest.example:9000#x",
            "srt://ingest.example:9000?latency=200000",
            "srt://ingest.example:9000?passphrase=0123456789",
            "srt://ingest.example:9000?streamid=x",
            "srt://ingest.example:9000?mode=rendezvous",
            "srt://ingest.example:90 00",
        ] {
            assert_eq!(
                address(url).unwrap_err(),
                PublishError::fatal(StreamFailure::InvalidServerUrl),
                "{url}"
            );
        }
    }

    #[test]
    fn secrets_are_checked_and_never_printed() {
        let server = "srt://ingest.example:9000";
        let full = SrtAddress::new(
            server,
            Some(&Secret::new(" publish:SECRET-ID ")),
            Some(&Secret::new("SECRET-PASSPHRASE")),
        )
        .unwrap();
        assert_eq!(
            full.stream_id.as_ref().unwrap().expose(),
            "publish:SECRET-ID"
        );
        assert!(full.passphrase.is_some());
        for text in [format!("{full:?}"), format!("{full}")] {
            assert!(!text.contains("SECRET"), "{text}");
        }
        assert!(format!("{full:?}").contains("encrypted: true"));

        let unusable = Err(PublishError::fatal(StreamFailure::NotConfigured));
        let long = Secret::new("x".repeat(513));
        assert_eq!(
            SrtAddress::new(server, Some(&long), None).map(|_| ()),
            unusable
        );
        for length in [9, 80] {
            let passphrase = Secret::new("p".repeat(length));
            let result = SrtAddress::new(server, None, Some(&passphrase));
            assert_eq!(result.map(|_| ()), unusable, "{length} bytes");
        }
        // A key of spaces is none.
        let blank = SrtAddress::new(server, Some(&Secret::new("  ")), None).unwrap();
        assert!(blank.stream_id.is_none());
    }
}
