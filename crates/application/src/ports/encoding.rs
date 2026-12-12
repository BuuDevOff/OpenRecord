//! Encoding port.

use async_trait::async_trait;

use crate::errors::ApplicationError;

/// Hardware or software video codec identifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VideoCodec {
    /// H.264 / AVC.
    H264,
    /// H.265 / HEVC.
    Hevc,
    /// AV1.
    Av1,
    /// VP8.
    Vp8,
    /// VP9.
    Vp9,
}

/// Audio codec identifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudioCodec {
    /// AAC-LC.
    Aac,
    /// Opus.
    Opus,
    /// FLAC.
    Flac,
    /// Raw PCM.
    Pcm,
}

/// Encoder adapter port.
#[async_trait]
pub trait EncodingPort: Send + Sync {
    /// Return the list of codecs the current host can encode in hardware or
    /// software.
    async fn supported_codecs(&self) -> Result<Vec<VideoCodec>, ApplicationError>;
}
