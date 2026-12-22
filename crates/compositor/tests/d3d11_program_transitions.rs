//! The `TransitionComposer` port of the program canvas on Direct3D 11
//! against the CPU reference (ADR-0260): studio fades and wipes, placed
//! from the frames' media timestamps, on a 16:9 and a 9:16 canvas.
//!
//! WARP only, the software rasterizer every Windows installation has: no
//! hardware GPU is opened. Inputs are synthetic: a hash pattern, a
//! gradient and a half-transparent ramp.
//!
//! Tolerance, stated before measuring: the scenes have no rotated layer,
//! so the scene tolerance of `d3d11_transitions` holds, max |Δ| ≤ 1 on
//! every Y', Cb and Cr sample and mean |Δ| ≤ 0.25; the port only derives
//! the kind and progress both compositors are then given.
//!
//! ```text
//! cargo test -p openrecord-compositor --test d3d11_program_transitions -- --nocapture
//! ```

#![cfg(windows)]

use std::sync::Arc;

use openrecord_application::ports::compositor::{
    CanvasFormat, ProgramTransition, SceneComposer, TransitionComposer,
};
use openrecord_compositor::{CpuSceneCompositor, D3d11Compositor, Layer, Rect, Scene};
use openrecord_domain::studio::Transition;
use openrecord_gpu::d3d11::{read_texture, AdapterPreference, D3d11Device, PooledTexture};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

fn warp() -> Arc<D3d11Device> {
    D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows")
}

fn canvas(width: u32, height: u32) -> CanvasFormat {
    CanvasFormat {
        width,
        height,
        pixel_format: PixelFormat::Nv12,
        color_space: ColorSpace::BT709_SDR,
    }
}

