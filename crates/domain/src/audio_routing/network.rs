//! Sound served on the network, as an input of the routing (TASK.md 6.1x,
//! ADR-0323).

use std::fmt;

use thiserror::Error;

/// The address of a live sound another computer, or a program of this
/// one, serves over HTTP.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct NetworkSource {
    address: String,
}

impl fmt::Debug for NetworkSource {
    // An address of the user's network: left out, so a log cannot leak
    // it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NetworkSource").finish_non_exhaustive()
    }
}

/// Why an address cannot be listened to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum NetworkSourceError {
    /// Another protocol than plain HTTP.
    #[error("only http:// addresses are listened to")]
    Protocol,
    /// It holds a user name or a password, which would be saved with the
    /// routing.
    #[error("an address with a user name or a password is not kept")]
    Password,
    /// It is not an address.
    #[error("not an http:// address of a computer")]
    Address,
}

/// The protocol listened to.
const SCHEME: &str = "http://";

impl NetworkSource {
    /// Longest address, in bytes.
    pub const MAX_ADDRESS: usize = 512;

    /// The source at the address the user typed; one without a protocol
    /// is read as `http://`.
    ///
    /// # Errors
    ///
    /// Why the address cannot be listened to.
    pub fn parse(typed: &str) -> Result<Self, NetworkSourceError> {
        let typed = typed.trim();
        let rest = match typed.split_once("://") {
            Some((scheme, rest)) if scheme.eq_ignore_ascii_case("http") => rest,
            Some(_) => return Err(NetworkSourceError::Protocol),
            None => typed,
        };
        let source = Self {
            address: format!("{SCHEME}{rest}"),
        };
        source.check().map(|()| source)
    }

    /// The first thing wrong with the address.
    fn check(&self) -> Result<(), NetworkSourceError> {
        let plain = self.address.bytes().all(|b| b.is_ascii_graphic());
        if !plain || self.address.len() > Self::MAX_ADDRESS || self.address.contains('#') {
            return Err(NetworkSourceError::Address);
        }
        if self.authority().contains('@') {
            return Err(NetworkSourceError::Password);
        }
        self.server().map(|_| ()).ok_or(NetworkSourceError::Address)
    }

    /// The address, as `http://host:port/path`.
    #[must_use]
    pub fn address(&self) -> &str {
        &self.address
    }

    /// The host and the port as written, which a request names.
    #[must_use]
    pub fn authority(&self) -> &str {
        let rest = &self.address[SCHEME.len()..];
        &rest[..rest.find(['/', '?']).unwrap_or(rest.len())]
    }

    /// What is asked of the server.
    #[must_use]
    pub fn path(&self) -> String {
        let path = &self.address[SCHEME.len() + self.authority().len()..];
        if path.starts_with('/') {
            path.to_owned()
        } else {
            format!("/{path}")
        }
    }

    /// The host, without the brackets of an IPv6 address, and the port,
    /// 80 when the address names none.
    fn server(&self) -> Option<(&str, u16)> {
        let authority = self.authority();
        let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
            let (host, port) = rest.split_once(']')?;
            host.parse::<std::net::Ipv6Addr>().ok()?;
            let port = if port.is_empty() {
                "80"
            } else {
                port.strip_prefix(':')?
            };
            (host, port)
        } else {
            authority.split_once(':').unwrap_or((authority, "80"))
        };
        let named = host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._:".contains(&b));
        let port = port.parse().ok().filter(|port| *port > 0)?;
        (named && !host.is_empty()).then_some((host, port))
    }

    /// The host asked.
    #[must_use]
    pub fn host(&self) -> &str {
        self.server().map_or("", |(host, _)| host)
    }

    /// The port asked.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.server().map_or(80, |(_, port)| port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_names_its_server_and_what_is_asked_of_it() {
        for (typed, address, host, port, path) in [
            (
                " http://192.0.2.7:8000/live.wav ",
                "http://192.0.2.7:8000/live.wav",
                "192.0.2.7",
                8_000,
                "/live.wav",
            ),
            ("HTTP://desk", "http://desk", "desk", 80, "/"),
            (
                "desk.local:8000?mix=1",
                "http://desk.local:8000?mix=1",
                "desk.local",
                8_000,
                "/?mix=1",
            ),
            (
                "[fd00::7]:81/a",
                "http://[fd00::7]:81/a",
                "fd00::7",
                81,
                "/a",
            ),
            ("[::1]", "http://[::1]", "::1", 80, "/"),
        ] {
            let source = NetworkSource::parse(typed).unwrap_or_else(|e| panic!("{typed}: {e}"));
            assert_eq!(source.address(), address);
            assert_eq!((source.host(), source.port()), (host, port), "{typed}");
            assert_eq!(source.path(), path, "{typed}");
            // What is saved reads back the same.
            assert_eq!(NetworkSource::parse(source.address()), Ok(source));
        }
    }

    #[test]
    fn what_is_no_address_says_why() {
        for (typed, why) in [
            ("https://desk/live.wav", NetworkSourceError::Protocol),
            ("rtsp://desk", NetworkSourceError::Protocol),
            ("file:///C:/a.wav", NetworkSourceError::Protocol),
            ("http://me:secret@desk/", NetworkSourceError::Password),
            ("", NetworkSourceError::Address),
            ("http://", NetworkSourceError::Address),
            ("http:///live.wav", NetworkSourceError::Address),
            ("desk:0", NetworkSourceError::Address),
            ("desk:65536", NetworkSourceError::Address),
            ("desk:", NetworkSourceError::Address),
            ("[fd00::7", NetworkSourceError::Address),
            ("[desk]", NetworkSourceError::Address),
            ("[::1]x", NetworkSourceError::Address),
            ("a desk", NetworkSourceError::Address),
            ("desk/\r\nHost: other", NetworkSourceError::Address),
            ("desk/#part", NetworkSourceError::Address),
            ("bureau-é", NetworkSourceError::Address),
        ] {
            assert_eq!(NetworkSource::parse(typed), Err(why), "{typed}");
        }
        let long = format!("desk/{}", "a".repeat(NetworkSource::MAX_ADDRESS));
        assert_eq!(
            NetworkSource::parse(&long),
            Err(NetworkSourceError::Address)
        );
    }

    #[test]
    fn a_log_of_a_source_does_not_name_the_server() {
        let source = NetworkSource::parse("192.0.2.7:8000").unwrap();
        assert!(!format!("{source:?}").contains("192"));
    }
}
