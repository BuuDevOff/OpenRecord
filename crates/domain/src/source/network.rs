//! Network sources (ADR-0304): video read from an address of the network.
//!
//! The address is `http` or `https`: a stream another computer sends, or a
//! file it serves. The domain never opens it. An address can hold a
//! private token, so it is user content: it is never logged, and a name
//! and password in it are refused, since the scenes are exported and
//! shared as plain text.

use std::fmt;

/// Longest address, in bytes.
pub const MAX_NETWORK_ADDRESS_BYTES: usize = 2048;

/// Settings of a network source.
#[derive(Clone, Default, PartialEq, Eq, Hash)]
pub struct NetworkSource {
    /// Where the video is read from, or `None` until one is typed.
    pub address: Option<String>,
}

impl NetworkSource {
    /// The server the address names, with its port when it has one: what
    /// may be shown of the address, whose rest can be private.
    #[must_use]
    pub fn server(&self) -> Option<&str> {
        let rest = self.address.as_deref()?.split_once("://")?.1;
        rest.split(['/', '?', '#']).next()
    }
}

impl fmt::Debug for NetworkSource {
    // The address may hold a token: left out.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NetworkSource")
            .field("address", &self.address.is_some())
            .finish()
    }
}

/// Why an address is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NetworkProblem {
    /// Longer than [`MAX_NETWORK_ADDRESS_BYTES`].
    TooLong,
    /// Does not start with `http://` or `https://`.
    Scheme,
    /// Names no server.
    Host,
    /// Holds a name or a password before the server.
    Credentials,
    /// Holds a space, a control character or one that has to be escaped.
    Character,
}

impl fmt::Display for NetworkProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooLong => "the address is too long",
            Self::Scheme => "the address must start with http:// or https://",
            Self::Host => "the address names no server",
            Self::Credentials => "the address must not hold a name or a password",
            Self::Character => "the address holds a character that is not allowed",
        })
    }
}

/// `address` without the spaces around it, if a network source can read
/// it.
///
/// # Errors
///
/// Why it cannot.
pub fn network_address(address: &str) -> Result<&str, NetworkProblem> {
    let address = address.trim();
    if address.len() > MAX_NETWORK_ADDRESS_BYTES {
        return Err(NetworkProblem::TooLong);
    }
    let after = |scheme: &str| {
        let head = address.get(..scheme.len())?;
        head.eq_ignore_ascii_case(scheme)
            .then(|| &address[scheme.len()..])
    };
    let rest = after("http://")
        .or_else(|| after("https://"))
        .ok_or(NetworkProblem::Scheme)?;
    if !address
        .bytes()
        .all(|byte| byte.is_ascii_graphic() && !b"\"<>\\^`{|}".contains(&byte))
    {
        return Err(NetworkProblem::Character);
    }
    let server = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if server.contains('@') {
        return Err(NetworkProblem::Credentials);
    }
    let host = match server.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => server.split(':').next().unwrap_or_default(),
    };
    if host.is_empty() {
        return Err(NetworkProblem::Host);
    }
    Ok(address)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_names_a_server_over_http() {
        for good in [
            "http://192.168.1.20:8080/live.ts",
            "HTTPS://camera.example/stream?token=abc",
            "http://[::1]:9000/",
            "http://localhost",
        ] {
            assert_eq!(network_address(good), Ok(good));
        }
        assert_eq!(
            network_address("  http://a.example/x \n"),
            Ok("http://a.example/x")
        );
        for (bad, problem) in [
            ("", NetworkProblem::Scheme),
            ("camera.example/live", NetworkProblem::Scheme),
            ("file:///C:/secret.mp4", NetworkProblem::Scheme),
            ("rtmp://a.example/live", NetworkProblem::Scheme),
            ("http://", NetworkProblem::Host),
            ("http://:8080/live", NetworkProblem::Host),
            ("https:///live", NetworkProblem::Host),
            ("http://me:pass@a.example/", NetworkProblem::Credentials),
            ("http://a.example/a b", NetworkProblem::Character),
            ("http://a.example/é", NetworkProblem::Character),
        ] {
            assert_eq!(network_address(bad), Err(problem), "{bad}");
        }
        let long = format!("http://a.example/{}", "a".repeat(2048));
        assert_eq!(network_address(&long), Err(NetworkProblem::TooLong));
    }

    #[test]
    fn a_logged_source_never_shows_its_address() {
        let source = NetworkSource {
            address: Some("http://a.example/?token=secret".into()),
        };
        assert!(!format!("{source:?}").contains("secret"));
        assert_eq!(source.server(), Some("a.example"));
        assert_eq!(NetworkSource::default().server(), None);
    }
}
