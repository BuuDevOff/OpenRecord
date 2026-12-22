//! Decoding the stream's own video (`TASK.md` 17.7a, 17.7d; ADR-0301):
//! what the Cinematic profile of Instant Delay needs to draw on a replayed
//! picture or to play stored content at another speed. Nothing else in
//! the app decodes what it encoded.

use bytes::Bytes;
use openrecord_media_core::{ColorSpace, FrameRate, VideoFrame};
use thiserror::Error;

use crate::ports::encoding::{AudioEncoderConfig, EncodedPacket, VideoCodec};
use crate::ports::live_audio::{AudioDecoder, LiveAudioError};

/// Why video could not be decoded.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DecodeError {
    /// No decoder here takes this stream.
    #[error("no decoder here takes this video: {0}")]
    Unsupported(String),
    /// The decoder failed.
    #[error("the video could not be decoded: {0}")]
    Failed(String),
}

/// The video a decoder is opened for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedVideo {
    /// Its codec.
    pub codec: VideoCodec,
    /// Width of its pictures, in pixels.
    pub width: u32,
    /// Height of its pictures, in pixels.
    pub height: u32,
    /// Its frame rate.
    pub frame_rate: FrameRate,
    /// Its color description.
    pub color_space: ColorSpace,
    /// Its codec configuration record (`avcC`, `hvcC`, `av1C`).
    pub codec_config: Option<Bytes>,
}

/// An open decoder.
pub trait VideoDecoder: Send + std::fmt::Debug {
    /// Decode one packet; the first must be a keyframe.
    ///
    /// # Errors
    ///
    /// The packet cannot be decoded.
    fn feed(&mut self, packet: &EncodedPacket) -> Result<(), DecodeError>;

    /// Move the pictures ready into `out`, in presentation order: CPU
    /// frames stamped with their packet's presentation time.
    ///
    /// # Errors
    ///
    /// The decoder failed.
    fn drain(&mut self, out: &mut Vec<VideoFrame>) -> Result<(), DecodeError>;

    /// The end of the video: move every picture left into `out`.
    ///
    /// # Errors
    ///
    /// The decoder failed.
    fn flush(&mut self, out: &mut Vec<VideoFrame>) -> Result<(), DecodeError>;
}

/// Opens decoders.
pub trait VideoDecoding: Send + Sync + std::fmt::Debug {
    /// Open a decoder of `video`.
    ///
    /// # Errors
    ///
    /// [`DecodeError::Unsupported`] when none takes it.
    fn open(&self, video: &DecodedVideo) -> Result<Box<dyn VideoDecoder>, DecodeError>;
}

/// Opens decoders of the stream's audio tracks.
pub trait AudioDecoding: Send + Sync + std::fmt::Debug {
    /// Open a decoder of a track encoded with `config`, whose
    /// configuration record is `record`.
    ///
    /// # Errors
    ///
    /// The track cannot be decoded.
    fn open(
        &self,
        config: &AudioEncoderConfig,
        record: Option<&Bytes>,
    ) -> Result<Box<dyn AudioDecoder>, LiveAudioError>;
}
