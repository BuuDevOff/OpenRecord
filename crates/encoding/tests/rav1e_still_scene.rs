//! A still or black scene at a bitrate it cannot spend, encoded by rav1e
//! for as long as a user leaves it (ADR-0349).
//!
//! rav1e's rate control drifted there until it overflowed: a debug build,
//! as this one, panicked in `rate.rs` after 1 to 11 seconds of pictures.

use std::sync::Arc;

use openrecord_application::ports::encoding::{
    EncodedPacket, GopConfig, LatencyMode, QualityPreset, RateControlMode, VideoCodec,
    VideoEncoder, VideoEncoderConfig,
};
use openrecord_encoding::{Rav1eBackend, Rav1eVideoEncoder};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, VideoFrame};

/// Small, so that seconds of pictures are encoded in moments: how far the
/// rate control drifts depends on the time, not on the size.
const SIDE: u32 = 32;

/// Frames between keyframes, as Record and Go Live have them.
const GOP: u32 = 60;

fn encoder(rate_control: RateControlMode) -> Rav1eVideoEncoder {
    Rav1eVideoEncoder::new(VideoEncoderConfig {
        codec: VideoCodec::Av1,
        input_pixel_format: PixelFormat::I420,
        width: SIDE,
        height: SIDE,
        frame_rate: FrameRate::FPS_30,
        color_space: ColorSpace::BT709_SDR,
        rate_control,
        gop: GopConfig {
            keyframe_interval_frames: GOP,
            max_b_frames: 0,
            scene_cut_detection: false,
        },
        preset: QualityPreset::UltraFast,
        latency: LatencyMode::LowLatency,
    })
    .expect("a session")
}

/// Black for a `None` seed; noise, the same for the same seed, otherwise.
fn picture(seed: Option<u32>, index: i64) -> VideoFrame {
    let pixels = (SIDE * SIDE) as usize;
    let mut data = vec![16_u8; pixels];
    if let Some(seed) = seed {
        let mut state = seed.wrapping_mul(2_654_435_761) | 1;
        for value in &mut data {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            *value = 16 + u8::try_from(state % 200).expect("below 200");
        }
    }
    data.resize(pixels * 3 / 2, 128);
    VideoFrame::Cpu {
        format: PixelFormat::I420,
        width: SIDE,
        height: SIDE,
        stride: SIDE,
        data: Arc::from(data),
        color_space: ColorSpace::BT709_SDR,
        pts: FrameRate::FPS_30.pts(index),
    }
}

/// The packets of `frames` pictures of `seed`, then of `busy` pictures that
/// each differ from the last.
fn encoded(
    rate_control: RateControlMode,
    seed: Option<u32>,
    frames: i64,
    busy: i64,
) -> Vec<EncodedPacket> {
    let mut encoder = encoder(rate_control);
    let mut packets = Vec::new();
    for index in 0..frames + busy {
        let seed = if index < frames {
            seed
        } else {
            Some(u32::try_from(index).expect("a few pictures"))
        };
        encoder.feed(&picture(seed, index)).expect("fed");
        encoder.drain(&mut packets).expect("drained");
    }
    encoder.flush(&mut packets).expect("flushed");
    packets
}

fn constant(bitrate_kbps: u32) -> RateControlMode {
    RateControlMode::ConstantBitrate {
        bitrate_kbps,
        buffer_ms: 1_000,
    }
}

fn variable(kbps: u32) -> RateControlMode {
    RateControlMode::VariableBitrate {
        average_kbps: kbps,
        max_kbps: kbps,
    }
}

/// A count of packets or bits, as the pictures are counted.
fn whole(count: usize) -> i64 {
    i64::try_from(count).expect("a few pictures")
}

/// Each for longer than it took to overflow: 50, 205 and 116 pictures.
#[test]
fn a_black_scene_is_encoded_at_any_bitrate_the_settings_take() {
    let most = Rav1eBackend::limits().max_bitrate_kbps;
    for (rate, frames) in [
        (constant(1_000), 120),
        // What Go Live streams at on this encoder.
        (variable(1_000), 270),
        (variable(most), 180),
    ] {
        let packets = encoded(rate, None, frames, 0);
        assert_eq!(whole(packets.len()), frames, "{rate:?}");
        for (index, packet) in packets.iter().enumerate() {
            assert_eq!(packet.is_keyframe, index % GOP as usize == 0, "{rate:?}");
        }
        // Black costs next to nothing: 5 to 6 kb/s measured.
        let bits = whole(packets.iter().map(|packet| packet.data.len() * 8).sum());
        let kbps = bits * 30 / frames / 1_000;
        assert!(kbps < 20, "{rate:?} spent {kbps} kb/s on black");
    }
}

/// A still picture that is not black, then a scene that is never still:
/// the rate control takes hold of it again.
#[test]
fn a_busy_scene_after_a_still_one_is_brought_back_to_its_bitrate() {
    const KBPS: u32 = 400;
    let (still, busy) = (240, 150);
    let packets = encoded(variable(KBPS), Some(1), still, busy);
    assert_eq!(whole(packets.len()), still + busy);
    let last_two_seconds: usize = packets[packets.len() - 60..]
        .iter()
        .map(|packet| packet.data.len() * 8)
        .sum();
    let kbps = last_two_seconds / 2 / 1_000;
    println!("{kbps} kb/s in the last two seconds of the busy scene");
    assert!(kbps < 2 * KBPS as usize, "{kbps} kb/s");
}
