//! OAuth 2.0 adapters for the platform sign-in (ADR-0189).
//!
//! They sit in this crate because it already holds the HTTPS client
//! (ureq on rustls with the operating system's trust store), *ring* and
//! serde_json; nothing here shares state with the update check.
//!
//! - [`HttpOAuthTransport`] posts to a platform's token and revocation
//!   endpoints.
//! - [`LoopbackRedirectListener`] receives the browser's callback on
//!   `127.0.0.1`.
//! - [`HttpRegisteredClients`] reads the app's client identifiers from
//!   its server (ADR-0379).
//! - [`RingOAuthEntropy`] draws the PKCE verifier and the state from the
//!   system's random source and hashes the verifier.
//!
//! No token, code, state or server text reaches a log or an error.

mod entropy;
mod listener;
mod pages;
mod registered;
mod transport;

#[cfg(test)]
mod fake_server;
#[cfg(test)]
mod fuzz_tests;
#[cfg(test)]
mod tests;

pub use entropy::RingOAuthEntropy;
pub use listener::LoopbackRedirectListener;
pub use registered::HttpRegisteredClients;
pub(crate) use transport::https_agent;
pub use transport::HttpOAuthTransport;
