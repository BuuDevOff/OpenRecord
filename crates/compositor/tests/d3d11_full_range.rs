//! Full-range NV12 canvases on Direct3D 11 against the CPU reference
//! (ADR-0238).
//!
//! Every case runs on WARP only, the software adapter every Windows
//! installation has; the hardware adapter is not used. Inputs are
//! synthetic hash patterns.
//!
//! Tolerance, stated before measuring, as ADR-0017 states it for limited
//! range:
//!
//! - Fit conversion against `CpuConverter`: bit-exact, max |Δ| = 0, at
//!   full range and, as a check that the shader change left it alone, at
//!   limited range.
//! - A full-canvas scene layer against `CpuConverter`: bit-exact.
//! - A scene with a background and an axis-aligned layer against
//!   `CpuSceneCompositor`: max |Δ| ≤ 1 on every sample.
//!
//! ```text
//! cargo test -p openrecord-compositor --test d3d11_full_range -- --nocapture
//! ```

#![cfg(windows)]

use std::sync::Arc;

use openrecord_application::ports::compositor::{CanvasFormat, FrameConverter};
use openrecord_compositor::{
    CpuConverter, CpuSceneCompositor, D3d11Compositor, Layer, Rect, Scene,
};
use openrecord_gpu::d3d11::{
    read_texture, upload_image, AdapterPreference, D3d11Device, PooledTexture,
};
use openrecord_media_core::{
    ColorRange, ColorSpace, MatrixCoefficients, PixelFormat, Timestamp, VideoFrame,
};

fn warp() -> Arc<D3d11Device> {
    D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows")
}

/// A full-range NV12 canvas with `matrix`.
fn canvas(width: u32, height: u32, matrix: MatrixCoefficients) -> CanvasFormat {
    canvas_in(width, height, matrix, ColorRange::Full)
}

/// An NV12 canvas with `matrix` in `range`.
fn canvas_in(
    width: u32,
    height: u32,
    matrix: MatrixCoefficients,
    range: ColorRange,
) -> CanvasFormat {
    CanvasFormat {
        width,
        height,
        pixel_format: PixelFormat::Nv12,
        color_space: ColorSpace {
            matrix,
            range,
            ..ColorSpace::BT709_SDR
        },
    }
}

const MATRICES: [MatrixCoefficients; 2] = [MatrixCoefficients::Bt709, MatrixCoefficients::Bt601];

