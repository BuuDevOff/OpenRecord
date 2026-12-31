//! The media part of protocol 1, since host API 0.1.1 (ADR-0306).
//!
//! Some messages announce **raw bytes that follow their frame** on the
//! same pipe, in a `bytes` field: pixels, samples and encoded packets are
//! never written as JSON. The announced size is checked against the
//! limits here, and against the message's other fields, before a byte of
//! it is read.
//!
//! The host leads: it asks for a picture with
//! [`HostMessage::DrawFrame`](super::HostMessage::DrawFrame) and hands
//! over sound with
//! [`HostMessage::ProcessAudio`](super::HostMessage::ProcessAudio), and a
//! plugin answers each once, with the same `seq`. A plugin therefore
//! never sends more media than Open Record asked for, and draws nothing
//! nobody looks at.

use std::io::{self, Read};
use std::ops::RangeInclusive;

use serde::{Deserialize, Serialize};

use super::ProtocolError;

/// Longest side of a picture, in pixels.
pub const MAX_PICTURE_SIDE: u32 = 3840;

/// Largest picture, in bytes: 3840 x 2160 pixels of 4 bytes.
pub const MAX_PICTURE_BYTES: u32 = 3840 * 2160 * 4;

/// Longest side of a picture handed over to be filtered; a larger one is
/// made smaller first (ADR-0451).
pub const MAX_FILTER_LONG_SIDE: u32 = 1920;

/// Its shortest side at most.
pub const MAX_FILTER_SHORT_SIDE: u32 = 1080;

/// Most samples of one channel in a block of sound.
pub const MAX_BLOCK_SAMPLES: u32 = 8192;

/// Most channels in a block of sound.
pub const MAX_CHANNELS: u8 = 8;

/// Largest encoded packet: 8 MiB.
pub const MAX_PACKET_BYTES: u32 = 8 * 1024 * 1024;

/// How much sound an audio source is asked for at a time, in
/// milliseconds (ADR-0342).
pub const SOUND_BLOCK_MS: u32 = 20;

/// Sample rates an audio source may give its sound at.
pub const SOUND_RATES: RangeInclusive<u32> = 8_000..=192_000;

/// Bytes of one sample: a 32-bit little-endian float.
pub const SAMPLE_BYTES: u32 = 4;

/// The video of a stream handed to a destination plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StreamVideo {
    /// `h264`, `hevc` or `av1`.
    pub codec: String,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Frames per second, numerator.
    pub fps_num: u32,
    /// Frames per second, denominator.
    pub fps_den: u32,
    /// How the packets are laid out: `annex-b` (start codes),
    /// `length-prefixed-4` (each NAL unit behind its length, 4 bytes
    /// big-endian) or `obu` (AV1).
    pub framing: String,
    /// The decoder configuration record of the codec, as lower-case hex.
    pub config: String,
}

/// One audio track of a stream handed to a destination plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StreamAudio {
    /// `aac`, `opus` or another codec's name.
    pub codec: String,
    /// Samples per second.
    pub sample_rate: u32,
    /// Channels.
    pub channels: u8,
    /// The decoder configuration of the codec, as lower-case hex.
    pub config: String,
}

/// The size in bytes of a picture of `width` by `height` RGBA pixels, if
/// a plugin may send one.
#[must_use]
pub fn picture_bytes(width: u32, height: u32) -> Option<u32> {
    let sides = 1..=MAX_PICTURE_SIDE;
    if !sides.contains(&width) || !sides.contains(&height) {
        return None;
    }
    let bytes = width.checked_mul(height)?.checked_mul(4)?;
    (bytes <= MAX_PICTURE_BYTES).then_some(bytes)
}

/// The size in bytes of a picture of `width` by `height` RGBA pixels, if
/// one may be handed over to be filtered.
#[must_use]
pub fn filter_bytes(width: u32, height: u32) -> Option<u32> {
    let fits =
        width.max(height) <= MAX_FILTER_LONG_SIDE && width.min(height) <= MAX_FILTER_SHORT_SIDE;
    picture_bytes(width, height).filter(|_| fits)
}

/// Whether `bytes` holds a whole number of samples for each of `channels`
/// channels, within the limits of a block.
#[must_use]
pub fn is_block(channels: u8, bytes: u32) -> bool {
    if channels == 0 || channels > MAX_CHANNELS || bytes == 0 {
        return false;
    }
    let frame = u32::from(channels) * SAMPLE_BYTES;
    bytes.is_multiple_of(frame) && bytes / frame <= MAX_BLOCK_SAMPLES
}

