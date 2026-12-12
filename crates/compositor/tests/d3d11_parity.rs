//! GPU against CPU pixel parity of the Direct3D 11 compositor (ADR-0017).
//!
//! Every case runs on WARP, which every Windows installation has, and on
//! the default hardware adapter when one can be created. Inputs are
//! synthetic: hash patterns, gradients, checkerboards and alpha ramps.
//!
//! Tolerance, stated before measuring (design D9):
//!
//! - Fit conversion (`FrameConverter::convert`) against `CpuConverter`:
//!   bit-exact, max |Δ| = 0 on Y, Cb and Cr.
//! - Scenes against `CpuSceneCompositor`: max |Δ| ≤ 1 on every sample
//!   outside the edge band (samples whose pixel center lies within 1 px of
//!   the boundary of a layer rotated by other than a quarter turn; a chroma
//!   sample is in the band when one of its four luma pixels is). In the
//!   band |Δ| ≤ 8, and samples with |Δ| > 1 are at most 0.5 % of all
//!   samples. Mean |Δ| over all samples ≤ 0.25.
//!
//! Run with `--nocapture` to see the adapters and the histograms:
//!
//! ```text
//! cargo test --release -p openrecord-compositor --test d3d11_parity -- --nocapture
//! ```

#![cfg(windows)]

use std::sync::Arc;

use openrecord_application::ports::compositor::{CanvasFormat, FrameConverter};
use openrecord_compositor::{
    CpuConverter, CpuSceneCompositor, Crop, D3d11Compositor, Layer, Rect, Scene,
};
use openrecord_gpu::d3d11::{
    read_texture, upload_image, AdapterPreference, D3d11Device, PooledTexture,
};
use openrecord_media_core::{ColorSpace, MatrixCoefficients, PixelFormat, Timestamp, VideoFrame};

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

fn name(device: &D3d11Device) -> &str {
    &device.adapter().description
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

/// A BT.601 limited-range NV12 canvas.
fn canvas_bt601(width: u32, height: u32) -> CanvasFormat {
    let mut format = canvas(width, height);
    format.color_space.matrix = MatrixCoefficients::Bt601;
    format
}

/// The same picture as `image`, stored as RGBA8.
fn rgba(frame: &VideoFrame) -> VideoFrame {
    let VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width,
        height,
        stride,
        data,
        color_space,
        pts,
    } = frame
    else {
        panic!("CPU BGRA frame expected");
    };
    let data: Vec<u8> = data
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[blue, green, red, alpha]| [red, green, blue, alpha])
        .collect();
    VideoFrame::Cpu {
        format: PixelFormat::Rgba8,
        width: *width,
        height: *height,
        stride: *stride,
        data: Arc::from(data.into_boxed_slice()),
        color_space: *color_space,
        pts: *pts,
    }
}

/// Every pixel differs from its neighbours, so any misplaced tap shows.
fn hash(x: u32, y: u32) -> [u8; 4] {
    let value = (x.wrapping_mul(7) ^ y.wrapping_mul(13)).wrapping_mul(2_654_435_761);
    let [red, green, blue, _] = value.to_le_bytes();
    [red, green, blue, 255]
}

fn byte(value: u32) -> u8 {
    u8::try_from(value.min(255)).unwrap_or(u8::MAX)
}

/// Smooth horizontal and vertical ramps.
fn gradient(width: u32, height: u32) -> impl Fn(u32, u32) -> [u8; 4] {
    move |x, y| {
        [
            byte(x * 255 / width.max(2).saturating_sub(1)),
            byte(y * 255 / height.max(2).saturating_sub(1)),
            byte((x + y) * 255 / (width + height).saturating_sub(2).max(1)),
            255,
        ]
    }
}

/// A checkerboard of `cell`-pixel squares in two colors.
fn checker(cell: u32, a: [u8; 4], b: [u8; 4]) -> impl Fn(u32, u32) -> [u8; 4] {
    move |x, y| {
        if (x / cell + y / cell).is_multiple_of(2) {
            a
        } else {
            b
        }
    }
}

