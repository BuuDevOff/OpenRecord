//! Clips encoded by NVENC decode to the pictures that went in (ADR-0018).
//!
//! A white bar moves across a dark canvas for 60 frames. Each frame is a
//! CPU image that the Direct3D 11 compositor turns into an NV12 texture.
//! NVENC encodes it, the fragmented MP4 writer stores it, and Media
//! Foundation decodes the file. Every decoded picture must have the
//! canvas size, and the bar where that frame put it, in display order.
//! Frame 20 re-submits frame 19's texture, which the encoder may still
//! hold, so the repeated-texture path is decoded too.
//!
//! Runs only where an NVIDIA GPU with NVENC is present, and prints
//! SKIPPED elsewhere. `write_fixtures` (ignored; run it by name) writes the
//! committed 10-frame clips that `hw_codec_fixtures` checks on every
//! platform.

#![cfg(windows)]

#[path = "common/media_foundation.rs"]
mod media_foundation;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use futures::executor::block_on;
use openrecord_application::ports::compositor::{CanvasFormat, FrameConverter};
use openrecord_application::ports::encoding::{
    BackendId, EncodedPacket, EncodingPort, GopConfig, LatencyMode, QualityPreset, RateControlMode,
    VideoCodec, VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{ContainerWriter, VideoTrackConfig};
use openrecord_compositor::D3d11Compositor;
use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device, NVIDIA_VENDOR_ID};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, VideoFrame};
use openrecord_muxing::{scan_fragmented_mp4, Fmp4Writer};
use openrecord_nvenc::{NvencBackend, NVENC_BACKEND_ID};

const FRAMES: i64 = 60;
const RATE: FrameRate = FrameRate::FPS_30;
/// The frame that re-submits the previous frame's texture.
const REPEATED: i64 = 20;
const BACKGROUND: u8 = 16;

/// The NVIDIA device and its NVENC backend, or `None` (and a SKIPPED line).
fn nvenc() -> Option<(Arc<D3d11Device>, NvencBackend)> {
    let device = match D3d11Device::create(AdapterPreference::Vendor(NVIDIA_VENDOR_ID)) {
        Ok(device) => device,
        Err(error) => {
            println!("SKIPPED: no NVIDIA adapter: {error}");
            return None;
        }
    };
    let backend = NvencBackend::new(Arc::clone(&device));
    match backend.probe() {
        Ok(_) => Some((device, backend)),
        Err(error) => {
            println!("SKIPPED: {error}");
            None
        }
    }
}

fn bar_width(width: u32) -> u32 {
    (width / 16) & !1
}

/// Left edge of the bar in frame `index` of `count` (even, so chroma
/// subsampling never splits it).
fn bar_left(width: u32, index: i64, count: i64) -> u32 {
    let index = if index == REPEATED { index - 1 } else { index };
    let travel = i64::from(width - bar_width(width));
    u32::try_from(index * travel / (count - 1)).unwrap() & !1
}

/// A BGRA frame: dark background, white bar.
fn picture(width: u32, height: u32, index: i64, count: i64) -> VideoFrame {
    let left = bar_left(width, index, count);
    let right = left + bar_width(width);
    let mut data = Vec::with_capacity(width as usize * height as usize * 4);
    for _ in 0..height {
        for x in 0..width {
            let value = if (left..right).contains(&x) {
                255
            } else {
                BACKGROUND
            };
            data.extend_from_slice(&[value, value, value, 255]);
        }
    }
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width,
        height,
        stride: width * 4,
        data: Arc::from(data.into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: RATE.pts(index),
    }
}

