//! Source filters on Direct3D 11 against the CPU reference (`TASK.md`
//! 4.7): color correction, chroma key and image mask, in BGRA8 and RGBA8,
//! at even and odd sizes.
//!
//! Every case runs on WARP, the software adapter every Windows
//! installation has; no hardware adapter is used. Inputs are synthetic: a
//! hash pattern with varied alpha, and a green screen with a soft-edged
//! subject and green spill.
//!
//! Tolerance, stated before measuring: both sides compute the same `f32`
//! operations in the same order from the same constants (IEEE strictness
//! on the GPU), so the image mask, which only multiplies, must match
//! exactly. Color correction and the chroma key also use log2/exp2 (gamma)
//! and sqrt, which the GPU may round differently: max |Δ| ≤ 1 on every
//! byte, and at most 1 % of the bytes differing.
//!
//! ```text
//! cargo test -p openrecord-compositor --test d3d11_filters -- --nocapture
//! ```

#![cfg(windows)]
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::float_cmp
)]

use std::sync::Arc;

use openrecord_application::ports::compositor::Crop;
use openrecord_compositor::filters::{
    backdrop, chroma_key, color_correct, image_mask, ChromaKey, ColorCorrection, ImageMask,
    MaskChannel,
};
use openrecord_compositor::D3d11SourceFilters;
use openrecord_gpu::d3d11::{
    read_texture, upload_image, AdapterPreference, D3d11Device, PooledTexture,
};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

fn warp() -> Arc<D3d11Device> {
    D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows")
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
        data: Arc::from(data),
        color_space: ColorSpace::BT709_SDR,
        pts: Timestamp::from_nanos(1_000),
    }
}

fn hash(x: u32, y: u32, salt: u32) -> u8 {
    let mut h = x
        .wrapping_mul(0x9E37_79B1)
        .wrapping_add(y.wrapping_mul(0x85EB_CA77))
        .wrapping_add(salt.wrapping_mul(0xC2B2_AE3D));
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h.to_le_bytes()[0]
}

fn noise(format: PixelFormat, width: u32, height: u32) -> VideoFrame {
    image(format, width, height, |x, y| {
        [hash(x, y, 1), hash(x, y, 2), hash(x, y, 3), hash(x, y, 4)]
    })
}

/// A green screen behind a round subject with a soft edge, green spill on
/// the subject and a darker, noisy background.
fn green_screen(format: PixelFormat, width: u32, height: u32) -> VideoFrame {
    image(format, width, height, |x, y| {
        let (cx, cy) = (width as f32 / 2.0, height as f32 / 2.0);
        let radius = width.min(height) as f32 * 0.35;
        let distance = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
        // 0 inside the subject, 1 on the screen, a ramp between.
        let screen = ((distance - radius) / 6.0).clamp(0.0, 1.0);
        let shade = hash(x, y, 9) / 8;
        let subject = [200 - shade, 150 + shade / 2, 120, 255];
        let backdrop = [20 + shade, 210 - shade, 40 + shade / 2, 255];
        let mix = |a: u8, b: u8| (f32::from(a) * (1.0 - screen) + f32::from(b) * screen) as u8;
        [
            mix(subject[0], backdrop[0]),
            mix(subject[1], backdrop[1]),
            mix(subject[2], backdrop[2]),
            255,
        ]
    })
}

/// The frame on `device`.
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

/// The bytes of a GPU frame, rows packed, in its storage order.
fn read_back(device: &D3d11Device, frame: &VideoFrame) -> Vec<u8> {
    let VideoFrame::Gpu { handle, height, .. } = frame else {
        panic!("a GPU frame");
    };
    let texture = PooledTexture::from_handle(handle, device).expect("a texture of the device");
    let guard = device.lock_context();
    let image = read_texture(&guard, texture.texture()).expect("read back");
    (0..*height).flat_map(|y| image.row(y).to_vec()).collect()
}

fn cpu_bytes(frame: &VideoFrame) -> Vec<u8> {
    let VideoFrame::Cpu {
        width,
        height,
        stride,
        data,
        ..
    } = frame
    else {
        panic!("a CPU frame");
    };
    (0..*height as usize)
        .flat_map(|y| {
            let start = y * *stride as usize;
            data[start..start + *width as usize * 4].to_vec()
        })
        .collect()
}

/// Max |Δ| and the number of differing bytes.
fn compare(case: &str, cpu: &[u8], gpu: &[u8]) -> (u8, usize) {
    assert_eq!(cpu.len(), gpu.len(), "{case}: sizes");
    let max = cpu
        .iter()
        .zip(gpu)
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap_or(0);
    let differing = cpu.iter().zip(gpu).filter(|(a, b)| a != b).count();
    println!(
        "{case}: max |Δ| {max}, {differing} of {} bytes differ",
        cpu.len()
    );
    (max, differing)
}

