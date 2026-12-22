//! Wave format parsing and sample conversion, free of platform code so
//! it is unit-tested everywhere.
//!
//! WASAPI describes formats with a `WAVEFORMATEX`, often extended to a
//! `WAVEFORMATEXTENSIBLE` that adds the valid bits per sample, the
//! speaker mask and a sub-format GUID. The structures are packed and
//! little-endian; they are parsed here from their raw bytes, never
//! through field references.
//!
//! References:
//! <https://learn.microsoft.com/en-us/windows/win32/api/mmreg/ns-mmreg-waveformatex>,
//! <https://learn.microsoft.com/en-us/windows/win32/api/mmreg/ns-mmreg-waveformatextensible>.

use openrecord_application::ports::audio::{DeviceFormat, SampleEncoding};

/// `WAVE_FORMAT_PCM`.
pub const WAVE_FORMAT_PCM: u16 = 1;
/// `WAVE_FORMAT_IEEE_FLOAT`.
pub const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
/// `WAVE_FORMAT_EXTENSIBLE`.
pub const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;

/// `KSDATAFORMAT_SUBTYPE_PCM` in memory order
/// (00000001-0000-0010-8000-00aa00389b71).
pub const SUBTYPE_PCM: [u8; 16] = [
    0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
];
/// `KSDATAFORMAT_SUBTYPE_IEEE_FLOAT` in memory order
/// (00000003-0000-0010-8000-00aa00389b71).
pub const SUBTYPE_IEEE_FLOAT: [u8; 16] = [
    0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
];

/// Size of `WAVEFORMATEX` without its trailing extra bytes.
pub const WAVEFORMATEX_SIZE: usize = 18;
/// Extra bytes of a `WAVEFORMATEXTENSIBLE`.
pub const EXTENSIBLE_EXTRA: usize = 22;

/// A parsed wave format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WaveFormat {
    /// Frames per second.
    pub sample_rate: u32,
    /// Interleaved channels.
    pub channels: u16,
    /// Speaker mask (`0` when the format does not carry one).
    pub channel_mask: u32,
    /// Sample encoding.
    pub encoding: SampleEncoding,
    /// Bytes per frame.
    pub block_align: u16,
}