fn encoder_config(
    codec: VideoCodec,
    (width, height): (u32, u32),
    b_frames: u8,
) -> VideoEncoderConfig {
    let pixels = u64::from(width) * u64::from(height);
    VideoEncoderConfig {
        codec,
        input_pixel_format: PixelFormat::Nv12,
        width,
        height,
        frame_rate: RATE,
        color_space: ColorSpace::BT709_SDR,
        rate_control: RateControlMode::ConstantBitrate {
            bitrate_kbps: u32::try_from((pixels / 150).clamp(1_500, 15_000)).unwrap(),
            buffer_ms: 1_000,
        },
        gop: GopConfig {
            keyframe_interval_frames: 30,
            max_b_frames: b_frames,
            scene_cut_detection: false,
        },
        preset: QualityPreset::Balanced,
        latency: if b_frames == 0 {
            LatencyMode::LowLatency
        } else {
            LatencyMode::HighQuality
        },
    }
}

/// Compose, encode and mux `count` frames into `path`.
fn record(
    device: &Arc<D3d11Device>,
    backend: &NvencBackend,
    codec: VideoCodec,
    size: (u32, u32),
    b_frames: u8,
    count: i64,
    path: &Path,
) -> Vec<EncodedPacket> {
    let (width, height) = size;
    let mut compositor = D3d11Compositor::new(
        Arc::clone(device),
        CanvasFormat {
            width,
            height,
            pixel_format: PixelFormat::Nv12,
            color_space: ColorSpace::BT709_SDR,
        },
    )
    .expect("compositor");
    let mut encoder = block_on(backend.open_video_encoder(
        &BackendId::new(NVENC_BACKEND_ID),
        encoder_config(codec, size, b_frames),
    ))
    .unwrap_or_else(|error| panic!("{codec:?} {width}x{height}: {error}"));
    let mut packets = Vec::new();
    let mut previous: Option<VideoFrame> = None;
    for index in 0..count {
        let frame = match (&previous, index == REPEATED) {
            (
                Some(VideoFrame::Gpu {
                    format,
                    width,
                    height,
                    handle,
                    color_space,
                    ..
                }),
                true,
            ) => VideoFrame::Gpu {
                format: *format,
                width: *width,
                height: *height,
                handle: handle.clone(),
                color_space: *color_space,
                pts: RATE.pts(index),
            },
            _ => compositor
                .convert(&picture(width, height, index, count))
                .expect("compose"),
        };
        encoder.feed(&frame).expect("feed");
        encoder.drain(&mut packets).expect("drain");
        previous = Some(frame);
    }
    drop(previous);
    encoder.flush(&mut packets).expect("flush");
    assert_eq!(packets.len(), usize::try_from(count).unwrap());
    let in_display_order = packets
        .windows(2)
        .all(|pair| pair[0].pts.ticks < pair[1].pts.ticks);
    assert_eq!(
        in_display_order,
        b_frames == 0,
        "packets leave display order exactly when B-frames are on"
    );

    let track = VideoTrackConfig {
        codec,
        width,
        height,
        frame_rate: RATE,
        timescale: RATE.num,
        codec_config: encoder.codec_config(),
        color_space: ColorSpace::BT709_SDR,
    };
    let file = std::fs::File::create(path).expect("output file");
    let mut writer = Fmp4Writer::new(file, track, Duration::from_secs(2)).expect("writer");
    for packet in &packets {
        writer.write_packet(0, packet).expect("write packet");
    }
    writer.finish().expect("finish");
    drop(writer);
    let bytes = std::fs::read(path).unwrap();
    let scan = scan_fragmented_mp4(&bytes).expect("scan");
    assert_eq!(scan.readable_len, bytes.len() as u64, "{scan:?}");
    assert_eq!(scan.samples, u64::try_from(count).unwrap(), "{scan:?}");
    packets
}

/// First and last column of row `y` brighter than mid-grey.
fn bright_span(row: &[u8]) -> Option<(u32, u32)> {
    let first = row.iter().position(|&luma| luma > 128)?;
    let last = row.iter().rposition(|&luma| luma > 128)?;
    Some((u32::try_from(first).unwrap(), u32::try_from(last).unwrap()))
}

