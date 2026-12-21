//! Samples over full scale at the encoders (TASK 6.11): the engine never
//! clips, so the PCM and FLAC encoders are where a signal over full scale
//! meets an integer range. Every such sample must saturate with its sign
//! kept (never wrap around), be counted, and leave the rest untouched; a
//! value that is not a number becomes silence and is counted too.

use std::sync::Arc;

use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, EncodedPacket,
};
use openrecord_audio_codecs::flac::{FlacDepth, FlacEncoder};
use openrecord_audio_codecs::lpcm::{PcmEncoder, PcmFormat};
use openrecord_media_core::{AudioFrame, ChannelLayout, SampleFormat, Timestamp};

const RATE: u32 = 48_000;

/// Values at and around every edge: full scale, just over it, far over
/// it, the largest floats, infinities, NaN, the smallest normal float and
/// a negative zero.
const EDGES: [f32; 20] = [
    0.0,
    0.5,
    -0.5,
    1.0,
    -1.0,
    1.000_000_1,
    -1.000_000_1,
    1.5,
    -1.5,
    4.0,
    -4.0,
    1.0e9,
    -1.0e9,
    f32::MAX,
    f32::MIN,
    f32::INFINITY,
    f32::NEG_INFINITY,
    f32::NAN,
    f32::MIN_POSITIVE,
    -0.0,
];

/// The edge values, then a +12 dBFS 1 kHz sine, interleaved stereo with
/// the right channel inverted.
fn input() -> Vec<f32> {
    let mut left: Vec<f32> = EDGES.to_vec();
    #[allow(clippy::cast_possible_truncation)]
    left.extend((0..4_800).map(|n| {
        (4.0 * (std::f64::consts::TAU * 1000.0 * f64::from(n) / f64::from(RATE)).sin()) as f32
    }));
    left.iter().flat_map(|l| [*l, -*l]).collect()
}

fn frame(samples: &[f32]) -> AudioFrame {
    AudioFrame {
        format: SampleFormat::F32Interleaved,
        layout: ChannelLayout::Stereo,
        sample_rate: RATE,
        samples_per_channel: u32::try_from(samples.len() / 2).unwrap(),
        data: Arc::from(
            samples
                .iter()
                .flat_map(|s| s.to_le_bytes())
                .collect::<Vec<u8>>(),
        ),
        pts: Timestamp::new(0, RATE),
    }
}

fn config(codec: AudioCodec) -> AudioEncoderConfig {
    AudioEncoderConfig {
        codec,
        sample_rate: RATE,
        channels: 2,
        bitrate_kbps: 0,
    }
}

/// Samples the encoders count: outside [-1, 1], or not numbers.
fn expected_clipped(samples: &[f32]) -> u64 {
    samples
        .iter()
        .filter(|s| !s.is_finite() || s.abs() > 1.0)
        .count() as u64
}

fn encode(encoder: &mut dyn AudioEncoder, samples: &[f32]) -> Vec<u8> {
    // Fed in 480-frame engine blocks, as a recording feeds it.
    let mut packets: Vec<EncodedPacket> = Vec::new();
    for (index, block) in samples.chunks(960).enumerate() {
        let mut frame = frame(block);
        frame.pts = Timestamp::new(i64::try_from(index * 480).unwrap(), RATE);
        encoder.feed(&frame).unwrap();
        encoder.drain(&mut packets).unwrap();
    }
    encoder.flush(&mut packets).unwrap();
    packets
        .iter()
        .flat_map(|p| p.data.iter().copied())
        .collect()
}

/// Check one integer output sample against its input.
fn check_integer(input: f32, output: i32, max: i32) {
    if !input.is_finite() {
        assert_eq!(output, 0, "{input} becomes silence");
        return;
    }
    assert!(output.abs() <= max, "{input} gave {output}");
    if input.abs() >= 1.0 {
        // Saturated at the side of its sign.
        let side = if input > 0.0 { max } else { -max };
        assert_eq!(output, side, "{input} gave {output}");
    } else if f64::from(input.abs()) * f64::from(max) >= 1.0 {
        // Far enough from zero to round to a non-zero value: same sign.
        assert_eq!(output > 0, input > 0.0, "{input} gave {output}");
    }
}

#[test]
fn pcm_16_bit_saturates_with_the_sign_kept_and_counts_every_clip() {
    let samples = input();
    let mut encoder = PcmEncoder::open(config(AudioCodec::Pcm), PcmFormat::S16Le).unwrap();
    let bytes = encode(&mut encoder, &samples);
    let decoded: Vec<i32> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| i32::from(i16::from_le_bytes(*b)))
        .collect();
    assert_eq!(decoded.len(), samples.len());
    for (input, output) in samples.iter().zip(&decoded) {
        check_integer(*input, *output, 32_767);
    }
    assert_eq!(encoder.clipped_samples(), expected_clipped(&samples));
    println!(
        "16-bit PCM: {} of {} samples clipped and counted",
        encoder.clipped_samples(),
        samples.len()
    );
}

#[test]
fn pcm_24_bit_saturates_with_the_sign_kept_and_counts_every_clip() {
    let samples = input();
    let mut encoder = PcmEncoder::open(config(AudioCodec::Pcm), PcmFormat::S24Le).unwrap();
    let bytes = encode(&mut encoder, &samples);
    let decoded: Vec<i32> = bytes
        .as_chunks::<3>()
        .0
        .iter()
        .map(|b| i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8)
        .collect();
    assert_eq!(decoded.len(), samples.len());
    for (input, output) in samples.iter().zip(&decoded) {
        check_integer(*input, *output, 8_388_607);
    }
    assert_eq!(encoder.clipped_samples(), expected_clipped(&samples));
}

#[test]
fn pcm_float_keeps_the_headroom_and_only_silences_what_is_not_a_number() {
    let samples = input();
    let mut encoder = PcmEncoder::open(config(AudioCodec::Pcm), PcmFormat::F32Le).unwrap();
    let bytes = encode(&mut encoder, &samples);
    let decoded: Vec<f32> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    assert_eq!(decoded.len(), samples.len());
    for (input, output) in samples.iter().zip(&decoded) {
        if input.is_finite() {
            assert_eq!(input.to_bits(), output.to_bits(), "{input} gave {output}");
        } else {
            assert_eq!(output.to_bits(), 0, "{input} gave {output}");
        }
    }
    let not_numbers = samples.iter().filter(|s| !s.is_finite()).count() as u64;
    assert_eq!(encoder.clipped_samples(), not_numbers);
}

#[test]
fn flac_counts_every_clip_at_both_depths() {
    let samples = input();
    for depth in FlacDepth::ALL {
        let mut encoder = FlacEncoder::open(config(AudioCodec::Flac), depth).unwrap();
        let bytes = encode(&mut encoder, &samples);
        assert!(bytes.len() > 100, "{depth:?}: {} bytes", bytes.len());
        assert_eq!(
            encoder.clipped_samples(),
            expected_clipped(&samples),
            "{depth:?}"
        );
    }
}
