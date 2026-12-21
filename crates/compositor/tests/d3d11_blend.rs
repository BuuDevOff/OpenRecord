//! Blend modes, crop, quarter and free rotations and opacity on the
//! Direct3D 11 compositor against the CPU reference (ADR-0103), on WARP
//! only, at three canvas sizes (16:9 small and large, and 9:16).
//!
//! Tolerance, stated before measuring: the scene tolerance of
//! `d3d11_parity` (ADR-0017, design D9). Max |Δ| ≤ 1 on every sample
//! outside the edge band (samples whose pixel center lies within 1 px of
//! the boundary of a layer rotated by other than a quarter turn; a chroma
//! sample is in the band when one of its four luma pixels is); in the band
//! |Δ| ≤ 8; samples with |Δ| > 1 at most 0.5 % of all; mean |Δ| ≤ 0.25.
//! The blend modes add the products and sums of the blend state, which the
//! CPU reference computes in the same order in `f32`.
//!
//! ```text
//! cargo test --release -p openrecord-compositor --test d3d11_blend -- --nocapture
//! ```

#![cfg(windows)]

use std::sync::Arc;

use openrecord_application::ports::compositor::CanvasFormat;
use openrecord_compositor::{
    CpuSceneCompositor, Crop, D3d11Compositor, Layer, LayerBlend, Rect, Scene,
};
use openrecord_gpu::d3d11::{read_texture, AdapterPreference, D3d11Device, PooledTexture};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

/// The software adapter: these tests never use a hardware GPU.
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
        pts: Timestamp::new(3, 60),
    }
}

fn byte(value: u32) -> u8 {
    u8::try_from(value.min(255)).unwrap_or(u8::MAX)
}

/// Every pixel differs from its neighbours, so any misplaced tap shows.
fn hash(x: u32, y: u32) -> [u8; 4] {
    let value = (x.wrapping_mul(7) ^ y.wrapping_mul(13)).wrapping_mul(2_654_435_761);
    let [red, green, blue, _] = value.to_le_bytes();
    [red, green, blue, 255]
}

/// The sources, by index.
fn sources() -> Vec<VideoFrame> {
    vec![
        // 0: smooth ramps, the base of every scene.
        image(640, 360, |x, y| {
            [byte(x * 255 / 639), byte(y * 255 / 359), 160, 255]
        }),
        // 1: a hash pattern with an alpha ramp.
        image(320, 240, |x, y| {
            let [red, green, blue, _] = hash(x, y);
            [red, green, blue, byte(40 + x * 215 / 319)]
        }),
        // 2: an opaque checkerboard of bright and dark squares.
        image(96, 64, |x, y| {
            if (x / 8 + y / 8) % 2 == 0 {
                [250, 230, 40, 255]
            } else {
                [30, 60, 220, 255]
            }
        }),
        // 3: an opaque hash pattern.
        image(200, 120, hash),
    ]
}

fn f32_of(value: u32) -> f32 {
    #[allow(clippy::cast_precision_loss)] // small canvases
    let value = value as f32;
    value
}

/// A scene on a `width` × `height` canvas: the ramp under four layers
/// that use crop, a free angle, the three quarter turns, upscaling,
/// downscaling and opacity, with a layer off the canvas between them.
fn scene(width: u32, height: u32) -> Scene {
    let (w, h) = (f32_of(width), f32_of(height));
    let at = |x: f32, y: f32, rw: f32, rh: f32| Rect::new(x * w, y * h, rw * w, rh * h);
    Scene {
        background: [20, 40, 60],
        layers: vec![
            Layer::new(0, Rect::new(0.0, 0.0, w, h)),
            // Off the canvas: drawn by neither compositor.
            Layer::new(3, Rect::new(-4.0 * w, -4.0 * h, w / 2.0, h / 2.0)),
            Layer {
                crop: Some(Crop {
                    x: 40,
                    y: 30,
                    width: 240,
                    height: 180,
                }),
                rotation_degrees: 20.0,
                opacity: 0.75,
                ..Layer::new(1, at(0.05, 0.1, 0.5, 0.55))
            },
            Layer {
                rotation_degrees: 90.0,
                ..Layer::new(2, at(0.45, 0.15, 0.3, 0.3))
            },
            Layer {
                crop: Some(Crop {
                    x: 10,
                    y: 8,
                    width: 60,
                    height: 40,
                }),
                rotation_degrees: 180.0,
                opacity: 0.9,
                ..Layer::new(2, at(0.6, 0.55, 0.35, 0.4))
            },
            Layer {
                rotation_degrees: 270.0,
                opacity: 0.5,
                ..Layer::new(3, at(0.2, 0.6, 0.25, 0.3))
            },
        ],
    }
}

