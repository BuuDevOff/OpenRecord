//! The HTTP client of both adapters.

use std::sync::Arc;
use std::time::Duration;

use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::Agent;

/// The user agent GitHub requires. It names the program, not its version
/// or the user.
const USER_AGENT: &str = "OpenRecord-update-check";

/// A client that follows up to five redirects (release files are served
/// from another host), verifies servers with the operating system's trust
/// store, and gives up after `total`.
///
/// `https_only` is false only for the tests, which serve plain HTTP on the
/// loopback interface.
///
/// The *ring* provider is deprecated in rustls because it has no
/// post-quantum key exchange; it is used as for RTMPS (see
/// `openrecord-streaming`'s `tls.rs`, ADR-0023): it builds with a C
/// compiler alone on every CI system.
#[allow(deprecated)]
pub(crate) fn agent(total: Duration, https_only: bool) -> Agent {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .build();
    let config = Agent::config_builder()
        .tls_config(tls)
        .https_only(https_only)
        .user_agent(USER_AGENT)
        .max_redirects(5)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_global(Some(total))
        .build();
    Agent::new_with_config(config)
}
