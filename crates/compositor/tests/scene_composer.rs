//! The compose port of ADR-0061 section 14: one scene through
//! `CpuSceneCompositor` and `D3d11Compositor`, each used only as a
//! `dyn SceneComposer`, as the program canvas will use them.
//!
//! The CPU adapter must give the frame of its own method byte for byte.
//! The Direct3D 11 adapter runs on WARP, which every Windows installation
//! has, and on the default hardware adapter when one can be created. Its
//! tolerance against the CPU, stated before measuring, is the scene
//! tolerance of `d3d11_parity` for scenes without rotated layers: max
//! |Δ| ≤ 1 on every sample and mean |Δ| ≤ 0.25.
//!
//! ```text
//! cargo test -p openrecord-compositor --test scene_composer -- --nocapture
//! ```

use std::sync::Arc;

use openrecord_application::ports::compositor::{CanvasFormat, SceneComposer};
use openrecord_compositor::{CpuSceneCompositor, Layer, Rect, Scene};
use openrecord_media_core::{ColorSpace, FrameStorage, PixelFormat, Timestamp, VideoFrame};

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

/// Source 0: a pattern where every pixel differs from its neighbours;
/// 1: a gradient; 2: a half-transparent ramp.
fn sources(width: u32, height: u32) -> Vec<VideoFrame> {
    vec![
        image(width, height, |x, y| {
            let value = (x.wrapping_mul(7) ^ y.wrapping_mul(13)).wrapping_mul(2_654_435_761);
            let [red, green, blue, _] = value.to_le_bytes();
            [red, green, blue, 255]
        }),
        image(width / 2, height / 2, |x, y| {
            [byte(x * 4), byte(y * 4), 90, 255]
        }),
        image(16, 16, |x, y| {
            [byte(x * 16), 200, byte(y * 16), byte(x * 8 + 64)]
        }),
    ]
}

fn f32_of(value: u32) -> f32 {
    f32::from(u16::try_from(value).expect("a small canvas"))
}

/// The pattern full canvas, the gradient in a corner, the ramp over both
/// at half opacity.
fn scene(width: u32, height: u32) -> Scene {
    let (w, h) = (f32_of(width), f32_of(height));
    let mut ramp = Layer::new(2, Rect::new(w * 0.25, h * 0.25, w * 0.5, h * 0.5));
    ramp.opacity = 0.5;
    Scene {
        background: [16, 32, 64],
        layers: vec![
            Layer::new(0, Rect::new(0.0, 0.0, w, h)),
            Layer::new(1, Rect::new(w * 0.5, 0.0, w * 0.5, h * 0.5)),
            ramp,
        ],
    }
}

/// Y, then interleaved Cb and Cr, of a CPU NV12 frame.
fn cpu_bytes(frame: &VideoFrame) -> Vec<u8> {
    match frame {
        VideoFrame::Cpu { data, .. } => data.to_vec(),
        VideoFrame::Gpu { .. } => panic!("a CPU frame"),
    }
}

#[test]
fn the_cpu_composer_gives_the_frame_of_its_own_method() {
    for (width, height) in [(64, 36), (36, 64)] {
        let sources = sources(width, height);
        let scene = scene(width, height);
        let pts = Timestamp::new(7, 30);
        let reference = CpuSceneCompositor::new(canvas(width, height))
            .unwrap()
            .compose(&scene, &sources, pts)
            .unwrap();
        let mut composer: Box<dyn SceneComposer> =
            Box::new(CpuSceneCompositor::new(canvas(width, height)).unwrap());
        assert_eq!(composer.canvas(), canvas(width, height));
        assert_eq!(composer.output_storage(), FrameStorage::Cpu);
        let frame = composer.compose(&scene, &sources, pts).unwrap();
        assert_eq!(frame.pts(), pts);
        assert_eq!(frame.size(), (width, height));
        assert_eq!(frame.format(), PixelFormat::Nv12);
        assert_eq!(cpu_bytes(&frame), cpu_bytes(&reference));
    }
}

#[cfg(windows)]
mod d3d11 {
    use openrecord_compositor::D3d11Compositor;
    use openrecord_gpu::d3d11::{read_texture, AdapterPreference, D3d11Device, PooledTexture};

    use super::*;

    /// WARP always; the default hardware adapter when it can be created.
    fn devices() -> Vec<(&'static str, Arc<D3d11Device>)> {
        let mut devices = vec![(
            "WARP",
            D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows"),
        )];
        match D3d11Device::create(AdapterPreference::Default) {
            Ok(device) => devices.push(("hardware", device)),
            Err(error) => println!("no hardware device ({error}): hardware variant skipped"),
        }
        devices
    }

    /// The bytes of a `"d3d11"` NV12 frame, laid out as a CPU frame's.
    fn gpu_bytes(device: &D3d11Device, frame: &VideoFrame) -> Vec<u8> {
        let VideoFrame::Gpu { handle, .. } = frame else {
            panic!("a GPU frame");
        };
        let (_, height) = frame.size();
        let texture = PooledTexture::from_handle(handle, device).expect("texture of device");
        let image = read_texture(&device.lock_context(), texture.texture()).expect("readback");
        (0..height * 3 / 2)
            .flat_map(|y| image.row(y).to_vec())
            .collect()
    }

    #[test]
    fn the_d3d11_composer_matches_the_cpu_within_the_scene_tolerance() {
        for (name, device) in devices() {
            for (width, height) in [(64, 36), (36, 64)] {
                let sources = sources(width, height);
                let scene = scene(width, height);
                let pts = Timestamp::new(7, 30);
                let mut composer: Box<dyn SceneComposer> = Box::new(
                    D3d11Compositor::new(Arc::clone(&device), canvas(width, height)).unwrap(),
                );
                assert_eq!(composer.canvas(), canvas(width, height));
                assert!(
                    matches!(composer.output_storage(), FrameStorage::Gpu { .. }),
                    "{:?}",
                    composer.output_storage()
                );
                let frame = composer.compose(&scene, &sources, pts).unwrap();
                assert_eq!(frame.pts(), pts);
                assert_eq!(frame.size(), (width, height));
                let gpu = gpu_bytes(&device, &frame);
                let cpu = cpu_bytes(
                    &CpuSceneCompositor::new(canvas(width, height))
                        .unwrap()
                        .compose(&scene, &sources, pts)
                        .unwrap(),
                );
                assert_eq!(gpu.len(), cpu.len());
                let max = gpu
                    .iter()
                    .zip(&cpu)
                    .map(|(a, b)| a.abs_diff(*b))
                    .max()
                    .unwrap();
                let sum: u64 = gpu
                    .iter()
                    .zip(&cpu)
                    .map(|(a, b)| u64::from(a.abs_diff(*b)))
                    .sum();
                let samples = u64::try_from(cpu.len()).unwrap();
                println!("{name} {width}x{height}: max |Δ| {max}, sum {sum} over {samples}");
                assert!(max <= 1, "{name} {width}x{height}: max |Δ| {max}");
                // mean ≤ 0.25, in whole numbers.
                assert!(sum * 4 <= samples, "{name} {width}x{height}: sum {sum}");
            }
        }
    }
}
