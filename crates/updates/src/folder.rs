//! The files of one HTTPS folder, read one at a time (ADR-0320): the
//! plugin registry the user's trust file names, here because this crate
//! already has the HTTPS client, as for the sign-in.
//!
//! A file is read by its path under the folder's address only. No redirect
//! is followed, so the address the user trusts is the one that answers; no
//! cookie, no token and no version is sent; and reading stops past the
//! size asked for, whatever the server says of the length. Addresses are
//! never logged.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::Agent;

/// The user agent: the program's name, not its version or the user.
const USER_AGENT: &str = "OpenRecord";

/// How long one file may take: the largest of a package on a slow line.
const TOTAL: Duration = Duration::from_secs(600);

/// Why a file was not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FolderError {
    /// No answer, no secure connection, or a connection that broke.
    Network,
    /// The server answered with something other than the file.
    Refused,
    /// The file is larger than asked for.
    TooLarge,
    /// The file could not be written on this computer.
    Storage,
}

impl fmt::Display for FolderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Network => "the server could not be reached",
            Self::Refused => "the server did not give the file",
            Self::TooLarge => "the file is larger than expected",
            Self::Storage => "the file could not be written",
        })
    }
}

impl std::error::Error for FolderError {}

/// One folder of a web server.
pub struct HttpsFolder {
    agent: Agent,
    /// The address, ending with `/`.
    base: String,
}

impl fmt::Debug for HttpsFolder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpsFolder").finish_non_exhaustive()
    }
}

impl HttpsFolder {
    /// The folder at `address`, an `https` address. Connects to nothing.
    #[must_use]
    pub fn new(address: &str) -> Self {
        Self::at(address, true)
    }

    pub(crate) fn at(address: &str, https_only: bool) -> Self {
        Self::within(address, https_only, TOTAL)
    }

    /// [`Self::at`], where a file may take `total` at most.
    pub(crate) fn within(address: &str, https_only: bool, total: Duration) -> Self {
        Self {
            agent: agent(https_only, total),
            base: format!("{}/", address.trim_end_matches('/')),
        }
    }

    /// The file at `path` under the folder, percent-encoded, of at most
    /// `most` bytes. Blocks: call it off the UI thread.
    ///
    /// # Errors
    ///
    /// See [`FolderError`].
    pub fn read(&self, path: &str, most: u64) -> Result<Vec<u8>, FolderError> {
        let mut response = self
            .agent
            .get(format!("{}{path}", self.base))
            .call()
            .map_err(|_| FolderError::Network)?;
        if response.status().as_u16() != 200 {
            return Err(FolderError::Refused);
        }
        // One byte more than asked for tells a file of exactly that size
        // from a longer one.
        let body = response
            .body_mut()
            .with_config()
            .limit(most.saturating_add(1))
            .read_to_vec()
            .map_err(|error| match error {
                ureq::Error::BodyExceedsLimit(_) => FolderError::TooLarge,
                _ => FolderError::Network,
            })?;
        if u64::try_from(body.len()).unwrap_or(u64::MAX) > most {
            return Err(FolderError::TooLarge);
        }
        Ok(body)
    }
}

/// The agent: rustls with the *ring* provider and the platform verifier,
/// as for the update check (ADR-0036), no redirects, error statuses
/// returned as answers.
#[allow(deprecated)]
fn agent(https_only: bool, total: Duration) -> Agent {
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
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_global(Some(total))
        .build();
    Agent::new_with_config(config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_server::{Reply, TestServer};

    #[test]
    fn a_file_is_read_under_the_address_within_its_size() {
        let server = TestServer::start(vec![
            Reply::ok("/registry/index.json", b"12345"),
            Reply::redirect("/registry/moved", "/registry/index.json"),
        ]);
        for address in [server.url("/registry"), server.url("/registry/")] {
            let folder = HttpsFolder::at(&address, false);
            assert_eq!(folder.read("index.json", 5), Ok(b"12345".to_vec()));
            assert_eq!(folder.read("index.json", 4), Err(FolderError::TooLarge));
            assert_eq!(folder.read("missing", 5), Err(FolderError::Refused));
            assert_eq!(
                folder.read("moved", 5),
                Err(FolderError::Refused),
                "no redirect is followed"
            );
        }
        for request in server.requests() {
            assert!(!request.to_ascii_lowercase().contains("cookie"));
        }
    }

    #[test]
    fn plain_http_is_refused_outside_the_tests() {
        let server = TestServer::start(vec![Reply::ok("/index.json", b"1")]);
        let folder = HttpsFolder::new(&server.url(""));
        assert_eq!(folder.read("index.json", 1), Err(FolderError::Network));
        assert!(server.requests().is_empty(), "nothing was sent");
    }
}
