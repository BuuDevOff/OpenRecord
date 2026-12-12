//! Streaming port.

use async_trait::async_trait;

use crate::errors::ApplicationError;

/// Streaming adapter port.
#[async_trait]
pub trait StreamingPort: Send + Sync {
    /// Return provider ids the adapter supports (e.g. "twitch", "youtube").
    async fn supported_providers(&self) -> Result<Vec<String>, ApplicationError>;
}
