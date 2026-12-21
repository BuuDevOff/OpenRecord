//! Rate control, GOP, preset and latency settings of the rav1e backend
//! (`TASK.md` 7.3, ADR-0097): each setting is checked by encoding small
//! synthetic pictures on the CPU and looking at what comes out.

use std::sync::Arc;

use openrecord_application::ports::encoding::GopConfig;
use openrecord_media_core::{ColorSpace, FrameRate};

use super::*;

const WIDTH: u32 = 128;
const HEIGHT: u32 = 72;
const RATE: FrameRate = FrameRate::FPS_30;

fn config(rate_control: RateControlMode, keyframe_interval: u32) -> VideoEncoderConfig {
    VideoEncoderConfig {
        codec: VideoCodec::Av1,
        input_pixel_format: PixelFormat::I420,
        width: WIDTH,
        height: HEIGHT,
        frame_rate: RATE,
        color_space: ColorSpace::BT709_SDR,
        rate_control,
        gop: GopConfig {
            keyframe_interval_frames: keyframe_interval,
            max_b_frames: 0,
            scene_cut_detection: false,
        },
        preset: QualityPreset::UltraFast,
        latency: LatencyMode::LowLatency,
    }
}

fn quality(value: u8) -> RateControlMode {
    RateControlMode::ConstantQuality { quality: value }
}

/// Picture content: a smooth moving gradient, noise that no quantizer
/// below the coarsest makes cheap (new noise in every frame), or one
/// noise picture that stays still.
#[derive(Clone, Copy)]
enum Content {
    Gradient,
    Noise,
    StillNoise,
}

fn picture(content: Content, index: i64) -> VideoFrame {
    let (w, h) = (WIDTH as usize, HEIGHT as usize);
    let len = w * h * 3 / 2;
    let data: Vec<u8> = match content {
        Content::Gradient => {
            let shift = usize::try_from(index).unwrap_or(0) * 3;
            let mut data = Vec::with_capacity(len);
            for y in 0..h {
                for x in 0..w {
                    data.push(u8::try_from((x + y + shift) % 220 + 16).unwrap_or(16));
                }
            }
            data.resize(len, 128);
            data
        }
        Content::Noise | Content::StillNoise => {
            // xorshift64, seeded per frame unless the picture stays still.
            let seed = match content {
                Content::StillNoise => 0,
                _ => u64::try_from(index).unwrap_or(0) + 1,
            };
            let mut state = 0x9E37_79B9_7F4A_7C15_u64 ^ seed;
            (0..len)
                .map(|_| {
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    u8::try_from(state >> 56).unwrap_or(0) / 2 + 64
                })
                .collect()
        }
    };
    VideoFrame::Cpu {
        format: PixelFormat::I420,
        width: WIDTH,
        height: HEIGHT,
        stride: WIDTH,
        data: Arc::from(data.into_boxed_slice()),
        color_space: ColorSpace::BT709_SDR,
        pts: RATE.pts(index),
    }
}

/// Encode `count` frames, the content of each chosen by `content`.
fn encode_with(
    config: VideoEncoderConfig,
    count: i64,
    content: impl Fn(i64) -> Content,
) -> Vec<EncodedPacket> {
    let mut encoder = Rav1eVideoEncoder::new(config).expect("rav1e opens");
    let mut packets = Vec::new();
    for index in 0..count {
        let input = picture(content(index), index);
        loop {
            match encoder.feed(&input) {
                Ok(()) => break,
                Err(EncoderError::EncoderBusy) => encoder.drain(&mut packets).unwrap(),
                Err(error) => panic!("feed failed: {error}"),
            }
        }
        encoder.drain(&mut packets).unwrap();
    }
    encoder.flush(&mut packets).unwrap();
    assert_eq!(packets.len(), usize::try_from(count).unwrap());
    packets
}

fn keyframes(packets: &[EncodedPacket]) -> Vec<i64> {
    (0_i64..)
        .zip(packets)
        .filter(|(_, packet)| packet.is_keyframe)
        .map(|(index, _)| index)
        .collect()
}

fn bytes(packets: &[EncodedPacket]) -> usize {
    packets.iter().map(|packet| packet.data.len()).sum()
}

/// The bitrate of `packets` in kbit/s at [`RATE`].
fn kbps(packets: &[EncodedPacket]) -> f64 {
    let count = f64::from(u32::try_from(packets.len()).unwrap());
    let bits = f64::from(u32::try_from(bytes(packets)).unwrap()) * 8.0;
    let seconds = count * f64::from(RATE.den) / f64::from(RATE.num);
    bits / seconds / 1_000.0
}

#[test]
fn keyframes_follow_the_interval() {
    for (interval, expected) in [
        (1, (0..20).collect::<Vec<i64>>()),
        // 0 means every frame, as in the NVENC mapping.
        (0, (0..20).collect()),
        (5, vec![0, 5, 10, 15]),
        (7, vec![0, 7, 14]),
        (30, vec![0]),
    ] {
        let packets = encode_with(config(quality(30), interval), 20, |_| Content::Gradient);
        assert_eq!(keyframes(&packets), expected, "interval {interval}");
    }
}

