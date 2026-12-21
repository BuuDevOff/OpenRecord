//! FLAC unit tests, with a small decoder (RFC 9639) that checks both
//! CRCs and every field the encoder writes.

use std::sync::Arc;

use openrecord_media_core::{ChannelLayout, SampleFormat};

use super::*;
use crate::pcm::PcmSample;

/// Reads bits most significant first.
struct BitReader<'a> {
    data: &'a [u8],
    bit: usize,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, bit: 0 }
    }

    fn read(&mut self, bits: u32) -> u64 {
        let mut value = 0;
        for _ in 0..bits {
            let byte = self.data[self.bit / 8];
            let set = (byte >> (7 - self.bit % 8)) & 1;
            value = (value << 1) | u64::from(set);
            self.bit += 1;
        }
        value
    }

    fn read_signed(&mut self, bits: u32) -> i64 {
        let raw = self.read(bits);
        let shift = 64 - bits;
        #[allow(clippy::cast_possible_wrap)]
        let value = ((raw << shift) as i64) >> shift;
        value
    }

    fn unary(&mut self) -> u64 {
        let mut zeros = 0;
        while self.read(1) == 0 {
            zeros += 1;
        }
        zeros
    }

    fn align(&mut self) {
        self.bit = self.bit.div_ceil(8) * 8;
    }

    fn byte(&self) -> usize {
        self.bit / 8
    }
}

/// What a decoded frame holds.
#[derive(Debug)]
struct Decoded {
    frame_number: u64,
    assignment: u64,
    sample_rate_code: u64,
    /// Interleaved.
    samples: Vec<i32>,
    subframe_types: Vec<u64>,
}

fn decode_subframe(r: &mut BitReader<'_>, n: usize, bits: u32) -> (Vec<i64>, u64) {
    assert_eq!(r.read(1), 0, "subframe padding bit");
    let kind = r.read(6);
    let shift = if r.read(1) == 1 {
        u32::try_from(r.unary()).unwrap() + 1
    } else {
        0
    };
    let bits = bits - shift;
    let mut out: Vec<i64> = Vec::with_capacity(n);
    match kind {
        0 => out.resize(n, r.read_signed(bits)),
        1 => out.extend((0..n).map(|_| r.read_signed(bits))),
        8..=12 => {
            let order = usize::try_from(kind - 8).unwrap();
            out.extend((0..order).map(|_| r.read_signed(bits)));
            let method = r.read(2);
            assert!(method <= 1, "Rice coding method");
            let width = if method == 0 { 4 } else { 5 };
            let escape = (1 << width) - 1;
            let partition_order = r.read(4);
            let size = n >> partition_order;
            assert_eq!(size << partition_order, n, "partitions split the block");
            let mut residual = Vec::with_capacity(n);
            for index in 0..1_usize << partition_order {
                let count = size - if index == 0 { order } else { 0 };
                let k = r.read(width);
                if k == escape {
                    let raw = u32::try_from(r.read(5)).unwrap();
                    residual.extend((0..count).map(|_| r.read_signed(raw)));
                } else {
                    for _ in 0..count {
                        let folded = (r.unary() << k) | r.read(u32::try_from(k).unwrap());
                        #[allow(clippy::cast_possible_wrap)]
                        let value = (folded >> 1) as i64 ^ -((folded & 1) as i64);
                        residual.push(value);
                    }
                }
            }
            for value in residual {
                let i = out.len();
                let x = |back: usize| out[i - back];
                let predicted = match order {
                    0 => 0,
                    1 => x(1),
                    2 => 2 * x(1) - x(2),
                    3 => 3 * x(1) - 3 * x(2) + x(3),
                    _ => 4 * x(1) - 6 * x(2) + 4 * x(3) - x(4),
                };
                out.push(predicted + value);
            }
        }
        other => panic!("unexpected subframe type {other}"),
    }
    for value in &mut out {
        *value <<= shift;
    }
    (out, kind)
}

