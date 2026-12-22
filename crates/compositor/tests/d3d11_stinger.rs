//! The stinger on the Direct3D 11 compositor against the CPU reference
//! (TASK.md 5.7b, ADR-0141), on WARP only: every Windows installation
//! has it, and this test opens no hardware adapter.
//!
//! The stinger frame is one more layer over the scene of the moment, so
//! the tolerance, stated before measuring, is the scene tolerance of
//! `d3d11_parity` for layers without rotation: max |Δ| ≤ 1 on every
//! sample and mean |Δ| ≤ 0.25. Cases: frames before the cut point, on
//! it, after it and past the last frame, on a 16:9 and a 9:16 canvas,
//! with a stinger of the canvas's size and a smaller one stretched over
//! it; the frames have alpha from 0 to 255.
//!
//! ```text
//! cargo test -p openrecord-compositor --test d3d11_stinger -- --nocapture
//! ```

#![cfg(windows)]

use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::compositor::CanvasFormat;
use openrecord_compositor::{CpuSceneCompositor, D3d11Compositor, Layer, Rect, Scene, Stinger};
use openrecord_gpu::d3d11::{read_texture, AdapterPreference, D3d11Device, PooledTexture};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, Timestamp, VideoFrame};

fn canvas(width: u32, height: u32) -> CanvasFormat {
    CanvasFormat {
        width,
        height,
        pixel_format: PixelFormat::Nv12,
        color_space: ColorSpace::BT709_SDR,
    }
}

