//! The graphics card's encoders on Linux, on a real card (ADR-0388).
//!
//! ```text
//! cargo test --release -p openrecord-encoding --test vaapi_live -- --ignored --nocapture
//! ```
//!
//! Needs a card with a VA-API driver that encodes, and ffmpeg on `PATH`.
//! `OPENRECORD_VAAPI_DEVICE=/dev/dri/renderD129` picks a card,
//! `OPENRECORD_VAAPI_KEEP=<folder>` keeps the streams. It opens no window
//! and encodes a few seconds of a drawn picture.
//!
//! In a container over WSL2 (`LIBVA_DRIVER_NAME=d3d12`), Microsoft's library
//! crashes when a test's thread ends unless it is loaded beforehand:
//! `LD_PRELOAD=libd3d12core.so`.
#![cfg(target_os = "linux")]

use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::time::Instant;

use openrecord_application::ports::encoding::{
    BackendId, EncodedPacket, GopConfig, LatencyMode, QualityPreset, RateControlMode, VideoCodec,
    VideoEncoder, VideoEncoderConfig,
};
use openrecord_encoding::vaapi::{VAAPI_BACKEND_ID, VA_CODECS};
use openrecord_encoding::VaapiBackend;
use openrecord_media_core::bitstream::split_annex_b;
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, Timestamp, VideoFrame};

const FPS: u32 = 60;

fn backend() -> VaapiBackend {
    match std::env::var_os("OPENRECORD_VAAPI_DEVICE") {
        Some(device) => VaapiBackend::new().on_device(PathBuf::from(device)),
        None => VaapiBackend::new(),
    }
}

fn config(
    codec: VideoCodec,
    (width, height): (u32, u32),
    rate: RateControlMode,
) -> VideoEncoderConfig {
    VideoEncoderConfig {
        codec,
        input_pixel_format: PixelFormat::Nv12,
        width,
        height,
        frame_rate: FrameRate::FPS_60,
        color_space: ColorSpace::BT709_SDR,
        rate_control: rate,
        gop: GopConfig {
            keyframe_interval_frames: 60,
            max_b_frames: 0,
            scene_cut_detection: false,
        },
        preset: QualityPreset::Balanced,
        latency: LatencyMode::LowLatency,
    }
}

const fn cbr(bitrate_kbps: u32) -> RateControlMode {
    RateControlMode::ConstantBitrate {
        bitrate_kbps,
        buffer_ms: 1_000,
    }
}

/// A gradient that slides, a square that moves faster and some grain; its
/// last rows and columns differ from the others, so that a wrong crop shows.
fn picture(index: u32, (width, height): (u32, u32)) -> VideoFrame {
    let (w, h) = (width as usize, height as usize);
    let step = index as usize;
    let mut data = Vec::with_capacity(w * h * 3 / 2);
    let mut grain = 0x2545_F491_u32 ^ index;
    let square = (step * 7) % (w - 64);
    for y in 0..h {
        for x in 0..w {
            grain ^= grain << 13;
            grain ^= grain >> 17;
            grain ^= grain << 5;
            let inside = (square..square + 64).contains(&x) && (h / 3..h / 3 + 64).contains(&y);
            let edge = y >= h - 2 || x >= w - 2;
            let level = if inside {
                210
            } else if edge {
                30
            } else {
                60 + (x / 4 + y / 4 + step) % 120
            };
            data.push(u8::try_from(level + (grain % 4) as usize).unwrap());
        }
    }
    for y in 0..h / 2 {
        for x in 0..w / 2 {
            data.push(u8::try_from(90 + (x / 8 + step) % 70).unwrap());
            data.push(u8::try_from(100 + (y / 8) % 60).unwrap());
        }
    }
    VideoFrame::Cpu {
        format: PixelFormat::Nv12,
        width,
        height,
        stride: width,
        data: Arc::from(data),
        color_space: ColorSpace::BT709_SDR,
        pts: Timestamp::new(i64::from(index), FPS),
    }
}

