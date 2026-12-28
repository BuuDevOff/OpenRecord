//! The system's AAC, Media Foundation's on Windows and AudioToolbox's on
//! macOS: encode synthetic tones, decode them with the system decoder, and
//! check timing, channel isolation and settings. On macOS, ffmpeg decodes
//! them too (`at_aac_ffmpeg.rs`).
//!
//! Skipped (with a printed note) when the AAC encoder cannot be created,
//! unless `OPENRECORD_REQUIRE_MF=1`. (On a Windows edition
//! without Media Foundation at all, the test executable does not start:
//! `mfplat.dll` is a load-time import, ADR-0022.)

#![cfg(any(windows, target_os = "macos"))]

use std::f32::consts::TAU;
use std::sync::Arc;

use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, BackendId, EncodedPacket, EncoderError,
    EncodingPort,
};
use openrecord_audio_codecs::{
    asc, AacDecoder, AacEncoder, AudioCodecRegistry, AAC_FRAME_SAMPLES, SYSTEM_AAC_BACKEND,
};
use openrecord_media_core::{AudioFrame, ChannelLayout, SampleFormat, Timestamp};

const RATE: u32 = 48_000;
/// Distinct tones per channel; the 5.1 LFE (index 3) gets a low one.
const TONES: [f32; 6] = [300.0, 500.0, 700.0, 90.0, 1100.0, 1300.0];

fn available() -> bool {
    if AudioCodecRegistry::system_aac_descriptor().is_some() {
        return true;
    }
    assert!(
        std::env::var("OPENRECORD_REQUIRE_MF").as_deref() != Ok("1"),
        "OPENRECORD_REQUIRE_MF=1 but the system's AAC encoder is missing"
    );
    println!("SKIPPED: the system's AAC encoder is not available");
    false
}

fn config(channels: u8, bitrate_kbps: u32) -> AudioEncoderConfig {
    AudioEncoderConfig {
        codec: AudioCodec::Aac,
        sample_rate: RATE,
        channels,
        bitrate_kbps,
    }
}

/// `count` samples of one tone per channel at amplitude 0.4, starting at
/// sample `offset` of the tone.
fn tones(channels: u8, offset: usize, count: usize) -> Vec<f32> {
    let channels = usize::from(channels);
    let mut out = Vec::with_capacity(count * channels);
    for index in offset..offset + count {
        #[allow(clippy::cast_precision_loss)]
        let t = index as f32 / RATE as f32;
        for tone in &TONES[..channels] {
            out.push(0.4 * (TAU * tone * t).sin());
        }
    }
    out
}

fn frame(samples: &[f32], channels: u8, at: i64) -> AudioFrame {
    AudioFrame {
        format: SampleFormat::F32Interleaved,
        layout: ChannelLayout::from_channel_count(channels).unwrap(),
        sample_rate: RATE,
        samples_per_channel: u32::try_from(samples.len() / usize::from(channels)).unwrap(),
        data: Arc::from(
            samples
                .iter()
                .flat_map(|s| s.to_le_bytes())
                .collect::<Vec<u8>>(),
        ),
        pts: Timestamp::new(at, RATE),
    }
}

/// Feed `samples` in 480-sample blocks from `start`, then flush.
fn encode(
    encoder: &mut AacEncoder,
    samples: &[f32],
    channels: u8,
    start: i64,
) -> Vec<EncodedPacket> {
    let block = 480 * usize::from(channels);
    let mut packets = Vec::new();
    for (index, chunk) in samples.chunks(block).enumerate() {
        let at = start + i64::try_from(index * 480).unwrap();
        encoder.feed(&frame(chunk, channels, at)).unwrap();
        encoder.drain(&mut packets).unwrap();
    }
    encoder.flush(&mut packets).unwrap();
    packets
}

fn decode(encoder: &AacEncoder, packets: &[EncodedPacket], channels: u8) -> Vec<f32> {
    let asc = encoder.codec_config().unwrap();
    let mut aac = AacDecoder::new(RATE, channels, &asc).unwrap();
    let mut decoded = Vec::new();
    for packet in packets {
        aac.decode(&packet.data, &mut decoded).unwrap();
    }
    aac.finish(&mut decoded).unwrap();
    decoded
}