fn assert_close(case: &str, cpu: &[u8], gpu: &[u8]) {
    let (max, differing) = compare(case, cpu, gpu);
    assert!(max <= 1, "{case}: max |Δ| {max}");
    assert!(
        differing * 100 <= cpu.len(),
        "{case}: {differing} bytes differ"
    );
}

const FORMATS: [PixelFormat; 2] = [PixelFormat::Bgra8, PixelFormat::Rgba8];
const SIZES: [(u32, u32); 2] = [(64, 36), (37, 23)];

#[test]
fn color_correction_matches_the_cpu_reference() {
    let device = warp();
    let mut filters = D3d11SourceFilters::new(Arc::clone(&device)).expect("filters");
    let corrections = [
        ("identity", ColorCorrection::default()),
        (
            "brightness and contrast",
            ColorCorrection {
                brightness: -0.15,
                contrast: 1.7,
                ..ColorCorrection::default()
            },
        ),
        (
            "saturation and hue",
            ColorCorrection {
                saturation: 1.8,
                hue_shift_degrees: 47.0,
                ..ColorCorrection::default()
            },
        ),
        (
            "grayscale",
            ColorCorrection {
                saturation: 0.0,
                ..ColorCorrection::default()
            },
        ),
        (
            "everything with gamma",
            ColorCorrection {
                brightness: 0.05,
                contrast: 0.8,
                saturation: 0.6,
                gamma: 1.8,
                hue_shift_degrees: -130.0,
            },
        ),
        (
            "dark gamma",
            ColorCorrection {
                gamma: 0.45,
                ..ColorCorrection::default()
            },
        ),
    ];
    for format in FORMATS {
        for (width, height) in SIZES {
            let source = noise(format, width, height);
            let gpu_source = on_gpu(&device, &source);
            for (name, correction) in &corrections {
                let case = format!("{name}, {format:?} {width}x{height}");
                let cpu = color_correct(correction, &source).expect("cpu");
                let gpu = filters.color_correct(correction, &gpu_source).expect("gpu");
                assert_eq!(gpu.pts(), source.pts());
                let (cpu, gpu) = (cpu_bytes(&cpu), read_back(&device, &gpu));
                if correction.gamma == 1.0 {
                    // No log2/exp2: the same f32 operations.
                    let (max, _) = compare(&case, &cpu, &gpu);
                    assert!(max <= 1, "{case}: max |Δ| {max}");
                } else {
                    assert_close(&case, &cpu, &gpu);
                }
                if *name == "identity" {
                    assert_eq!(
                        gpu,
                        cpu_bytes(&source),
                        "{case}: the identity changes nothing"
                    );
                }
            }
        }
    }
}

#[test]
fn chroma_key_matches_the_cpu_reference() {
    let device = warp();
    let mut filters = D3d11SourceFilters::new(Arc::clone(&device)).expect("filters");
    let keys = [
        ("default green", ChromaKey::default()),
        (
            "hard edge, strong spill",
            ChromaKey {
                similarity: 0.3,
                smoothness: 0.0,
                spill: 0.9,
                ..ChromaKey::default()
            },
        ),
        (
            "wide soft edge",
            ChromaKey {
                similarity: 0.1,
                smoothness: 0.5,
                spill: 0.3,
                key: [30, 200, 50],
            },
        ),
        (
            "blue key",
            ChromaKey {
                key: [0, 40, 230],
                ..ChromaKey::default()
            },
        ),
    ];
    for format in FORMATS {
        for (width, height) in SIZES {
            for (input, source) in [
                ("green screen", green_screen(format, width, height)),
                ("noise", noise(format, width, height)),
            ] {
                let gpu_source = on_gpu(&device, &source);
                for (name, key) in &keys {
                    let case = format!("{name} on {input}, {format:?} {width}x{height}");
                    let cpu = chroma_key(key, &source).expect("cpu");
                    let gpu = filters.chroma_key(key, &gpu_source).expect("gpu");
                    assert_close(&case, &cpu_bytes(&cpu), &read_back(&device, &gpu));
                }
            }
        }
    }
}

#[test]
fn the_green_screen_is_removed_and_the_subject_kept_on_the_gpu() {
    let device = warp();
    let mut filters = D3d11SourceFilters::new(Arc::clone(&device)).expect("filters");
    let source = green_screen(PixelFormat::Bgra8, 64, 36);
    let keyed = filters
        .chroma_key(&ChromaKey::default(), &on_gpu(&device, &source))
        .expect("gpu");
    let bytes = read_back(&device, &keyed);
    let alpha = |x: usize, y: usize| bytes[(y * 64 + x) * 4 + 3];
    assert_eq!(alpha(1, 1), 0, "a screen corner is removed");
    assert_eq!(alpha(62, 34), 0, "the other corner too");
    assert_eq!(alpha(32, 18), 255, "the subject's center is kept");
}

