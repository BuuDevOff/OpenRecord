//! Muxing port (ADR-0010, ADR-0013).
//!
//! A muxer turns encoded packets into a container file. Opening a writer
//! and writing packets are synchronous: they run on the recording thread,
//! which already owns the output sink.

use std::fmt;
use std::io::{self, Seek, SeekFrom, Write};
use std::time::Duration;

use bytes::Bytes;
use openrecord_media_core::{ColorSpace, FrameRate};
use thiserror::Error;

use crate::ports::encoding::{AudioCodec, EncodedPacket, VideoCodec};

mod compatibility;

pub use compatibility::{
    audio_fit, check_codecs, check_combination, check_tracks, fit, video_fit, Codec, Fit,
    Incompatibility,
};

/// Container formats supported by muxing adapters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Container {
    /// MP4 (ISO BMFF) with moov at the end. Not crash-safe: a file whose
    /// writing stops before [`ContainerWriter::finish`] has no `moov` and
    /// cannot be read, so `Recording::start` refuses it and recordings
    /// use [`Container::FMp4`] (ADR-0070).
    Mp4,
    /// Fragmented MP4: what was written before a crash stays readable,
    /// fragment by fragment (ADR-0010, ADR-0013).
    FMp4,
    /// Matroska. Written in clusters: what was written before a crash
    /// stays readable up to the last complete cluster, which recovery
    /// copies to a new file (ADR-0070, ADR-0073).
    Mkv,
    /// WebM: Matroska restricted to AV1, VP8 and VP9 video and Opus and
    /// Vorbis audio (ADR-0070).
    WebM,
    /// QuickTime, with moov at the end. Not crash-safe, and refused for
    /// recordings, as [`Container::Mp4`] (ADR-0070).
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

/// A codec the container does not take is an unsupported layout; the
/// message is the whole [`Incompatibility`] sentence.
impl From<Incompatibility> for MuxError {
    fn from(incompatibility: Incompatibility) -> Self {
        Self::Unsupported(incompatibility.to_string())
    }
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

    /// Whether [`SyncWrite::rewrite_behind`] works on this sink. Files and
    /// memory buffers can; pipes and network streams cannot. `false` by
    /// default. A file opened for appending says it can, but its
    /// [`SyncWrite::rewrite_behind`] fails: the platform cannot tell.
    fn can_rewrite(&self) -> bool {
        false
    }

    /// Overwrite bytes already written: `bytes` replace what starts
    /// `distance` bytes before the end of the data written so far
    /// (`distance >= bytes.len()`), and later writes go on at the end.
    /// Containers whose header is only known at the end need it (MP4 and
    /// MOV with the movie box last, ADR-0070). The distance counts from
    /// the end, so it does not matter where the sink started.
    ///
    /// # Errors
    ///
    /// [`io::ErrorKind::Unsupported`] by default; the distance does not
    /// fit in what was written; or the sink failed.
    fn rewrite_behind(&mut self, distance: u64, bytes: &[u8]) -> io::Result<()> {
        let _ = (distance, bytes);
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "this sink cannot rewrite what it wrote",
        ))
    }
}

/// Overwrite `bytes` at `distance` bytes before the current position of
/// `target`, then go back to that position.
fn rewrite_seekable<T: Write + Seek>(
    target: &mut T,
    distance: u64,
    bytes: &[u8],
) -> io::Result<()> {
    if distance < bytes.len() as u64 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the bytes to rewrite run past the end",
        ));
    }
    let end = target.stream_position()?;
    let at = end.checked_sub(distance).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "the bytes to rewrite start before the sink",
        )
    })?;
    target.seek(SeekFrom::Start(at))?;
    let written = target.write_all(bytes).and_then(|()| {
        // A file opened for appending writes at its end whatever the
        // position: the bytes were added, not rewritten.
        if target.stream_position()? == at + bytes.len() as u64 {
            Ok(())
        } else {
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "the bytes went to the end: is the file opened for appending?",
            ))
        }
    });
    // Back to the end also when the write failed, so the sink is where
    // its writer expects it.
    target.seek(SeekFrom::Start(end))?;
    written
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

    fn can_rewrite(&self) -> bool {
        true
    }

    fn rewrite_behind(&mut self, distance: u64, bytes: &[u8]) -> io::Result<()> {
        rewrite_seekable(self, distance, bytes)
    }
}

