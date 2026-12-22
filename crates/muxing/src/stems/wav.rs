//! The header of a WAV file whose length is known before it is written.
//!
//! - Integer samples of 8 or 16 bits with one or two channels take the
//!   plain `WAVE_FORMAT_PCM` description; anything wider or with more
//!   channels takes `WAVE_FORMAT_EXTENSIBLE`, with the PCM or IEEE float
//!   sub-format and the usual speaker mask for the channel count (mono,
//!   stereo, 3.0, quad, 5.0, 5.1, 7.1; none for other counts), as
//!   Microsoft's documentation of `WAVEFORMATEXTENSIBLE` asks.
//! - Float data has a `fact` chunk with the frame count.
//! - A file past 4 GiB is RF64 (EBU Tech 3306): the 32-bit sizes are
//!   `0xFFFFFFFF` and a `ds64` chunk right after the `WAVE` tag holds the
//!   64-bit ones.
//! - A data chunk of odd length is followed by one pad byte, as RIFF
//!   chunks are word-aligned.
//!
//! These layouts follow the published descriptions of the formats as we
//! know them; the integration test reads the files back with a reader of
//! its own, and ffprobe is not run on them here.

use openrecord_application::ports::remux::stems::StemSample;

/// `WAVE_FORMAT_PCM`.
const FORMAT_PCM: u16 = 1;
/// `WAVE_FORMAT_IEEE_FLOAT`.
const FORMAT_FLOAT: u16 = 3;
/// `WAVE_FORMAT_EXTENSIBLE`.
const FORMAT_EXTENSIBLE: u16 = 0xFFFE;
/// The tail of `KSDATAFORMAT_SUBTYPE_PCM` and `..._IEEE_FLOAT`, after
/// their first two bytes (the format tag).
const SUBTYPE_TAIL: [u8; 14] = [
    0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
];

/// What a WAV file holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct WavShape {
    /// How samples are stored.
    pub sample: StemSample,
    /// Channels.
    pub channels: u16,
    /// Samples per second.
    pub sample_rate: u32,
    /// Samples per channel.
    pub frames: u64,
}

impl WavShape {
    /// Bytes of one frame (a sample of every channel).
    pub fn frame_bytes(&self) -> u64 {
        u64::from(self.sample.bytes()) * u64::from(self.channels)
    }

    /// Bytes of sample data.
    pub fn data_len(&self) -> u64 {
        self.frames.saturating_mul(self.frame_bytes())
    }

    fn extensible(&self) -> bool {
        self.channels > 2 || self.sample.bytes() > 2
    }

    fn fmt_len(&self) -> u32 {
        if self.extensible() {
            40
        } else {
            16
        }
    }

    /// Bytes after the data: one pad byte when its length is odd.
    pub fn pad_len(&self) -> u64 {
        self.data_len() % 2
    }

    fn header_len_with(&self, rf64: bool) -> u64 {
        let ds64 = if rf64 { 8 + 28 } else { 0 };
        let fact = if self.sample.is_float() { 8 + 4 } else { 0 };
        12 + ds64 + 8 + u64::from(self.fmt_len()) + fact + 8
    }

    fn is_rf64(&self) -> bool {
        let riff = self.header_len_with(false) - 8 + self.data_len() + self.pad_len();
        riff > u64::from(u32::MAX - 1)
    }

    /// Bytes before the sample data.
    pub fn header_len(&self) -> u64 {
        self.header_len_with(self.is_rf64())
    }

    /// Exact length of the file.
    pub fn file_len(&self) -> u64 {
        self.header_len()
            .saturating_add(self.data_len())
            .saturating_add(self.pad_len())
    }

