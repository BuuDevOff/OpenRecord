//! Mirrored layers on the Direct3D 11 compositor against the CPU
//! reference (ADR-0017): a mirrored item is drawn on the GPU as on the
//! CPU, through both samplers. On WARP only.
//!
//! Tolerance, as `d3d11_parity` states it for axis-aligned layers: max
//! |Δ| ≤ 1 on every Y, Cb and Cr sample. The case with a layer turned by
//! other than a quarter turn compares the samples away from its edge, as
//! the edge pixels may differ more there.

#![cfg(windows)]

use std::sync::Arc;

use openrecord_application::ports::compositor::CanvasFormat;
use openrecord_compositor::{CpuSceneCompositor, Crop, D3d11Compositor, Layer, Rect, Scene};
use openrecord_gpu::d3d11::{read_texture, AdapterPreference, D3d11Device, PooledTexture};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

const WIDTH: u32 = 96;
const HEIGHT: u32 = 64;

fn canvas() -> CanvasFormat {
    CanvasFormat {
        width: WIDTH,
        height: HEIGHT,
        pixel_format: PixelFormat::Nv12,
        color_space: ColorSpace::BT709_SDR,
    }
}

/// A CPU BGRA frame where every pixel differs from its neighbours, so a
/// tap read from the wrong side shows.
fn hashed(width: u32, height: u32) -> VideoFrame {
    let mut data = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        for x in 0..width {
            let value = (x.wrapping_mul(7) ^ y.wrapping_mul(13)).wrapping_mul(2_654_435_761);
            let [red, green, blue, _] = value.to_le_bytes();
            data.extend_from_slice(&[blue, green, red, 255]);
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

/// The Y, Cb and Cr planes of an NV12 frame, read back from `device`
/// when it is a texture.
fn planes(device: &D3d11Device, frame: &VideoFrame) -> [Vec<u8>; 3] {
    let (luma, chroma): (Vec<u8>, Vec<u8>) = match frame {
        VideoFrame::Cpu { data, .. } => {
            let luma = (WIDTH * HEIGHT) as usize;
            (data[..luma].to_vec(), data[luma..luma * 3 / 2].to_vec())
        }
        VideoFrame::Gpu { handle, .. } => {
            let texture = PooledTexture::from_handle(handle, device).expect("texture of device");
            let image = read_texture(&device.lock_context(), texture.texture()).expect("readback");
            let luma = (0..HEIGHT).flat_map(|y| image.row(y).to_vec()).collect();
            let chroma = (HEIGHT..HEIGHT + HEIGHT / 2)
                .flat_map(|y| image.row(y).to_vec())
                .collect();
            (luma, chroma)
        }
    };
    let cb = chroma.iter().step_by(2).copied().collect();
    let cr = chroma.iter().skip(1).step_by(2).copied().collect();
    [luma, cb, cr]
}

/// Whether the luma pixel at `(x, y)`, or every pixel of the chroma
/// sample there, lies more than 1.5 pixels from the edge of `turned`, a
/// layer turned by other than a quarter turn; `None` compares everything.
fn compared(x: u32, y: u32, chroma: bool, turned: Option<&Layer>) -> bool {
    let Some(layer) = turned else {
        return true;
    };
    let pixels: Vec<(u32, u32)> = if chroma {
        vec![
            (2 * x, 2 * y),
            (2 * x + 1, 2 * y),
            (2 * x, 2 * y + 1),
            (2 * x + 1, 2 * y + 1),
        ]
    } else {
        vec![(x, y)]
    };
    let rect = layer.rect;
    let (half_w, half_h) = (f64::from(rect.width) / 2.0, f64::from(rect.height) / 2.0);
    let center = (f64::from(rect.x) + half_w, f64::from(rect.y) + half_h);
    let (sin, cos) = f64::from(layer.rotation_degrees).to_radians().sin_cos();
    pixels.iter().all(|&(px, py)| {
        let (dx, dy) = (
            f64::from(px) + 0.5 - center.0,
            f64::from(py) + 0.5 - center.1,
        );
        // Into the layer's frame by the inverse of its clockwise turn.
        let (lx, ly) = ((dx * cos + dy * sin).abs(), (dy * cos - dx * sin).abs());
        let inside = lx < half_w - 1.5 && ly < half_h - 1.5;
        let outside = lx > half_w + 1.5 || ly > half_h + 1.5;
        inside || outside
    })
}

/// `scene` over `sources` composed on WARP and on the CPU, compared within
/// one code, away from the edge of `turned` when given.
fn assert_matches(label: &str, scene: &Scene, sources: &[VideoFrame], turned: Option<&Layer>) {
    let device = D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
    let mut gpu = D3d11Compositor::new(Arc::clone(&device), canvas()).expect("GPU compositor");
    let cpu = CpuSceneCompositor::new(canvas()).expect("CPU compositor");
    let pts = Timestamp::new(1, 60);
    let drawn = planes(
        &device,
        &gpu.compose(scene, sources, pts).expect("GPU frame"),
    );
    let reference = planes(
        &device,
        &cpu.compose(scene, sources, pts).expect("CPU frame"),
    );
    for (plane, (composed, wanted)) in ["Y", "Cb", "Cr"].iter().zip(drawn.iter().zip(&reference)) {
        let chroma = *plane != "Y";
        let width = if chroma { WIDTH / 2 } else { WIDTH };
        let mut checked = 0;
        for (index, (a, b)) in composed.iter().zip(wanted).enumerate() {
            let index = u32::try_from(index).unwrap();
            if !compared(index % width, index / width, chroma, turned) {
                continue;
            }
            checked += 1;
            assert!(
                a.abs_diff(*b) <= 1,
                "{label}: {plane} sample {index} is {a} on the GPU and {b} on the CPU"
            );
        }
        assert!(checked > 0, "{label}: no {plane} sample compared");
    }
}

#[test]
fn mirrored_layers_match_the_cpu_reference_through_both_samplers() {
    let sources = [hashed(40, 30), hashed(200, 120)];
    let mut one_to_one = Layer::new(0, Rect::new(4.0, 6.0, 30.0, 20.0));
    one_to_one.crop = Some(Crop {
        x: 7,
        y: 5,
        width: 30,
        height: 20,
    });
    one_to_one.mirrored = true;
    // The area filter: 200 x 120 texels into 50 x 30 pixels.
    let shrunk = Layer {
        mirrored: true,
        ..Layer::new(1, Rect::new(40.0, 2.0, 50.0, 30.0))
    };
    // Bilinear: 40 x 30 texels stretched over 48 x 28 pixels, turned half
    // a turn, which mirrors top to bottom.
    let stretched = Layer {
        mirrored: true,
        rotation_degrees: 180.0,
        ..Layer::new(0, Rect::new(40.0, 34.0, 48.0, 28.0))
    };
    let scene = Scene {
        background: [20, 40, 60],
        layers: vec![one_to_one, shrunk, stretched],
    };
    assert_matches("axis-aligned", &scene, &sources, None);

    // Turned by 30 degrees: compared away from its edge.
    let turned = Layer {
        mirrored: true,
        rotation_degrees: 30.0,
        ..Layer::new(1, Rect::new(28.0, 12.0, 40.0, 40.0))
    };
    let scene = Scene {
        background: [20, 40, 60],
        layers: vec![turned],
    };
    assert_matches("turned", &scene, &sources, Some(&turned));
}

#[test]
fn a_mirrored_layer_is_the_plain_layer_read_right_to_left_on_the_gpu() {
    let device = D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
    let mut gpu = D3d11Compositor::new(Arc::clone(&device), canvas()).expect("GPU compositor");
    let source = [hashed(WIDTH, HEIGHT)];
    let plain = Layer::new(0, Rect::new(0.0, 0.0, 96.0, 64.0));
    let draw = |gpu: &mut D3d11Compositor, layer: Layer| {
        let scene = Scene {
            background: [0, 0, 0],
            layers: vec![layer],
        };
        planes(
            &device,
            &gpu.compose(&scene, &source, Timestamp::new(0, 60))
                .expect("GPU frame"),
        )
    };
    let [plain_luma, ..] = draw(&mut gpu, plain);
    let [mirrored_luma, ..] = draw(
        &mut gpu,
        Layer {
            mirrored: true,
            ..plain
        },
    );
    for y in 0..HEIGHT as usize {
        for x in 0..WIDTH as usize {
            assert_eq!(
                mirrored_luma[y * WIDTH as usize + x],
                plain_luma[y * WIDTH as usize + (WIDTH as usize - 1 - x)],
                "luma at {x},{y}"
            );
        }
    }
}
