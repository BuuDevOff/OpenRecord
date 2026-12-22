//! The scale filter of an item (ADR-0293) on Direct3D 11 against the CPU:
//! the program's compositor and the preview, on WARP only.
//!
//! Tolerance, stated before measuring: that of the scenes of ADR-0017
//! outside a turned layer's edges, |Δ| ≤ 1 on every sample. Both sides
//! start from the same geometry and compute coverage and coordinates with
//! the same rounded operations, so no edge band is set apart here.
//!
//! The CPU preview is compared on the filters it draws as the reference
//! does; its area average is four texels over a strong reduction, by
//! design (`preview.rs`).

#![cfg(windows)]

use std::sync::Arc;

use openrecord_application::ports::compositor::CanvasFormat;
use openrecord_application::ports::program::PreviewRenderer;
use openrecord_compositor::{
    CpuPreviewRenderer, CpuSceneCompositor, Crop, D3d11Compositor, D3d11PreviewRenderer, Layer,
    Rect, Scene,
};
use openrecord_domain::scene::ScaleFilter;
use openrecord_gpu::d3d11::{read_texture, AdapterPreference, D3d11Device, PooledTexture};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

const WIDTH: u32 = 320;
const HEIGHT: u32 = 180;
const PTS: Timestamp = Timestamp::new(5, 60);

/// The software adapter: this test never uses a hardware GPU.
fn warp() -> Arc<D3d11Device> {
    D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows")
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
        pts: Timestamp::new(0, 60),
    }
}

/// Every pixel differs from its neighbours, so any misplaced tap shows.
fn hash(x: u32, y: u32) -> [u8; 4] {
    let value = (x.wrapping_mul(7) ^ y.wrapping_mul(13)).wrapping_mul(2_654_435_761);
    let [red, green, blue, _] = value.to_le_bytes();
    [red, green, blue, 255]
}

/// An opaque noise, and the same with every alpha.
fn sources() -> Vec<VideoFrame> {
    vec![
        image(300, 170, hash),
        image(160, 90, |x, y| {
            let [red, green, blue, _] = hash(x, y);
            let alpha = u8::try_from((x * 5 + y * 3) % 256).expect("a code");
            [red, green, blue, alpha]
        }),
    ]
}

/// Source 0 reduced over the whole canvas, then `top` reduced, enlarged,
/// enlarged from a crop, turned, and turned, mirrored and leaning, all
/// sampled by `filter`.
fn scene(filter: ScaleFilter, top: usize) -> Scene {
    let layers = [
        Layer::new(0, Rect::new(0.0, 0.0, 320.0, 180.0)),
        Layer::new(0, Rect::new(3.25, 5.5, 97.0, 61.0)),
        Layer::new(top, Rect::new(110.0, 4.0, 201.5, 80.25)),
        Layer {
            crop: Some(Crop {
                x: 20,
                y: 11,
                width: 23,
                height: 17,
            }),
            ..Layer::new(top, Rect::new(6.0, 80.0, 120.0, 90.0))
        },
        Layer {
            rotation_degrees: 23.0,
            ..Layer::new(top, Rect::new(160.0, 85.0, 130.0, 70.0))
        },
        Layer {
            rotation_degrees: -40.0,
            mirrored: true,
            skew: 0.4,
            ..Layer::new(top, Rect::new(120.0, 90.0, 50.0, 40.0))
        },
    ];
    Scene {
        background: [20, 40, 60],
        layers: layers
            .into_iter()
            .map(|layer| Layer {
                scale_filter: filter,
                ..layer
            })
            .collect(),
    }
}

fn canvas() -> CanvasFormat {
    CanvasFormat {
        width: WIDTH,
        height: HEIGHT,
        pixel_format: PixelFormat::Nv12,
        color_space: ColorSpace::BT709_SDR,
    }
}

/// The rows of an NV12 frame, luma then chroma.
fn nv12(device: &D3d11Device, frame: &VideoFrame) -> Vec<u8> {
    match frame {
        VideoFrame::Cpu { data, .. } => data.to_vec(),
        VideoFrame::Gpu { handle, .. } => {
            let texture = PooledTexture::from_handle(handle, device).expect("of the device");
            let image = read_texture(&device.lock_context(), texture.texture()).expect("read back");
            (0..HEIGHT * 3 / 2)
                .flat_map(|row| image.row(row).to_vec())
                .collect()
        }
    }
}

/// Assert that `got` is `want` within one code, and print how close.
fn close(label: &str, got: &[u8], want: &[u8]) {
    assert_eq!(got.len(), want.len(), "{label}");
    let differing = got.iter().zip(want).filter(|(a, b)| a != b).count();
    let worst = got.iter().zip(want).map(|(a, b)| a.abs_diff(*b)).max();
    println!(
        "{label}: {differing} of {} samples differ, max |d| {worst:?}",
        got.len()
    );
    assert!(worst <= Some(1), "{label}: off by {worst:?}");
}