/// Decode one frame of a stream of `channels` channels of `bits` bits.
fn decode_frame(frame: &[u8], channels: usize, bits: u32) -> Decoded {
    let mut r = BitReader::new(frame);
    assert_eq!(r.read(16), 0xFFF8, "sync code, fixed blocksize");
    let block_code = r.read(4);
    let sample_rate_code = r.read(4);
    let assignment = r.read(4);
    let size_code = r.read(3);
    assert_eq!(size_code, sample_size_code(bits));
    assert_eq!(r.read(1), 0);
    let first = r.read(8);
    let frame_number = if first < 0x80 {
        first
    } else {
        let extra = u8::try_from(first).unwrap().leading_ones() - 1;
        let mut value = first & (0x7F >> (extra + 1));
        for _ in 0..extra {
            let next = r.read(8);
            assert_eq!(next & 0xC0, 0x80, "continuation byte");
            value = (value << 6) | (next & 0x3F);
        }
        value
    };
    let n = match block_code {
        1 => 192,
        2..=5 => 576 << (block_code - 2),
        6 => r.read(8) + 1,
        7 => r.read(16) + 1,
        8..=15 => 256 << (block_code - 8),
        other => panic!("block size code {other}"),
    };
    let n = usize::try_from(n).unwrap();
    match sample_rate_code {
        12 => {
            r.read(8);
        }
        13 | 14 => {
            r.read(16);
        }
        _ => {}
    }
    let header_crc = crc8(&frame[..r.byte()]);
    assert_eq!(r.read(8), u64::from(header_crc), "header CRC-8");
    let widths: Vec<u32> = match assignment {
        // Left/side and mid/side: the side channel second.
        8 | 10 => vec![bits, bits + 1],
        9 => vec![bits + 1, bits],
        independent => {
            assert_eq!(usize::try_from(independent).unwrap() + 1, channels);
            vec![bits; channels]
        }
    };
    let mut decoded = Vec::new();
    let mut subframe_types = Vec::new();
    for width in widths {
        let (samples, kind) = decode_subframe(&mut r, n, width);
        decoded.push(samples);
        subframe_types.push(kind);
    }
    match assignment {
        8 => {
            let right = decoded[0].iter().zip(&decoded[1]).map(|(l, s)| l - s);
            decoded[1] = right.collect();
        }
        9 => {
            let left = decoded[0].iter().zip(&decoded[1]).map(|(s, r)| s + r);
            decoded[0] = left.collect();
        }
        10 => {
            let pairs: Vec<(i64, i64)> = decoded[0]
                .iter()
                .zip(&decoded[1])
                .map(|(&m, &s)| {
                    let mid = (m << 1) | (s & 1);
                    ((mid + s) >> 1, (mid - s) >> 1)
                })
                .collect();
            decoded[0] = pairs.iter().map(|p| p.0).collect();
            decoded[1] = pairs.iter().map(|p| p.1).collect();
        }
        _ => {}
    }
    r.align();
    let frame_crc = crc16(&frame[..r.byte()]);
    assert_eq!(r.read(16), u64::from(frame_crc), "frame CRC-16");
    assert_eq!(r.byte(), frame.len(), "nothing after the frame");
    let mut samples = Vec::with_capacity(n * channels);
    for index in 0..n {
        for channel in &decoded {
            samples.push(i32::try_from(channel[index]).unwrap());
        }
    }
    Decoded {
        frame_number,
        assignment,
        sample_rate_code,
        samples,
        subframe_types,
    }
}

/// A repeatable pseudo-random sequence (xorshift).
struct Noise(u64);

impl Noise {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// A value in [-limit, limit].
    fn sample(&mut self, limit: i32) -> i32 {
        let span = u64::try_from(limit).unwrap() * 2 + 1;
        i32::try_from(self.next() % span).unwrap() - limit
    }
}