/// Goertzel magnitude of `frequency` in channel `channel`.
fn magnitude(samples: &[f32], channels: usize, channel: usize, frequency: f32) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let coefficient = 2.0 * (TAU * frequency / RATE as f32).cos();
    let (mut s1, mut s2) = (0.0_f32, 0.0_f32);
    let mut count = 0_usize;
    for value in samples.iter().skip(channel).step_by(channels) {
        let s0 = value + coefficient * s1 - s2;
        s2 = s1;
        s1 = s0;
        count += 1;
    }
    #[allow(clippy::cast_precision_loss)]
    let scale = count as f32;
    (s1 * s1 + s2 * s2 - coefficient * s1 * s2).max(0.0).sqrt() / scale
}

fn db(ratio: f32) -> f32 {
    20.0 * ratio.max(1e-12).log10()
}

fn round_trip(channels: u8, bitrate_kbps: u32) {
    let mut encoder = AacEncoder::open(config(channels, bitrate_kbps)).unwrap();
    let delay = encoder.delay_samples();
    println!("{channels} channel(s) at {bitrate_kbps} kbps: encoder delay {delay} samples");
    assert!(delay <= 4096, "a plausible AAC delay, got {delay}");
    let expected_asc = asc::aac_lc(RATE, channels).unwrap();
    assert_eq!(
        asc::parse(&encoder.codec_config().unwrap()).unwrap(),
        asc::parse(&expected_asc).unwrap()
    );

    let start = 1_234_567_i64;
    let count = RATE as usize; // one second
    let input = tones(channels, 0, count);
    let packets = encode(&mut encoder, &input, channels, start);
    // Contiguous stamps from the first input sample minus the delay.
    for (k, packet) in packets.iter().enumerate() {
        let k = i64::try_from(k).unwrap();
        assert_eq!(
            packet.pts,
            Timestamp::new(
                start - i64::from(delay) + k * i64::from(AAC_FRAME_SAMPLES),
                RATE
            )
        );
        assert_eq!(packet.dts, packet.pts);
        assert!(packet.is_keyframe);
    }
    let covered = packets.len() * AAC_FRAME_SAMPLES as usize;
    assert!(
        covered >= count + delay as usize,
        "{} packets cover the input and the delay",
        packets.len()
    );
    assert!(covered < count + delay as usize + 2 * AAC_FRAME_SAMPLES as usize);

    let decoded = decode(&encoder, &packets, channels);
    let width = usize::from(channels);
    // How long the first frame takes to fade in: the first decoded
    // frame has no predecessor to overlap with.
    let fade_in = decoded
        .iter()
        .step_by(width)
        .skip(delay as usize)
        .position(|v| v.abs() > 0.01);
    println!(
        "{} packets for {count} samples, {} decoded; first decoded sample above 0.01 at {fade_in:?}",
        packets.len(),
        decoded.len() / width
    );
    assert_eq!(
        decoded.len(),
        covered * width,
        "the decoder outputs 1024 samples per packet, the first included"
    );
    // Decoded sample `delay + n` is input sample `n`.
    let window = &decoded[(delay as usize + 4800) * width..(delay as usize + count - 4800) * width];
    for (channel, tone) in TONES[..width].iter().enumerate() {
        let own = magnitude(window, width, channel, *tone);
        assert!(own > 0.1, "channel {channel} carries its tone ({own})");
        for (other, other_tone) in TONES[..width].iter().enumerate() {
            if other != channel {
                let leak = magnitude(window, width, channel, *other_tone);
                let isolation = db(own / leak);
                assert!(
                    isolation >= 30.0,
                    "channel {channel}: tone of channel {other} only {isolation:.1} dB down"
                );
            }
        }
    }
    // Alignment: the decoded tone of channel 0 matches the input to
    // within one sample (cross-correlation over +-8 samples).
    let reference: Vec<f32> = input.iter().step_by(width).copied().collect();
    let output: Vec<f32> = decoded.iter().step_by(width).copied().collect();
    let score = |shift: i64| -> f32 {
        (9600..19_200)
            .map(|n: usize| {
                let at =
                    usize::try_from(i64::try_from(n + delay as usize).unwrap() + shift).unwrap();
                reference[n] * output[at]
            })
            .sum()
    };
    let best = (-8..=8)
        .max_by(|a, b| score(*a).total_cmp(&score(*b)))
        .unwrap();
    assert!(best.abs() <= 1, "decoded audio is offset by {best} samples");
}

