//! What an SRT server address may ask for besides the server: the options
//! of `srt://host:port?option=value` (ADR-0312).
//!
//! The names and units are those of libsrt's `srt-live-transmit`
//! (<https://github.com/Haivision/srt/blob/master/docs/apps/srt-live-transmit.md>),
//! so `latency` is in milliseconds. The passphrase and the stream ID are
//! secrets with fields of their own and are refused here. An option that
//! changes nothing for a live caller, such as `transtype=live`, is
//! accepted, and one this list does not know is ignored, as other callers
//! do.

use std::fmt;

/// Shortest latency offered, in milliseconds.
pub const MIN_LATENCY_MS: u32 = 20;
/// Longest latency offered, in milliseconds.
pub const MAX_LATENCY_MS: u32 = 8_000;
/// The latency of an address that names none: libsrt's own.
pub const DEFAULT_LATENCY_MS: u32 = 120;

/// The AES key an encrypted stream uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SrtKeyLength {
    /// 128 bits.
    Aes128,
    /// 192 bits.
    Aes192,
    /// 256 bits.
    Aes256,
}

/// The options of an SRT address.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SrtOptions {
    /// How long the receiver holds the stream back so lost packets can be
    /// sent again. `None` when the address does not say.
    pub latency_ms: Option<u32>,
    /// The length of the encryption key. `None` leaves it to the server.
    pub key_length: Option<SrtKeyLength>,
}

/// Why the options of an address were refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SrtOptionProblem {
    /// The address has no port, which SRT has no default for, or it has a
    /// path, which SRT has no use for.
    Server,
    /// The latency is not a whole number of milliseconds in range.
    Latency,
    /// The key length is not 16, 24 or 32 bytes.
    KeyLength,
    /// The address asks to wait for the server or to meet it, or for file
    /// transfer: Open Record only calls, and only streams live.
    Mode,
    /// The address carries a passphrase or a stream ID.
    Secret,
}

impl fmt::Display for SrtOptionProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Server => "the SRT address is not srt://host:port",
            Self::Latency => "the SRT latency is not a number of milliseconds from 20 to 8000",
            Self::KeyLength => "the SRT key length is not 16, 24 or 32",
            Self::Mode => "the SRT address asks for another mode than a live caller",
            Self::Secret => "the SRT address carries a passphrase or a stream ID",
        })
    }
}

/// The name an option goes by.
fn is(name: &str, expected: &str) -> bool {
    name.eq_ignore_ascii_case(expected)
}

/// `value` as a latency in range.
#[must_use]
pub fn parse_latency(value: &str) -> Option<u32> {
    // `parse` alone would take a leading plus sign.
    if !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let latency = value.parse().ok()?;
    (MIN_LATENCY_MS..=MAX_LATENCY_MS)
        .contains(&latency)
        .then_some(latency)
}

/// Whether `address` is `scheme://host:port`, with nothing after it but a
/// lone slash.
fn is_host_and_port(address: &str) -> bool {
    let server = address
        .split_once("://")
        .map_or(address, |(_, server)| server);
    let server = server.strip_suffix('/').unwrap_or(server);
    // An IPv6 address keeps its own colons between brackets.
    server
        .rsplit_once(':')
        .is_some_and(|(_, port)| !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit()))
}

impl SrtOptions {
    /// The options of `url`, an SRT server address checked to be a URL
    /// with a host: here it must also have a port and no path. Without a
    /// query, or with an empty one, there are none.
    pub fn of_url(url: &str) -> Result<Self, SrtOptionProblem> {
        let (address, query) = url.split_once('?').unwrap_or((url, ""));
        if !is_host_and_port(address) {
            return Err(SrtOptionProblem::Server);
        }
        let mut options = Self::default();
        for option in query.split('&').filter(|option| !option.is_empty()) {
            let (name, value) = option.split_once('=').unwrap_or((option, ""));
            if is(name, "latency") {
                options.latency_ms = Some(parse_latency(value).ok_or(SrtOptionProblem::Latency)?);
            } else if is(name, "pbkeylen") {
                options.key_length = match value {
                    "0" => None,
                    "16" => Some(SrtKeyLength::Aes128),
                    "24" => Some(SrtKeyLength::Aes192),
                    "32" => Some(SrtKeyLength::Aes256),
                    _ => return Err(SrtOptionProblem::KeyLength),
                };
            } else if is(name, "passphrase") || is(name, "streamid") {
                return Err(SrtOptionProblem::Secret);
            } else if (is(name, "mode") && !is(value, "caller"))
                || (is(name, "transtype") && !is(value, "live"))
            {
                return Err(SrtOptionProblem::Mode);
            }
        }
        Ok(options)
    }
}

