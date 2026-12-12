//! TLS for RTMPS (ADR-0023).
//!
//! rustls with the *ring* provider passed explicitly, and the operating
//! system's verifier through `rustls-platform-verifier` (Windows
//! CryptoAPI, macOS Security.framework, the system bundle plus webpki on
//! Linux; <https://github.com/rustls/rustls-platform-verifier>).
//! Certificate validation is always on: [`TlsTrust`] only chooses the
//! trust anchors, and there is no option that turns verification off.

use std::fmt;
use std::sync::Arc;

use openrecord_application::ports::streaming::{PublishError, StreamFailure};
use rustls::{ClientConfig, RootCertStore};
use rustls_platform_verifier::BuilderVerifierExt;

/// Which certificate authorities an RTMPS server certificate must chain
/// to.
#[derive(Clone, Default)]
pub enum TlsTrust {
    /// The operating system's trust store, with its revocation checks.
    #[default]
    Platform,
    /// Only these roots, verified by rustls' own WebPKI verifier. Meant
    /// for tests and private servers with their own authority.
    Roots(Arc<RootCertStore>),
}

impl fmt::Debug for TlsTrust {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Platform => f.write_str("Platform"),
            Self::Roots(roots) => write!(f, "Roots({} anchors)", roots.len()),
        }
    }
}

/// The client configuration for `trust`.
///
/// The *ring* provider is deprecated in rustls since 0.23.48 because it
/// has no post-quantum key exchange. It is used anyway, in this one
/// function: classical ECDHE is enough for RTMPS ingest, and *ring*
/// builds with a C compiler alone on every CI system, while aws-lc-rs
/// needs NASM on Windows (ADR-0023). Switch providers if rustls removes
/// *ring* or post-quantum key exchange becomes a requirement.
#[allow(deprecated)]
pub(crate) fn client_config(trust: &TlsTrust) -> Result<Arc<ClientConfig>, PublishError> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let builder = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|_| PublishError::fatal(StreamFailure::Tls))?;
    let config = match trust {
        TlsTrust::Platform => builder
            .with_platform_verifier()
            .map_err(|_| PublishError::fatal(StreamFailure::Tls))?
            .with_no_client_auth(),
        TlsTrust::Roots(roots) => builder
            .with_root_certificates(Arc::clone(roots))
            .with_no_client_auth(),
    };
    Ok(Arc::new(config))
}

/// The failure behind a rustls error. Certificate problems are never
/// retried and never fall back to plain RTMP.
pub(crate) fn classify(error: &rustls::Error) -> PublishError {
    match error {
        rustls::Error::InvalidCertificate(_)
        | rustls::Error::InvalidCertRevocationList(_)
        | rustls::Error::NoCertificatesPresented => PublishError::fatal(StreamFailure::Certificate),
        rustls::Error::PeerIncompatible(_)
        | rustls::Error::AlertReceived(_)
        | rustls::Error::UnsupportedNameType => PublishError::fatal(StreamFailure::Tls),
        _ => PublishError::retryable(StreamFailure::Tls),
    }
}

#[cfg(test)]
mod tests {
    use rustls::{AlertDescription, CertificateError};

    use super::*;

    #[test]
    fn both_trust_modes_build_a_configuration() {
        assert!(client_config(&TlsTrust::Roots(Arc::new(RootCertStore::empty()))).is_ok());
        // The platform verifier is built lazily by rustls-platform-verifier;
        // building the configuration needs no network.
        assert!(client_config(&TlsTrust::Platform).is_ok());
    }

    #[test]
    fn certificate_errors_are_fatal() {
        for error in [
            rustls::Error::InvalidCertificate(CertificateError::UnknownIssuer),
            rustls::Error::InvalidCertificate(CertificateError::NotValidForName),
            rustls::Error::InvalidCertificate(CertificateError::Expired),
            rustls::Error::NoCertificatesPresented,
        ] {
            assert_eq!(
                classify(&error),
                PublishError::fatal(StreamFailure::Certificate)
            );
        }
        assert_eq!(
            classify(&rustls::Error::AlertReceived(
                AlertDescription::HandshakeFailure
            )),
            PublishError::fatal(StreamFailure::Tls)
        );
        assert_eq!(
            classify(&rustls::Error::DecryptError),
            PublishError::retryable(StreamFailure::Tls)
        );
    }

    #[test]
    fn debug_lists_no_certificate_data() {
        assert_eq!(format!("{:?}", TlsTrust::Platform), "Platform");
        assert_eq!(
            format!("{:?}", TlsTrust::Roots(Arc::new(RootCertStore::empty()))),
            "Roots(0 anchors)"
        );
    }
}
