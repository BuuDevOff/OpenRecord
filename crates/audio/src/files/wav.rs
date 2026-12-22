//! WAV files: the RIFF header and the sample formats, read here with no
//! dependency (ADR-0173).
//!
//! [`read_format`] walks the chunks of a `RIFF`/`WAVE` file up to its
//! `data` chunk and returns where the samples are and how they are
//! stored; [`decode`] turns stored samples into `f32`. Only the header is
//! read up front: the samples are streamed by the reader thread.
//!
//! Accepted: integer PCM in 8 (unsigned), 16, 24 or 32 bits and IEEE
//! float in 32 or 64 bits, from `WAVE_FORMAT_PCM`, `WAVE_FORMAT_IEEE_FLOAT`
//! or `WAVE_FORMAT_EXTENSIBLE` with the PCM or float sub-format (24 valid
//! bits in a 32-bit container read as 32-bit integers, which they are,
//! left-justified); 1 to [`MAX_CHANNELS`] channels; [`MIN_RATE`] to
//! [`MAX_RATE`] Hz. Unknown chunks are skipped with their pad byte; a
//! `data` size of 0, of `0xFFFFFFFF` or past the end of the file (a file
//! still being written, or cut) is clamped to the whole frames present.
//! Refused, with a named error: compressed formats, RF64 and big-endian
//! RIFX files, other bit depths, a block size that does not match the
//! channels, and a file without audio.
//!
//! Every file is untrusted: nothing here panics or allocates by a size
//! the file declares.

use std::fmt;
use std::io::{self, Read, Seek, SeekFrom};

use openrecord_application::ports::audio::SampleEncoding;

/// Most channels a file may have.
pub const MAX_CHANNELS: u16 = 32;

/// Lowest sample rate accepted, in hertz.
pub const MIN_RATE: u32 = 8_000;

/// Highest sample rate accepted, in hertz.
pub const MAX_RATE: u32 = 384_000;

const WAVE_FORMAT_PCM: u16 = 1;
const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;

/// Bytes 4 to 15 of the `KSDATAFORMAT_SUBTYPE_*` GUIDs whose first two
/// bytes are a format tag (`xxxxxxxx-0000-0010-8000-00AA00389B71`).
const SUBFORMAT_TAIL: [u8; 12] = [
    0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
];

/// How one sample is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WavSample {
    /// 8-bit unsigned integer, 128 being silence.
    U8,
    /// 16-bit signed integer.
    I16,
    /// 24-bit signed integer in 3 bytes.
    I24,
    /// 32-bit signed integer (also 24 valid bits in a 32-bit container).
    I32,
    /// 32-bit IEEE float.
    F32,
    /// 64-bit IEEE float.
    F64,
}

impl WavSample {
    /// Bytes per sample.
    #[must_use]
    pub const fn bytes(self) -> usize {
        match self {
            Self::U8 => 1,
            Self::I16 => 2,
            Self::I24 => 3,
            Self::I32 | Self::F32 => 4,
            Self::F64 => 8,
        }
    }

    /// The device encoding a stream reports for it: the nearest the port
    /// can name (8-bit as 16-bit, 64-bit float as 32-bit float). It only
    /// informs; the stream always delivers `f32`.
    #[must_use]
    pub const fn encoding(self) -> SampleEncoding {
        match self {
            Self::U8 | Self::I16 => SampleEncoding::Int16,
            Self::I24 => SampleEncoding::Int24,
            Self::I32 => SampleEncoding::Int32,
            Self::F32 | Self::F64 => SampleEncoding::Float32,
        }
    }
}

/// Where the samples of a WAV file are and how they are stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WavFormat {
    /// Frames per second.
    pub sample_rate: u32,
    /// Interleaved channels.
    pub channels: u16,
    /// Speaker positions (`WAVEFORMATEXTENSIBLE` mask), 0 when the file
    /// does not say.
    pub channel_mask: u32,
    /// Sample storage.
    pub sample: WavSample,
    /// Bytes per frame.
    pub block_align: usize,
    /// Offset of the first sample in the file.
    pub data_offset: u64,
    /// Whole frames of audio.
    pub frames: u64,
}

/// Why a file cannot be played.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WavError {
    /// Reading failed.
    Io(io::ErrorKind),
    /// Not a RIFF file.
    NotRiff,
    /// An RF64 file (over 4 GiB), not read.
    Rf64,
    /// A big-endian RIFX file, not read.
    BigEndian,
    /// A RIFF file that is not WAVE.
    NotWave,
    /// No `fmt ` chunk before the `data` chunk, or a short one.
    NoFormat,
    /// No `data` chunk.
    NoData,
    /// A compressed or unknown format tag.
    Compressed(u16),
    /// A bit depth that is not read.
    Bits {
        /// Bits per sample of the container.
        bits: u16,
        /// Whether the samples are floats.
        float: bool,
    },
    /// Zero channels, or more than [`MAX_CHANNELS`].
    Channels(u16),
    /// A rate outside [`MIN_RATE`]..=[`MAX_RATE`].
    Rate(u32),
    /// The bytes per frame do not match the channels and sample size.
    BlockAlign(u16),
    /// The data chunk holds no whole frame.
    Empty,
}