/// A CPU BGRA frame filled by `pixel(x, y) -> [r, g, b, a]`.
fn image(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> VideoFrame {
    let mut data = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        for x in 0..width {
            let [r, g, b, a] = pixel(x, y);
            data.extend_from_slice(&[b, g, r, a]);
        }
    }
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width,
        height,
        stride: width * 4,
        data: Arc::from(data.into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::new(0, 1_000),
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

/// Source 0: a hash pattern; 1: a gradient; 2: a half-transparent ramp.
fn sources(width: u32, height: u32) -> Vec<VideoFrame> {
    vec![
        image(width, height, hash),
        image(width, height, |x, y| {
            [byte(x * 255 / width), byte(y * 255 / height), 90, 255]
        }),
        image(16, 16, |x, y| {
            [byte(x * 16), 200, byte(y * 16), byte(x * 8 + 64)]
        }),
    ]
}

fn f32_of(value: u32) -> f32 {
    #[allow(clippy::cast_precision_loss)] // small canvases
    let value = value as f32;
    value
}

/// The outgoing scene: the hash pattern, the ramp over it.
fn outgoing(width: u32, height: u32) -> Scene {
    let mut ramp = Layer::new(
        2,
        Rect::new(
            f32_of(width) / 4.0,
            2.0,
            f32_of(width) / 2.0,
            f32_of(height) / 2.0,
        ),
    );
    ramp.opacity = 0.7;
    Scene {
        background: [10, 20, 30],
        layers: vec![
            Layer::new(0, Rect::new(0.0, 0.0, f32_of(width), f32_of(height))),
            ramp,
        ],
    }
}

/// The incoming scene: the gradient on part of the canvas, over a
/// background of its own.
fn incoming(width: u32, height: u32) -> Scene {
    Scene {
        background: [240, 200, 16],
        layers: vec![Layer::new(
            1,
            Rect::new(2.0, 1.0, f32_of(width) - 6.0, f32_of(height) - 3.0),
        )],
    }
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

/// The largest |Δ| and the sum of |Δ| over every sample, and the count.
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

fn at_ms(ms: i64) -> Timestamp {
    Timestamp::new(ms, 1_000)
}

/// A studio fade and wipe of 1 s starting at 100 ms, each at these media
/// times.
const TIMES_MS: [i64; 6] = [100, 200, 350, 600, 850, 1_100];

#[test]
fn studio_fades_and_wipes_match_the_cpu_reference_on_warp() {
    let device = warp();
    for (width, height) in [(64, 36), (36, 64)] {
        let sources = sources(width, height);
        let (from, to) = (outgoing(width, height), incoming(width, height));
        let mut cpu = CpuSceneCompositor::new(canvas(width, height)).unwrap();
        let mut gpu = D3d11Compositor::new(Arc::clone(&device), canvas(width, height)).unwrap();
        let (mut worst, mut sum, mut count) = (0, 0, 0);
        let mut frames = 0;
        for transition in [
            Transition::fade(1_000).unwrap(),
            Transition::wipe(1_000).unwrap(),
        ] {
            let frame = ProgramTransition {
                from: &from,
                to: &to,
                transition,
                start: at_ms(100),
            };
            for ms in TIMES_MS {
                let expected =
                    TransitionComposer::compose_transition(&mut cpu, &frame, &sources, at_ms(ms))
                        .unwrap();
                let got =
                    TransitionComposer::compose_transition(&mut gpu, &frame, &sources, at_ms(ms))
                        .unwrap();
                assert_eq!(got.pts(), at_ms(ms));
                let (max, case_sum, case_count) =
                    compare(&planes(&device, &got), &planes(&device, &expected));
                assert!(
                    max <= 1,
                    "{width}x{height} {:?} at {ms} ms: max |Δ| {max}",
                    transition.kind()
                );
                worst = worst.max(max);
                sum += case_sum;
                count += case_count;
                frames += 1;
            }
        }
        #[allow(clippy::cast_precision_loss)]
        let mean = sum as f64 / count as f64;
        println!("WARP {width}x{height}, {frames} frames: max |Δ| {worst}, mean |Δ| {mean:.4}");
        assert!(mean <= 0.25, "mean |Δ| {mean}");
    }
}

#[test]
fn the_ends_are_one_scene_and_the_middle_both_on_warp() {
    let device = warp();
    let (width, height) = (64, 36);
    let sources = sources(width, height);
    let (from, to) = (outgoing(width, height), incoming(width, height));
    let mut gpu = D3d11Compositor::new(Arc::clone(&device), canvas(width, height)).unwrap();
    let mut alone = |scene: &Scene, ms| {
        let frame = SceneComposer::compose(&mut gpu, scene, &sources, at_ms(ms)).unwrap();
        planes(&device, &frame)
    };
    let (first, last) = (alone(&from, 100), alone(&to, 1_100));
    for transition in [
        Transition::fade(1_000).unwrap(),
        Transition::wipe(1_000).unwrap(),
    ] {
        let frame = ProgramTransition {
            from: &from,
            to: &to,
            transition,
            start: at_ms(100),
        };
        let mut drawn = |ms| {
            let frame =
                TransitionComposer::compose_transition(&mut gpu, &frame, &sources, at_ms(ms))
                    .unwrap();
            planes(&device, &frame)
        };
        assert_eq!(drawn(100), first, "{transition:?} at its start");
        assert_eq!(drawn(1_100), last, "{transition:?} at its end");
        let middle = drawn(600);
        assert_ne!(middle, first, "{transition:?} midway");
        assert_ne!(middle, last, "{transition:?} midway");
    }
}

#[test]
fn a_stinger_is_refused_on_warp() {
    let mut gpu = D3d11Compositor::new(warp(), canvas(8, 4)).unwrap();
    let sources = sources(8, 4);
    let (from, to) = (outgoing(8, 4), incoming(8, 4));
    let frame = ProgramTransition {
        from: &from,
        to: &to,
        transition: Transition::stinger(1_000, 500).unwrap(),
        start: at_ms(0),
    };
    assert!(TransitionComposer::compose_transition(&mut gpu, &frame, &sources, at_ms(10)).is_err());
}