/// Mean over the pictures of the luma's PSNR, and the worst picture's.
#[allow(clippy::cast_precision_loss)] // Far under 2^53.
fn psnr(decoded: &[u8], size: (u32, u32), count: u32) -> (f64, f64) {
    let luma = (size.0 * size.1) as usize;
    let whole = luma * 3 / 2;
    assert_eq!(decoded.len(), whole * count as usize, "pictures decoded");
    let mut all = Vec::new();
    for (index, shown) in (0..count).zip(decoded.chunks_exact(whole)) {
        let VideoFrame::Cpu { data, .. } = picture(index, size) else {
            unreachable!()
        };
        let error: u64 = shown[..luma]
            .iter()
            .zip(&data[..luma])
            .map(|(a, b)| u64::from(a.abs_diff(*b)).pow(2))
            .sum();
        let mean = error.max(1) as f64 / luma as f64;
        all.push(10.0 * (255.0 * 255.0 / mean).log10());
    }
    let worst = all.iter().copied().fold(f64::INFINITY, f64::min);
    (all.iter().sum::<f64>() / all.len() as f64, worst)
}

fn decode(codec: VideoCodec, name: &str, packets: &[EncodedPacket]) -> Vec<u8> {
    let kept = std::env::var_os("OPENRECORD_VAAPI_KEEP");
    let folder = kept.as_ref().map_or_else(std::env::temp_dir, PathBuf::from);
    let format = if codec == VideoCodec::Hevc {
        "hevc"
    } else {
        "h264"
    };
    let path = folder.join(format!("openrecord-vaapi-{name}.{format}"));
    let stream: Vec<u8> = packets
        .iter()
        .flat_map(|packet| packet.data.to_vec())
        .collect();
    std::fs::write(&path, stream).unwrap();
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-err_detect", "explode", "-f", format, "-i"])
        .arg(&path)
        .args([
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            "nv12",
            "-f",
            "rawvideo",
            "-",
        ])
        .output()
        .expect("ffmpeg on PATH");
    if kept.is_none() {
        std::fs::remove_file(&path).unwrap();
    }
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success() && said.is_empty(), "ffmpeg: {said}");
    output.stdout
}

fn kbps(packets: &[EncodedPacket]) -> usize {
    let bytes: usize = packets.iter().map(|packet| packet.data.len()).sum();
    bytes * 8 * FPS as usize / packets.len() / 1_000
}

fn keyframes(packets: &[EncodedPacket]) -> Vec<usize> {
    packets
        .iter()
        .enumerate()
        .filter(|(_, packet)| packet.is_keyframe)
        .map(|(index, _)| index)
        .collect()
}

#[test]
#[ignore = "needs a graphics card whose VA-API driver encodes"]
fn the_cards_encoders_give_streams_that_decode_live() {
    let backend = backend();
    let inventory = backend.inventory();
    println!("{inventory:#?}");
    let entries = inventory.entries();
    assert_eq!(inventory.reasons(), Vec::<String>::new());
    let modes = backend.descriptors(&entries)[0].rate_control_modes.clone();
    let rates = [
        ("cbr", cbr(8_000)),
        (
            "vbr",
            RateControlMode::VariableBitrate {
                average_kbps: 6_000,
                max_kbps: 9_000,
            },
        ),
        ("cq", RateControlMode::ConstantQuality { quality: 23 }),
        ("cqp", RateControlMode::ConstantQuantization { qp: 28 }),
    ];
    for codec in VA_CODECS {
        if backend.choice(&entries, codec).is_none() {
            println!("{codec:?}: not encoded by this card");
            continue;
        }
        for (name, rate) in rates {
            if !modes.contains(&rate.kind()) {
                println!("{codec:?} {name}: not offered");
                continue;
            }
            // Neither side of the second is a whole number of macroblocks.
            for size in [(1920, 1080), (1000, 562)] {
                let count = 90;
                let frames: Vec<VideoFrame> =
                    (0..count).map(|index| picture(index, size)).collect();
                let mut encoder = backend.open(config(codec, size, rate)).unwrap();
                let mut packets = Vec::new();
                let start = Instant::now();
                for (index, frame) in frames.iter().enumerate() {
                    if index == 25 {
                        encoder.request_keyframe();
                    }
                    encoder.feed(frame).unwrap();
                    encoder.drain(&mut packets).unwrap();
                    assert!(packets.len() >= index, "at most one frame late");
                }
                encoder.flush(&mut packets).unwrap();
                let took = start.elapsed().as_secs_f64() * 1_000.0 / f64::from(count);
                assert_eq!(keyframes(&packets), [0, 25, 85], "{codec:?} {name}");
                let times: Vec<i64> = packets.iter().map(|packet| packet.pts.ticks).collect();
                assert_eq!(times, (0..i64::from(count)).collect::<Vec<_>>());
                for index in keyframes(&packets) {
                    let first = split_annex_b(&packets[index].data).unwrap()[0][0];
                    let wanted = if codec == VideoCodec::Hevc {
                        0x40
                    } else {
                        0x67
                    };
                    assert_eq!(first, wanted, "the parameter sets come first");
                }
                let label = format!("{codec:?}-{name}-{}x{}", size.0, size.1);
                let (mean, worst) = psnr(&decode(codec, &label, &packets), size, count);
                println!(
                    "{label}: {} kbit/s, PSNR {mean:.1} dB (worst {worst:.1}), {took:.1} ms a frame",
                    kbps(&packets)
                );
                assert!(worst > 30.0, "{label}: {worst:.1} dB");
            }
        }
    }
}

