//! Storage port.
//!
//! Settings, credential store and recording library persistence. The
//! application layer must never read raw filesystem or credential APIs
//! directly; it goes through this port.

use async_trait::async_trait;

use crate::errors::ApplicationError;

/// Storage adapter port.
#[async_trait]
pub trait StoragePort: Send + Sync {
    /// Load a settings blob by key; `Ok(None)` if the key is unset.
    async fn load(&self, key: &str) -> Result<Option<Vec<u8>>, ApplicationError>;

    /// Store a settings blob by key with an atomic write.
    async fn store(&self, key: &str, value: &[u8]) -> Result<(), ApplicationError>;
}