impl WaveFormat {
    /// As a port [`DeviceFormat`].
    #[must_use]
    pub fn device_format(&self) -> DeviceFormat {
        DeviceFormat {
            sample_rate: self.sample_rate,
            channels: self.channels,
            channel_mask: self.channel_mask,
            encoding: self.encoding,
        }
    }
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// Parse a `WAVEFORMATEX` or `WAVEFORMATEXTENSIBLE` from its bytes.
pub fn parse_wave_format(bytes: &[u8]) -> Result<WaveFormat, String> {
    if bytes.len() < WAVEFORMATEX_SIZE {
        return Err(format!("wave format too short: {} bytes", bytes.len()));
    }
    let tag = u16_at(bytes, 0);
    let channels = u16_at(bytes, 2);
    let sample_rate = u32_at(bytes, 4);
    let block_align = u16_at(bytes, 12);
    let bits = u16_at(bytes, 14);
    let extra = usize::from(u16_at(bytes, 16));
    if channels == 0 || sample_rate == 0 {
        return Err(format!(
            "empty wave format: {sample_rate} Hz, {channels} channels"
        ));
    }
    let (encoding, channel_mask) = match tag {
        WAVE_FORMAT_IEEE_FLOAT if bits == 32 => (SampleEncoding::Float32, 0),
        WAVE_FORMAT_PCM => (pcm_encoding(bits, bits)?, 0),
        WAVE_FORMAT_EXTENSIBLE => {
            if extra < EXTENSIBLE_EXTRA || bytes.len() < WAVEFORMATEX_SIZE + EXTENSIBLE_EXTRA {
                return Err("truncated WAVEFORMATEXTENSIBLE".into());
            }
            let valid_bits = match u16_at(bytes, 18) {
                0 => bits,
                valid => valid,
            };
            let mask = u32_at(bytes, 20);
            let sub_format = &bytes[24..40];
            let encoding = if sub_format == SUBTYPE_IEEE_FLOAT && bits == 32 {
                SampleEncoding::Float32
            } else if sub_format == SUBTYPE_PCM {
                pcm_encoding(bits, valid_bits)?
            } else {
                return Err(format!(
                    "unsupported sub-format {sub_format:02x?}, {bits} bits"
                ));
            };
            (encoding, mask)
        }
        _ => return Err(format!("unsupported format tag {tag:#06x}, {bits} bits")),
    };
    if usize::from(block_align) != encoding.bytes() * usize::from(channels) {
        return Err(format!(
            "block align {block_align} does not match {channels} channels of {encoding:?}"
        ));
    }
    Ok(WaveFormat {
        sample_rate,
        channels,
        channel_mask,
        encoding,
        block_align,
    })
}

fn pcm_encoding(container_bits: u16, valid_bits: u16) -> Result<SampleEncoding, String> {
    match (container_bits, valid_bits) {
        (16, 16) => Ok(SampleEncoding::Int16),
        (24, 24) => Ok(SampleEncoding::Int24),
        (32, 24) => Ok(SampleEncoding::Int24In32),
        (32, 32) => Ok(SampleEncoding::Int32),
        _ => Err(format!(
            "unsupported PCM layout: {valid_bits} valid bits in {container_bits}"
        )),
    }
}

/// Convert `samples` interleaved samples of `encoding` from `bytes` to
/// `f32` in `out`. Real time: no allocation. Returns the number of
/// samples written (bounded by both buffers).
pub fn convert_to_f32(encoding: SampleEncoding, bytes: &[u8], out: &mut [f32]) -> usize {
    let width = encoding.bytes();
    let count = (bytes.len() / width).min(out.len());
    let source = &bytes[..count * width];
    let out = &mut out[..count];
    match encoding {
        SampleEncoding::Float32 => {
            for (sample, raw) in out.iter_mut().zip(source.as_chunks::<4>().0) {
                *sample = f32::from_le_bytes(*raw);
            }
        }
        SampleEncoding::Int16 => {
            for (sample, raw) in out.iter_mut().zip(source.as_chunks::<2>().0) {
                *sample = f32::from(i16::from_le_bytes(*raw)) / 32_768.0;
            }
        }
        SampleEncoding::Int24 => {
            for (sample, raw) in out.iter_mut().zip(source.as_chunks::<3>().0) {
                // Place the 24 bits at the top of an i32 to sign-extend.
                let value = i32::from_le_bytes([0, raw[0], raw[1], raw[2]]);
                #[allow(clippy::cast_precision_loss)]
                let scaled = value as f32 / 2_147_483_648.0;
                *sample = scaled;
            }
        }
        // 24-in-32 is left-justified, so both scale by 2^31.
        SampleEncoding::Int24In32 | SampleEncoding::Int32 => {
            for (sample, raw) in out.iter_mut().zip(source.as_chunks::<4>().0) {
                #[allow(clippy::cast_precision_loss)]
                let scaled = i32::from_le_bytes(*raw) as f32 / 2_147_483_648.0;
                *sample = scaled;
            }
        }
    }
    count
}

/// The usual speaker mask for `channels` channels: mono is front
/// centre, stereo front left and right, six channels 5.1 and eight 7.1
/// (the `KSAUDIO_SPEAKER_*` masks); 0 (no positions) otherwise.
#[must_use]
pub const fn default_channel_mask(channels: u16) -> u32 {
    match channels {
        1 => 0x4,
        2 => 0x3,
        6 => 0x3F,
        8 => 0x63F,
        _ => 0,
    }
}

/// The bytes of a `WAVEFORMATEXTENSIBLE` for interleaved 32-bit float
/// at `sample_rate` with `channels` channels at the positions of
/// `channel_mask` ([`default_channel_mask`] when 0): what a render
/// stream asks WASAPI for (ADR-0199).
#[must_use]
pub fn float_extensible(sample_rate: u32, channels: u16, channel_mask: u32) -> Vec<u8> {
    let block_align = channels.saturating_mul(4);
    let mask = if channel_mask == 0 {
        default_channel_mask(channels)
    } else {
        channel_mask
    };
    let mut bytes = Vec::with_capacity(WAVEFORMATEX_SIZE + EXTENSIBLE_EXTRA);
    bytes.extend_from_slice(&WAVE_FORMAT_EXTENSIBLE.to_le_bytes());
    bytes.extend_from_slice(&channels.to_le_bytes());
    bytes.extend_from_slice(&sample_rate.to_le_bytes());
    bytes.extend_from_slice(
        &sample_rate
            .saturating_mul(u32::from(block_align))
            .to_le_bytes(),
    );
    bytes.extend_from_slice(&block_align.to_le_bytes());
    bytes.extend_from_slice(&32_u16.to_le_bytes());
    #[allow(clippy::cast_possible_truncation)]
    bytes.extend_from_slice(&(EXTENSIBLE_EXTRA as u16).to_le_bytes());
    bytes.extend_from_slice(&32_u16.to_le_bytes());
    bytes.extend_from_slice(&mask.to_le_bytes());
    bytes.extend_from_slice(&SUBTYPE_IEEE_FLOAT);
    bytes
}

/// Write `samples` as little-endian 32-bit floats into `out`. Real
/// time: no allocation. Returns the samples written (bounded by both
/// buffers).
pub fn write_f32_le(samples: &[f32], out: &mut [u8]) -> usize {
    let (chunks, _) = out.as_chunks_mut::<4>();
    let count = samples.len().min(chunks.len());
    for (raw, sample) in chunks.iter_mut().zip(&samples[..count]) {
        *raw = sample.to_le_bytes();
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_render_format_reads_back_as_the_float_format_asked_for() {
        let bytes = float_extensible(48_000, 2, 0);
        assert_eq!(bytes.len(), WAVEFORMATEX_SIZE + EXTENSIBLE_EXTRA);
        let wave = parse_wave_format(&bytes).unwrap();
        assert_eq!(wave.sample_rate, 48_000);
        assert_eq!(wave.channels, 2);
        assert_eq!(wave.channel_mask, 0x3);
        assert_eq!(wave.encoding, SampleEncoding::Float32);
        assert_eq!(wave.block_align, 8);
        let surround = parse_wave_format(&float_extensible(44_100, 6, 0)).unwrap();
        assert_eq!(surround.channel_mask, 0x3F);
        assert_eq!(surround.block_align, 24);
        let custom = parse_wave_format(&float_extensible(48_000, 2, 0x600)).unwrap();
        assert_eq!(custom.channel_mask, 0x600);
        assert_eq!(default_channel_mask(1), 0x4);
        assert_eq!(default_channel_mask(8), 0x63F);
        assert_eq!(default_channel_mask(3), 0);
    }

    #[test]
    fn floats_are_written_little_endian_and_read_back_unchanged() {
        let samples = [0.5_f32, -1.0, 0.25, 1.0e-7];
        let mut bytes = [0_u8; 16];
        assert_eq!(write_f32_le(&samples, &mut bytes), 4);
        let mut back = [0.0_f32; 4];
        convert_to_f32(SampleEncoding::Float32, &bytes, &mut back);
        assert_eq!(back, samples);
        // Bounded by the shorter buffer.
        let mut short = [0_u8; 9];
        assert_eq!(write_f32_le(&samples, &mut short), 2);
        assert_eq!(short[8], 0);
    }

    fn wave_format_ex(tag: u16, channels: u16, rate: u32, bits: u16, extra: u16) -> Vec<u8> {
        let block = channels * bits / 8;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&tag.to_le_bytes());
        bytes.extend_from_slice(&channels.to_le_bytes());
        bytes.extend_from_slice(&rate.to_le_bytes());
        bytes.extend_from_slice(&(rate * u32::from(block)).to_le_bytes());
        bytes.extend_from_slice(&block.to_le_bytes());
        bytes.extend_from_slice(&bits.to_le_bytes());
        bytes.extend_from_slice(&extra.to_le_bytes());
        bytes
    }

    fn extensible(
        channels: u16,
        rate: u32,
        bits: u16,
        valid: u16,
        mask: u32,
        sub: [u8; 16],
    ) -> Vec<u8> {
        let mut bytes = wave_format_ex(WAVE_FORMAT_EXTENSIBLE, channels, rate, bits, 22);
        bytes.extend_from_slice(&valid.to_le_bytes());
        bytes.extend_from_slice(&mask.to_le_bytes());
        bytes.extend_from_slice(&sub);
        bytes
    }

    #[test]
    fn parses_the_usual_shared_mode_mix_format() {
        // What GetMixFormat returns on most systems: 48 kHz stereo float.
        let format =
            parse_wave_format(&extensible(2, 48_000, 32, 32, 0x3, SUBTYPE_IEEE_FLOAT)).unwrap();
        assert_eq!(
            format,
            WaveFormat {
                sample_rate: 48_000,
                channels: 2,
                channel_mask: 0x3,
                encoding: SampleEncoding::Float32,
                block_align: 8,
            }
        );
        let surround =
            parse_wave_format(&extensible(6, 44_100, 32, 32, 0x3F, SUBTYPE_IEEE_FLOAT)).unwrap();
        assert_eq!((surround.channels, surround.channel_mask), (6, 0x3F));
    }

    #[test]
    fn parses_pcm_layouts() {
        let cases = [
            (16, 16, SampleEncoding::Int16),
            (24, 24, SampleEncoding::Int24),
            (32, 24, SampleEncoding::Int24In32),
            (32, 32, SampleEncoding::Int32),
        ];
        for (bits, valid, encoding) in cases {
            let format =
                parse_wave_format(&extensible(2, 96_000, bits, valid, 0x3, SUBTYPE_PCM)).unwrap();
            assert_eq!(format.encoding, encoding, "{bits}/{valid}");
        }
        let plain = parse_wave_format(&wave_format_ex(WAVE_FORMAT_PCM, 1, 16_000, 16, 0)).unwrap();
        assert_eq!(
            (plain.encoding, plain.channel_mask),
            (SampleEncoding::Int16, 0)
        );
        let float =
            parse_wave_format(&wave_format_ex(WAVE_FORMAT_IEEE_FLOAT, 2, 48_000, 32, 0)).unwrap();
        assert_eq!(float.encoding, SampleEncoding::Float32);
    }

    #[test]
    fn rejects_what_it_cannot_convert() {
        assert!(parse_wave_format(&[0; 10]).is_err());
        assert!(parse_wave_format(&wave_format_ex(WAVE_FORMAT_PCM, 2, 48_000, 8, 0)).is_err());
        assert!(parse_wave_format(&wave_format_ex(0x0055, 2, 48_000, 16, 0)).is_err());
        assert!(
            parse_wave_format(&wave_format_ex(WAVE_FORMAT_IEEE_FLOAT, 2, 48_000, 64, 0)).is_err()
        );
        let mut truncated = extensible(2, 48_000, 32, 32, 3, SUBTYPE_IEEE_FLOAT);
        truncated.truncate(30);
        assert!(parse_wave_format(&truncated).is_err());
        let mut unknown = SUBTYPE_PCM;
        unknown[0] = 0x92;
        assert!(parse_wave_format(&extensible(2, 48_000, 16, 16, 3, unknown)).is_err());
        assert!(parse_wave_format(&wave_format_ex(WAVE_FORMAT_PCM, 0, 48_000, 16, 0)).is_err());
    }

    #[test]
    fn converts_every_encoding_to_float() {
        let mut out = [0.0_f32; 4];
        let float: Vec<u8> = [0.5_f32, -1.0, 0.25, 0.0]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        assert_eq!(convert_to_f32(SampleEncoding::Float32, &float, &mut out), 4);
        assert_eq!(out, [0.5, -1.0, 0.25, 0.0]);

        let int16: Vec<u8> = [16_384_i16, -32_768, 32_767, 0]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        convert_to_f32(SampleEncoding::Int16, &int16, &mut out);
        assert_eq!(out[..2], [0.5, -1.0]);
        assert!((out[2] - 1.0).abs() < 1e-4);

        // 24-bit: 0x400000 = +0.5, 0x800000 = -1.0.
        let int24 = [
            0x00, 0x00, 0x40, 0x00, 0x00, 0x80, 0xFF, 0xFF, 0xFF, 0, 0, 0,
        ];
        convert_to_f32(SampleEncoding::Int24, &int24, &mut out);
        assert_eq!(out[..2], [0.5, -1.0]);
        assert!(out[2] < 0.0 && out[2] > -1e-6);

        let int32: Vec<u8> = [0x4000_0000_i32, i32::MIN, 0, 0x2000_0000]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        convert_to_f32(SampleEncoding::Int24In32, &int32, &mut out);
        assert_eq!(out, [0.5, -1.0, 0.0, 0.25]);
        convert_to_f32(SampleEncoding::Int32, &int32, &mut out);
        assert_eq!(out, [0.5, -1.0, 0.0, 0.25]);

        // Bounded by the shorter buffer.
        let mut short = [0.0_f32; 2];
        assert_eq!(
            convert_to_f32(SampleEncoding::Float32, &float, &mut short),
            2
        );
    }
}