#[test]
#[ignore = "needs a graphics card whose VA-API driver encodes"]
fn the_rate_changes_while_the_stream_runs_live() {
    let backend = backend();
    let inventory = backend.inventory();
    assert_eq!(inventory.reasons(), Vec::<String>::new());
    let entries = inventory.entries();
    for codec in VA_CODECS {
        if backend.choice(&entries, codec).is_none() {
            continue;
        }
        let size = (1280, 720);
        let mut encoder = backend.open(config(codec, size, cbr(8_000))).unwrap();
        let record = encoder.codec_config().unwrap();
        let mut packets = Vec::new();
        let count = 240;
        for index in 0..count {
            if index == 120 {
                encoder.switch_rate(cbr(2_000), false).unwrap();
            }
            encoder.feed(&picture(index, size)).unwrap();
            encoder.drain(&mut packets).unwrap();
        }
        let other = encoder.switch_rate(RateControlMode::ConstantQuality { quality: 23 }, true);
        println!("{codec:?}: from a bitrate to a constant quality: {other:?}");
        assert_eq!(encoder.codec_config().unwrap(), record);
        encoder.feed(&picture(count, size)).unwrap();
        encoder.flush(&mut packets).unwrap();
        assert_eq!(packets.len(), count as usize + 1);
        // Drivers settle at their own pace, and not all at the bitrate, so
        // the stream is held against one that had the second rate all along.
        let mut fresh = backend.open(config(codec, size, cbr(2_000))).unwrap();
        let mut steady = Vec::new();
        for index in 0..count {
            fresh.feed(&picture(index, size)).unwrap();
            fresh.drain(&mut steady).unwrap();
        }
        fresh.flush(&mut steady).unwrap();
        let steady = kbps(&steady[120..]);
        let (before, after) = (kbps(&packets[..120]), kbps(&packets[120..240]));
        let (mean, worst) = psnr(&decode(codec, "switch", &packets), size, count + 1);
        println!(
            "{codec:?}: {before} then {after} kbit/s ({steady} without a switch), \
             PSNR {mean:.1} dB (worst {worst:.1})"
        );
        assert!(after * 10 < before * 6, "the rate follows the switch");
        assert!(after * 10 < steady * 16 && steady * 10 < after * 16);
    }
}

#[test]
#[ignore = "needs a graphics card whose VA-API driver encodes"]
fn the_trial_the_app_makes_passes_live() {
    let backend = backend();
    let inventory = backend.inventory();
    assert_eq!(inventory.reasons(), Vec::<String>::new());
    let entries = inventory.entries();
    let id = BackendId::new(VAAPI_BACKEND_ID);
    for codec in VA_CODECS {
        if backend.choice(&entries, codec).is_some() {
            backend
                .trial(&id, config(codec, (1920, 1080), cbr(6_000)), cbr(3_000))
                .unwrap();
        }
    }
}

#[test]
#[ignore = "needs a graphics card whose VA-API driver encodes"]
fn a_session_dropped_with_pictures_in_flight_ends_cleanly_live() {
    let backend = backend();
    for _ in 0..3 {
        let mut encoder = backend
            .open(config(VideoCodec::H264, (1280, 720), cbr(6_000)))
            .unwrap();
        encoder.feed(&picture(0, (1280, 720))).unwrap();
        encoder.feed(&picture(1, (1280, 720))).unwrap();
    }
}