#[test]
fn a_scene_cut_adds_a_keyframe_only_when_detection_is_on() {
    // A hard cut from a moving gradient to a still noise picture at frame
    // 20, inside a long GOP. (New noise in every frame reads as a run of
    // flashes to rav1e's detector, not as one cut.)
    let cut = |index| {
        if index < 20 {
            Content::Gradient
        } else {
            Content::StillNoise
        }
    };
    let mut detecting = config(quality(30), 120);
    detecting.gop.scene_cut_detection = true;
    assert_eq!(keyframes(&encode_with(detecting, 30, cut)), vec![0, 20]);
    let blind = config(quality(30), 120);
    assert_eq!(keyframes(&encode_with(blind, 30, cut)), vec![0]);
}

#[test]
fn a_lower_constant_quality_value_spends_more_bits() {
    let sizes: Vec<usize> = [10, 25, 40]
        .into_iter()
        .map(|value| {
            bytes(&encode_with(config(quality(value), 30), 8, |_| {
                Content::Noise
            }))
        })
        .collect();
    println!("bytes at quality 10, 25, 40: {sizes:?}");
    assert!(sizes[0] > sizes[1] && sizes[1] > sizes[2], "{sizes:?}");
}

#[test]
fn constant_quality_and_constant_qp_use_the_same_flat_quantizer() {
    let cq = encode_with(config(quality(28), 30), 6, |_| Content::Noise);
    let cqp = encode_with(
        config(RateControlMode::ConstantQuantization { qp: 28 }, 30),
        6,
        |_| Content::Noise,
    );
    let payloads = |packets: &[EncodedPacket]| -> Vec<Bytes> {
        packets.iter().map(|packet| packet.data.clone()).collect()
    };
    assert_eq!(payloads(&cq), payloads(&cqp));
}

#[test]
fn the_ends_of_the_quality_scale_encode() {
    for value in [0, 51] {
        let packets = encode_with(config(quality(value), 30), 3, |_| Content::Gradient);
        assert!(
            packets.iter().all(|packet| !packet.data.is_empty()),
            "quality {value}"
        );
    }
}

#[test]
fn a_variable_bitrate_follows_its_average() {
    // Three seconds of noise, which spends whatever rate it is given.
    let measured: Vec<f64> = [150_u32, 600]
        .into_iter()
        .map(|average_kbps| {
            let mode = RateControlMode::VariableBitrate {
                average_kbps,
                max_kbps: average_kbps,
            };
            kbps(&encode_with(config(mode, 60), 90, |_| Content::Noise))
        })
        .collect();
    println!("kbit/s measured for 150 and 600: {measured:?}");
    assert!(
        (100.0..=200.0).contains(&measured[0]),
        "150 kbit/s target: {measured:?}"
    );
    assert!(
        (450.0..=750.0).contains(&measured[1]),
        "600 kbit/s target: {measured:?}"
    );
}

#[test]
fn a_variable_bitrate_leaves_the_quantizer_uncapped() {
    let mode = RateControlMode::VariableBitrate {
        average_kbps: 150,
        max_kbps: 300,
    };
    let mapped = rav1e_config(&config(mode, 60));
    assert_eq!(mapped.bitrate, 150_000);
    assert_eq!(mapped.quantizer, 255);
    let constant = rav1e_config(&config(quality(51), 60));
    assert_eq!((constant.bitrate, constant.quantizer), (0, 255));
    let constant = rav1e_config(&config(quality(10), 60));
    assert_eq!((constant.bitrate, constant.quantizer), (0, 50));
}

#[test]
fn presets_run_from_rav1e_s_fastest_to_slowest_speed() {
    let speeds: Vec<u8> = [
        QualityPreset::UltraFast,
        QualityPreset::Fast,
        QualityPreset::Balanced,
        QualityPreset::HighQuality,
        QualityPreset::Placebo,
    ]
    .into_iter()
    .map(speed_preset)
    .collect();
    assert_eq!(speeds, vec![10, 9, 7, 4, 0]);
}

fn lookahead(preset: QualityPreset, latency: LatencyMode) -> usize {
    rav1e_config(&VideoEncoderConfig {
        preset,
        latency,
        ..config(quality(30), 60)
    })
    .speed_settings
    .rdo_lookahead_frames
}

