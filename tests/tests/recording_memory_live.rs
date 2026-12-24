//! What a recording leaves behind in memory, on the machine's NVIDIA card:
//! composed by Direct3D 11 and encoded by NVENC, synthetic pictures, no
//! window, no capture, no sound. Ignored: it measures, run it by name.

#![cfg(windows)]

#[path = "../../crates/audio/tests/support/process.rs"]
mod process;

use std::sync::Arc;

use futures::executor::block_on;
use openrecord_application::ports::compositor::{CanvasFormat, FrameConverter};
use openrecord_application::ports::encoding::{
    BackendId, EncodingPort, GopConfig, LatencyMode, QualityPreset, RateControlMode, VideoCodec,
    VideoEncoderConfig,
};
use openrecord_compositor::D3d11Compositor;
use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device, NVIDIA_VENDOR_ID};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, VideoFrame};
use openrecord_nvenc::{NvencBackend, NVENC_BACKEND_ID};

fn say(step: &str) {
    std::thread::sleep(std::time::Duration::from_millis(700));
    let private = process::private_bytes().unwrap_or(0) / (1 << 20);
    println!("{step:<34} {private:>6} MiB private");
}

fn record(device: &Arc<D3d11Device>) {
    let (width, height) = (1920, 1080);
    let canvas = CanvasFormat {
        width,
        height,
        pixel_format: PixelFormat::Nv12,
        color_space: ColorSpace::BT709_SDR,
    };
    let mut compositor = D3d11Compositor::new(Arc::clone(device), canvas).expect("compositor");
    say("  compositor made");
    let config = VideoEncoderConfig {
        codec: VideoCodec::H264,
        input_pixel_format: PixelFormat::Nv12,
        width,
        height,
        frame_rate: FrameRate::FPS_60,
        color_space: ColorSpace::BT709_SDR,
        rate_control: RateControlMode::ConstantBitrate {
            bitrate_kbps: 12_000,
            buffer_ms: 1_000,
        },
        gop: GopConfig {
            keyframe_interval_frames: 120,
            max_b_frames: 2,
            scene_cut_detection: false,
        },
        preset: QualityPreset::Balanced,
        latency: LatencyMode::HighQuality,
    };
    let backend = NvencBackend::new(Arc::clone(device));
    let mut encoder =
        block_on(backend.open_video_encoder(&BackendId::new(NVENC_BACKEND_ID), config))
            .expect("encoder");
    say("  encoder open");
    let mut packets = Vec::new();
    for index in 0..240_i64 {
        let grey = u8::try_from(index % 200).unwrap();
        let source = VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width: 3440,
            height: 1440,
            stride: 3440 * 4,
            data: vec![grey; 3440 * 1440 * 4].into(),
            color_space: ColorSpace::SRGB,
            pts: FrameRate::FPS_60.pts(index),
        };
        let frame = compositor.convert(&source).expect("compose");
        encoder.feed(&frame).expect("feed");
        encoder.drain(&mut packets).expect("drain");
        packets.clear();
    }
    say("  recording");
    encoder.flush(&mut packets).expect("flush");
}

#[test]
#[ignore = "measures the NVIDIA card's memory; run it by name"]
fn what_a_recording_leaves_in_memory() {
    say("start");
    let Ok(device) = D3d11Device::create(AdapterPreference::Vendor(NVIDIA_VENDOR_ID)) else {
        println!("SKIPPED: no NVIDIA adapter");
        return;
    };
    say("device made");
    for _ in 0..2 {
        record(&device);
        say("recording ended");
        device.trim();
        say("trimmed");
    }
    drop(device);
    say("device dropped");
}