/// The size in bytes of `ms` milliseconds of sound at `sample_rate`, if
/// an audio source may give them: a rate of [`SOUND_RATES`] that makes a
/// whole number of samples of them, and a block within the limits.
#[must_use]
pub fn sound_bytes(sample_rate: u32, channels: u8, ms: u32) -> Option<u32> {
    let samples = sample_rate.checked_mul(ms)?;
    if !SOUND_RATES.contains(&sample_rate) || !samples.is_multiple_of(1_000) {
        return None;
    }
    let bytes = (samples / 1_000).checked_mul(u32::from(channels) * SAMPLE_BYTES)?;
    is_block(channels, bytes).then_some(bytes)
}

/// Read the `bytes` that follow a frame.
pub fn read_payload<R: Read>(reader: &mut R, bytes: u32) -> Result<Vec<u8>, ProtocolError> {
    let mut payload = vec![0_u8; bytes as usize];
    reader.read_exact(&mut payload).map_err(|error| {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            ProtocolError::Truncated
        } else {
            ProtocolError::Io(error.kind())
        }
    })?;
    Ok(payload)
}

/// `samples` as they cross the pipe.
#[must_use]
pub fn samples_to_bytes(samples: &[f32]) -> Vec<u8> {
    samples
        .iter()
        .flat_map(|sample| sample.to_le_bytes())
        .collect()
}

/// The samples of `bytes`, a whole number of them. A value that is not a
/// finite number is silence: it never reaches a mixer.
#[must_use]
pub fn samples_from_bytes(bytes: &[u8]) -> Vec<f32> {
    bytes
        .as_chunks::<{ SAMPLE_BYTES as usize }>()
        .0
        .iter()
        .map(|chunk| {
            let sample = f32::from_le_bytes(*chunk);
            if sample.is_finite() {
                sample
            } else {
                0.0
            }
        })
        .collect()
}

/// `bytes` as lower-case hex, for a stream's codec configuration.
#[must_use]
pub fn to_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;

    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_and_blocks_keep_their_limits() {
        assert_eq!(picture_bytes(64, 36), Some(64 * 36 * 4));
        assert_eq!(picture_bytes(3840, 2160), Some(MAX_PICTURE_BYTES));
        assert_eq!(picture_bytes(2160, 3840), Some(MAX_PICTURE_BYTES));
        for (width, height) in [
            (0, 1),
            (1, 0),
            (3841, 1),
            (1, 3841),
            (3840, 2161),
            (u32::MAX, u32::MAX),
        ] {
            assert_eq!(picture_bytes(width, height), None, "{width} x {height}");
        }
        assert!(is_block(2, 480 * 2 * 4));
        assert!(is_block(1, 4));
        assert!(is_block(8, MAX_BLOCK_SAMPLES * 8 * 4));
        for (channels, bytes) in [
            (0, 4),
            (9, 36),
            (2, 0),
            (2, 4),
            (2, 9),
            (1, (MAX_BLOCK_SAMPLES + 1) * 4),
        ] {
            assert!(!is_block(channels, bytes), "{channels} channels, {bytes}");
        }
    }

    #[test]
    fn a_sources_block_is_whole_and_within_its_limits() {
        assert_eq!(sound_bytes(48_000, 2, 20), Some(960 * 2 * 4));
        assert_eq!(sound_bytes(44_100, 1, 20), Some(882 * 4));
        assert_eq!(sound_bytes(192_000, 8, 20), Some(3_840 * 8 * 4));
        for (rate, channels, ms) in [
            (7_999, 1, 20),
            (192_001, 1, 20),
            // 220.5 samples.
            (11_025, 1, 20),
            (48_000, 0, 20),
            (48_000, 9, 20),
            (48_000, 2, 0),
            (48_000, 2, 1_000),
            (u32::MAX, 2, u32::MAX),
        ] {
            assert_eq!(
                sound_bytes(rate, channels, ms),
                None,
                "{rate} {channels} {ms}"
            );
        }
    }

    #[test]
    fn samples_cross_as_little_endian_floats_and_never_as_nan() {
        let samples = [0.0, 1.0, -0.5, f32::MIN_POSITIVE];
        assert_eq!(samples_from_bytes(&samples_to_bytes(&samples)), samples);
        assert_eq!(samples_to_bytes(&[1.0]), [0x00, 0x00, 0x80, 0x3f]);
        let bad = samples_to_bytes(&[f32::NAN, f32::INFINITY, 0.25]);
        assert_eq!(samples_from_bytes(&bad), [0.0, 0.0, 0.25]);
    }

    #[test]
    fn a_payload_cut_short_is_told_apart() {
        let mut input = &b"abcd"[..];
        assert_eq!(read_payload(&mut input, 3), Ok(b"abc".to_vec()));
        assert_eq!(read_payload(&mut input, 2), Err(ProtocolError::Truncated));
        assert_eq!(to_hex(&[0, 0x1f, 0xff]), "001fff");
    }
}