fn tone(n: usize, channels: usize, bits: u32, amplitude: f64) -> Vec<i32> {
    let full = f64::from((1_i32 << (bits - 1)) - 1);
    let mut out = Vec::with_capacity(n * channels);
    for index in 0..n {
        for channel in 0..channels {
            #[allow(clippy::cast_precision_loss)]
            let phase = index as f64 * (0.01 + 0.013 * channel as f64);
            #[allow(clippy::cast_possible_truncation)]
            out.push((amplitude * full * phase.sin()).round() as i32);
        }
    }
    out
}

fn round_trip(samples: &[i32], channels: usize, bits: u32, rate: u32) -> Decoded {
    let mut work = Work::default();
    let frame = encode_frame(samples, channels, bits, rate, 7, &mut work);
    let decoded = decode_frame(&frame, channels, bits);
    assert_eq!(decoded.samples, samples, "{channels} ch, {bits} bits");
    assert_eq!(decoded.frame_number, 7);
    decoded
}

#[test]
fn crcs_match_their_check_values() {
    assert_eq!(crc8(b"123456789"), 0xF4);
    assert_eq!(crc16(b"123456789"), 0xFEE8);
}

#[test]
fn frame_numbers_use_the_utf8_coding() {
    for (value, expected) in [
        (0_u64, vec![0x00]),
        (0x7F, vec![0x7F]),
        (0x80, vec![0xC2, 0x80]),
        (0x7FF, vec![0xDF, 0xBF]),
        (0x800, vec![0xE0, 0xA0, 0x80]),
        (0xFFFF, vec![0xEF, 0xBF, 0xBF]),
        (0x7FFF_FFFF, vec![0xFD, 0xBF, 0xBF, 0xBF, 0xBF, 0xBF]),
        (
            0xF_FFFF_FFFF,
            vec![0xFE, 0xBF, 0xBF, 0xBF, 0xBF, 0xBF, 0xBF],
        ),
    ] {
        let mut w = BitWriter::default();
        put_coded_number(&mut w, value);
        assert_eq!(w.bytes, expected, "{value:#x}");
    }
}

#[test]
fn header_codes_follow_the_tables() {
    assert_eq!(block_size_code(4096), (12, None));
    assert_eq!(block_size_code(192), (1, None));
    assert_eq!(block_size_code(4608), (5, None));
    assert_eq!(block_size_code(100), (6, Some((99, 8))));
    assert_eq!(block_size_code(1000), (7, Some((999, 16))));
    assert_eq!(sample_rate_code(48_000), (10, None));
    assert_eq!(sample_rate_code(44_100), (9, None));
    assert_eq!(sample_rate_code(12_000), (12, Some((12, 8))));
    assert_eq!(sample_rate_code(11_025), (13, Some((11_025, 16))));
    assert_eq!(sample_rate_code(352_800), (14, Some((35_280, 16))));
    assert_eq!(sample_rate_code(655_349), (0, None));
}

#[test]
fn stream_info_packs_its_fields() {
    let info = StreamInfo {
        min_block_size: 4096,
        max_block_size: 4096,
        min_frame_size: 0x01_0203,
        max_frame_size: 0x04_0506,
        sample_rate: 48_000,
        channels: 2,
        bits_per_sample: 24,
        total_samples: 0x1_2345_6789,
        md5: [0; 16],
    };
    let header = info.to_flac_header();
    assert_eq!(&header[..8], b"fLaC\x80\x00\x00\x22");
    assert_eq!(
        &header[8..26],
        &[
            0x10, 0x00, 0x10, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06,
            // 48000 = 0x0BB80 in 20 bits, channels - 1 = 1, bits - 1 = 23,
            // then 36 bits of sample count.
            0x0B, 0xB8, 0x03, 0x71, 0x23, 0x45, 0x67, 0x89
        ]
    );
    assert_eq!(header.len(), 42);
}

