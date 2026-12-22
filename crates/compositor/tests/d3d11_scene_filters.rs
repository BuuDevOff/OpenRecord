//! Source filters and blend modes of scene layers on the Direct3D 11
//! compositor against the CPU reference (ADR-0127), on WARP only, at three
//! canvas sizes (16:9 small and large, and 9:16): colour correction,
//! chroma key and image mask chains, each layer in its own blend mode
//! taken from the layer, with crop, a free angle, a quarter turn and
//! opacity; sources on the CPU, on the GPU, and on the GPU with a CPU
//! mask image; and a fade between two filtered scenes.
//!
//! Tolerance, stated before measuring: the scene tolerance of
//! `d3d11_parity` and `d3d11_blend` (ADR-0017, design D9). Max |Δ| ≤ 1 on
//! every sample outside the edge band (samples whose pixel center lies
//! within 1 px of the boundary of a layer rotated by other than a quarter
//! turn; a chroma sample is in the band when one of its four luma pixels
//! is); in the band |Δ| ≤ 8; samples with |Δ| > 1 at most 0.5 % of all;
//! mean |Δ| ≤ 0.25. The filter passes match their CPU reference byte for
//! byte on WARP (`d3d11_filters`), so the filtered sources add nothing to
//! it.
//!
//! ```text
//! cargo test --release -p openrecord-compositor --test d3d11_scene_filters -- --nocapture
//! ```

#![cfg(windows)]

use std::sync::Arc;

use openrecord_application::ports::compositor::{BlendMode, CanvasFormat, LayerFilter};
use openrecord_compositor::filters::filter_scene;
use openrecord_compositor::{
    CpuSceneCompositor, Crop, D3d11Compositor, Layer, Rect, Scene, TransitionKind,
};
use openrecord_domain::scene::{ChromaKey, ColorCorrection, MaskChannel};
use openrecord_gpu::d3d11::{
    read_texture, upload_image, AdapterPreference, D3d11Device, PooledTexture,
};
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