#[test]
fn mono_round_trips_with_its_delay() {
    if available() {
        round_trip(1, 96);
    }
}

#[test]
fn stereo_round_trips_with_its_delay() {
    if available() {
        round_trip(2, 160);
    }
}

#[test]
fn five_point_one_round_trips_with_its_delay() {
    if available() {
        round_trip(6, 768);
    }
}

#[test]
fn higher_bitrates_produce_more_bytes() {
    if !available() {
        return;
    }
    // Noise is hard to compress: the rate controls the size.
    let mut state = 7_u32;
    let noise: Vec<f32> = (0..RATE as usize * 2)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            #[allow(clippy::cast_precision_loss)]
            let unit = (state >> 8) as f32 / (1_u32 << 24) as f32;
            unit - 0.5
        })
        .collect();
    let bytes = |kbps| {
        let mut encoder = AacEncoder::open(config(2, kbps)).unwrap();
        encode(&mut encoder, &noise, 2, 0)
            .iter()
            .map(|p| p.data.len())
            .sum::<usize>()
    };
    let (low, high) = (bytes(96), bytes(192));
    println!("one second of stereo noise: {low} bytes at 96 kbps, {high} at 192 kbps");
    assert!(high * 10 > low * 15, "{high} vs {low}");
}

#[test]
fn clipping_gaps_and_threads_are_handled() {
    if !available() {
        return;
    }
    // Opened on one thread, used on another.
    let mut encoder = std::thread::spawn(|| AacEncoder::open(config(2, 128)).unwrap())
        .join()
        .unwrap();
    let packets = std::thread::spawn(move || {
        let mut packets = Vec::new();
        let loud = vec![2.0_f32; 480 * 2];
        encoder.feed(&frame(&loud, 2, 0)).unwrap();
        assert_eq!(encoder.clipped_samples(), 960);
        // A 480-sample gap, filled with silence.
        encoder.feed(&frame(&tones(2, 0, 480), 2, 960)).unwrap();
        encoder.flush(&mut packets).unwrap();
        packets
    })
    .join()
    .unwrap();
    // 1440 input samples plus the delay, in 1024-sample packets.
    let first = packets[0].pts.ticks;
    for (k, packet) in packets.iter().enumerate() {
        assert_eq!(packet.pts.ticks, first + i64::try_from(k).unwrap() * 1024);
    }
    assert!(packets.len() >= 2);
}

#[test]
fn the_registry_opens_aac_and_refuses_the_rest() {
    if !available() {
        return;
    }
    let registry = AudioCodecRegistry::new();
    let descriptors = block_on(registry.describe_backends()).unwrap();
    // AAC first, then the FLAC and PCM encoders written in Rust.
    assert_eq!(
        descriptors.len(),
        1 + AudioCodecRegistry::software_descriptors().len()
    );
    assert_eq!(descriptors[0].id.as_str(), SYSTEM_AAC_BACKEND);
    let backend = BackendId::new(SYSTEM_AAC_BACKEND);
    let encoder = block_on(registry.open_audio_encoder(&backend, config(2, 128))).unwrap();
    assert_eq!(encoder.config().channels, 2);
    assert!(encoder.delay_samples() <= 4096);
    let seven_one = block_on(registry.open_audio_encoder(&backend, config(8, 768)));
    assert!(matches!(seven_one, Err(EncoderError::UnsupportedConfig(_))));
    let odd_rate = block_on(registry.open_audio_encoder(&backend, config(2, 1)));
    assert!(matches!(odd_rate, Err(EncoderError::UnsupportedConfig(_))));
}

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    let mut future = std::pin::pin!(future);
    loop {
        if let std::task::Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return output;
        }
    }
}