#[test]
fn the_latency_mode_bounds_the_lookahead() {
    use LatencyMode::{Balanced, HighQuality, LowLatency, ZeroLatency};
    // The fastest preset's own lookahead is 10 frames.
    for latency in [LowLatency, Balanced, HighQuality] {
        assert_eq!(lookahead(QualityPreset::UltraFast, latency), 10);
    }
    assert_eq!(lookahead(QualityPreset::UltraFast, ZeroLatency), 1);
    // A slower preset looks further ahead unless low latency caps it.
    assert_eq!(lookahead(QualityPreset::HighQuality, HighQuality), 30);
    assert_eq!(lookahead(QualityPreset::HighQuality, Balanced), 30);
    assert_eq!(lookahead(QualityPreset::HighQuality, LowLatency), 10);
    assert_eq!(lookahead(QualityPreset::HighQuality, ZeroLatency), 1);
}

/// The most frames rav1e holds before a packet comes out, feeding one
/// frame at a time and draining after each.
fn worst_delay(preset: QualityPreset, latency: LatencyMode) -> i64 {
    let mut encoder = Rav1eVideoEncoder::new(VideoEncoderConfig {
        preset,
        latency,
        ..config(quality(30), 60)
    })
    .unwrap();
    let mut packets = Vec::new();
    let mut worst = 0;
    for index in 0..40 {
        encoder.feed(&picture(Content::Gradient, index)).unwrap();
        let before = packets.len();
        encoder.drain(&mut packets).unwrap();
        for packet in &packets[before..] {
            worst = worst.max(index - packet.pts.ticks / i64::from(RATE.den));
        }
    }
    worst
}

#[test]
fn low_latency_keeps_a_slow_preset_as_prompt_as_the_fastest() {
    let low = worst_delay(QualityPreset::Balanced, LatencyMode::LowLatency);
    let balanced = worst_delay(QualityPreset::Balanced, LatencyMode::Balanced);
    println!("delay in frames at the Balanced preset: low latency {low}, balanced {balanced}");
    assert_eq!(low, 13);
    assert!(balanced > low, "{balanced} <= {low}");
}

fn refusal(config: VideoEncoderConfig) -> String {
    match Rav1eVideoEncoder::new(config) {
        Err(EncoderError::UnsupportedConfig(message)) => message,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn assert_refused(config: VideoEncoderConfig, expected: &str) {
    let message = refusal(config);
    assert!(message.starts_with("software.rav1e refuses: "), "{message}");
    assert!(message.contains(expected), "{message} lacks {expected:?}");
}

#[test]
fn rate_settings_rav1e_cannot_honour_are_refused_by_name() {
    let vbr = |average_kbps, max_kbps| RateControlMode::VariableBitrate {
        average_kbps,
        max_kbps,
    };
    for (rate_control, expected) in [
        (
            RateControlMode::ConstantBitrate {
                bitrate_kbps: 2_000,
                buffer_ms: 1_000,
            },
            "constant bitrate is not offered",
        ),
        (vbr(0, 0), "must not be zero"),
        (vbr(2_000, 1_000), "below the average"),
        (vbr(3_000_000, 3_000_000), "above the highest bitrate"),
        (quality(52), "outside 0 to 51"),
        (RateControlMode::ConstantQuantization { qp: 99 }, "QP 99"),
    ] {
        assert_refused(
            VideoEncoderConfig {
                rate_control,
                ..config(quality(30), 30)
            },
            expected,
        );
    }
}

#[test]
fn picture_and_gop_settings_rav1e_cannot_honour_are_refused_by_name() {
    let base = || config(quality(30), 30);
    let cases = [
        (
            VideoEncoderConfig {
                gop: GopConfig {
                    max_b_frames: 2,
                    ..base().gop
                },
                ..base()
            },
            "max_b_frames to 0",
        ),
        (
            VideoEncoderConfig {
                gop: GopConfig {
                    keyframe_interval_frames: u32::MAX,
                    ..base().gop
                },
                ..base()
            },
            "longest interval",
        ),
        (
            VideoEncoderConfig {
                width: 8,
                height: 8,
                ..base()
            },
            "below the smallest size, 16x16",
        ),
        (
            VideoEncoderConfig {
                frame_rate: FrameRate { num: 480, den: 1 },
                ..base()
            },
            "above the highest frame rate",
        ),
        (
            VideoEncoderConfig {
                codec: VideoCodec::H264,
                ..base()
            },
            "H264 is not encoded here",
        ),
        (
            VideoEncoderConfig {
                width: 127,
                ..base()
            },
            "even width and height",
        ),
    ];
    for (config, expected) in cases {
        assert_refused(config, expected);
    }
}

#[test]
fn the_backend_refuses_with_the_same_reasons() {
    let backend = Rav1eBackend;
    let config = VideoEncoderConfig {
        rate_control: RateControlMode::ConstantBitrate {
            bitrate_kbps: 2_000,
            buffer_ms: 1_000,
        },
        ..config(quality(30), 30)
    };
    let opened = futures::executor::block_on(
        backend.open_video_encoder(&BackendId::new(RAV1E_BACKEND_ID), config),
    );
    match opened {
        Err(EncoderError::UnsupportedConfig(message)) => {
            assert!(
                message.contains("constant bitrate is not offered"),
                "{message}"
            );
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
}