/// The blend of each layer of [`scene`] when the drawn layers use `mode`.
fn uniform(mode: LayerBlend) -> Vec<LayerBlend> {
    vec![LayerBlend::Normal, mode, mode, mode, mode, mode]
}

/// Each drawn layer in another mode, the off-canvas one too.
fn mixed() -> Vec<LayerBlend> {
    vec![
        LayerBlend::Normal,
        LayerBlend::Screen,
        LayerBlend::Multiply,
        LayerBlend::Additive,
        LayerBlend::Screen,
        LayerBlend::Multiply,
    ]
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
            (
                (0..rows).flat_map(|y| image.row(y).to_vec()).collect(),
                (rows..rows + rows / 2)
                    .flat_map(|y| image.row(y).to_vec())
                    .collect(),
            )
        }
    };
    let cb = chroma.iter().step_by(2).copied().collect();
    let cr = chroma.iter().skip(1).step_by(2).copied().collect();
    [luma, cb, cr]
}

/// Luma pixels whose center lies within 1 px of the boundary of a layer
/// rotated by other than a quarter turn.
fn edge_band(scene: &Scene, width: u32, height: u32) -> Vec<bool> {
    let mut band = vec![false; (width * height) as usize];
    for layer in &scene.layers {
        if f64::from(layer.rotation_degrees).rem_euclid(90.0) == 0.0 {
            continue;
        }
        let rect = layer.rect;
        let half = (f64::from(rect.width) / 2.0, f64::from(rect.height) / 2.0);
        let center = (f64::from(rect.x) + half.0, f64::from(rect.y) + half.1);
        let (sin, cos) = f64::from(layer.rotation_degrees).to_radians().sin_cos();
        for y in 0..height {
            for x in 0..width {
                let dx = f64::from(x) + 0.5 - center.0;
                let dy = f64::from(y) + 0.5 - center.1;
                let u = (dx * cos + dy * sin).abs() - half.0;
                let v = (dy * cos - dx * sin).abs() - half.1;
                if (u.abs() < 1.0 && v < 1.0) || (v.abs() < 1.0 && u < 1.0) {
                    band[(y * width + x) as usize] = true;
                }
            }
        }
    }
    band
}

/// Assert the tolerance stated at the top; print what was measured.
fn check(label: &str, band: &[bool], width: u32, gpu: &[Vec<u8>; 3], cpu: &[Vec<u8>; 3]) {
    let chroma_width = (width / 2) as usize;
    let in_band = |plane: usize, index: usize| {
        if plane == 0 {
            return band[index];
        }
        let (cx, cy) = (index % chroma_width, index / chroma_width);
        [(0, 0), (1, 0), (0, 1), (1, 1)]
            .iter()
            .any(|(dx, dy)| band[(cy * 2 + dy) * width as usize + cx * 2 + dx])
    };
    let (mut total, mut above_one, mut sum) = (0_u64, 0_u64, 0_u64);
    for (plane, (gpu, cpu)) in gpu.iter().zip(cpu).enumerate() {
        assert_eq!(gpu.len(), cpu.len(), "{label}: plane {plane} size");
        let (mut outside_max, mut inside_max, mut exact) = (0_u8, 0_u8, 0_u64);
        for (index, (&g, &c)) in gpu.iter().zip(cpu).enumerate() {
            let difference = g.abs_diff(c);
            if in_band(plane, index) {
                inside_max = inside_max.max(difference);
            } else {
                outside_max = outside_max.max(difference);
            }
            total += 1;
            sum += u64::from(difference);
            above_one += u64::from(difference > 1);
            exact += u64::from(difference == 0);
        }
        println!(
            "{label}: plane {plane}: {exact} of {} exact, max |d| {outside_max} outside the \
             edge band, {inside_max} in it",
            gpu.len()
        );
        assert!(
            outside_max <= 1,
            "{label}: plane {plane} off by {outside_max}"
        );
        assert!(
            inside_max <= 8,
            "{label}: plane {plane} off by {inside_max} in the band"
        );
    }
    #[allow(clippy::cast_precision_loss)]
    let (share, mean) = (above_one as f64 / total as f64, sum as f64 / total as f64);
    assert!(
        share <= 0.005,
        "{label}: {above_one} of {total} samples off by more than 1"
    );
    assert!(mean <= 0.25, "{label}: mean |d| {mean}");
}

/// Samples of two frames that differ.
fn differing(a: &[Vec<u8>; 3], b: &[Vec<u8>; 3]) -> usize {
    a.iter()
        .zip(b)
        .map(|(a, b)| a.iter().zip(b).filter(|(x, y)| x != y).count())
        .sum()
}