/// The same picture as a `"d3d11"` GPU frame of `device`, uploaded once.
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
        panic!("CPU frame expected");
    };
    let guard = device.lock_context();
    let texture =
        upload_image(&guard, *width, *height, *format, data, *stride).expect("upload source");
    drop(guard);
    VideoFrame::Gpu {
        format: *format,
        width: *width,
        height: *height,
        handle: texture.into_handle(),
        color_space: *color_space,
        pts: *pts,
    }
}

/// Y, Cb and Cr planes of an NV12 frame, CPU or `"d3d11"`.
fn planes(device: &D3d11Device, frame: &VideoFrame) -> [Vec<u8>; 3] {
    let (width, height) = frame.size();
    let (width, height) = (width as usize, height as usize);
    let (luma, chroma): (Vec<u8>, Vec<u8>) = match frame {
        VideoFrame::Cpu { data, format, .. } => {
            assert_eq!(*format, PixelFormat::Nv12);
            (
                data[..width * height].to_vec(),
                data[width * height..width * height * 3 / 2].to_vec(),
            )
        }
        VideoFrame::Gpu { handle, format, .. } => {
            assert_eq!(*format, PixelFormat::Nv12);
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

/// Histogram of |Δ| between two planes: 0, 1, 2, 3..=8, above 8.
#[derive(Debug, Default, Clone, Copy)]
struct Histogram {
    buckets: [u64; 5],
    sum: u64,
    count: u64,
    max: u8,
}

impl Histogram {
    fn add(&mut self, difference: u8) {
        let bucket = match difference {
            0 => 0,
            1 => 1,
            2 => 2,
            3..=8 => 3,
            _ => 4,
        };
        self.buckets[bucket] += 1;
        self.sum += u64::from(difference);
        self.count += 1;
        self.max = self.max.max(difference);
    }

    fn mean(&self) -> f64 {
        #[allow(clippy::cast_precision_loss)]
        let mean = self.sum as f64 / self.count.max(1) as f64;
        mean
    }
}

impl std::fmt::Display for Histogram {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [zero, one, two, upto8, above] = self.buckets;
        write!(
            f,
            "|d|=0: {zero}, 1: {one}, 2: {two}, 3-8: {upto8}, >8: {above}; max {}, mean {:.5}",
            self.max,
            self.mean()
        )
    }
}

const PLANES: [&str; 3] = ["Y", "Cb", "Cr"];

fn assert_bit_exact(label: &str, gpu: &[Vec<u8>; 3], cpu: &[Vec<u8>; 3]) {
    for ((plane, gpu), cpu) in PLANES.iter().zip(gpu).zip(cpu) {
        assert_eq!(gpu.len(), cpu.len(), "{label}: {plane} plane size");
        let differing: Vec<usize> = (0..gpu.len()).filter(|&i| gpu[i] != cpu[i]).collect();
        assert!(
            differing.is_empty(),
            "{label}: {} {plane} samples differ, first at index {} (GPU {} vs CPU {})",
            differing.len(),
            differing[0],
            gpu[differing[0]],
            cpu[differing[0]]
        );
    }
}

#[test]
fn fit_conversion_is_bit_exact_with_the_cpu_converter() {
    let large = image(3440, 1440, hash);
    let full_hd = image(1920, 1080, hash);
    let hd = image(1280, 720, hash);
    let portrait = image(1080, 1920, gradient(1080, 1920));
    let odd = image(1001, 777, hash);
    let cases: [(&str, &VideoFrame, (u32, u32)); 9] = [
        ("3440x1440 -> 640x360", &large, (640, 360)),
        ("3440x1440 -> 1280x720", &large, (1280, 720)),
        ("3440x1440 -> 1920x1080", &large, (1920, 1080)),
        ("1920x1080 -> 640x360", &full_hd, (640, 360)),
        ("1920x1080 -> 1280x720", &full_hd, (1280, 720)),
        ("1920x1080 -> 1920x1080", &full_hd, (1920, 1080)),
        ("1280x720 -> 1920x1080 (upscale)", &hd, (1920, 1080)),
        ("1080x1920 -> 1280x720 (pillarbox)", &portrait, (1280, 720)),
        ("1001x777 -> 640x360", &odd, (640, 360)),
    ];
    let expected: Vec<[Vec<u8>; 3]> = cases
        .iter()
        .map(|(_, source, (width, height))| {
            let out = CpuConverter::new(canvas(*width, *height))
                .unwrap()
                .convert(source)
                .unwrap();
            let [y, cb, cr] = cpu_planes(&out);
            [y, cb, cr]
        })
        .collect();

    for device in devices() {
        let mut uploaded: Vec<(*const VideoFrame, VideoFrame)> = Vec::new();
        for ((label, source, (width, height)), cpu) in cases.iter().zip(&expected) {
            let key: *const VideoFrame = *source;
            if !uploaded.iter().any(|(k, _)| *k == key) {
                uploaded.push((key, on_gpu(&device, source)));
            }
            let gpu_source = &uploaded.iter().find(|(k, _)| *k == key).unwrap().1;
            let mut compositor = D3d11Compositor::new(Arc::clone(&device), canvas(*width, *height))
                .expect("compositor");
            let out = compositor.convert(gpu_source).expect("GPU conversion");
            assert_eq!(out.pts(), Timestamp::new(3, 60));
            assert_bit_exact(
                &format!("{} {label}", name(&device)),
                &planes(&device, &out),
                cpu,
            );
            println!("{}: fit {label}: bit-exact", name(&device));
        }

        // A CPU frame goes through the compositor's upload path.
        let mut compositor =
            D3d11Compositor::new(Arc::clone(&device), canvas(1280, 720)).expect("compositor");
        let out = compositor.convert(&full_hd).expect("CPU frame upload");
        assert_bit_exact(
            &format!("{} CPU input", name(&device)),
            &planes(&device, &out),
            &expected[4],
        );
        println!(
            "{}: fit 1920x1080 CPU frame -> 1280x720: bit-exact",
            name(&device)
        );
    }
}

fn cpu_planes(frame: &VideoFrame) -> [Vec<u8>; 3] {
    let VideoFrame::Cpu {
        data,
        width,
        height,
        ..
    } = frame
    else {
        panic!("CPU frame expected");
    };
    let luma = (*width * *height) as usize;
    let chroma = &data[luma..luma * 3 / 2];
    [
        data[..luma].to_vec(),
        chroma.iter().step_by(2).copied().collect(),
        chroma.iter().skip(1).step_by(2).copied().collect(),
    ]
}

/// Luma pixels whose center lies within 1 px of the boundary of a layer
/// rotated by other than a quarter turn.
fn edge_band(scene: &Scene, width: u32, height: u32) -> Vec<bool> {
    let mut band = vec![false; (width * height) as usize];
    for layer in &scene.layers {
        let turn = f64::from(layer.rotation_degrees).rem_euclid(90.0);
        if turn == 0.0 {
            continue;
        }
        let rect = layer.rect;
        let (half_width, half_height) = (f64::from(rect.width) / 2.0, f64::from(rect.height) / 2.0);
        let center = (
            f64::from(rect.x) + half_width,
            f64::from(rect.y) + half_height,
        );
        let (sin, cos) = f64::from(layer.rotation_degrees).to_radians().sin_cos();
        for y in 0..height {
            for x in 0..width {
                let dx = f64::from(x) + 0.5 - center.0;
                let dy = f64::from(y) + 0.5 - center.1;
                // Distance from the boundary along each local axis.
                let u = (dx * cos + dy * sin).abs() - half_width;
                let v = (dy * cos - dx * sin).abs() - half_height;
                let near = (u.abs() < 1.0 && v < 1.0) || (v.abs() < 1.0 && u < 1.0);
                if near {
                    band[(y * width + x) as usize] = true;
                }
            }
        }
    }
    band
}

/// Compare a scene's planes under the D9 tolerance; print the histograms.
fn check_scene_tolerance(
    label: &str,
    band: &[bool],
    width: u32,
    gpu: &[Vec<u8>; 3],
    cpu: &[Vec<u8>; 3],
) {
    let chroma_width = (width / 2) as usize;
    let chroma_band = |index: usize| {
        let (cx, cy) = (index % chroma_width, index / chroma_width);
        [(0, 0), (1, 0), (0, 1), (1, 1)]
            .iter()
            .any(|(dx, dy)| band[(cy * 2 + dy) * width as usize + cx * 2 + dx])
    };
    let mut total = 0_u64;
    let mut above_one = 0_u64;
    let mut overall = Histogram::default();
    for (plane_index, ((plane, gpu), cpu)) in PLANES.iter().zip(gpu).zip(cpu).enumerate() {
        assert_eq!(gpu.len(), cpu.len(), "{label}: {plane} plane size");
        let (mut outside, mut inside) = (Histogram::default(), Histogram::default());
        for (index, (&g, &c)) in gpu.iter().zip(cpu).enumerate() {
            let in_band = if plane_index == 0 {
                band[index]
            } else {
                chroma_band(index)
            };
            let difference = g.abs_diff(c);
            if in_band {
                inside.add(difference);
            } else {
                outside.add(difference);
            }
            overall.add(difference);
            total += 1;
            if difference > 1 {
                above_one += 1;
            }
        }
        println!("{label}: {plane} outside the edge band: {outside}");
        if inside.count > 0 {
            println!(
                "{label}: {plane} in the edge band ({} samples): {inside}",
                inside.count
            );
        }
        assert!(
            outside.max <= 1,
            "{label}: {plane} differs by {} outside the edge band",
            outside.max
        );
        assert!(
            inside.max <= 8,
            "{label}: {plane} differs by {} in the edge band",
            inside.max
        );
    }
    #[allow(clippy::cast_precision_loss)]
    let share = above_one as f64 / total as f64;
    assert!(
        share <= 0.005,
        "{label}: {above_one} of {total} samples differ by more than 1"
    );
    assert!(
        overall.mean() <= 0.25,
        "{label}: mean |d| {} exceeds 0.25",
        overall.mean()
    );
}

struct SceneCase {
    label: &'static str,
    scene: Scene,
    /// Indices of sources passed as CPU frames (uploaded by the compositor)
    /// rather than as GPU frames.
    cpu_sources: &'static [usize],
}

/// The sources of the scene cases, by index.
fn scene_sources() -> Vec<VideoFrame> {
    vec![
        image(1920, 1080, hash),                 // 0
        image(3440, 1440, gradient(3440, 1440)), // 1
        // 2: an alpha ramp over a hash pattern.
        image(640, 360, |x, y| {
            let [red, green, blue, _] = hash(x, y);
            [red, green, blue, byte(x * 255 / 639)]
        }),
        image(320, 180, checker(8, [255, 240, 0, 255], [20, 40, 200, 255])), // 3
        image(
            400,
            300,
            checker(16, [250, 250, 250, 200], [10, 10, 10, 60]),
        ), // 4
    ]
}

/// The scenes compared on a 1280x720 canvas; each draws over a large area.
fn scene_cases() -> [SceneCase; 4] {
    let layer = |source, rect| Layer::new(source, rect);
    [
        SceneCase {
            label: "(a) opaque 1:1 with crop",
            scene: Scene {
                background: [0, 0, 0],
                layers: vec![Layer {
                    crop: Some(Crop {
                        x: 300,
                        y: 200,
                        width: 800,
                        height: 450,
                    }),
                    ..layer(0, Rect::new(100.0, 50.0, 800.0, 450.0))
                }],
            },
            cpu_sources: &[],
        },
        SceneCase {
            label: "(b) half opacity, downscaled 4x, over a colored background",
            scene: Scene {
                background: [30, 90, 160],
                layers: vec![Layer {
                    opacity: 0.5,
                    ..layer(1, Rect::new(200.0, 100.0, 860.0, 360.0))
                }],
            },
            cpu_sources: &[],
        },
        SceneCase {
            label: "(c) 30 degrees, opacity 0.8, alpha ramp",
            scene: Scene {
                background: [200, 60, 40],
                layers: vec![Layer {
                    rotation_degrees: 30.0,
                    opacity: 0.8,
                    ..layer(2, Rect::new(300.0, 150.0, 640.0, 360.0))
                }],
            },
            cpu_sources: &[],
        },
        SceneCase {
            label: "(d) four overlapping layers",
            scene: Scene {
                background: [16, 16, 16],
                layers: vec![
                    // Full canvas, downscaled 1.5x (area).
                    layer(0, Rect::new(0.0, 0.0, 1280.0, 720.0)),
                    // Upscaled 2x (bilinear), from a CPU frame.
                    layer(3, Rect::new(80.0, 60.0, 640.0, 360.0)),
                    // Rotated -15 degrees, translucent checkerboard.
                    Layer {
                        rotation_degrees: -15.0,
                        ..layer(4, Rect::new(500.0, 200.0, 400.0, 300.0))
                    },
                    // Cropped, 1:1 at a fractional position, opacity 0.6.
                    Layer {
                        crop: Some(Crop {
                            x: 1000,
                            y: 500,
                            width: 300,
                            height: 200,
                        }),
                        opacity: 0.6,
                        ..layer(0, Rect::new(900.25, 450.5, 300.0, 200.0))
                    },
                ],
            },
            cpu_sources: &[3],
        },
    ]
}

#[test]
fn scenes_match_the_cpu_reference_within_the_stated_tolerance() {
    let (width, height) = (1280, 720);
    let sources = scene_sources();
    let cases = scene_cases();
    let pts = Timestamp::new(9, 60);
    let reference = CpuSceneCompositor::new(canvas(width, height)).unwrap();
    let expected: Vec<[Vec<u8>; 3]> = cases
        .iter()
        .map(|case| cpu_planes(&reference.compose(&case.scene, &sources, pts).unwrap()))
        .collect();
    // The comparison means something only if the layers were drawn: each
    // scene must differ from its bare background over a large area.
    for (case, cpu) in cases.iter().zip(&expected) {
        let bare = Scene {
            background: case.scene.background,
            layers: Vec::new(),
        };
        let [background, ..] = cpu_planes(&reference.compose(&bare, &sources, pts).unwrap());
        let drawn = cpu[0]
            .iter()
            .zip(&background)
            .filter(|(a, b)| a != b)
            .count();
        println!(
            "{}: {drawn} luma samples differ from the bare background",
            case.label
        );
        assert!(
            drawn > cpu[0].len() / 10,
            "{}: layers barely drawn",
            case.label
        );
    }

    for device in devices() {
        let gpu_sources: Vec<VideoFrame> = sources.iter().map(|s| on_gpu(&device, s)).collect();
        let mut compositor =
            D3d11Compositor::new(Arc::clone(&device), canvas(width, height)).expect("compositor");
        for (case, cpu) in cases.iter().zip(&expected) {
            let inputs: Vec<VideoFrame> = (0..sources.len())
                .map(|index| {
                    if case.cpu_sources.contains(&index) {
                        sources[index].clone()
                    } else {
                        gpu_sources[index].clone()
                    }
                })
                .collect();
            let out = compositor
                .compose(&case.scene, &inputs, pts)
                .expect("GPU scene");
            assert_eq!(out.pts(), pts);
            let band = edge_band(&case.scene, width, height);
            check_scene_tolerance(
                &format!("{}: {}", name(&device), case.label),
                &band,
                width,
                &planes(&device, &out),
                cpu,
            );
        }
    }
}

#[test]
fn a_full_canvas_scene_layer_is_bit_exact_with_the_cpu_converter() {
    let source = image(1280, 720, hash);
    let expected = cpu_planes(
        &CpuConverter::new(canvas(1280, 720))
            .unwrap()
            .convert(&source)
            .unwrap(),
    );
    let scene = Scene {
        background: [0, 0, 0],
        layers: vec![Layer::new(0, Rect::new(0.0, 0.0, 1280.0, 720.0))],
    };
    for device in devices() {
        let mut compositor =
            D3d11Compositor::new(Arc::clone(&device), canvas(1280, 720)).expect("compositor");
        let out = compositor
            .compose(&scene, &[on_gpu(&device, &source)], Timestamp::new(0, 60))
            .expect("GPU scene");
        assert_bit_exact(
            &format!("{} full-canvas scene layer", name(&device)),
            &planes(&device, &out),
            &expected,
        );
        println!(
            "{}: full-canvas 1:1 scene layer: bit-exact with CpuConverter",
            name(&device)
        );
    }
}

#[test]
fn bt601_canvases_and_rgba_sources_match_too() {
    let bgra = image(1920, 1080, hash);
    let rgba_source = rgba(&bgra);
    let overlay = rgba(&image(640, 360, |x, y| {
        let [red, green, blue, _] = hash(x, y);
        [red, green, blue, byte(y * 255 / 359)]
    }));
    let fits: [(&str, &VideoFrame, CanvasFormat); 3] = [
        (
            "BGRA 1920x1080 -> BT.601 1280x720",
            &bgra,
            canvas_bt601(1280, 720),
        ),
        (
            "RGBA 1920x1080 -> BT.709 1280x720",
            &rgba_source,
            canvas(1280, 720),
        ),
        (
            "RGBA 1920x1080 -> BT.601 640x360",
            &rgba_source,
            canvas_bt601(640, 360),
        ),
    ];
    let scene = Scene {
        background: [40, 120, 60],
        layers: vec![
            Layer::new(0, Rect::new(0.0, 0.0, 1280.0, 720.0)),
            Layer {
                rotation_degrees: 90.0,
                opacity: 0.7,
                ..Layer::new(1, Rect::new(400.0, 200.0, 480.0, 270.0))
            },
            Layer {
                rotation_degrees: 12.5,
                ..Layer::new(1, Rect::new(100.0, 380.0, 320.0, 180.0))
            },
        ],
    };
    let sources = [rgba_source.clone(), overlay];
    let pts = Timestamp::new(5, 60);
    let expected_scene = cpu_planes(
        &CpuSceneCompositor::new(canvas_bt601(1280, 720))
            .unwrap()
            .compose(&scene, &sources, pts)
            .unwrap(),
    );

    for device in devices() {
        for (label, source, format) in &fits {
            let cpu = cpu_planes(&CpuConverter::new(*format).unwrap().convert(source).unwrap());
            let mut compositor =
                D3d11Compositor::new(Arc::clone(&device), *format).expect("compositor");
            let out = compositor
                .convert(&on_gpu(&device, source))
                .expect("GPU conversion");
            assert_bit_exact(
                &format!("{} {label}", name(&device)),
                &planes(&device, &out),
                &cpu,
            );
            println!("{}: fit {label}: bit-exact", name(&device));
        }

        let gpu_sources: Vec<VideoFrame> = sources.iter().map(|s| on_gpu(&device, s)).collect();
        let mut compositor =
            D3d11Compositor::new(Arc::clone(&device), canvas_bt601(1280, 720)).expect("compositor");
        let out = compositor
            .compose(&scene, &gpu_sources, pts)
            .expect("GPU scene");
        check_scene_tolerance(
            &format!(
                "{}: (e) BT.601 canvas, RGBA sources, 90 and 12.5 degrees",
                name(&device)
            ),
            &edge_band(&scene, 1280, 720),
            1280,
            &planes(&device, &out),
            &expected_scene,
        );
    }
}