#[test]
fn signals_round_trip_bit_exactly() {
    let mut noise = Noise(0x9E37_79B9_7F4A_7C15);
    for bits in [16, 24] {
        let full = (1 << (bits - 1)) - 1;
        let min = -(1 << (bits - 1));
        for channels in [1, 2, 6, 8] {
            for n in [4096, 1000, 100, 17, 1] {
                round_trip(&tone(n, channels, bits, 0.5), channels, bits, 48_000);
                let random: Vec<i32> = (0..n * channels).map(|_| noise.sample(full)).collect();
                round_trip(&random, channels, bits, 44_100);
                let quiet: Vec<i32> = (0..n * channels).map(|_| noise.sample(3)).collect();
                round_trip(&quiet, channels, bits, 22_050);
                // Full-scale square wave: the widest residuals.
                let square: Vec<i32> = (0..n * channels)
                    .map(|i| if (i / channels) % 2 == 0 { full } else { min })
                    .collect();
                round_trip(&square, channels, bits, 96_000);
            }
        }
    }
}

#[test]
fn subframe_kinds_fit_the_signal() {
    // Silence is a constant subframe.
    let decoded = round_trip(&[0; 2048], 1, 16, 48_000);
    assert_eq!(decoded.subframe_types, vec![0]);
    // A smooth tone is predicted.
    let decoded = round_trip(&tone(4096, 1, 16, 0.5), 1, 16, 48_000);
    assert!((8..=12).contains(&decoded.subframe_types[0]));
    // White noise at full scale does not compress: verbatim.
    let mut noise = Noise(7);
    let random: Vec<i32> = (0..4096).map(|_| noise.sample(32_767)).collect();
    let decoded = round_trip(&random, 1, 16, 48_000);
    assert_eq!(decoded.subframe_types, vec![1]);
    // 16-bit values in a 24-bit stream: 8 wasted bits, still predicted.
    let wide: Vec<i32> = tone(4096, 1, 16, 0.5).iter().map(|s| s << 8).collect();
    let mut work = Work::default();
    let narrow_len = encode_frame(&tone(4096, 1, 16, 0.5), 1, 16, 48_000, 0, &mut work).len();
    let wide_len = encode_frame(&wide, 1, 24, 48_000, 0, &mut work).len();
    assert!(wide_len <= narrow_len + 2, "{wide_len} vs {narrow_len}");
    round_trip(&wide, 1, 24, 48_000);
}

#[test]
fn stereo_frames_decorrelate() {
    // The same signal on both sides: the side channel is all zeros.
    let mono = tone(4096, 1, 16, 0.5);
    let same: Vec<i32> = mono.iter().flat_map(|&s| [s, s]).collect();
    let decoded = round_trip(&same, 2, 16, 48_000);
    assert_ne!(decoded.assignment, 1, "a side channel is used");
    assert!(decoded.subframe_types.contains(&0), "the side is constant");
    // Unrelated noise on each side stays independent.
    let mut noise = Noise(11);
    let random: Vec<i32> = (0..8192).map(|_| noise.sample(32_767)).collect();
    assert_eq!(round_trip(&random, 2, 16, 48_000).assignment, 1);
    // The extremes of the side channel fit in its extra bit.
    let extremes: Vec<i32> = (0..512)
        .flat_map(|i| {
            if i % 2 == 0 {
                [32_767, -32_768]
            } else {
                [-32_768, 32_767]
            }
        })
        .collect();
    round_trip(&extremes, 2, 16, 48_000);
}

#[test]
fn odd_sample_rates_are_coded_in_the_header() {
    for (rate, code) in [
        (48_000, 10),
        (12_000, 12),
        (11_025, 13),
        (352_800, 14),
        (655_349, 0),
    ] {
        let decoded = round_trip(&tone(256, 2, 16, 0.3), 2, 16, rate);
        assert_eq!(decoded.sample_rate_code, code, "{rate} Hz");
    }
}

fn config(channels: u8) -> AudioEncoderConfig {
    AudioEncoderConfig {
        codec: AudioCodec::Flac,
        sample_rate: 48_000,
        channels,
        bitrate_kbps: 0,
    }
}