    /// The header: every byte before the sample data.
    pub fn header(&self) -> Vec<u8> {
        let rf64 = self.is_rf64();
        let data_len = self.data_len();
        let riff_len = self.file_len() - 8;
        let small = |value: u64| u32::try_from(value).unwrap_or(u32::MAX);
        let mut out = Vec::with_capacity(usize::try_from(self.header_len()).unwrap_or(0));
        if rf64 {
            out.extend_from_slice(b"RF64");
            out.extend_from_slice(&u32::MAX.to_le_bytes());
            out.extend_from_slice(b"WAVE");
            out.extend_from_slice(b"ds64");
            out.extend_from_slice(&28_u32.to_le_bytes());
            out.extend_from_slice(&riff_len.to_le_bytes());
            out.extend_from_slice(&data_len.to_le_bytes());
            out.extend_from_slice(&self.frames.to_le_bytes());
            out.extend_from_slice(&0_u32.to_le_bytes()); // no table
        } else {
            out.extend_from_slice(b"RIFF");
            out.extend_from_slice(&small(riff_len).to_le_bytes());
            out.extend_from_slice(b"WAVE");
        }
        let bits = self.sample.bytes() * 8;
        let block_align = self.sample.bytes().saturating_mul(self.channels);
        let tag = if self.sample.is_float() {
            FORMAT_FLOAT
        } else {
            FORMAT_PCM
        };
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&self.fmt_len().to_le_bytes());
        out.extend_from_slice(
            &(if self.extensible() {
                FORMAT_EXTENSIBLE
            } else {
                tag
            })
            .to_le_bytes(),
        );
        out.extend_from_slice(&self.channels.to_le_bytes());
        out.extend_from_slice(&self.sample_rate.to_le_bytes());
        let byte_rate = u64::from(self.sample_rate) * u64::from(block_align);
        out.extend_from_slice(&small(byte_rate).to_le_bytes());
        out.extend_from_slice(&block_align.to_le_bytes());
        out.extend_from_slice(&bits.to_le_bytes());
        if self.extensible() {
            out.extend_from_slice(&22_u16.to_le_bytes()); // cbSize
            out.extend_from_slice(&bits.to_le_bytes()); // valid bits
            out.extend_from_slice(&speaker_mask(self.channels).to_le_bytes());
            out.extend_from_slice(&tag.to_le_bytes());
            out.extend_from_slice(&SUBTYPE_TAIL);
        }
        if self.sample.is_float() {
            out.extend_from_slice(b"fact");
            out.extend_from_slice(&4_u32.to_le_bytes());
            let frames = if rf64 { u32::MAX } else { small(self.frames) };
            out.extend_from_slice(&frames.to_le_bytes());
        }
        out.extend_from_slice(b"data");
        let data = if rf64 { u32::MAX } else { small(data_len) };
        out.extend_from_slice(&data.to_le_bytes());
        out
    }
}