/// A CPU RGBA frame filled by `pixel(x, y) -> [r, g, b, a]`.
fn image(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> VideoFrame {
    let mut data = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        for x in 0..width {
            data.extend_from_slice(&pixel(x, y));
        }
    }
    VideoFrame::Cpu {
        format: PixelFormat::Rgba8,
        width,
        height,
        stride: width * 4,
        data: Arc::from(data.into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::new(0, 60),
    }
}

fn byte(value: u32) -> u8 {
    u8::try_from(value % 256).unwrap_or(u8::MAX)
}

/// Every pixel differs from its neighbours.
fn hash(x: u32, y: u32) -> [u8; 4] {
    let value = (x.wrapping_mul(7) ^ y.wrapping_mul(13)).wrapping_mul(2_654_435_761);
    let [red, green, blue, _] = value.to_le_bytes();
    [red, green, blue, 255]
}

fn f32_of(value: u32) -> f32 {
    #[allow(clippy::cast_precision_loss)] // small canvases
    let value = value as f32;
    value
}

/// Source 0, a hash pattern, fills the outgoing scene; source 1, a
/// gradient, most of the incoming one.
fn scenes(width: u32, height: u32) -> (Vec<VideoFrame>, Scene, Scene) {
    let sources = vec![
        image(width, height, hash),
        image(width, height, |x, y| {
            [byte(x * 255 / width), byte(y * 255 / height), 90, 255]
        }),
    ];
    let from = Scene {
        background: [10, 20, 30],
        layers: vec![Layer::new(
            0,
            Rect::new(0.0, 0.0, f32_of(width), f32_of(height)),
        )],
    };
    let to = Scene {
        background: [240, 200, 16],
        layers: vec![Layer::new(
            1,
            Rect::new(2.0, 1.0, f32_of(width) - 6.0, f32_of(height) - 3.0),
        )],
    };
    (sources, from, to)
}

/// Six frames of `width` x `height`, alpha ramping across each, colors
/// moving from frame to frame.
fn stinger_frames(width: u32, height: u32) -> Vec<VideoFrame> {
    (0..6_u32)
        .map(|index| {
            image(width, height, |x, y| {
                [
                    byte(x * 9 + index * 40),
                    byte(y * 11 + 30),
                    byte(200 - index * 20),
                    byte((x + index * 5) * 255 / (width + 25)),
                ]
            })
        })
        .collect()
}

/// Y, Cb and Cr of an NV12 frame, CPU or `"d3d11"`.
fn planes(device: &D3d11Device, frame: &VideoFrame) -> [Vec<u8>; 3] {
    let (width, height) = frame.size();
    let (width, height) = (width as usize, height as usize);
    let (luma, chroma): (Vec<u8>, Vec<u8>) = match frame {
        VideoFrame::Cpu { data, .. } => (
            data[..width * height].to_vec(),
            data[width * height..width * height * 3 / 2].to_vec(),
        ),
        VideoFrame::Gpu { handle, .. } => {
            let texture = PooledTexture::from_handle(handle, device).expect("texture of device");
            let image = read_texture(&device.lock_context(), texture.texture()).expect("readback");
            let rows = u32::try_from(height).unwrap();
            let luma = (0..rows).flat_map(|y| image.row(y).to_vec()).collect();
            let chroma = (rows..rows + rows / 2)
                .flat_map(|y| image.row(y).to_vec())
                .collect();
            (luma, chroma)
        }
    };
    let cb = chroma.iter().step_by(2).copied().collect();
    let cr = chroma.iter().skip(1).step_by(2).copied().collect();
    [luma, cb, cr]
}

/// The largest |Δ|, the sum of |Δ| and the number of samples.
fn compare(gpu: &[Vec<u8>; 3], cpu: &[Vec<u8>; 3]) -> (u8, u64, u64) {
    let mut max = 0;
    let mut sum = 0;
    let mut count = 0;
    for (gpu, cpu) in gpu.iter().zip(cpu) {
        assert_eq!(gpu.len(), cpu.len());
        for (a, b) in gpu.iter().zip(cpu) {
            let difference = a.abs_diff(*b);
            max = max.max(difference);
            sum += u64::from(difference);
            count += 1;
        }
    }
    (max, sum, count)
}

#[test]
fn stingers_match_the_cpu_reference_on_warp() {
    let device = D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
    for (width, height) in [(64, 36), (36, 64)] {
        let (sources, from, to) = scenes(width, height);
        let cpu = CpuSceneCompositor::new(canvas(width, height)).unwrap();
        let mut gpu = D3d11Compositor::new(Arc::clone(&device), canvas(width, height)).unwrap();
        // A stinger of the canvas's size and one stretched over it; six
        // frames at 30 fps (200 ms), cutting at 100 ms.
        for (name, frames) in [
            ("canvas-size", stinger_frames(width, height)),
            ("stretched", stinger_frames(20, 12)),
        ] {
            let stinger =
                Stinger::new(frames, FrameRate::FPS_30, Duration::from_millis(100)).unwrap();
            let start = FrameRate::FPS_60.pts(240);
            let mut worst = 0;
            let (mut sum, mut count) = (0, 0);
            // Canvas frames at 60 fps: before the cut, on it (frame 6),
            // after it, and past the last stinger frame (frame 12 on).
            for index in [0, 1, 3, 5, 6, 7, 9, 11, 12, 14] {
                let now = FrameRate::FPS_60.pts(240 + index);
                let expected = cpu
                    .compose_stinger(&stinger, start, now, &from, &to, &sources)
                    .unwrap();
                let got = gpu
                    .compose_stinger(&stinger, start, now, &from, &to, &sources)
                    .unwrap();
                assert_eq!(got.pts(), now);
                let (max, case_sum, case_count) =
                    compare(&planes(&device, &got), &planes(&device, &expected));
                assert!(
                    max <= 1,
                    "{width}x{height} {name}, canvas frame {index}: max |Δ| {max}"
                );
                worst = worst.max(max);
                sum += case_sum;
                count += case_count;
            }
            #[allow(clippy::cast_precision_loss)]
            let mean = sum as f64 / count as f64;
            println!(
                "{}: {width}x{height} {name} stinger, 10 frames: max |Δ| {worst}, mean |Δ| {mean:.4}",
                device.adapter().description
            );
            assert!(mean <= 0.25, "mean |Δ| {mean}");
        }
    }
}

#[test]
fn past_its_last_frame_a_stinger_is_the_incoming_scene_alone_on_warp() {
    let device = D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
    let (width, height) = (64, 36);
    let (sources, from, to) = scenes(width, height);
    let mut gpu = D3d11Compositor::new(device.clone(), canvas(width, height)).unwrap();
    let stinger = Stinger::new(
        stinger_frames(width, height),
        FrameRate::FPS_60,
        Duration::from_millis(50),
    )
    .unwrap();
    let start = FrameRate::FPS_60.pts(0);
    let now = FrameRate::FPS_60.pts(6);
    let alone = gpu.compose(&to, &sources, now).unwrap();
    let done = gpu
        .compose_stinger(&stinger, start, now, &from, &to, &sources)
        .unwrap();
    assert_eq!(planes(&device, &done), planes(&device, &alone));
    // A frame before the cut differs from the outgoing scene alone: the
    // stinger is drawn over it.
    let before = gpu
        .compose_stinger(&stinger, start, start, &from, &to, &sources)
        .unwrap();
    let outgoing = gpu.compose(&from, &sources, start).unwrap();
    assert_ne!(planes(&device, &before), planes(&device, &outgoing));
}