fn frame(at: i64, samples: &[f32], layout: ChannelLayout) -> AudioFrame {
    let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    AudioFrame {
        format: SampleFormat::F32Interleaved,
        layout,
        sample_rate: 48_000,
        samples_per_channel: u32::try_from(samples.len() / usize::from(layout.channel_count()))
            .unwrap(),
        data: Arc::from(bytes),
        pts: Timestamp::new(at, 48_000),
    }
}

#[test]
fn configs_are_checked() {
    assert!(validate_flac(&config(2)).is_ok());
    assert!(validate_flac(&config(8)).is_ok());
    assert!(validate_flac(&config(0)).is_err());
    assert!(validate_flac(&config(9)).is_err());
    assert!(validate_flac(&AudioEncoderConfig {
        sample_rate: 700_000,
        ..config(2)
    })
    .is_err());
    assert!(validate_flac(&AudioEncoderConfig {
        codec: AudioCodec::Pcm,
        ..config(2)
    })
    .is_err());
    assert!(FlacEncoder::open_with_block_size(config(2), FlacDepth::S16, 15).is_err());
    assert!(FlacEncoder::open_with_block_size(config(2), FlacDepth::S16, 65_536).is_err());
    for depth in FlacDepth::ALL {
        assert_eq!(FlacDepth::from_backend_id(depth.backend_id()), Some(depth));
    }
}

#[test]
fn the_encoder_frames_stamps_and_describes_the_stream() {
    for depth in FlacDepth::ALL {
        let mut encoder = FlacEncoder::open_with_block_size(config(2), depth, 1000).unwrap();
        let before = encoder.codec_config().unwrap();
        assert_eq!(&before[..4], b"fLaC");
        assert_eq!(&before[12..18], &[0, 0, 0, 0, 0, 0], "frame sizes unknown");
        let mut fed = Vec::new();
        let mut out = Vec::new();
        for k in 0..5_i64 {
            let block: Vec<f32> = (0..700 * 2)
                .map(|i| {
                    #[allow(clippy::cast_precision_loss)]
                    let t = (k * 700 + i / 2) as f32;
                    0.3 * (t * 0.02).sin() + if i % 2 == 0 { 0.0 } else { 0.1 }
                })
                .collect();
            fed.extend_from_slice(&block);
            encoder
                .feed(&frame(900 + k * 700, &block, ChannelLayout::Stereo))
                .unwrap();
            encoder.drain(&mut out).unwrap();
        }
        // 3500 sample frames: three blocks of 1000, then 500 at the flush.
        assert_eq!(out.len(), 3);
        encoder.flush(&mut out).unwrap();
        assert_eq!(out.len(), 4);
        let ticks: Vec<i64> = out.iter().map(|p| p.pts.ticks).collect();
        assert_eq!(ticks, vec![900, 1900, 2900, 3900]);
        assert!(out.iter().all(|p| p.pts == p.dts && p.is_keyframe));

        let mut decoded = Vec::new();
        for (index, packet) in out.iter().enumerate() {
            let frame = decode_frame(&packet.data, 2, depth.bits());
            assert_eq!(frame.frame_number, index as u64);
            decoded.extend(frame.samples);
        }
        let expected: Vec<i32> = fed
            .iter()
            .map(|&s| match depth {
                FlacDepth::S16 => i32::from(i16::from_f32(s).0),
                FlacDepth::S24 => I24::from_f32(s).0 .0,
            })
            .collect();
        assert_eq!(decoded, expected);

        let info = encoder.stream_info();
        assert_eq!(info.total_samples, 3500);
        assert_eq!(info.min_block_size, 1000);
        let sizes: Vec<u32> = out
            .iter()
            .map(|p| u32::try_from(p.data.len()).unwrap())
            .collect();
        assert_eq!(info.min_frame_size, *sizes.iter().min().unwrap());
        assert_eq!(info.max_frame_size, *sizes.iter().max().unwrap());
        let after = encoder.codec_config().unwrap();
        assert_eq!(after.as_ref(), info.to_flac_header().as_slice());
        assert!(encoder
            .feed(&frame(5000, &[0.0, 0.0], ChannelLayout::Stereo))
            .is_err());
    }
}