impl fmt::Display for WavError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(kind) => write!(f, "the audio file cannot be read ({kind})"),
            Self::NotRiff => f.write_str("not a WAV file"),
            Self::Rf64 => f.write_str("RF64 WAV files are not read"),
            Self::BigEndian => f.write_str("big-endian (RIFX) WAV files are not read"),
            Self::NotWave => f.write_str("a RIFF file that is not WAV"),
            Self::NoFormat => f.write_str("the WAV file has no format before its audio"),
            Self::NoData => f.write_str("the WAV file has no audio chunk"),
            Self::Compressed(tag) => {
                write!(f, "compressed WAV audio (format 0x{tag:04X}) is not read")
            }
            Self::Bits { bits, float: true } => write!(f, "{bits}-bit float WAV audio is not read"),
            Self::Bits { bits, float: false } => write!(f, "{bits}-bit WAV audio is not read"),
            Self::Channels(channels) => write!(
                f,
                "{channels} channels: a WAV file may have 1 to {MAX_CHANNELS}"
            ),
            Self::Rate(rate) => write!(
                f,
                "{rate} Hz: a WAV file may run at {MIN_RATE} to {MAX_RATE} Hz"
            ),
            Self::BlockAlign(align) => write!(
                f,
                "{align} bytes per frame do not match the WAV file's channels"
            ),
            Self::Empty => f.write_str("the WAV file holds no audio"),
        }
    }
}

impl std::error::Error for WavError {}

impl From<io::Error> for WavError {
    fn from(error: io::Error) -> Self {
        // The kind only: an I/O error may carry a path in its message.
        Self::Io(error.kind())
    }
}

