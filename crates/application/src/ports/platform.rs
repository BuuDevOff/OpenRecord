//! Platform integration port.

use async_trait::async_trait;

use crate::errors::ApplicationError;

/// Platform integration port — dialogs, notifications, permission flows,
/// clipboard, hotkeys, DPI awareness.
#[async_trait]
pub trait PlatformPort: Send + Sync {
    /// Ask the OS to display a native notification.
    async fn notify(&self, title: &str, body: &str) -> Result<(), ApplicationError>;
}
