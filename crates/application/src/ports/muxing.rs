//! Muxing port (ADR-0010).
//!
//! A muxer turns encoded packets into a container file. Opening a writer
//! and writing packets are synchronous: they run on the recording thread,
//! which already owns the output sink.

use std::fmt;
use std::io::Write;
use std::time::Duration;

use bytes::Bytes;
use openrecord_media_core::{ColorSpace, FrameRate};
use thiserror::Error;

use crate::ports::encoding::{EncodedPacket, VideoCodec};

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

/// A video track to write.
#[derive(Debug, Clone)]
pub struct VideoTrackConfig {
    /// Codec of the packets.
    pub codec: VideoCodec,
    /// Coded width in pixels.
    pub width: u32,
    /// Coded height in pixels.
    pub height: u32,
    /// Nominal frame rate; the last sample of the stream lasts one frame.
    pub frame_rate: FrameRate,
    /// Ticks per second of the track. Packet timestamps are rescaled to
    /// it; use the packets' own time base to keep durations exact.
    pub timescale: u32,
    /// Codec configuration record from the encoder
    /// (`VideoEncoder::codec_config`).
    pub codec_config: Option<Bytes>,
    /// Color description of the coded pictures, signalled by the
    /// container as well as by the bitstream.
    pub color_space: ColorSpace,
}

/// One track of a container.
#[derive(Debug, Clone)]
pub enum TrackConfig {
    /// A video track.
    Video(VideoTrackConfig),
}

/// Position of a track in the list given to [`MuxingPort::open`].
pub type TrackIndex = usize;

/// What a finished container holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MuxSummary {
    /// Bytes written to the sink.
    pub bytes_written: u64,
    /// Fragments written (0 for unfragmented containers).
    pub fragments: u64,
    /// Samples written, all tracks together.
    pub samples: u64,
    /// Duration of the longest track.
    pub duration: Duration,
}

/// Errors raised by muxers.
#[derive(Debug, Error)]
pub enum MuxError {
    /// The container, codec or track layout is not supported.
    #[error("unsupported: {0}")]
    Unsupported(String),
    /// A packet cannot be written (wrong track, timestamps going backwards,
    /// malformed payload).
    #[error("invalid packet: {0}")]
    InvalidPacket(String),
    /// The writer was finished, or no packet was ever written.
    #[error("invalid state: {0}")]
    InvalidState(String),
    /// The sink failed.
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
}

/// Byte sink a container is written to, usually a file.
pub type MuxSink = Box<dyn Write + Send>;

/// A container being written.
pub trait ContainerWriter: Send + fmt::Debug {
    /// Write one packet of track `track`. Packets of a track must come in
    /// decoding order.
    fn write_packet(&mut self, track: TrackIndex, packet: &EncodedPacket) -> Result<(), MuxError>;

    /// Write what is still buffered and close the container. A writer that
    /// received no packet writes nothing and reports an empty summary.
    /// Later calls fail with [`MuxError::InvalidState`].
    fn finish(&mut self) -> Result<MuxSummary, MuxError>;
}

/// Muxer factory port.
pub trait MuxingPort: Send + Sync {
    /// Containers this adapter can write.
    fn supported_containers(&self) -> Vec<Container>;

    /// Start a `container` with `tracks`, writing into `sink`.
    fn open(
        &self,
        container: Container,
        tracks: Vec<TrackConfig>,
        sink: MuxSink,
    ) -> Result<Box<dyn ContainerWriter>, MuxError>;
}
