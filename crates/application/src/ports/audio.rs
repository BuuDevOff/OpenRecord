//! Audio engine port.

use async_trait::async_trait;

use crate::errors::ApplicationError;

/// Audio engine adapter port.
#[async_trait]
pub trait AudioPort: Send + Sync {
    /// Enumerate audio input and output devices.
    async fn enumerate_devices(&self) -> Result<Vec<String>, ApplicationError>;
}
