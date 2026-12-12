//! Plugin host port.

use async_trait::async_trait;

use crate::errors::ApplicationError;

/// A loaded plugin descriptor.
#[derive(Debug, Clone)]
pub struct PluginDescriptor {
    /// Plugin identifier declared in its manifest.
    pub id: String,
    /// Plugin human-readable name.
    pub name: String,
    /// Plugin version.
    pub version: String,
}

/// Plugin host adapter port.
#[async_trait]
pub trait PluginsPort: Send + Sync {
    /// Return the list of installed plugins.
    async fn list(&self) -> Result<Vec<PluginDescriptor>, ApplicationError>;
}