/// A CPU BGRA frame where every pixel differs from its neighbours, with
/// pure black and white pixels mixed in so both ends of the range show.
fn image(width: u32, height: u32) -> VideoFrame {
    let mut data = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        for x in 0..width {
            let value = (x.wrapping_mul(7) ^ y.wrapping_mul(13)).wrapping_mul(2_654_435_761);
            let [b, g, r, _] = match (x + y) % 11 {
                0 => [0; 4],
                1 => [255; 4],
                _ => value.to_le_bytes(),
            };
            data.extend_from_slice(&[b, g, r, 255]);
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

/// Y, Cb and Cr planes of an NV12 frame, CPU or `"d3d11"`, after checking
/// that it says it is full range.
fn planes(device: &D3d11Device, frame: &VideoFrame) -> [Vec<u8>; 3] {
    planes_in(device, frame, ColorRange::Full)
}

/// Y, Cb and Cr planes of an NV12 frame that says it is in `range`.
fn planes_in(device: &D3d11Device, frame: &VideoFrame, range: ColorRange) -> [Vec<u8>; 3] {
    let (width, height) = frame.size();
    let (width, height) = (width as usize, height as usize);
    let (luma, chroma): (Vec<u8>, Vec<u8>) = match frame {
        VideoFrame::Cpu {
            data,
            format,
            color_space,
            ..
        } => {
            assert_eq!(*format, PixelFormat::Nv12);
            assert_eq!(color_space.range, range);
            (
                data[..width * height].to_vec(),
                data[width * height..width * height * 3 / 2].to_vec(),
            )
        }
        VideoFrame::Gpu {
            handle,
            format,
            color_space,
            ..
        } => {
            assert_eq!(*format, PixelFormat::Nv12);
            assert_eq!(color_space.range, range);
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

/// Largest |Δ| between two sets of planes.
fn max_difference(gpu: &[Vec<u8>; 3], cpu: &[Vec<u8>; 3]) -> u8 {
    gpu.iter()
        .zip(cpu)
        .flat_map(|(gpu, cpu)| {
            assert_eq!(gpu.len(), cpu.len());
            gpu.iter().zip(cpu).map(|(a, b)| a.abs_diff(*b))
        })
        .max()
        .unwrap_or(0)
}

#[test]
fn fit_conversion_is_bit_exact_with_the_cpu_converter() {
    let device = warp();
    let wide = image(1280, 720);
    let portrait = image(360, 640);
    for matrix in MATRICES {
        for (label, source, (width, height)) in [
            ("1280x720 -> 640x360", &wide, (640, 360)),
            ("1280x720 -> 1280x720", &wide, (1280, 720)),
            ("360x640 -> 640x360 (pillarbox)", &portrait, (640, 360)),
        ] {
            let format = canvas(width, height, matrix);
            let cpu = CpuConverter::new(format).unwrap().convert(source).unwrap();
            let expected = planes(&device, &cpu);
            let mut compositor = D3d11Compositor::new(Arc::clone(&device), format).unwrap();
            let gpu = compositor.convert(&on_gpu(&device, source)).unwrap();
            let got = planes(&device, &gpu);
            assert_eq!(max_difference(&got, &expected), 0, "{matrix:?} {label}");
            // Full range reaches both ends: black (the pillarbox bars and
            // black pixels) is 0, white pixels drawn 1:1 are 255.
            if (width, height) == source.size() {
                assert!(got[0].contains(&0) && got[0].contains(&255), "{label}");
            }
            if label.contains("pillarbox") {
                assert_eq!(got[0][0], 0, "{label}");
            }
            // A CPU source goes through the upload path to the same planes.
            let uploaded = compositor.convert(source).unwrap();
            assert_eq!(
                max_difference(&planes(&device, &uploaded), &expected),
                0,
                "{matrix:?} {label} CPU input"
            );
            println!("WARP {matrix:?} full range, fit {label}: bit-exact");
        }
    }
}

#[test]
fn limited_range_fit_conversion_is_still_bit_exact() {
    let device = warp();
    let source = image(1280, 720);
    for matrix in MATRICES {
        for (width, height) in [(640, 360), (1280, 720)] {
            let format = canvas_in(width, height, matrix, ColorRange::Limited);
            let expected = planes_in(
                &device,
                &CpuConverter::new(format).unwrap().convert(&source).unwrap(),
                ColorRange::Limited,
            );
            let mut compositor = D3d11Compositor::new(Arc::clone(&device), format).unwrap();
            let got = planes_in(
                &device,
                &compositor.convert(&on_gpu(&device, &source)).unwrap(),
                ColorRange::Limited,
            );
            assert_eq!(
                max_difference(&got, &expected),
                0,
                "{matrix:?} {width}x{height}"
            );
            // Limited range keeps black at 16 and white at 235.
            if (width, height) == source.size() {
                assert_eq!(got[0].iter().min(), Some(&16));
                assert_eq!(got[0].iter().max(), Some(&235));
            }
            println!("WARP {matrix:?} limited range, fit to {width}x{height}: bit-exact");
        }
    }
}

#[test]
fn a_full_canvas_scene_layer_is_bit_exact_with_the_cpu_converter() {
    let device = warp();
    let source = image(640, 360);
    let scene = Scene {
        background: [0, 0, 0],
        layers: vec![Layer::new(0, Rect::new(0.0, 0.0, 640.0, 360.0))],
    };
    for matrix in MATRICES {
        let format = canvas(640, 360, matrix);
        let expected = planes(
            &device,
            &CpuConverter::new(format).unwrap().convert(&source).unwrap(),
        );
        let mut compositor = D3d11Compositor::new(Arc::clone(&device), format).unwrap();
        let out = compositor
            .compose(&scene, &[on_gpu(&device, &source)], Timestamp::new(0, 60))
            .unwrap();
        assert_eq!(
            max_difference(&planes(&device, &out), &expected),
            0,
            "{matrix:?}"
        );
        println!("WARP {matrix:?} full range, full-canvas scene layer: bit-exact");
    }
}

#[test]
fn a_scene_matches_the_cpu_scene_compositor_within_one_code() {
    let device = warp();
    let source = image(320, 180);
    let scene = Scene {
        background: [40, 80, 200],
        layers: vec![Layer::new(0, Rect::new(160.0, 90.0, 320.0, 180.0))],
    };
    let pts = Timestamp::new(0, 60);
    for matrix in MATRICES {
        let format = canvas(640, 360, matrix);
        let expected = planes(
            &device,
            &CpuSceneCompositor::new(format)
                .unwrap()
                .compose(&scene, std::slice::from_ref(&source), pts)
                .unwrap(),
        );
        let mut compositor = D3d11Compositor::new(Arc::clone(&device), format).unwrap();
        let out = compositor
            .compose(&scene, &[on_gpu(&device, &source)], pts)
            .unwrap();
        let got = planes(&device, &out);
        let max = max_difference(&got, &expected);
        assert!(max <= 1, "{matrix:?}: max |d| {max}");
        // The background is drawn in full range too: its BT.709 or BT.601
        // full-range luma, not the limited-range one.
        let background = if matrix == MatrixCoefficients::Bt709 {
            80
        } else {
            82
        };
        assert_eq!(got[0][0].abs_diff(background), 0, "{matrix:?} background");
        println!("WARP {matrix:?} full range scene: max |d| {max}");
    }
}