/// The fields of a `fmt ` chunk this reader needs.
#[derive(Debug, Clone, Copy)]
struct FmtChunk {
    tag: u16,
    channels: u16,
    sample_rate: u32,
    block_align: u16,
    bits: u16,
    channel_mask: u32,
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// Fill `buffer`, or fail with [`io::ErrorKind::UnexpectedEof`].
fn read_exact<R: Read>(reader: &mut R, buffer: &mut [u8]) -> Result<(), WavError> {
    reader.read_exact(buffer).map_err(WavError::from)
}

fn parse_fmt(bytes: &[u8]) -> Result<FmtChunk, WavError> {
    if bytes.len() < 16 {
        return Err(WavError::NoFormat);
    }
    let mut chunk = FmtChunk {
        tag: u16_at(bytes, 0),
        channels: u16_at(bytes, 2),
        sample_rate: u32_at(bytes, 4),
        block_align: u16_at(bytes, 12),
        bits: u16_at(bytes, 14),
        channel_mask: 0,
    };
    if chunk.tag == WAVE_FORMAT_EXTENSIBLE {
        // cbSize, wValidBitsPerSample, dwChannelMask, SubFormat.
        if bytes.len() < 40 || u16_at(bytes, 16) < 22 {
            return Err(WavError::NoFormat);
        }
        chunk.channel_mask = u32_at(bytes, 20);
        let guid = &bytes[24..40];
        if guid[2..4] != [0, 0] || guid[4..16] != SUBFORMAT_TAIL {
            return Err(WavError::Compressed(WAVE_FORMAT_EXTENSIBLE));
        }
        chunk.tag = u16_at(guid, 0);
    }
    Ok(chunk)
}

fn sample_of(chunk: &FmtChunk) -> Result<WavSample, WavError> {
    match (chunk.tag, chunk.bits) {
        (WAVE_FORMAT_PCM, 8) => Ok(WavSample::U8),
        (WAVE_FORMAT_PCM, 16) => Ok(WavSample::I16),
        (WAVE_FORMAT_PCM, 24) => Ok(WavSample::I24),
        (WAVE_FORMAT_PCM, 32) => Ok(WavSample::I32),
        (WAVE_FORMAT_IEEE_FLOAT, 32) => Ok(WavSample::F32),
        (WAVE_FORMAT_IEEE_FLOAT, 64) => Ok(WavSample::F64),
        (WAVE_FORMAT_PCM, bits) => Err(WavError::Bits { bits, float: false }),
        (WAVE_FORMAT_IEEE_FLOAT, bits) => Err(WavError::Bits { bits, float: true }),
        (tag, _) => Err(WavError::Compressed(tag)),
    }
}

/// Read the header of the WAV file `reader`, from its start, up to the
/// first sample. On success the reader is positioned on that sample.
///
/// # Errors
///
/// A [`WavError`] naming why the file is not played.
pub fn read_format<R: Read + Seek>(reader: &mut R) -> Result<WavFormat, WavError> {
    let length = reader.seek(SeekFrom::End(0))?;
    reader.seek(SeekFrom::Start(0))?;
    let mut riff = [0_u8; 12];
    read_exact(reader, &mut riff).map_err(|_| WavError::NotRiff)?;
    match &riff[0..4] {
        b"RIFF" => {}
        b"RF64" => return Err(WavError::Rf64),
        b"RIFX" => return Err(WavError::BigEndian),
        _ => return Err(WavError::NotRiff),
    }
    if &riff[8..12] != b"WAVE" {
        return Err(WavError::NotWave);
    }
    let mut position: u64 = 12;
    let mut fmt: Option<FmtChunk> = None;
    loop {
        let mut header = [0_u8; 8];
        if position + 8 > length {
            return Err(if fmt.is_some() {
                WavError::NoData
            } else {
                WavError::NoFormat
            });
        }
        read_exact(reader, &mut header)?;
        position += 8;
        let size = u64::from(u32_at(&header, 4));
        match &header[0..4] {
            b"fmt " => {
                // The fields read fit in 40 bytes; the rest is skipped.
                let mut bytes = [0_u8; 40];
                let take = usize::try_from(size.min(40)).unwrap_or(40);
                read_exact(reader, &mut bytes[..take])?;
                fmt = Some(parse_fmt(&bytes[..take])?);
                let next = position + size + (size & 1);
                reader.seek(SeekFrom::Start(next))?;
                position = next;
            }
            b"data" => {
                let chunk = fmt.ok_or(WavError::NoFormat)?;
                return format_of(&chunk, position, size, length);
            }
            _ => {
                let next = position + size + (size & 1);
                reader.seek(SeekFrom::Start(next))?;
                position = next;
            }
        }
    }
}

fn format_of(
    chunk: &FmtChunk,
    data_offset: u64,
    declared: u64,
    length: u64,
) -> Result<WavFormat, WavError> {
    let sample = sample_of(chunk)?;
    if chunk.channels == 0 || chunk.channels > MAX_CHANNELS {
        return Err(WavError::Channels(chunk.channels));
    }
    if !(MIN_RATE..=MAX_RATE).contains(&chunk.sample_rate) {
        return Err(WavError::Rate(chunk.sample_rate));
    }
    let block_align = usize::from(chunk.channels) * sample.bytes();
    if usize::from(chunk.block_align) != block_align {
        return Err(WavError::BlockAlign(chunk.block_align));
    }
    let present = length.saturating_sub(data_offset);
    let bytes = if declared == 0 || declared == u64::from(u32::MAX) || declared > present {
        present
    } else {
        declared
    };
    let frames = bytes / block_align as u64;
    if frames == 0 {
        return Err(WavError::Empty);
    }
    Ok(WavFormat {
        sample_rate: chunk.sample_rate,
        channels: chunk.channels,
        channel_mask: chunk.channel_mask,
        sample,
        block_align,
        data_offset,
        frames,
    })
}

/// Clean a decoded float: NaN and infinities become silence, which the
/// resampler and the mix could not recover from.
fn finite(value: f32) -> f32 {
    if value.is_finite() {
        value
    } else {
        0.0
    }
}

/// Decode the stored samples `bytes` into `out`, one `f32` per stored
/// sample, in full scale (-1.0 to 1.0 for integers). Decodes
/// `min(bytes.len() / size, out.len())` samples and returns that count.
pub fn decode(sample: WavSample, bytes: &[u8], out: &mut [f32]) -> usize {
    let size = sample.bytes();
    let count = (bytes.len() / size).min(out.len());
    let stored = bytes[..count * size].chunks_exact(size);
    match sample {
        WavSample::U8 => {
            for (value, b) in out.iter_mut().zip(stored) {
                *value = (f32::from(b[0]) - 128.0) / 128.0;
            }
        }
        WavSample::I16 => {
            for (value, b) in out.iter_mut().zip(stored) {
                *value = f32::from(i16::from_le_bytes([b[0], b[1]])) / 32_768.0;
            }
        }
        WavSample::I24 => {
            for (value, b) in out.iter_mut().zip(stored) {
                // Sign-extend through the top byte of an i32.
                let raw = i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8;
                #[allow(clippy::cast_precision_loss)]
                let scaled = raw as f32 / 8_388_608.0;
                *value = scaled;
            }
        }
        WavSample::I32 => {
            for (value, b) in out.iter_mut().zip(stored) {
                let raw = i32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                #[allow(clippy::cast_precision_loss)]
                let scaled = raw as f32 / 2_147_483_648.0;
                *value = scaled;
            }
        }
        WavSample::F32 => {
            for (value, b) in out.iter_mut().zip(stored) {
                *value = finite(f32::from_le_bytes([b[0], b[1], b[2], b[3]]));
            }
        }
        WavSample::F64 => {
            for (value, b) in out.iter_mut().zip(stored) {
                let raw = f64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
                #[allow(clippy::cast_possible_truncation)]
                let narrowed = raw as f32;
                *value = finite(narrowed);
            }
        }
    }
    count
}

#[cfg(test)]
#[path = "wav_tests.rs"]
mod tests;