/// A CPU frame of `format` filled by `pixel(x, y) -> [r, g, b, a]`.
fn image(
    format: PixelFormat,
    width: u32,
    height: u32,
    pixel: impl Fn(u32, u32) -> [u8; 4],
) -> VideoFrame {
    let mut data = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        for x in 0..width {
            let [r, g, b, a] = pixel(x, y);
            if format == PixelFormat::Bgra8 {
                data.extend_from_slice(&[b, g, r, a]);
            } else {
                data.extend_from_slice(&[r, g, b, a]);
            }
        }
    }
    VideoFrame::Cpu {
        format,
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

/// The sources, by index, on the CPU.
fn sources() -> Vec<VideoFrame> {
    vec![
        // 0: smooth ramps, the base of every scene.
        image(PixelFormat::Bgra8, 640, 360, |x, y| {
            [byte(x * 255 / 639), byte(y * 255 / 359), 160, 255]
        }),
        // 1: a "camera": a green screen on the left half with a little
        // noise, a hash pattern on the right, the bottom rows half
        // transparent.
        image(PixelFormat::Bgra8, 320, 180, |x, y| {
            let [red, green, blue, _] = hash(x, y);
            let alpha = if y >= 160 { 128 } else { 255 };
            if x < 160 {
                [red / 10, 200 + green / 10, blue / 10, alpha]
            } else {
                [red, green, blue, alpha]
            }
        }),
        // 2: a mask: a luma ramp with an alpha ramp the other way.
        image(PixelFormat::Rgba8, 64, 48, |x, y| {
            let v = byte(x * 4);
            [v, v, v, byte(255 - y * 5)]
        }),
        // 3: an opaque hash pattern.
        image(PixelFormat::Bgra8, 200, 120, hash),
    ]
}

/// `frame` on `device`.
fn on_gpu(device: &D3d11Device, frame: &VideoFrame) -> VideoFrame {
    let VideoFrame::Cpu {
        format,
        width,
        height,
        stride,
        data,
        color_space,
        pts,
    } = frame
    else {
        panic!("a CPU frame");
    };
    let guard = device.lock_context();
    let texture = upload_image(&guard, *width, *height, *format, data, *stride).expect("upload");
    VideoFrame::Gpu {
        format: *format,
        width: *width,
        height: *height,
        handle: texture.into_handle(),
        color_space: *color_space,
        pts: *pts,
    }
}

fn f32_of(value: u32) -> f32 {
    #[allow(clippy::cast_precision_loss)] // small canvases
    let value = value as f32;
    value
}

fn warm() -> ColorCorrection {
    ColorCorrection {
        brightness: 0.04,
        contrast: 1.25,
        saturation: 1.5,
        gamma: 1.8,
        hue_shift_degrees: 30.0,
        opacity: 1.0,
    }
}

fn green_key() -> ChromaKey {
    ChromaKey {
        key: [0, 210, 0],
        similarity: 0.35,
        smoothness: 0.1,
        spill: 0.5,
    }
}

/// A scene on a `width` × `height` canvas: the ramp under three layers,
/// each in another blend mode, the camera twice.
fn scene(width: u32, height: u32) -> Scene {
    let (w, h) = (f32_of(width), f32_of(height));
    let at = |x: f32, y: f32, rw: f32, rh: f32| Rect::new(x * w, y * h, rw * w, rh * h);
    Scene {
        background: [20, 40, 60],
        layers: vec![
            Layer::new(0, Rect::new(0.0, 0.0, w, h)),
            Layer {
                rotation_degrees: 20.0,
                opacity: 0.9,
                blend: BlendMode::Screen,
                ..Layer::new(1, at(0.05, 0.1, 0.55, 0.6))
            },
            Layer {
                crop: Some(Crop {
                    x: 100,
                    y: 20,
                    width: 200,
                    height: 140,
                }),
                rotation_degrees: 90.0,
                blend: BlendMode::Multiply,
                ..Layer::new(1, at(0.55, 0.1, 0.3, 0.35))
            },
            Layer {
                opacity: 0.6,
                blend: BlendMode::Additive,
                ..Layer::new(3, at(0.5, 0.55, 0.45, 0.4))
            },
        ],
    }
}

/// The chains of [`scene`]'s layers: colour correction on the base, the
/// key then a correction on the rotated camera, a luma mask on the
/// cropped camera, an inverted alpha mask then a correction on the hash.
fn chains() -> Vec<Vec<LayerFilter>> {
    vec![
        vec![LayerFilter::ColorCorrection(ColorCorrection {
            saturation: 0.3,
            ..ColorCorrection::default()
        })],
        vec![
            LayerFilter::ChromaKey(green_key()),
            LayerFilter::ColorCorrection(warm()),
        ],
        vec![LayerFilter::ImageMask {
            mask: 2,
            channel: MaskChannel::Luma,
            invert: false,
        }],
        vec![
            LayerFilter::ImageMask {
                mask: 2,
                channel: MaskChannel::Alpha,
                invert: true,
            },
            LayerFilter::ColorCorrection(warm()),
        ],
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
fn filtered_scenes_match_the_cpu_reference_on_warp_at_three_sizes() {
    let device = warp();
    println!("adapter: {}", device.adapter().description);
    let cpu_sources = sources();
    let gpu_sources: Vec<VideoFrame> = cpu_sources.iter().map(|s| on_gpu(&device, s)).collect();
    // The camera and the hash on the GPU, the mask image on the CPU.
    let mut mixed_sources = gpu_sources.clone();
    mixed_sources[2] = cpu_sources[2].clone();
    let pts = Timestamp::new(7, 60);
    let chains = chains();
    for (width, height) in [(256, 144), (1280, 720), (360, 640)] {
        let scene = scene(width, height);
        let band = edge_band(&scene, width, height);
        let reference = CpuSceneCompositor::new(canvas(width, height)).unwrap();
        let cpu = planes(
            &device,
            &reference
                .compose_filtered(&scene, &chains, &cpu_sources, pts)
                .unwrap(),
        );
        // The comparison means something only if the filters change the
        // picture widely.
        let unfiltered = planes(
            &device,
            &reference.compose(&scene, &cpu_sources, pts).unwrap(),
        );
        let changed = differing(&cpu, &unfiltered);
        println!("{width}x{height}: {changed} samples differ from the unfiltered scene");
        assert!(changed > cpu[0].len() / 4, "the filters barely change it");
        let mut compositor =
            D3d11Compositor::new(Arc::clone(&device), canvas(width, height)).expect("compositor");
        for (label, sources) in [
            ("CPU sources", &cpu_sources),
            ("GPU sources", &gpu_sources),
            ("GPU sources, CPU mask", &mixed_sources),
        ] {
            let label = format!("{width}x{height} {label}");
            let out = compositor
                .compose_filtered(&scene, &chains, sources, pts)
                .expect("GPU scene");
            assert_eq!(out.pts(), pts);
            check(&label, &band, width, &planes(&device, &out), &cpu);
        }
    }
}

#[test]
fn a_fade_between_filtered_scenes_matches_the_cpu_reference() {
    let device = warp();
    let (width, height) = (320, 180);
    let cpu_sources = sources();
    let gpu_sources: Vec<VideoFrame> = cpu_sources.iter().map(|s| on_gpu(&device, s)).collect();
    let from = scene(width, height);
    let to = Scene {
        background: [0, 0, 0],
        layers: vec![Layer {
            rotation_degrees: -15.0,
            blend: BlendMode::Screen,
            ..Layer::new(1, Rect::new(40.0, 20.0, 240.0, 135.0))
        }],
    };
    let to_chains = vec![vec![
        LayerFilter::ChromaKey(green_key()),
        LayerFilter::ImageMask {
            mask: 2,
            channel: MaskChannel::Luma,
            invert: true,
        },
    ]];
    let pts = Timestamp::new(9, 60);
    let reference = CpuSceneCompositor::new(canvas(width, height)).unwrap();
    let (cpu_from, after_from) = filter_scene(&from, &chains(), &cpu_sources).unwrap();
    let (cpu_to, all) = filter_scene(&to, &to_chains, &after_from).unwrap();
    let cpu = planes(
        &device,
        &reference
            .compose_transition(TransitionKind::Fade, 0.4, &cpu_from, &cpu_to, &all, pts)
            .unwrap(),
    );
    let mut compositor =
        D3d11Compositor::new(Arc::clone(&device), canvas(width, height)).expect("compositor");
    let (gpu_from, after_from) = compositor
        .filter_scene(&from, &chains(), &gpu_sources)
        .unwrap();
    let (gpu_to, all) = compositor
        .filter_scene(&to, &to_chains, &after_from)
        .unwrap();
    let out = compositor
        .compose_transition(TransitionKind::Fade, 0.4, &gpu_from, &gpu_to, &all, pts)
        .expect("GPU transition");
    let mut band = edge_band(&from, width, height);
    for (pixel, other) in band.iter_mut().zip(edge_band(&to, width, height)) {
        *pixel |= other;
    }
    check("320x180 fade", &band, width, &planes(&device, &out), &cpu);
}

#[test]
fn no_chains_are_compose_and_bad_chains_are_refused() {
    let device = warp();
    let sources: Vec<VideoFrame> = sources().iter().map(|s| on_gpu(&device, s)).collect();
    let scene = scene(256, 144);
    let pts = Timestamp::new(2, 60);
    let mut compositor =
        D3d11Compositor::new(Arc::clone(&device), canvas(256, 144)).expect("compositor");
    let plain = planes(&device, &compositor.compose(&scene, &sources, pts).unwrap());
    for chains in [Vec::new(), vec![Vec::new(); 4]] {
        let out = compositor
            .compose_filtered(&scene, &chains, &sources, pts)
            .unwrap();
        assert_eq!(differing(&plain, &planes(&device, &out)), 0);
    }
    let error = compositor
        .compose_filtered(&scene, &chains()[..1], &sources, pts)
        .unwrap_err();
    assert!(
        error.to_string().contains("1 filter chains for 4 layers"),
        "{error}"
    );
    // A CPU source cannot be masked by a GPU image.
    let mut cpu_camera = sources.clone();
    cpu_camera[1] = self::sources()[1].clone();
    let error = compositor
        .compose_filtered(&scene, &chains(), &cpu_camera, pts)
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("layer 2: an image mask on a CPU source needs a CPU mask image"),
        "{error}"
    );
    // Out-of-range parameters are refused before any pass.
    let mut bad = chains();
    bad[1][0] = LayerFilter::ChromaKey(ChromaKey {
        spill: 3.0,
        ..green_key()
    });
    let error = compositor
        .compose_filtered(&scene, &bad, &sources, pts)
        .unwrap_err();
    assert!(error.to_string().contains("layer 1: spill"), "{error}");
}

#[test]
fn many_filtered_gpu_layers_fit_in_one_frame() {
    // More filtered layers of one source than the first pool allowed (8),
    // each with its own chain so that none shares a copy, then the same
    // over sources of three sizes taken in turn.
    let device = warp();
    let (width, height) = (256, 144);
    let cpu_sources = sources();
    let gpu_sources: Vec<VideoFrame> = cpu_sources.iter().map(|s| on_gpu(&device, s)).collect();
    let count = 24_u16;
    let layers = |source: &dyn Fn(u16) -> usize| -> Vec<Layer> {
        (0..count)
            .map(|i| {
                let (x, y) = (f32::from(i % 6) * 40.0, f32::from(i / 6) * 34.0);
                Layer::new(source(i), Rect::new(x, y, 48.0, 30.0))
            })
            .collect()
    };
    let chains: Vec<Vec<LayerFilter>> = (0..count)
        .map(|i| {
            vec![LayerFilter::ColorCorrection(ColorCorrection {
                hue_shift_degrees: f32::from(i) * 7.0 - 80.0,
                ..warm()
            })]
        })
        .collect();
    let pts = Timestamp::new(4, 60);
    let reference = CpuSceneCompositor::new(canvas(width, height)).unwrap();
    let mut compositor =
        D3d11Compositor::new(Arc::clone(&device), canvas(width, height)).expect("compositor");
    for (label, scene) in [
        (
            "one source",
            Scene {
                background: [5, 5, 5],
                layers: layers(&|_| 1),
            },
        ),
        (
            "three sizes in turn",
            Scene {
                background: [5, 5, 5],
                layers: layers(&|i| 1 + usize::from(i % 3)),
            },
        ),
    ] {
        let cpu = planes(
            &device,
            &reference
                .compose_filtered(&scene, &chains, &cpu_sources, pts)
                .unwrap(),
        );
        for round in 0..2 {
            let out = compositor
                .compose_filtered(&scene, &chains, &gpu_sources, pts)
                .expect("GPU scene");
            check(
                &format!("{count} filtered GPU layers, {label}, round {round}"),
                &vec![false; (width * height) as usize],
                width,
                &planes(&device, &out),
                &cpu,
            );
        }
    }
    assert!(chains.len() < openrecord_compositor::MAX_FILTER_OUTPUTS);
}