impl SyncWrite for Vec<u8> {
    fn sync_data(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn can_rewrite(&self) -> bool {
        true
    }

    fn rewrite_behind(&mut self, distance: u64, bytes: &[u8]) -> io::Result<()> {
        let len = self.len() as u64;
        if distance < bytes.len() as u64 || distance > len {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the bytes to rewrite are not inside what was written",
            ));
        }
        // Both fit in `len`, which is a `usize`.
        let start = usize::try_from(len - distance).unwrap_or(usize::MAX);
        self[start..start + bytes.len()].copy_from_slice(bytes);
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
    fn can_rewrite(&self) -> bool {
        (**self).can_rewrite()
    }

    fn rewrite_behind(&mut self, distance: u64, bytes: &[u8]) -> io::Result<()> {
        (**self).rewrite_behind(distance, bytes)
    }
}

impl<T: SyncWrite + ?Sized> SyncWrite for Box<T> {
    fn sync_data(&mut self) -> io::Result<()> {
        (**self).sync_data()
    }

    fn sync_handle(&self) -> io::Result<Option<Box<dyn DataSync>>> {
        (**self).sync_handle()
    }
    fn can_rewrite(&self) -> bool {
        (**self).can_rewrite()
    }

    fn rewrite_behind(&mut self, distance: u64, bytes: &[u8]) -> io::Result<()> {
        (**self).rewrite_behind(distance, bytes)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_sinks_rewrite_from_the_end() {
        let mut sink: Vec<u8> = b"headerbody".to_vec();
        assert!(SyncWrite::can_rewrite(&sink));
        sink.rewrite_behind(10, b"HEAD").unwrap();
        sink.write_all(b"!").unwrap();
        assert_eq!(sink, b"HEADerbody!");
        assert!(sink.rewrite_behind(12, b"x").is_err(), "before the start");
        assert!(sink.rewrite_behind(1, b"xy").is_err(), "past the end");
    }

    #[test]
    fn boxed_sinks_forward_the_rewrite() {
        let mut boxed: MuxSink = Box::<Vec<u8>>::default();
        assert!(boxed.can_rewrite());
        boxed.write_all(b"abcd").unwrap();
        boxed.rewrite_behind(4, b"X").unwrap();
    }

    /// A sink without the capability.
    struct Pipe;

    impl Write for Pipe {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl SyncWrite for Pipe {
        fn sync_data(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn other_sinks_cannot_rewrite() {
        let mut pipe: MuxSink = Box::new(Pipe);
        assert!(!pipe.can_rewrite());
        let error = pipe.rewrite_behind(0, b"").unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Unsupported);
    }

    #[test]
    fn files_opened_for_appending_refuse_to_rewrite() {
        let path = std::env::temp_dir().join(format!(
            "openrecord-rewrite-append-{}-{:?}.bin",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_file(&path);
        let mut file = std::fs::File::options()
            .create(true)
            .append(true)
            .open(&path)
            .unwrap();
        file.write_all(b"0123456789").unwrap();
        // The write lands at the end in append mode: an error, not a
        // silent append.
        let error = file.rewrite_behind(8, b"ab").unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Unsupported);
        drop(file);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn files_rewrite_and_keep_appending_at_the_end() {
        let path = std::env::temp_dir().join(format!(
            "openrecord-rewrite-{}-{:?}.bin",
            std::process::id(),
            std::thread::current().id()
        ));
        let mut file = std::fs::File::create(&path).unwrap();
        file.write_all(b"0123456789").unwrap();
        assert!(SyncWrite::can_rewrite(&file));
        file.rewrite_behind(8, b"ab").unwrap();
        file.write_all(b"Z").unwrap();
        assert!(file.rewrite_behind(20, b"x").is_err());
        file.write_all(b"Y").unwrap();
        drop(file);
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(bytes, b"01ab456789ZY");
    }
}
