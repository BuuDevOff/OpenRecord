//! GPU against CPU parity of the program preview on Direct3D 11 (ADR-0030),
//! and the renderer's upload cache and read-back ring.
//!
//! Every parity case runs on WARP, which every Windows installation has,
//! and on the default hardware adapter when one can be created, with the
//! sources passed once as CPU frames (uploaded by the renderer) and once
//! as GPU frames of the device. Inputs are synthetic.
//!
//! Tolerances, stated before measuring:
//!
//! - Against `CpuSceneCompositor::compose_rgb`, the reference of the
//!   recording's compositor (the same filters, a float canvas, one
//!   rounding): the ADR-0017 scene tolerance, on R', G' and B'. |Δ| ≤ 1
//!   outside the edge band (pixels whose centre lies within 1 px of the
//!   boundary of a layer turned by other than a quarter turn), |Δ| ≤ 8 in
//!   it, at most 0.5 % of samples with |Δ| > 1, mean |Δ| ≤ 0.25. An odd
//!   size is compared with the top-left corner of the reference one pixel
//!   larger, as the canvas size only clips the layers.
//! - Against `CpuPreviewRenderer`, which trades exactness for speed. On
//!   scenes whose layers are drawn 1:1 on whole pixels, enlarged or
//!   turned, both sample alike: |Δ| ≤ 1 on every sample (the CPU renderer
//!   rounds to 8 bits after each layer, the GPU once). On scenes with a
//!   layer drawn smaller, the filters differ by design (bilinear below 1.5
//!   texels a pixel and four nearest texels above, against the exact area
//!   average): mean |Δ| ≤ 2 and at most 5 % of samples with |Δ| > 2.
//! - Alpha is 255 on every pixel.
//!
//! ```text
//! cargo test --release -p openrecord-compositor --test d3d11_preview_parity -- --nocapture
//! ```

#![cfg(windows)]

use std::sync::Arc;

use openrecord_application::ports::compositor::{CanvasFormat, CompositorError};
use openrecord_application::ports::program::PreviewRenderer;
use openrecord_compositor::{
    CpuPreviewRenderer, CpuSceneCompositor, Crop, D3d11PreviewRenderer, Layer, ReadWait, Rect,
    Scene,
};
use openrecord_gpu::d3d11::{upload_image, AdapterPreference, D3d11Device};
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

fn warp() -> Arc<D3d11Device> {
    D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows")
}

fn name(device: &D3d11Device) -> &str {
    &device.adapter().description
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
        pts: Timestamp::from_nanos(0),
    }
}

/// The same picture as a `"d3d11"` GPU frame of `device`.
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

/// The preview's BGRA rows as R, G, B; every alpha must be 255.
fn rgb(label: &str, rows: &[u8], width: u32, height: u32) -> Vec<[u8; 3]> {
    assert_eq!(
        rows.len(),
        width as usize * height as usize * 4,
        "{label}: row bytes"
    );
    rows.as_chunks::<4>()
        .0
        .iter()
        .map(|&[blue, green, red, alpha]| {
            assert_eq!(alpha, 255, "{label}: alpha");
            [red, green, blue]
        })
        .collect()
}

/// `compose_rgb` at any size: an odd side is drawn one pixel larger and
/// the extra column or row dropped.
fn reference(scene: &Scene, sources: &[VideoFrame], width: u32, height: u32) -> Vec<[u8; 3]> {
    let (even_width, even_height) = (width + width % 2, height + height % 2);
    let canvas = CanvasFormat {
        width: even_width,
        height: even_height,
        pixel_format: PixelFormat::Nv12,
        color_space: ColorSpace::BT709_SDR,
    };
    let full = CpuSceneCompositor::new(canvas)
        .unwrap()
        .compose_rgb(scene, sources)
        .unwrap();
    full.chunks(even_width as usize)
        .take(height as usize)
        .flat_map(|row| row[..width as usize].to_vec())
        .collect()
}

