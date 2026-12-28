//! Devices, pictures and comparisons of the tests.

use std::sync::Arc;

use openrecord_application::ports::compositor::CanvasFormat;
use openrecord_compositor::{Scene, WgpuCompositor};
use openrecord_gpu::portable::{AdapterPreference, WgpuDevice};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

/// The software adapter and the default graphics card, those there are.
pub fn devices() -> Vec<Arc<WgpuDevice>> {
    let mut devices = Vec::new();
    for preference in [AdapterPreference::Software, AdapterPreference::Default] {
        match WgpuDevice::create(preference) {
            Ok(device) => devices.push(device),
            Err(error) => println!("{preference:?}: {error}"),
        }
    }
    if devices.is_empty() {
        assert!(
            std::env::var_os("OPENRECORD_GPU_REQUIRED").is_none(),
            "no Vulkan or Metal adapter"
        );
        println!("SKIPPED: no Vulkan or Metal adapter");
    }
    devices
}

pub fn name(device: &WgpuDevice) -> &str {
    &device.adapter().description
}

pub fn compositor(device: &Arc<WgpuDevice>, canvas: CanvasFormat) -> WgpuCompositor {
    WgpuCompositor::new(Arc::clone(device), canvas).expect("compositor")
}

/// A BT.709 limited-range NV12 canvas.
pub fn canvas(width: u32, height: u32) -> CanvasFormat {
    CanvasFormat {
        width,
        height,
        pixel_format: PixelFormat::Nv12,
        color_space: ColorSpace::BT709_SDR,
    }
}

