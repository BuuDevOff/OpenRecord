//! Application-level errors.

use openrecord_domain::DomainError;
use thiserror::Error;

/// Errors raised by application services. Adapters map their infrastructure
/// errors into these variants.
#[derive(Debug, Error)]
pub enum ApplicationError {
    /// A domain rule was violated.
    #[error(transparent)]
    Domain(#[from] DomainError),

    /// An adapter failed to satisfy a port contract.
    #[error("adapter failure: {0}")]
    Adapter(String),

    /// The operation was cancelled.
    #[error("operation cancelled")]
    Cancelled,

    /// A port is not yet implemented on this platform.
    #[error("not implemented on this platform: {0}")]
    NotImplemented(&'static str),
}
