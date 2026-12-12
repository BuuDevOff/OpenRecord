//! Compositor port. Scene composition happens on the GPU; the application
//! layer only drives it through this interface.

use async_trait::async_trait;

use crate::errors::ApplicationError;

/// Compositor adapter port.
#[async_trait]
pub trait CompositorPort: Send + Sync {
    /// Submit a frame composition request for the current scene graph.
    async fn render_frame(&self) -> Result<(), ApplicationError>;
}
