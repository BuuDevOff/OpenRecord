//! Recovery port.

use async_trait::async_trait;

use crate::errors::ApplicationError;

/// A recovery journal entry summary (details are opaque to the application
/// layer and are owned by the recovery adapter).
#[derive(Debug, Clone)]
pub struct RecoveryEntry {
    /// Opaque entry identifier.
    pub id: String,
    /// Absolute path to the segment or journal this entry refers to.
    pub path: String,
    /// Whether the entry is finalized or still pending repair.
    pub finalized: bool,
}

/// Recovery adapter port.
#[async_trait]
pub trait RecoveryPort: Send + Sync {
    /// Scan the user's recording directory for recoverable sessions.
    async fn scan(&self) -> Result<Vec<RecoveryEntry>, ApplicationError>;
}