fn check_decoded(path: &Path, codec: VideoCodec, (width, height): (u32, u32), count: i64) {
    let decoded = media_foundation::decode(path)
        .unwrap_or_else(|error| panic!("Media Foundation could not decode {codec:?}: {error}"));
    assert_eq!((decoded.width, decoded.height), (width, height));
    assert_eq!(decoded.pictures.len(), usize::try_from(count).unwrap());
    let tolerance = (width / 256).max(2);
    let mut worst = 0;
    // The first picture may start after zero (the B-frame delay); every
    // later one follows it by exactly one frame.
    let start = decoded.pictures[0].time_100ns;
    for (index, picture) in decoded.pictures.iter().enumerate() {
        let frame = i64::try_from(index).unwrap();
        let expected_time = start + frame * 10_000_000 / i64::from(RATE.num);
        assert!(
            (picture.time_100ns - expected_time).abs() <= 10,
            "picture {index} at {} (100 ns), expected {expected_time}",
            picture.time_100ns
        );
        let left = bar_left(width, frame, count);
        let right = left + bar_width(width) - 1;
        for y in [height / 4, height / 2, height * 3 / 4] {
            let span = bright_span(decoded.luma_row(index, y));
            let Some((first, last)) = span else {
                panic!("picture {index} row {y}: no bar, expected {left}..={right}");
            };
            let error = first.abs_diff(left).max(last.abs_diff(right));
            worst = worst.max(error);
            assert!(
                error <= tolerance,
                "picture {index} row {y}: bar at {first}..={last}, expected {left}..={right}"
            );
        }
        let background =
            decoded.luma_row(index, height / 2)[if left > 8 { 0 } else { (right + 8) as usize }];
        assert!(
            background < 64,
            "picture {index}: background luma {background}"
        );
    }
    println!(
        "{codec:?} {width}x{height}: {} pictures decoded by Media Foundation, \
         bar edges within {worst} px (tolerance {tolerance})",
        decoded.pictures.len()
    );
}

fn output_dir() -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("nvenc_clips");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn clips_decode_to_the_pictures_that_went_in() {
    let Some((device, backend)) = nvenc() else {
        return;
    };
    let dir = output_dir();
    let cases = [
        (VideoCodec::H264, (256, 144), 0),
        (VideoCodec::H264, (1920, 1080), 2),
        (VideoCodec::Hevc, (256, 144), 2),
        (VideoCodec::Hevc, (1920, 1080), 0),
    ];
    for (codec, size, b_frames) in cases {
        let path = dir.join(format!("{codec:?}_{}x{}_b{b_frames}.mp4", size.0, size.1));
        let packets = record(&device, &backend, codec, size, b_frames, FRAMES, &path);
        let keyframes = packets.iter().filter(|packet| packet.is_keyframe).count();
        let bytes = std::fs::metadata(&path).unwrap().len();
        println!(
            "{codec:?} {}x{} with {b_frames} B-frames: {} packets, {keyframes} keyframes, \
             {bytes} bytes",
            size.0,
            size.1,
            packets.len()
        );
        assert!(keyframes >= 2, "a keyframe every 30 frames");
        check_decoded(&path, codec, size, FRAMES);
    }
}

/// Write the committed fixtures `tests/fixtures/nvenc/*.mp4` (10 frames,
/// 256x144). Run by name on a machine with NVENC.
#[test]
#[ignore = "writes the committed NVENC fixtures; run by name on an NVIDIA machine"]
fn write_fixtures() {
    let Some((device, backend)) = nvenc() else {
        return;
    };
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/nvenc");
    std::fs::create_dir_all(&dir).unwrap();
    for (codec, name) in [(VideoCodec::H264, "h264"), (VideoCodec::Hevc, "hevc")] {
        let path = dir.join(format!("{name}_256x144_10f.mp4"));
        record(&device, &backend, codec, (256, 144), 0, 10, &path);
        check_decoded(&path, codec, (256, 144), 10);
        println!("wrote {}", path.display());
    }
}
