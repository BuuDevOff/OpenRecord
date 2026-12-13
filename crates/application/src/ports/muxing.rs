//! Muxing port (ADR-0010, ADR-0013).
//!
//! A muxer turns encoded packets into a container file. Opening a writer
//! and writing packets are synchronous: they run on the recording thread,
//! which already owns the output sink.

use std::fmt;
use std::io::{self, Write};
use std::time::Duration;

use bytes::Bytes;
use openrecord_media_core::{ColorSpace, FrameRate};
use thiserror::Error;

use crate::ports::encoding::{AudioCodec, EncodedPacket, VideoCodec};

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

/// An audio track to write (ADR-0022).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioTrackConfig {
    /// Codec of the packets.
    pub codec: AudioCodec,
    /// Sample rate in Hertz.
    pub sample_rate: u32,
    /// Channels of the coded stream.
    pub channels: u8,
    /// Ticks per second of the track; use the sample rate so every
    /// packet time is a whole number of ticks.
    pub timescale: u32,
    /// Codec configuration record (`AudioEncoder::codec_config`): the
    /// `AudioSpecificConfig` for AAC.
    pub codec_config: Option<Bytes>,
    /// Encoder delay in samples (`AudioEncoder::delay_samples`), hidden
    /// from playback with an edit list.
    pub priming_samples: u32,
    /// Samples per packet (1024 for AAC-LC): the duration of the last
    /// packet of the stream.
    pub frame_samples: u32,
    /// Track name, written as the handler name.
    pub name: String,
    /// ISO 639-2/T language code, three lower-case letters (`*b"und"`
    /// when unknown).
    pub language: [u8; 3],
    /// Whether players should select this track by default. At most one
    /// audio track of a container is the default.
    pub default: bool,
    /// Average bitrate in bits per second, for the decoder configuration.
    pub avg_bitrate: u32,
    /// Peak bitrate in bits per second, for the decoder configuration.
    pub max_bitrate: u32,
}

/// One track of a container.
#[derive(Debug, Clone)]
pub enum TrackConfig {
    /// A video track.
    Video(VideoTrackConfig),
    /// An audio track (ADR-0022).
    Audio(AudioTrackConfig),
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

/// A byte sink whose written data can be pushed to stable storage.
pub trait SyncWrite: Write + Send {
    /// Push the data written so far to stable storage: `File::sync_data`
    /// for files (`fdatasync` on Linux, `F_FULLFSYNC` on macOS,
    /// `FlushFileBuffers` on Windows). Memory sinks have nothing to do.
    fn sync_data(&mut self) -> io::Result<()>;

    /// A handle that syncs the same data from another thread without
    /// holding up writes through this sink meanwhile, if the sink has one
    /// (ADR-0051). A sync through it covers what was written before it
    /// started. `None` by default: syncs then go through
    /// [`SyncWrite::sync_data`] on the writing thread.
    ///
    /// # Errors
    ///
    /// The handle could not be made.
    fn sync_handle(&self) -> io::Result<Option<Box<dyn DataSync>>> {
        Ok(None)
    }
}

/// Pushes the data of a sink to stable storage from another thread
/// ([`SyncWrite::sync_handle`]).
pub trait DataSync: Send + fmt::Debug {
    /// Push what was written to the sink before this call to stable
    /// storage.
    ///
    /// # Errors
    ///
    /// The sync failed: what was written may not be on stable storage.
    fn sync_data(&mut self) -> io::Result<()>;
}

impl DataSync for std::fs::File {
    fn sync_data(&mut self) -> io::Result<()> {
        std::fs::File::sync_data(self)
    }
}

impl SyncWrite for std::fs::File {
    fn sync_data(&mut self) -> io::Result<()> {
        std::fs::File::sync_data(self)
    }
}

impl SyncWrite for Vec<u8> {
    fn sync_data(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<T: SyncWrite + ?Sized> SyncWrite for &mut T {
    fn sync_data(&mut self) -> io::Result<()> {
        (**self).sync_data()
    }

    fn sync_handle(&self) -> io::Result<Option<Box<dyn DataSync>>> {
        (**self).sync_handle()
    }
}

impl<T: SyncWrite + ?Sized> SyncWrite for Box<T> {
    fn sync_data(&mut self) -> io::Result<()> {
        (**self).sync_data()
    }

    fn sync_handle(&self) -> io::Result<Option<Box<dyn DataSync>>> {
        (**self).sync_handle()
    }
}

/// Byte sink a container is written to, usually a file.
pub type MuxSink = Box<dyn SyncWrite>;

/// A point up to which the container is made of complete units (the init
/// segment and whole fragments): what a reader can use if writing stops
/// there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Checkpoint {
    /// Bytes, fragments, samples and duration up to this point.
    pub committed: MuxSummary,
    /// Whether what follows starts with a keyframe, so a new file could
    /// start here. A fragment cut by the maximum fragment duration starts
    /// mid-GOP.
    pub keyframe_aligned: bool,
}

/// A container being written.
pub trait ContainerWriter: Send + fmt::Debug {
    /// Write one packet of track `track`. Packets of a track must come in
    /// decoding order.
    fn write_packet(&mut self, track: TrackIndex, packet: &EncodedPacket) -> Result<(), MuxError>;

    /// Write what is still buffered and close the container. A writer that
    /// received no packet writes nothing and reports an empty summary.
    /// Later calls fail with [`MuxError::InvalidState`].
    fn finish(&mut self) -> Result<MuxSummary, MuxError>;

    /// The latest point up to which everything written forms complete
    /// units. It moves forward when a fragment (or the init segment) is
    /// written, and after [`ContainerWriter::finish`].
    fn checkpoint(&self) -> Checkpoint;

    /// Push everything written so far to stable storage
    /// ([`SyncWrite::sync_data`]). Allowed after
    /// [`ContainerWriter::finish`].
    fn sync(&mut self) -> Result<(), MuxError>;

    /// The sink's handle to sync from another thread
    /// ([`SyncWrite::sync_handle`]); `None` by default.
    ///
    /// # Errors
    ///
    /// The sink could not make the handle.
    fn sync_handle(&self) -> Result<Option<Box<dyn DataSync>>, MuxError> {
        Ok(None)
    }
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