#[test]
fn image_mask_matches_the_cpu_reference_exactly() {
    let device = warp();
    let mut filters = D3d11SourceFilters::new(Arc::clone(&device)).expect("filters");
    let masks = [
        ("alpha", ImageMask::default()),
        (
            "luma",
            ImageMask {
                channel: MaskChannel::Luma,
                invert: false,
            },
        ),
        (
            "inverted luma",
            ImageMask {
                channel: MaskChannel::Luma,
                invert: true,
            },
        ),
        (
            "inverted alpha",
            ImageMask {
                channel: MaskChannel::Alpha,
                invert: true,
            },
        ),
    ];
    for format in FORMATS {
        for (width, height) in SIZES {
            let source = noise(format, width, height);
            let gpu_source = on_gpu(&device, &source);
            // Smaller, larger and odd-sized masks, of either format.
            for (mask_width, mask_height, mask_format) in [
                (width, height, format),
                (13, 7, PixelFormat::Rgba8),
                (150, 91, PixelFormat::Bgra8),
            ] {
                let mask = image(mask_format, mask_width, mask_height, |x, y| {
                    [hash(x, y, 5), hash(x, y, 6), hash(x, y, 7), hash(x, y, 8)]
                });
                let gpu_mask = on_gpu(&device, &mask);
                for (name, params) in &masks {
                    let case = format!(
                        "{name} mask {mask_width}x{mask_height} on {format:?} {width}x{height}"
                    );
                    let cpu = image_mask(params, &source, &mask).expect("cpu");
                    let gpu = filters
                        .image_mask(params, &gpu_source, &gpu_mask)
                        .expect("gpu");
                    let (max, _) = compare(&case, &cpu_bytes(&cpu), &read_back(&device, &gpu));
                    assert_eq!(max, 0, "{case}");
                }
            }
        }
    }
}

#[test]
fn cpu_frames_and_textures_of_another_device_are_refused() {
    let device = warp();
    let mut filters = D3d11SourceFilters::new(Arc::clone(&device)).expect("filters");
    let source = noise(PixelFormat::Bgra8, 8, 8);
    assert!(filters
        .color_correct(&ColorCorrection::default(), &source)
        .is_err());
    let other = warp();
    let foreign = on_gpu(&other, &source);
    assert!(filters.chroma_key(&ChromaKey::default(), &foreign).is_err());
    let local = on_gpu(&device, &source);
    assert!(filters
        .image_mask(&ImageMask::default(), &local, &foreign)
        .is_err());
    // Out-of-range parameters are refused before anything is drawn.
    let bad = ColorCorrection {
        gamma: 0.0,
        ..ColorCorrection::default()
    };
    assert!(filters.color_correct(&bad, &local).is_err());
}

#[test]
fn filters_chain_on_the_gpu_as_on_the_cpu() {
    let device = warp();
    let mut filters = D3d11SourceFilters::new(Arc::clone(&device)).expect("filters");
    let source = green_screen(PixelFormat::Rgba8, 37, 23);
    let correction = ColorCorrection {
        saturation: 1.3,
        contrast: 1.2,
        ..ColorCorrection::default()
    };
    let key = ChromaKey::default();
    let cpu = chroma_key(&key, &color_correct(&correction, &source).unwrap()).unwrap();
    let corrected = filters
        .color_correct(&correction, &on_gpu(&device, &source))
        .unwrap();
    let gpu = filters.chroma_key(&key, &corrected).unwrap();
    assert_close(
        "correction then key",
        &cpu_bytes(&cpu),
        &read_back(&device, &gpu),
    );
}

#[test]
fn a_blurred_background_matches_the_cpu_reference_exactly() {
    let device = warp();
    let mut filters = D3d11SourceFilters::new(Arc::clone(&device)).expect("filters");
    for format in FORMATS {
        for (width, height) in SIZES.into_iter().chain([(640, 360), (3, 200)]) {
            let source = noise(format, width, height);
            let gpu_source = on_gpu(&device, &source);
            let part = Crop {
                x: width / 3,
                y: height / 4,
                width: width - width / 3,
                height: height / 2,
            };
            for crop in [None, Some(part)] {
                let case = format!("{crop:?} of {format:?} {width}x{height}");
                let cpu = backdrop(crop, &source).expect("cpu");
                let gpu = filters.backdrop(crop, &gpu_source).expect("gpu");
                assert_eq!(cpu.size(), gpu.size(), "{case}");
                assert_eq!(cpu_bytes(&cpu), read_back(&device, &gpu), "{case}");
            }
        }
    }
    let outside = Crop {
        x: 1,
        y: 0,
        width: 64,
        height: 1,
    };
    let source = on_gpu(&device, &noise(PixelFormat::Bgra8, 64, 36));
    assert!(filters.backdrop(Some(outside), &source).is_err());
}
