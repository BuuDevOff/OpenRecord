//! Domain-level errors.
//!
//! These errors describe *domain* rule violations. Infrastructure, I/O and
//! platform errors must be mapped to [`DomainError`] by adapters when they
//! cross the hexagonal boundary.

use thiserror::Error;

/// Errors raised by the domain layer.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DomainError {
    /// The referenced entity does not exist.
    #[error("entity not found: {0}")]
    NotFound(String),

    /// A domain invariant was violated.
    #[error("invariant violated: {0}")]
    InvariantViolated(String),

    /// The entity is in a state that does not allow the requested action.
    #[error("invalid state transition: {0}")]
    InvalidStateTransition(String),
}
