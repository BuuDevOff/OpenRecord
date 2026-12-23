//! How fast Microsoft's software VP9 encoder is at the sizes of a
//! recording, next to its VP8 and H.264 ones: what the size and the
//! preset of a VP9 recording were chosen from (ADR-0343). Run by hand, on
//! an idle machine:
//!
//! ```text
//! cargo test -p openrecord-encoding --test mf_vp9_speed -- --ignored --nocapture
//! ```

#![cfg(windows)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::encoding::{
    BackendId, EncodingPort, GopConfig, LatencyMode, QualityPreset, RateControlMode, VideoCodec,
    VideoEncoderConfig,
};
use openrecord_encoding::{MediaFoundationBackend, MF_SOFTWARE_BACKEND_ID};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, Timestamp, VideoFrame};

/// Frames encoded for each line printed.
const FRAMES: u32 = 90;

/// A pattern that scrolls, and with `noise` a quarter of the picture's
/// width of it, which no encoder predicts: harder than any game.
fn picture(width: u32, height: u32, index: u32, noise: bool) -> Arc<[u8]> {
    let luma = u64::from(width) * u64::from(height);
    let mut data = Vec::with_capacity(usize::try_from(luma * 3 / 2).unwrap());
    let mut random = 0x9E37_79B9_u32 ^ index;
    let left = (index * 12) % (width / 2);
    for y in 0..height {
        for x in 0..width {
            let inside =
                (left..left + width / 4).contains(&x) && (height / 4..height / 2).contains(&y);
            let value = if noise && inside {
                random ^= random << 13;
                random ^= random >> 17;
                random ^= random << 5;
                random >> 24
            } else {
                16 + ((x + index * 4) / 3 + y / 2 + (x * y) / 97 % 32) % 220
            };
            data.push(u8::try_from(value).unwrap());
        }
    }
    data.resize(usize::try_from(luma * 3 / 2).unwrap(), 128);
    data.into()
}

#[test]
#[ignore = "measures speed: run by hand, see the module docs"]
fn how_fast_each_software_codec_is() {
    let found = block_on(MediaFoundationBackend::new().describe_backends()).expect("listed");
    let id = BackendId::new(MF_SOFTWARE_BACKEND_ID);
    let Some(software) = found.iter().find(|found| found.id == id) else {
        println!("SKIPPED: no Microsoft software encoder");
        return;
    };
    for (width, height) in [(1920_u32, 1080_u32), (1280, 720)] {
        for noise in [false, true] {
            let pictures: Vec<_> = (0..12)
                .map(|index| picture(width, height, index, noise))
                .collect();
            for (codec, preset) in [
                (VideoCodec::H264, QualityPreset::Balanced),
                (VideoCodec::Vp9, QualityPreset::UltraFast),
                (VideoCodec::Vp9, QualityPreset::Fast),
                (VideoCodec::Vp8, QualityPreset::UltraFast),
            ] {
                if !software.supports_video_codec(codec) {
                    println!("SKIPPED {codec:?}: not on this system");
                    continue;
                }
                let config = VideoEncoderConfig {
                    codec,
                    input_pixel_format: PixelFormat::Nv12,
                    width,
                    height,
                    frame_rate: FrameRate::FPS_30,
                    color_space: ColorSpace::BT709_SDR,
                    rate_control: RateControlMode::ConstantQuality { quality: 23 },
                    gop: GopConfig {
                        keyframe_interval_frames: 60,
                        max_b_frames: 0,
                        scene_cut_detection: false,
                    },
                    preset,
                    latency: LatencyMode::LowLatency,
                };
                let backend = MediaFoundationBackend::new();
                let mut encoder = block_on(backend.open_video_encoder(&id, config)).expect("opens");
                let mut packets = Vec::new();
                let mut spent: Vec<Duration> = Vec::new();
                for (index, data) in (0..FRAMES).zip(pictures.iter().cycle()) {
                    let frame = VideoFrame::Cpu {
                        pts: Timestamp::new(i64::from(index) * 3_000, 90_000),
                        width,
                        height,
                        stride: width,
                        format: PixelFormat::Nv12,
                        color_space: ColorSpace::BT709_SDR,
                        data: Arc::clone(data),
                    };
                    let start = Instant::now();
                    encoder.feed(&frame).expect("fed");
                    encoder.drain(&mut packets).expect("drained");
                    spent.push(start.elapsed());
                }
                encoder.flush(&mut packets).expect("flushed");
                spent.sort_unstable();
                let total: Duration = spent.iter().sum();
                let bytes: u64 = packets.iter().map(|packet| packet.data.len() as u64).sum();
                println!(
                    "{width}x{height} noise {noise} {codec:?} {preset:?}: mean {:?}, median {:?}, \
                     p95 {:?}, {} kbit/s at 30 fps",
                    total / FRAMES,
                    spent[spent.len() / 2],
                    spent[spent.len() * 95 / 100],
                    bytes * 8 * 30 / u64::from(FRAMES) / 1_000,
                );
            }
        }
    }
}
