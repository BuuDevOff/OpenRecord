//! Muxing port.

use async_trait::async_trait;

use crate::errors::ApplicationError;

/// Container formats supported by muxing adapters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Container {
    /// MP4 (ISO BMFF) with moov at the end.
    Mp4,
    /// Fragmented MP4.
    FMp4,
    /// Matroska.
    Mkv,
    /// WebM.
    WebM,
    /// QuickTime.
    Mov,
}

/// Muxing adapter port.
#[async_trait]
pub trait MuxingPort: Send + Sync {
    /// Return the containers this adapter can write.
    async fn supported_containers(&self) -> Result<Vec<Container>, ApplicationError>;
}
