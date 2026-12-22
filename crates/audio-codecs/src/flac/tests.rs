//! FLAC unit tests: every frame the encoder writes is read back by the
//! crate's decoder ([`decode`]), which checks both CRCs.

use std::sync::Arc;

use openrecord_media_core::{ChannelLayout, SampleFormat};

use super::decode::DecodedFrame;
use super::*;
use crate::pcm::PcmSample;

/// The STREAMINFO of a stream of `channels` channels of `bits` bits at
/// `rate` hertz, as the decoder needs it.
fn info(channels: usize, bits: u32, rate: u32) -> StreamInfo {
    StreamInfo {
        min_block_size: 16,
        max_block_size: 65_535,
        min_frame_size: 0,
        max_frame_size: 0,
        sample_rate: rate,
        channels: u8::try_from(channels).unwrap(),
        bits_per_sample: u8::try_from(bits).unwrap(),
        total_samples: 0,
        md5: [0; 16],
    }
}

/// Decode one whole frame of a stream of `channels` channels of `bits`
/// bits with the crate's decoder, which checks both CRCs.
fn decode_frame(frame: &[u8], channels: usize, bits: u32) -> DecodedFrame {
    let decoded = decode::decode_frame(frame, &info(channels, bits, 48_000)).unwrap();
    assert_eq!(decoded.len, frame.len(), "nothing after the frame");
    assert!(!decoded.variable_block_size);
    decoded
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

fn round_trip(samples: &[i32], channels: usize, bits: u32, rate: u32) -> DecodedFrame {
    let mut work = Work::default();
    let frame = encode_frame(samples, channels, bits, rate, 7, &mut work);
    let decoded = decode::decode_frame(&frame, &info(channels, bits, rate)).unwrap();
    assert_eq!(decoded.len, frame.len(), "nothing after the frame");
    assert_eq!(decoded.samples, samples, "{channels} ch, {bits} bits");
    assert_eq!(decoded.number, 7);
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
    assert!(matches!(decoded.subframe_types[0], 8..=12 | 32..=63));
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
    assert_ne!(decoded.channel_assignment, 1, "a side channel is used");
    assert!(decoded.subframe_types.contains(&0), "the side is constant");
    // Unrelated noise on each side stays independent.
    let mut noise = Noise(11);
    let random: Vec<i32> = (0..8192).map(|_| noise.sample(32_767)).collect();
    assert_eq!(round_trip(&random, 2, 16, 48_000).channel_assignment, 1);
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
            assert_eq!(frame.number, index as u64);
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

/// A high tone with a little noise: fixed predictors, made for slow
/// signals, leave most of it; a linear predictor of the block does not.
fn high_tone(n: usize, bits: u32, seed: u64) -> Vec<i32> {
    let full = f64::from((1_i32 << (bits - 1)) - 1);
    let mut noise = Noise(seed);
    (0..n)
        .map(|index| {
            #[allow(clippy::cast_precision_loss)]
            let t = index as f64;
            let value = 0.4 * full * (t * 2.1).sin() + 0.2 * full * (t * 0.7).sin();
            #[allow(clippy::cast_possible_truncation)]
            let value = value.round() as i32;
            value + noise.sample(1 << (bits - 12))
        })
        .collect()
}

#[test]
fn linear_prediction_beats_the_fixed_predictors_where_they_fail() {
    for bits in [16, 24] {
        let samples = high_tone(4096, bits, 3);
        let decoded = round_trip(&samples, 1, bits, 48_000);
        let kind = decoded.subframe_types[0];
        assert!(
            (32..=63).contains(&kind),
            "{bits} bits: subframe type {kind}"
        );
        let order = usize::from(kind - 31);
        assert!(order <= MAX_LPC_ORDER, "within the streamable subset");

        // The frame is smaller than the best fixed predictor's.
        let mut work = Work::default();
        let lpc = plan_subframe(&samples, bits, &mut work);
        let mut fixed_best = u64::MAX;
        for order in 0..=MAX_FIXED_ORDER {
            fixed_residual(&samples, order, &mut work.residual);
            let (cost, ..) = plan_residual(&work.residual, samples.len(), order, &mut work.sums);
            fixed_best = fixed_best.min(cost + order as u64 * u64::from(bits));
        }
        assert!(
            lpc.cost * 10 < fixed_best * 9,
            "{bits} bits: LPC {} bits, fixed {fixed_best}",
            lpc.cost
        );
        let frame = encode_frame(&samples, 1, bits, 48_000, 0, &mut work);
        assert!(
            frame.len() as u64 * 8 <= lpc.cost + 128,
            "the estimate bounds the size"
        );
    }
    // Stereo, every channel assignment's subframes, LPC included.
    for bits in [16, 24] {
        let left = high_tone(4096, bits, 5);
        let right = high_tone(4096, bits, 9);
        let stereo: Vec<i32> = left
            .iter()
            .zip(&right)
            .flat_map(|(&l, &r)| [l, r])
            .collect();
        let decoded = round_trip(&stereo, 2, bits, 48_000);
        assert!(decoded.subframe_types.iter().any(|kind| *kind >= 32));
    }
}

#[test]
fn quantized_coefficients_stay_in_their_precision() {
    assert_eq!(quantize_lpc(&[0.0, 0.0], 12), None);
    // 1.5 needs one integer bit: 12 bits, sign included, leave a shift
    // of 10.
    let (shift, q) = quantize_lpc(&[1.5, -0.75], 12).unwrap();
    assert_eq!(shift, 10);
    assert_eq!(q, vec![1536, -768]);
    // Tiny coefficients: the shift stops at 15.
    let (shift, q) = quantize_lpc(&[0.001], 12).unwrap();
    assert_eq!(shift, MAX_LPC_SHIFT);
    assert_eq!(q, vec![33]);
    // Too large for a non-negative shift.
    assert_eq!(quantize_lpc(&[5000.0], 12), None);
    for precision in [7, 12, 15] {
        let limit = 1_i32 << (precision - 1);
        let (_, q) = quantize_lpc(&[1.99, -1.99, 0.5], precision).unwrap();
        assert!(q.iter().all(|c| (-limit..limit).contains(c)), "{q:?}");
    }
}

#[test]
fn the_decoder_refuses_damaged_frames_without_panicking() {
    let samples = high_tone(1024, 16, 13);
    let stereo: Vec<i32> = samples.iter().flat_map(|&s| [s, s / 2]).collect();
    let mut work = Work::default();
    let frame = encode_frame(&stereo, 2, 16, 48_000, 3, &mut work);
    let stream = info(2, 16, 48_000);
    assert!(decode::decode_frame(&frame, &stream).is_ok());
    for len in 0..frame.len() {
        assert!(
            decode::decode_frame(&frame[..len], &stream).is_err(),
            "cut at {len}"
        );
    }
    for index in 0..frame.len() {
        let mut damaged = frame.clone();
        damaged[index] ^= 0x10;
        assert!(
            decode::decode_frame(&damaged, &stream).is_err(),
            "byte {index}"
        );
    }
    assert!(decode::decode_frame(&frame, &info(1, 16, 48_000)).is_err());
}

#[test]
fn a_whole_stream_decodes_from_its_record_and_packets() {
    for depth in FlacDepth::ALL {
        let mut encoder = FlacEncoder::open(config(2), depth).unwrap();
        let mut fed = Vec::new();
        let mut out = Vec::new();
        for k in 0..12_i64 {
            let block: Vec<f32> = (0..1000 * 2)
                .map(|i| {
                    #[allow(clippy::cast_precision_loss)]
                    let t = (k * 1000 + i / 2) as f32;
                    0.4 * (t * 1.9).sin() + 0.1 * (t * 0.05).sin()
                })
                .collect();
            fed.extend_from_slice(&block);
            encoder
                .feed(&frame(k * 1000, &block, ChannelLayout::Stereo))
                .unwrap();
        }
        encoder.flush(&mut out).unwrap();
        let mut file = encoder.codec_config().unwrap().to_vec();
        for packet in &out {
            file.extend_from_slice(&packet.data);
        }
        let (info, decoded) = decode::decode_file(&file).unwrap();
        assert_eq!(info, encoder.stream_info());
        let expected: Vec<i32> = fed
            .iter()
            .map(|&s| match depth {
                FlacDepth::S16 => i32::from(i16::from_f32(s).0),
                FlacDepth::S24 => I24::from_f32(s).0 .0,
            })
            .collect();
        assert_eq!(decoded, expected, "{depth:?}");
        // A sample count STREAMINFO does not agree with is refused.
        let mut wrong = file.clone();
        wrong[25] ^= 1;
        assert!(decode::decode_file(&wrong).is_err());
        assert!(decode::read_stream_info(b"fLaC").is_err());
        assert!(decode::read_stream_info(b"OggS").is_err());
    }
}