/// A CPU BGRA frame filled by `pixel(x, y) -> [r, g, b, a]`.
pub fn image(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> VideoFrame {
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

/// The same picture as `frame`, stored as RGBA8 with 12 bytes after each
/// row.
pub fn padded_rgba(frame: &VideoFrame) -> VideoFrame {
    let VideoFrame::Cpu {
        width,
        height,
        data,
        color_space,
        pts,
        ..
    } = frame
    else {
        panic!("a CPU frame");
    };
    let mut padded = Vec::new();
    for row in data.chunks(*width as usize * 4) {
        for pixel in row.chunks(4) {
            padded.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
        }
        padded.extend_from_slice(&[0xEE; 12]);
    }
    VideoFrame::Cpu {
        format: PixelFormat::Rgba8,
        width: *width,
        height: *height,
        stride: *width * 4 + 12,
        data: Arc::from(padded.into_boxed_slice()),
        color_space: *color_space,
        pts: *pts,
    }
}

/// Every pixel differs from its neighbours, so any misplaced tap shows.
pub fn hash(x: u32, y: u32) -> [u8; 4] {
    let value = (x.wrapping_mul(7) ^ y.wrapping_mul(13)).wrapping_mul(2_654_435_761);
    let [red, green, blue, _] = value.to_le_bytes();
    [red, green, blue, 255]
}

pub fn byte(value: u32) -> u8 {
    u8::try_from(value.min(255)).unwrap_or(u8::MAX)
}

#[allow(clippy::cast_precision_loss)] // sides of canvases
pub fn f32_of(value: u32) -> f32 {
    value as f32
}

/// Smooth horizontal and vertical ramps.
pub fn gradient(width: u32, height: u32) -> impl Fn(u32, u32) -> [u8; 4] {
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
pub fn checker(cell: u32, a: [u8; 4], b: [u8; 4]) -> impl Fn(u32, u32) -> [u8; 4] {
    move |x, y| {
        if (x / cell + y / cell).is_multiple_of(2) {
            a
        } else {
            b
        }
    }
}

/// The bytes of a CPU frame.
pub fn bytes(frame: &VideoFrame) -> &[u8] {
    match frame {
        VideoFrame::Cpu { data, .. } => data,
        VideoFrame::Gpu { .. } => panic!("a CPU frame"),
    }
}

/// Y, Cb and Cr of an NV12 or I420 frame without row padding.
pub fn planes(frame: &VideoFrame) -> [Vec<u8>; 3] {
    let (width, height) = frame.size();
    let luma = (width * height) as usize;
    let data = bytes(frame);
    assert_eq!(data.len(), luma * 3 / 2, "tight 4:2:0 rows");
    let chroma = &data[luma..];
    let (cb, cr) = match frame.format() {
        PixelFormat::Nv12 => (
            chroma.iter().step_by(2).copied().collect(),
            chroma.iter().skip(1).step_by(2).copied().collect(),
        ),
        PixelFormat::I420 => (chroma[..luma / 4].to_vec(), chroma[luma / 4..].to_vec()),
        other => panic!("{other:?} is not 4:2:0"),
    };
    [data[..luma].to_vec(), cb, cr]
}

/// The R', G', B' of BGRA rows whose alpha must be 255.
pub fn rgb(rows: &[u8]) -> Vec<u8> {
    rows.chunks(4)
        .flat_map(|pixel| {
            assert_eq!(pixel[3], 255, "opaque");
            [pixel[2], pixel[1], pixel[0]]
        })
        .collect()
}

/// Samples that differ between two frames.
pub fn differing(a: &VideoFrame, b: &VideoFrame) -> usize {
    bytes(a)
        .iter()
        .zip(bytes(b))
        .filter(|(a, b)| a != b)
        .count()
}

/// Assert that `got` is `want` within one code and 0.25 on average, and
/// print how close it is when it is not exact.
pub fn close(label: &str, got: &[u8], want: &[u8]) {
    assert_eq!(got.len(), want.len(), "{label}: size");
    let off = got.iter().zip(want).map(|(a, b)| a.abs_diff(*b));
    let worst = off.clone().max().unwrap_or(0);
    let differing = off.clone().filter(|off| *off != 0).count();
    let sum: u64 = off.map(u64::from).sum();
    if differing > 0 {
        println!(
            "{label}: {differing} of {} samples differ, max |d| {worst}",
            got.len()
        );
    }
    assert!(worst <= 1, "{label}: off by {worst}");
    assert!(sum * 4 <= got.len() as u64, "{label}: mean |d| above 0.25");
}

/// Luma pixels whose center lies within 1 px of the boundary of a layer
/// rotated by other than a quarter turn.
pub fn edge_band(scene: &Scene, width: u32, height: u32) -> Vec<bool> {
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

/// Assert the tolerance stated in `main.rs` on the planes of two frames;
/// print what was measured. `band` is that of [`edge_band`].
pub fn check(label: &str, band: &[bool], got: &VideoFrame, want: &VideoFrame) {
    assert_eq!(got.size(), want.size(), "{label}: size");
    let width = got.size().0 as usize;
    let in_band = |plane: usize, index: usize| {
        if plane == 0 {
            return band[index];
        }
        let (cx, cy) = (index % (width / 2), index / (width / 2));
        [(0, 0), (1, 0), (0, 1), (1, 1)]
            .iter()
            .any(|(dx, dy)| band[(cy * 2 + dy) * width + cx * 2 + dx])
    };
    let mut samples = Vec::new();
    for (plane, (got, want)) in planes(got).iter().zip(planes(want)).enumerate() {
        for (index, (got, want)) in got.iter().zip(want).enumerate() {
            samples.push((got.abs_diff(want), in_band(plane, index)));
        }
    }
    check_samples(label, &samples);
}

/// The tolerance on samples, each the |Δ| and whether it is in the band.
pub fn check_samples(label: &str, samples: &[(u8, bool)]) {
    let worst = |band: bool| {
        let off = samples.iter().filter(|sample| sample.1 == band);
        off.map(|sample| sample.0).max().unwrap_or(0)
    };
    let (outside, inside) = (worst(false), worst(true));
    let exact = samples.iter().filter(|sample| sample.0 == 0).count();
    let above_one = samples.iter().filter(|sample| sample.0 > 1).count();
    let sum: u64 = samples.iter().map(|sample| u64::from(sample.0)).sum();
    println!(
        "{label}: {exact} of {} exact, max |d| {outside} outside the edge band, {inside} in it",
        samples.len()
    );
    assert!(outside <= 1, "{label}: off by {outside}");
    assert!(inside <= 8, "{label}: off by {inside} in the edge band");
    assert!(
        above_one * 200 <= samples.len(),
        "{label}: {above_one} samples off by more than 1"
    );
    assert!(
        sum * 4 <= samples.len() as u64,
        "{label}: mean |d| above 0.25"
    );
}