#[test]
fn blend_modes_match_the_cpu_reference_on_warp_at_three_sizes() {
    let device = warp();
    println!("adapter: {}", device.adapter().description);
    let sources = sources();
    let pts = Timestamp::new(7, 60);
    let cases: Vec<(String, Vec<LayerBlend>)> = LayerBlend::ALL
        .into_iter()
        .map(|mode| (format!("{mode:?}"), uniform(mode)))
        .chain([("mixed".to_owned(), mixed())])
        .collect();
    for (width, height) in [(256, 144), (1280, 720), (360, 640)] {
        let scene = scene(width, height);
        let band = edge_band(&scene, width, height);
        let reference = CpuSceneCompositor::new(canvas(width, height)).unwrap();
        let mut compositor =
            D3d11Compositor::new(Arc::clone(&device), canvas(width, height)).expect("compositor");
        let normal = planes(
            &device,
            &reference
                .compose_blended(&scene, &uniform(LayerBlend::Normal), &sources, pts)
                .unwrap(),
        );
        for (label, blends) in &cases {
            let label = format!("{width}x{height} {label}");
            let cpu = planes(
                &device,
                &reference
                    .compose_blended(&scene, blends, &sources, pts)
                    .unwrap(),
            );
            // The comparison means something only if the modes change the
            // picture: every mode but Normal differs from Normal widely.
            let changed = differing(&cpu, &normal);
            println!("{label}: {changed} samples differ from Normal on the CPU");
            if label.ends_with("Normal") {
                assert_eq!(changed, 0);
            } else {
                assert!(
                    changed > cpu[0].len() / 10,
                    "{label}: the mode barely changes the picture"
                );
            }
            let out = compositor
                .compose_blended(&scene, blends, &sources, pts)
                .expect("GPU scene");
            assert_eq!(out.pts(), pts);
            check(&label, &band, width, &planes(&device, &out), &cpu);
        }
    }
}

#[test]
fn additive_sums_above_white_clamp_like_the_cpu() {
    // Bright on bright: most sums pass 255 on the float canvas.
    let device = warp();
    let bright = image(64, 64, |x, y| [200, byte(120 + x), byte(100 + y), 255]);
    let scene = Scene {
        background: [180, 180, 180],
        layers: vec![
            Layer::new(0, Rect::new(0.0, 0.0, 128.0, 72.0)),
            Layer {
                opacity: 0.8,
                ..Layer::new(0, Rect::new(16.0, 8.0, 96.0, 56.0))
            },
            // Multiply over the overflow, then Screen: both read sums above
            // 255 from the canvas.
            Layer::new(0, Rect::new(30.0, 20.0, 40.0, 30.0)),
            Layer {
                opacity: 0.6,
                ..Layer::new(0, Rect::new(60.0, 30.0, 40.0, 30.0))
            },
        ],
    };
    let blends = [
        LayerBlend::Normal,
        LayerBlend::Additive,
        LayerBlend::Multiply,
        LayerBlend::Screen,
    ];
    let pts = Timestamp::new(1, 60);
    let reference = CpuSceneCompositor::new(canvas(128, 72)).unwrap();
    let rgb = reference
        .compose_blended_rgb(&scene, &blends, std::slice::from_ref(&bright))
        .unwrap();
    assert_eq!(rgb[20 * 128 + 20][0], 255, "red sum is clamped");
    let cpu = planes(
        &device,
        &reference
            .compose_blended(&scene, &blends, std::slice::from_ref(&bright), pts)
            .unwrap(),
    );
    let mut compositor =
        D3d11Compositor::new(Arc::clone(&device), canvas(128, 72)).expect("compositor");
    let out = compositor
        .compose_blended(&scene, &blends, &[bright], pts)
        .expect("GPU scene");
    check(
        "128x72 additive overflow",
        &vec![false; 128 * 72],
        128,
        &planes(&device, &out),
        &cpu,
    );
}

#[test]
fn compose_blended_without_modes_is_compose_and_a_wrong_count_is_refused() {
    let device = warp();
    let sources = sources();
    let scene = scene(256, 144);
    let pts = Timestamp::new(2, 60);
    let mut compositor =
        D3d11Compositor::new(Arc::clone(&device), canvas(256, 144)).expect("compositor");
    let plain = planes(&device, &compositor.compose(&scene, &sources, pts).unwrap());
    let blended = planes(
        &device,
        &compositor
            .compose_blended(&scene, &[], &sources, pts)
            .unwrap(),
    );
    assert_eq!(differing(&plain, &blended), 0);
    let error = compositor
        .compose_blended(&scene, &[LayerBlend::Screen], &sources, pts)
        .unwrap_err();
    assert!(error.to_string().contains("blend modes"), "{error}");
}