/// Pixels whose centre lies within 1 px of the boundary of a layer turned
/// by other than a quarter turn.
fn edge_band(scene: &Scene, width: u32, height: u32) -> Vec<bool> {
    let mut band = vec![false; width as usize * height as usize];
    for layer in &scene.layers {
        if f64::from(layer.rotation_degrees).rem_euclid(90.0) == 0.0 {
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
                let u = (dx * cos + dy * sin).abs() - half_width;
                let v = (dy * cos - dx * sin).abs() - half_height;
                if (u.abs() < 1.0 && v < 1.0) || (v.abs() < 1.0 && u < 1.0) {
                    band[y as usize * width as usize + x as usize] = true;
                }
            }
        }
    }
    band
}

/// Histogram of |Δ|: 0, 1, 2, 3..=8, above 8.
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

    #[allow(clippy::cast_precision_loss)]
    fn mean(&self) -> f64 {
        self.sum as f64 / self.count.max(1) as f64
    }

    #[allow(clippy::cast_precision_loss)]
    fn share_above(&self, bound: u8) -> f64 {
        let above: u64 = match bound {
            1 => self.buckets[2..].iter().sum(),
            2 => self.buckets[3..].iter().sum(),
            _ => panic!("bounds 1 and 2 only"),
        };
        above as f64 / self.count.max(1) as f64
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

/// The ADR-0017 scene tolerance on R', G', B'.
fn check_reference(label: &str, band: &[bool], gpu: &[[u8; 3]], cpu: &[[u8; 3]]) {
    assert_eq!(gpu.len(), cpu.len(), "{label}: pixels");
    let (mut outside, mut inside, mut all) = (
        Histogram::default(),
        Histogram::default(),
        Histogram::default(),
    );
    for (index, (g, c)) in gpu.iter().zip(cpu).enumerate() {
        for channel in 0..3 {
            let difference = g[channel].abs_diff(c[channel]);
            if band[index] {
                inside.add(difference);
            } else {
                outside.add(difference);
            }
            all.add(difference);
        }
    }
    println!("{label}: outside the edge band: {outside}");
    if inside.count > 0 {
        println!("{label}: in the edge band: {inside}");
    }
    assert!(outside.max <= 1, "{label}: |d| {} outside", outside.max);
    assert!(inside.max <= 8, "{label}: |d| {} in the band", inside.max);
    assert!(all.share_above(1) <= 0.005, "{label}: {all}");
    assert!(all.mean() <= 0.25, "{label}: {all}");
}

/// The stated tolerance against `CpuPreviewRenderer`.
fn check_preview(label: &str, same_filters: bool, gpu: &[[u8; 3]], cpu: &[[u8; 3]]) {
    assert_eq!(gpu.len(), cpu.len(), "{label}: pixels");
    let mut all = Histogram::default();
    for (g, c) in gpu.iter().zip(cpu) {
        for channel in 0..3 {
            all.add(g[channel].abs_diff(c[channel]));
        }
    }
    println!("{label}: against the CPU preview renderer: {all}");
    if same_filters {
        assert!(all.max <= 1, "{label}: {all}");
    } else {
        assert!(all.mean() <= 2.0, "{label}: {all}");
        assert!(all.share_above(2) <= 0.05, "{label}: {all}");
    }
}

/// The 3440 × 1440 display fitted into a `width` × `height` preview, as
/// the preview's own timing test places it.
#[allow(clippy::cast_precision_loss)]
fn fitted(width: u32, height: u32) -> Scene {
    let drawn = width as f32 * 1440.0 / 3440.0;
    let top = (height as f32 - drawn) / 2.0;
    Scene {
        background: [0, 0, 0],
        layers: vec![Layer::new(0, Rect::new(0.0, top, width as f32, drawn))],
    }
}

/// Render `scene` on `renderer` with the sources on the CPU, then on the
/// GPU, and hand both results to `check`.
fn both_ways(
    renderer: &D3d11PreviewRenderer,
    scene: &Scene,
    sources: &[VideoFrame],
    (width, height): (u32, u32),
    check: &mut dyn FnMut(&str, &[[u8; 3]]),
) {
    let device = renderer.device();
    let on_device: Vec<VideoFrame> = sources.iter().map(|s| on_gpu(device, s)).collect();
    for (way, inputs) in [("CPU sources", sources), ("GPU sources", &on_device[..])] {
        let rows = renderer
            .render(scene, inputs, width, height)
            .expect("render");
        let label = format!("{} {width}x{height} {way}", name(device));
        check(&label, &rgb(&label, &rows, width, height));
    }
}

/// The scenes of the recording compositor's parity test, and one with
/// layers partly off the canvas, on 1280 × 720.
fn compositor_scenes() -> (Vec<VideoFrame>, Vec<(&'static str, Scene)>) {
    let sources = vec![
        image(1920, 1080, hash),
        image(3440, 1440, gradient(3440, 1440)),
        image(640, 360, |x, y| {
            let [red, green, blue, _] = hash(x, y);
            [red, green, blue, byte(x * 255 / 639)]
        }),
        image(320, 180, checker(8, [255, 240, 0, 255], [20, 40, 200, 255])),
        image(
            400,
            300,
            checker(16, [250, 250, 250, 200], [10, 10, 10, 60]),
        ),
    ];
    let layer = |source, rect| Layer::new(source, rect);
    let mut scenes = vec![
        (
            "opaque 1:1 with crop",
            Scene {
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
        ),
        (
            "half opacity, 4x smaller, coloured background",
            Scene {
                background: [30, 90, 160],
                layers: vec![Layer {
                    opacity: 0.5,
                    ..layer(1, Rect::new(200.0, 100.0, 860.0, 360.0))
                }],
            },
        ),
        (
            "30 degrees, opacity 0.8, alpha ramp",
            Scene {
                background: [200, 60, 40],
                layers: vec![Layer {
                    rotation_degrees: 30.0,
                    opacity: 0.8,
                    ..layer(2, Rect::new(300.0, 150.0, 640.0, 360.0))
                }],
            },
        ),
        (
            "four overlapping layers",
            Scene {
                background: [16, 16, 16],
                layers: vec![
                    layer(0, Rect::new(0.0, 0.0, 1280.0, 720.0)),
                    layer(3, Rect::new(80.0, 60.0, 640.0, 360.0)),
                    Layer {
                        rotation_degrees: -15.0,
                        ..layer(4, Rect::new(500.0, 200.0, 400.0, 300.0))
                    },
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
        ),
    ];
    scenes.push(partly_off_every_edge());
    (sources, scenes)
}

/// Items arranged on the canvas may be dragged partly off it (ADR-0029):
/// every edge of the 1280 × 720 canvas clips a layer here.
fn partly_off_every_edge() -> (&'static str, Scene) {
    let layer = |source, rect| Layer::new(source, rect);
    (
        "partly off every edge",
        Scene {
            background: [40, 40, 40],
            layers: vec![
                layer(3, Rect::new(-100.0, -60.0, 640.0, 360.0)),
                Layer {
                    opacity: 0.7,
                    ..layer(4, Rect::new(1000.0, 500.0, 400.0, 300.0))
                },
                Layer {
                    rotation_degrees: 20.0,
                    ..layer(2, Rect::new(-200.0, 400.0, 640.0, 360.0))
                },
                Layer {
                    crop: Some(Crop {
                        x: 200,
                        y: 100,
                        width: 600,
                        height: 400,
                    }),
                    ..layer(0, Rect::new(1100.5, -40.25, 300.0, 200.0))
                },
            ],
        },
    )
}

#[test]
fn scenes_match_the_reference_within_the_adr_0017_tolerance() {
    let (sources, scenes) = compositor_scenes();
    let (width, height) = (1280, 720);
    let expected: Vec<Vec<[u8; 3]>> = scenes
        .iter()
        .map(|(_, scene)| reference(scene, &sources, width, height))
        .collect();
    for ((label, _), cpu) in scenes.iter().zip(&expected) {
        assert!(
            cpu.iter().any(|pixel| pixel != &cpu[0]),
            "{label}: the reference draws one colour only"
        );
    }
    for device in devices() {
        let renderer = D3d11PreviewRenderer::new(Arc::clone(&device)).expect("renderer");
        for ((label, scene), cpu) in scenes.iter().zip(&expected) {
            let band = edge_band(scene, width, height);
            both_ways(
                &renderer,
                scene,
                &sources,
                (width, height),
                &mut |way, gpu| {
                    check_reference(&format!("{way}: {label}"), &band, gpu, cpu);
                },
            );
        }
    }
}

#[test]
fn a_fitted_display_matches_the_reference_at_every_size() {
    let display = [image(3440, 1440, hash)];
    // Odd sizes too: 641 × 4 bytes is not a multiple of the row alignment
    // of most drivers, so the mapped rows are padded.
    let sizes = [
        (640, 360),
        (1280, 720),
        (1920, 1080),
        (2560, 1440),
        (641, 361),
        (1001, 563),
        (7, 5),
    ];
    let expected: Vec<Vec<[u8; 3]>> = sizes
        .iter()
        .map(|&(width, height)| reference(&fitted(width, height), &display, width, height))
        .collect();
    for device in devices() {
        let renderer = D3d11PreviewRenderer::new(Arc::clone(&device)).expect("renderer");
        for (&(width, height), cpu) in sizes.iter().zip(&expected) {
            let scene = fitted(width, height);
            let band = edge_band(&scene, width, height);
            both_ways(
                &renderer,
                &scene,
                &display,
                (width, height),
                &mut |way, gpu| {
                    check_reference(&format!("{way}: fitted display"), &band, gpu, cpu);
                },
            );
            if (width, height) == (641, 361) {
                let pitch = renderer.stats().engine.row_pitch;
                println!("{}: 641 px rows mapped {pitch} bytes apart", name(&device));
                assert!(pitch >= 641 * 4);
            }
        }
    }
}

#[test]
fn a_display_shrunk_past_the_area_filter_limit_is_still_drawn() {
    // Into one or two pixels, a 3440-texel-wide display would need more
    // texels averaged a pixel than one GPU thread may: it is sampled
    // bilinear instead, as the CPU renderer would have drawn it.
    let display = [image(3440, 1440, |_, _| [40, 80, 120, 255])];
    let renderer = D3d11PreviewRenderer::new(warp()).expect("renderer");
    for (width, height) in [(1, 1), (2, 1), (3, 2)] {
        let rows = renderer
            .render(&fitted(width, height), &display, width, height)
            .expect("drawn");
        let pixels = rgb("tiny", &rows, width, height);
        assert!(
            pixels.contains(&[40, 80, 120]),
            "{width}x{height}: {pixels:?}"
        );
    }
}

/// The scenes of `CpuPreviewRenderer`'s own tests, and the display of its
/// timing test at the four preview sizes: `(label, scene, sources, size,
/// whether both renderers sample alike)`.
type PreviewCase = (&'static str, Scene, Vec<VideoFrame>, (u32, u32), bool);

fn preview_cases() -> Vec<PreviewCase> {
    let stripes = image(16, 16, |x, _| {
        if (x / 2) % 2 == 0 {
            [0, 0, 0, 255]
        } else {
            [255, 255, 255, 255]
        }
    });
    let halves = image(4, 2, |x, _| {
        if x < 2 {
            [255, 0, 0, 255]
        } else {
            [0, 0, 255, 255]
        }
    });
    let half_green = image(1, 1, |_, _| [0, 255, 0, 128]);
    let red_blue = image(2, 1, |x, _| {
        if x == 0 {
            [255, 0, 0, 255]
        } else {
            [0, 0, 255, 255]
        }
    });
    let mut cropped = Layer::new(0, Rect::new(2.0, 0.0, 2.0, 2.0));
    cropped.crop = Some(Crop {
        x: 2,
        y: 0,
        width: 2,
        height: 2,
    });
    let mut turned = Layer::new(0, Rect::new(0.0, 1.0, 4.0, 2.0));
    turned.rotation_degrees = 90.0;
    let sawtooth = image(3440, 1440, |x, y| [byte(x % 251), byte(y % 241), 90, 255]);
    let mut cases: Vec<PreviewCase> = vec![
        (
            "empty scene",
            Scene {
                background: [10, 20, 30],
                layers: Vec::new(),
            },
            Vec::new(),
            (3, 2),
            true,
        ),
        (
            "stripes drawn 4x smaller",
            Scene {
                background: [0, 0, 0],
                layers: vec![Layer::new(0, Rect::new(0.0, 0.0, 4.0, 4.0))],
            },
            vec![stripes],
            (4, 4),
            false,
        ),
        (
            "cropped, then half green over black",
            Scene {
                background: [0, 0, 0],
                layers: vec![cropped, Layer::new(1, Rect::new(0.0, 0.0, 1.0, 1.0))],
            },
            vec![halves, half_green],
            (4, 2),
            true,
        ),
        (
            "a quarter turn",
            Scene {
                background: [0, 0, 0],
                layers: vec![turned],
            },
            vec![red_blue],
            (4, 4),
            true,
        ),
    ];
    for size in [
        (640, 360),
        (1280, 720),
        (1920, 1080),
        (2560, 1440),
        (641, 361),
    ] {
        cases.push((
            "fitted display",
            fitted(size.0, size.1),
            vec![sawtooth.clone()],
            size,
            false,
        ));
    }
    cases
}

#[test]
fn the_cpu_preview_renderer_agrees_within_the_stated_tolerance() {
    let cases = preview_cases();
    let cpu = CpuPreviewRenderer::new();
    let expected: Vec<Vec<[u8; 3]>> = cases
        .iter()
        .map(|(label, scene, sources, (width, height), _)| {
            let rows = cpu.render(scene, sources, *width, *height).unwrap();
            rgb(label, &rows, *width, *height)
        })
        .collect();
    for device in devices() {
        let renderer = D3d11PreviewRenderer::new(Arc::clone(&device)).expect("renderer");
        for ((label, scene, sources, size, same), cpu) in cases.iter().zip(&expected) {
            both_ways(&renderer, scene, sources, *size, &mut |way, gpu| {
                check_preview(&format!("{way}: {label}"), *same, gpu, cpu);
            });
            let band = edge_band(scene, size.0, size.1);
            let reference = reference(scene, sources, size.0, size.1);
            let rows = renderer.render(scene, sources, size.0, size.1).unwrap();
            let label = format!("{} {}x{}: {label}", name(&device), size.0, size.1);
            check_reference(
                &label,
                &band,
                &rgb(&label, &rows, size.0, size.1),
                &reference,
            );
        }
    }
}

/// A one-layer scene showing `source` over `background`.
fn over(background: [u8; 3]) -> Scene {
    Scene {
        background,
        layers: vec![Layer::new(0, Rect::new(1.0, 1.0, 4.0, 4.0))],
    }
}

#[test]
fn cpu_sources_are_uploaded_once_while_they_do_not_change() {
    let renderer = D3d11PreviewRenderer::new(warp()).expect("renderer");
    let picture = image(8, 8, hash);
    let colour = image(4, 4, |_, _| [200, 10, 10, 255]);
    let scene = Scene {
        background: [0, 0, 0],
        layers: vec![
            Layer::new(0, Rect::new(0.0, 0.0, 8.0, 8.0)),
            Layer::new(1, Rect::new(2.0, 2.0, 4.0, 4.0)),
            // The same source twice is uploaded once.
            Layer::new(1, Rect::new(10.0, 2.0, 4.0, 4.0)),
        ],
    };
    let sources = [picture.clone(), colour.clone()];
    let first = renderer.render(&scene, &sources, 16, 8).unwrap();
    let stats = renderer.stats();
    assert_eq!((stats.uploaded, stats.reused, stats.cached), (2, 0, 2));

    // The same frames, listed in another order: nothing is uploaded.
    let swapped = Scene {
        background: [0, 0, 0],
        layers: scene
            .layers
            .iter()
            .map(|layer| Layer {
                source: 1 - layer.source,
                ..*layer
            })
            .collect(),
    };
    let again = renderer
        .render(&swapped, &[colour.clone(), picture.clone()], 16, 8)
        .unwrap();
    assert_eq!(again, first);
    let stats = renderer.stats();
    assert_eq!((stats.uploaded, stats.reused, stats.cached), (2, 2, 2));

    // A new frame of the picture (equal bytes, another buffer) is uploaded
    // into the texture of the old one; the colour stays.
    let new_picture = image(8, 8, hash);
    let third = renderer
        .render(&scene, &[new_picture, colour.clone()], 16, 8)
        .unwrap();
    assert_eq!(third, first);
    let stats = renderer.stats();
    assert_eq!((stats.uploaded, stats.reused, stats.cached), (3, 3, 2));

    // A frame without the picture lets its texture go.
    let only_colour = Scene {
        background: [0, 0, 0],
        layers: vec![Layer::new(0, Rect::new(2.0, 2.0, 4.0, 4.0))],
    };
    renderer.render(&only_colour, &[colour], 16, 8).unwrap();
    assert_eq!(renderer.stats().cached, 1);
}

#[test]
fn the_ring_returns_frames_in_order_until_it_wraps() {
    let renderer = D3d11PreviewRenderer::with_ring_depth(warp(), 3).expect("renderer");
    let source = [image(4, 4, |_, _| [255, 255, 255, 255])];
    let tickets: Vec<_> = (0..3_u8)
        .map(|index| {
            renderer
                .submit(&over([index * 10, 0, 0]), &source, 6, 6)
                .unwrap()
        })
        .collect();
    let mut rows = Vec::new();
    for (index, ticket) in (0..3_u8).zip(&tickets) {
        // Poll until the GPU has finished, then the frame is the right one.
        while !renderer.read(*ticket, &mut rows, ReadWait::Poll).unwrap() {
            std::thread::yield_now();
        }
        assert_eq!(rows.len(), 6 * 6 * 4);
        assert_eq!(&rows[..4], &[0, 0, index * 10, 255], "frame {index}");
        assert_eq!(&rows[(6 + 1) * 4..][..4], &[255, 255, 255, 255]);
    }
    // A ticket is read once.
    assert!(renderer
        .read(tickets[0], &mut rows, ReadWait::Block)
        .is_err());

    // Four frames into three slots: the first is replaced unread.
    let tickets: Vec<_> = (0..4_u8)
        .map(|index| {
            renderer
                .submit(&over([0, index * 10, 0]), &source, 6, 6)
                .unwrap()
        })
        .collect();
    assert!(renderer
        .read(tickets[0], &mut rows, ReadWait::Block)
        .is_err());
    assert!(renderer
        .read(tickets[3], &mut rows, ReadWait::Block)
        .unwrap());
    assert_eq!(&rows[..4], &[0, 30, 0, 255]);
    assert_eq!(renderer.stats().engine.overwritten, 1);

    // Another size replaces the whole ring.
    let old = renderer.submit(&over([1, 2, 3]), &source, 6, 6).unwrap();
    let new = renderer.submit(&over([1, 2, 3]), &source, 7, 6).unwrap();
    assert!(renderer.read(old, &mut rows, ReadWait::Block).is_err());
    assert!(renderer.read(new, &mut rows, ReadWait::Block).unwrap());
    assert_eq!(rows.len(), 7 * 6 * 4);
    assert_eq!(renderer.stats().engine.allocations, 2);
}

#[test]
fn bad_sizes_foreign_textures_and_missing_sources_are_refused() {
    let renderer = D3d11PreviewRenderer::new(warp()).expect("renderer");
    let source = image(4, 4, hash);
    let scene = over([0, 0, 0]);
    for (width, height) in [(0, 4), (4, 0), (8_193, 4)] {
        assert!(matches!(
            renderer.render(&scene, std::slice::from_ref(&source), width, height),
            Err(CompositorError::Unsupported(_))
        ));
    }
    assert!(renderer.render(&scene, &[], 8, 8).is_err(), "no source 0");
    let foreign = on_gpu(&warp(), &source);
    assert!(matches!(
        renderer.render(&scene, &[foreign], 8, 8),
        Err(CompositorError::InvalidFrame(_))
    ));
    // Still drawing after refusals.
    assert!(renderer.render(&scene, &[source], 8, 8).is_ok());
}