/// `url` split into the address without its latency, and the value of the
/// latency as written, if there is one.
#[must_use]
pub fn split_latency(url: &str) -> (String, Option<&str>) {
    let Some((address, query)) = url.split_once('?') else {
        return (url.to_owned(), None);
    };
    let mut latency = None;
    let mut kept: Vec<&str> = Vec::new();
    for option in query.split('&') {
        match option.split_once('=') {
            Some((name, value)) if is(name, "latency") => latency = Some(value),
            _ => kept.push(option),
        }
    }
    if latency.is_none() {
        return (url.to_owned(), None);
    }
    let address = if kept.is_empty() {
        address.to_owned()
    } else {
        format!("{address}?{}", kept.join("&"))
    };
    (address, latency)
}

/// `url` asking for `latency_ms` in place of any latency it asked for.
#[must_use]
pub fn with_latency(url: &str, latency_ms: u32) -> String {
    let (address, _) = split_latency(url);
    let separator = if address.contains('?') { '&' } else { '?' };
    format!("{address}{separator}latency={latency_ms}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_without_options_asks_for_nothing() {
        for url in [
            "srt://ingest.example:9000",
            "srt://ingest.example:9000?",
            "srt://ingest.example:9000/?",
        ] {
            assert_eq!(SrtOptions::of_url(url), Ok(SrtOptions::default()));
        }
    }

    #[test]
    fn options_are_read_in_libsrts_names_and_units() {
        assert_eq!(
            SrtOptions::of_url(
                "srt://h:1?mode=caller&LATENCY=350&transtype=live&pbkeylen=32&pkt_size=1316"
            ),
            Ok(SrtOptions {
                latency_ms: Some(350),
                key_length: Some(SrtKeyLength::Aes256),
            })
        );
        for (value, length) in [
            ("0", None),
            ("16", Some(SrtKeyLength::Aes128)),
            ("24", Some(SrtKeyLength::Aes192)),
        ] {
            let options = SrtOptions::of_url(&format!("srt://h:1?pbkeylen={value}")).unwrap();
            assert_eq!(options.key_length, length);
        }
    }

    #[test]
    fn what_a_live_caller_cannot_do_is_refused() {
        for (query, problem) in [
            // Microseconds, as FFmpeg and OBS write them.
            ("latency=200000", SrtOptionProblem::Latency),
            ("latency=19", SrtOptionProblem::Latency),
            ("latency=8001", SrtOptionProblem::Latency),
            ("latency=+200", SrtOptionProblem::Latency),
            ("latency=", SrtOptionProblem::Latency),
            ("latency", SrtOptionProblem::Latency),
            ("pbkeylen=20", SrtOptionProblem::KeyLength),
            ("mode=listener", SrtOptionProblem::Mode),
            ("mode=rendezvous", SrtOptionProblem::Mode),
            ("transtype=file", SrtOptionProblem::Mode),
            ("passphrase=0123456789", SrtOptionProblem::Secret),
            ("latency=100&StreamID=abc", SrtOptionProblem::Secret),
        ] {
            let result = SrtOptions::of_url(&format!("srt://h:1?{query}"));
            assert_eq!(result, Err(problem), "{query}");
            assert!(!problem.to_string().contains("0123456789"));
        }
        assert_eq!(parse_latency("20"), Some(20));
        assert_eq!(parse_latency("8000"), Some(8_000));
    }

    #[test]
    fn an_address_needs_a_port_and_has_no_path() {
        for url in [
            "srt://h",
            "srt://h/",
            "srt://h:",
            "srt://h?latency=200",
            "srt://[2001:db8::1]",
            "srt://h:1/app",
            "srt://h:1//",
        ] {
            assert_eq!(
                SrtOptions::of_url(url),
                Err(SrtOptionProblem::Server),
                "{url}"
            );
        }
        for url in ["srt://h:1", "srt://h:1/", "srt://[2001:db8::1]:9000/?"] {
            assert_eq!(SrtOptions::of_url(url), Ok(SrtOptions::default()), "{url}");
        }
    }

    #[test]
    fn the_latency_is_taken_out_of_an_address_and_put_back() {
        let bare = "srt://h:1";
        assert_eq!(split_latency(bare), (bare.to_owned(), None));
        assert_eq!(with_latency(bare, 200), "srt://h:1?latency=200");
        assert_eq!(
            split_latency("srt://h:1?latency=200"),
            (bare.to_owned(), Some("200"))
        );
        let more = "srt://h:1?pbkeylen=16&latency=200&transtype=live";
        assert_eq!(
            split_latency(more),
            (
                "srt://h:1?pbkeylen=16&transtype=live".to_owned(),
                Some("200")
            )
        );
        assert_eq!(
            with_latency(more, 80),
            "srt://h:1?pbkeylen=16&transtype=live&latency=80"
        );
        // An address without one comes back as it was.
        let odd = "srt://h:1?&x";
        assert_eq!(split_latency(odd), (odd.to_owned(), None));
    }
}
