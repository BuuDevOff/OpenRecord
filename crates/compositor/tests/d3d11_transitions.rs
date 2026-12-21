//! Transitions on the Direct3D 11 compositor against the CPU reference
//! (ADR-0079): cut, fade and wipes in the four directions, hard and soft,
//! on a 16:9 and a 9:16 canvas.
//!
//! Every case runs on WARP, which every Windows installation has, and on
//! the default hardware adapter when one can be created. Inputs are
//! synthetic: a hash pattern, gradients and a half-transparent layer.
//!
//! Tolerance, stated before measuring: the scenes have no rotated layer,
//! so the scene tolerance of `d3d11_parity` is max |Δ| ≤ 1 on every
//! sample and mean |Δ| ≤ 0.25; the mix computes the same weight from the
//! same `f32` numbers with IEEE strictness, so it adds nothing to that.
//!
//! ```text
//! cargo test --release -p openrecord-compositor --test d3d11_transitions -- --nocapture
//! ```

#![cfg(windows)]

use std::sync::Arc;

use openrecord_application::ports::compositor::CanvasFormat;
use openrecord_compositor::{
    CpuSceneCompositor, D3d11Compositor, Layer, Rect, Scene, TransitionKind, WipeDirection,
};
use openrecord_gpu::d3d11::{read_texture, AdapterPreference, D3d11Device, PooledTexture};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

/// WARP always; the default hardware adapter when it can be created.
fn devices() -> Vec<Arc<D3d11Device>> {
    let mut devices =
        vec![D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows")];
    match D3d11Device::create(AdapterPreference::Default) {
        Ok(device) => devices.push(device),
        Err(error) => println!("no hardware device ({error}): hardware variant skipped"),
    }
    devices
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
        pts: Timestamp::new(3, 60),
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

fn cases() -> Vec<(String, TransitionKind, f32)> {
    let mut cases = vec![
        ("cut".to_owned(), TransitionKind::Cut, 0.4),
        ("fade at 0".to_owned(), TransitionKind::Fade, 0.0),
        ("fade at 1".to_owned(), TransitionKind::Fade, 1.0),
    ];
    for progress in [0.1, 0.5, 0.75] {
        cases.push((
            format!("fade at {progress}"),
            TransitionKind::Fade,
            progress,
        ));
    }
    for direction in [
        WipeDirection::Right,
        WipeDirection::Left,
        WipeDirection::Down,
        WipeDirection::Up,
    ] {
        for softness in [0.0, 0.25] {
            for progress in [0.3, 0.6] {
                cases.push((
                    format!("wipe {direction:?} softness {softness} at {progress}"),
                    TransitionKind::Wipe {
                        direction,
                        softness,
                    },
                    progress,
                ));
            }
        }
    }
    cases
}

#[test]
fn transitions_match_the_cpu_reference() {
    for device in devices() {
        for (width, height) in [(64, 36), (36, 64)] {
            let sources = sources(width, height);
            let (from, to) = (outgoing(width, height), incoming(width, height));
            let cpu = CpuSceneCompositor::new(canvas(width, height)).unwrap();
            let mut gpu = D3d11Compositor::new(Arc::clone(&device), canvas(width, height)).unwrap();
            let mut worst = 0;
            let (mut sum, mut count) = (0, 0);
            for (name, kind, progress) in cases() {
                let pts = Timestamp::new(7, 60);
                let expected = cpu
                    .compose_transition(kind, progress, &from, &to, &sources, pts)
                    .unwrap();
                let got = gpu
                    .compose_transition(kind, progress, &from, &to, &sources, pts)
                    .unwrap();
                assert_eq!(got.pts(), pts);
                let (max, case_sum, case_count) =
                    compare(&planes(&device, &got), &planes(&device, &expected));
                assert!(
                    max <= 1,
                    "{}: {width}x{height} {name}: max |Δ| {max}",
                    device.adapter().description
                );
                worst = worst.max(max);
                sum += case_sum;
                count += case_count;
            }
            #[allow(clippy::cast_precision_loss)]
            let mean = sum as f64 / count as f64;
            println!(
                "{}: {width}x{height}, {} transitions: max |Δ| {worst}, mean |Δ| {mean:.4}",
                device.adapter().description,
                cases().len()
            );
            assert!(mean <= 0.25, "mean |Δ| {mean}");
        }
    }
}

#[test]
fn a_transition_at_either_end_is_the_scene_alone() {
    let (width, height) = (64, 36);
    let sources = sources(width, height);
    let (from, to) = (outgoing(width, height), incoming(width, height));
    for device in devices() {
        let mut gpu = D3d11Compositor::new(Arc::clone(&device), canvas(width, height)).unwrap();
        let pts = Timestamp::new(1, 60);
        let scene = |gpu: &mut D3d11Compositor, scene: &Scene| {
            let frame = gpu.compose(scene, &sources, pts).unwrap();
            planes(&device, &frame)
        };
        let alone_from = scene(&mut gpu, &from);
        let alone_to = scene(&mut gpu, &to);
        let wipe = TransitionKind::Wipe {
            direction: WipeDirection::Left,
            softness: 0.1,
        };
        for (kind, progress, expected) in [
            (TransitionKind::Fade, 0.0, &alone_from),
            (TransitionKind::Fade, 1.0, &alone_to),
            (wipe, 0.0, &alone_from),
            (wipe, 1.0, &alone_to),
            (TransitionKind::Cut, 0.0, &alone_to),
        ] {
            let frame = gpu
                .compose_transition(kind, progress, &from, &to, &sources, pts)
                .unwrap();
            assert_eq!(
                &planes(&device, &frame),
                expected,
                "{}: {kind:?} at {progress}",
                device.adapter().description
            );
        }
    }
}

#[test]
fn a_progress_outside_zero_to_one_is_refused() {
    let device = D3d11Device::create(AdapterPreference::Warp).unwrap();
    let mut gpu = D3d11Compositor::new(device, canvas(8, 4)).unwrap();
    let sources = sources(8, 4);
    let (from, to) = (outgoing(8, 4), incoming(8, 4));
    let pts = Timestamp::new(0, 60);
    assert!(gpu
        .compose_transition(TransitionKind::Fade, 1.5, &from, &to, &sources, pts)
        .is_err());
}