#[test]
fn the_program_samples_each_filter_as_the_cpu_reference_does() {
    let device = warp();
    let mut gpu = D3d11Compositor::new(Arc::clone(&device), canvas()).expect("compositor");
    let cpu = CpuSceneCompositor::new(canvas()).expect("reference");
    let sources = sources();
    let mut drawn: Vec<Vec<u8>> = Vec::new();
    for filter in ScaleFilter::ALL {
        let scene = scene(filter, 1);
        let want = nv12(
            &device,
            &cpu.compose(&scene, &sources, PTS).expect("composed"),
        );
        let got = nv12(
            &device,
            &gpu.compose(&scene, &sources, PTS).expect("composed"),
        );
        close(&format!("program, {filter:?}"), &got, &want);
        assert!(!drawn.contains(&got), "{filter:?} draws as another filter");
        drawn.push(got);
    }
}

#[test]
fn the_preview_samples_each_filter_as_the_program_does() {
    let gpu = D3d11PreviewRenderer::new(warp()).expect("renderer");
    let reference = CpuSceneCompositor::new(canvas()).expect("reference");
    let sources = sources();
    for filter in ScaleFilter::ALL {
        let scene = scene(filter, 1);
        let rows = gpu.render(&scene, &sources, WIDTH, HEIGHT).expect("drawn");
        let got: Vec<u8> = rows
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|pixel| [pixel[2], pixel[1], pixel[0]])
            .collect();
        let want = reference.compose_rgb(&scene, &sources).expect("composed");
        close(&format!("preview, {filter:?}"), &got, want.as_flattened());
    }
}

#[test]
fn the_cpu_preview_samples_what_was_asked_for() {
    let gpu = D3d11PreviewRenderer::new(warp()).expect("renderer");
    let cpu = CpuPreviewRenderer::new();
    let sources = sources();
    for filter in ScaleFilter::ALL {
        // Opaque layers: the CPU preview rounds after each one.
        let mut scene = scene(filter, 0);
        if matches!(filter, ScaleFilter::Automatic | ScaleFilter::Area) {
            // Only the layers no smaller than their source.
            scene.layers = vec![scene.layers[3]];
        }
        close(
            &format!("CPU preview, {filter:?}"),
            &cpu.render(&scene, &sources, WIDTH, HEIGHT).expect("drawn"),
            &gpu.render(&scene, &sources, WIDTH, HEIGHT).expect("drawn"),
        );
    }
}

/// Asked for, an area average past what one GPU thread may take is drawn
/// bilinear, and the frame with it.
#[test]
fn an_area_average_over_too_many_texels_keeps_the_frame() {
    let device = warp();
    let mut gpu = D3d11Compositor::new(Arc::clone(&device), canvas()).expect("compositor");
    let sources = [
        image(16, 9, |_, _| [255; 4]),
        image(3_840, 2_160, |_, _| [128, 128, 128, 255]),
    ];
    for turn in [0.0, 30.0] {
        let shrunk = Layer {
            scale_filter: ScaleFilter::Area,
            rotation_degrees: turn,
            // 1920 by 1080 texels under a pixel.
            ..Layer::new(1, Rect::new(0.0, 0.0, 2.0, 2.0))
        };
        let scene = Scene {
            background: [0, 0, 0],
            layers: vec![Layer::new(0, Rect::new(160.0, 0.0, 160.0, 180.0)), shrunk],
        };
        let frame = gpu.compose(&scene, &sources, PTS).expect("composed");
        let got = nv12(&device, &frame);
        // Limited-range luma: 128 gives 126, black 16, white 235.
        assert_eq!([got[1], got[100], got[200]], [126, 16, 235], "{turn}");
    }
}

/// An enlargement whose pixels each cover less than an `f32` tells apart
/// at their place in the source: the average has no weight there.
#[test]
fn an_extreme_enlargement_by_area_has_no_hole() {
    let device = warp();
    let mut gpu = D3d11Compositor::new(Arc::clone(&device), canvas()).expect("compositor");
    let source = image(9_001, 1, |x, _| {
        [if x == 9_000 { 200 } else { 0 }, 0, 0, 255]
    });
    let layer = Layer {
        crop: Some(Crop {
            x: 9_000,
            y: 0,
            width: 1,
            height: 1,
        }),
        scale_filter: ScaleFilter::Area,
        ..Layer::new(0, Rect::new(0.0, 0.0, 16_000.0, 16_000.0))
    };
    let scene = Scene {
        background: [0, 0, 0],
        layers: vec![layer],
    };
    let got = nv12(
        &device,
        &gpu.compose(&scene, &[source], PTS).expect("composed"),
    );
    let luma = &got[..(WIDTH * HEIGHT) as usize];
    assert!(luma[0] > 16, "the layer is drawn");
    assert!(luma.iter().all(|value| *value == luma[0]));
}