/// The speaker positions of `channels` channels in WAV order: mono is the
/// front centre, then stereo, 3.0, quad, 5.0, 5.1 and 7.1; none for
/// other counts.
fn speaker_mask(channels: u16) -> u32 {
    const FL: u32 = 0x1;
    const FR: u32 = 0x2;
    const FC: u32 = 0x4;
    const LFE: u32 = 0x8;
    const BL: u32 = 0x10;
    const BR: u32 = 0x20;
    const SL: u32 = 0x200;
    const SR: u32 = 0x400;
    match channels {
        1 => FC,
        2 => FL | FR,
        3 => FL | FR | FC,
        4 => FL | FR | BL | BR,
        5 => FL | FR | FC | BL | BR,
        6 => FL | FR | FC | LFE | BL | BR,
        8 => FL | FR | FC | LFE | BL | BR | SL | SR,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(sample: StemSample, channels: u16, frames: u64) -> WavShape {
        WavShape {
            sample,
            channels,
            sample_rate: 48_000,
            frames,
        }
    }

    fn u32_at(data: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(data[at..at + 4].try_into().unwrap())
    }

    fn u16_at(data: &[u8], at: usize) -> u16 {
        u16::from_le_bytes(data[at..at + 2].try_into().unwrap())
    }

    #[test]
    fn sixteen_bit_stereo_takes_the_plain_44_byte_header() {
        let wav = shape(StemSample::I16, 2, 1_000);
        let header = wav.header();
        assert_eq!(header.len(), 44);
        assert_eq!(wav.header_len(), 44);
        assert_eq!(&header[..4], b"RIFF");
        assert_eq!(u32_at(&header, 4), 44 - 8 + 4_000);
        assert_eq!(&header[8..16], b"WAVEfmt ");
        assert_eq!(u32_at(&header, 16), 16);
        assert_eq!(u16_at(&header, 20), FORMAT_PCM);
        assert_eq!(u16_at(&header, 22), 2);
        assert_eq!(u32_at(&header, 24), 48_000);
        assert_eq!(u32_at(&header, 28), 192_000);
        assert_eq!(u16_at(&header, 32), 4);
        assert_eq!(u16_at(&header, 34), 16);
        assert_eq!(&header[36..40], b"data");
        assert_eq!(u32_at(&header, 40), 4_000);
        assert_eq!(wav.file_len(), 4_044);
    }

    #[test]
    fn float_and_surround_take_the_extensible_header_and_a_fact_chunk() {
        let wav = shape(StemSample::F32, 6, 10);
        let header = wav.header();
        assert_eq!(header.len() as u64, wav.header_len());
        assert_eq!(header.len(), 12 + 8 + 40 + 12 + 8);
        assert_eq!(u32_at(&header, 16), 40);
        assert_eq!(u16_at(&header, 20), FORMAT_EXTENSIBLE);
        assert_eq!(u16_at(&header, 32), 24, "block align");
        assert_eq!(u16_at(&header, 36), 22, "cbSize");
        assert_eq!(u16_at(&header, 38), 32, "valid bits");
        assert_eq!(u32_at(&header, 40), 0x3F, "5.1");
        assert_eq!(u16_at(&header, 44), FORMAT_FLOAT);
        assert_eq!(&header[46..60], &SUBTYPE_TAIL);
        assert_eq!(&header[60..64], b"fact");
        assert_eq!(u32_at(&header, 68), 10);
        assert_eq!(&header[72..76], b"data");
        assert_eq!(u32_at(&header, 76), 240);
        assert_eq!(u64::from(u32_at(&header, 4)), wav.file_len() - 8);
        assert_eq!(speaker_mask(1), 0x4);
        assert_eq!(speaker_mask(8), 0x63F);
        assert_eq!(speaker_mask(7), 0);
    }

    #[test]
    fn odd_data_takes_a_pad_byte() {
        let wav = shape(StemSample::I24, 1, 3);
        assert_eq!(wav.data_len(), 9);
        assert_eq!(wav.pad_len(), 1);
        assert_eq!(wav.file_len(), wav.header_len() + 10);
        let header = wav.header();
        assert_eq!(u64::from(u32_at(&header, 4)), wav.file_len() - 8);
        assert_eq!(u16_at(&header, 20), FORMAT_EXTENSIBLE, "24 bits");
    }

    #[test]
    fn past_four_gibibytes_the_file_is_rf64() {
        // Three hours of 5.1 floats at 48 kHz: about 12.4 GB.
        let frames = 3 * 3_600 * 48_000;
        let wav = shape(StemSample::F32, 6, frames);
        let header = wav.header();
        assert_eq!(header.len() as u64, wav.header_len());
        assert_eq!(&header[..4], b"RF64");
        assert_eq!(u32_at(&header, 4), u32::MAX);
        assert_eq!(&header[8..16], b"WAVEds64");
        assert_eq!(u32_at(&header, 16), 28);
        let long = |at: usize| u64::from_le_bytes(header[at..at + 8].try_into().unwrap());
        assert_eq!(long(20), wav.file_len() - 8);
        assert_eq!(long(28), frames * 24);
        assert_eq!(long(36), frames);
        let data = header.len() - 8;
        assert_eq!(&header[data..data + 4], b"data");
        assert_eq!(u32_at(&header, data + 4), u32::MAX);

        // Just under the limit, RIFF stays.
        let under = shape(StemSample::I16, 2, (u64::from(u32::MAX) - 100) / 4 - 20);
        assert_eq!(&under.header()[..4], b"RIFF");
        let over = shape(StemSample::I16, 2, u64::from(u32::MAX) / 4);
        assert_eq!(&over.header()[..4], b"RF64");
    }
}
