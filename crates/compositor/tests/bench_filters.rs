//! CPU cost of the source filters (ADR-0127, ADR-0163) at 720p, 1080p and
//! 1440p, in release:
//!
//! ```text
//! cargo test --release -p openrecord-compositor --test bench_filters -- --ignored --nocapture
//! ```
//!
//! Every row filters one BGRA8 source of the canvas size whose rows are
//! padded (as captures deliver them): a green screen with noise on its
//! left third, noise elsewhere, half transparent at the bottom. Colour
//! correction runs with a gamma other than 1, so its power curve is
//! computed; the chroma key keys the green and removes its spill; the
//! image mask reads the luma of a 640 x 360 ramp stretched over the
//! source. "Reference" is the first implementation of the filters, kept
//! here pixel for pixel (one closure call and one `extend_from_slice` per
//! pixel, then the bytes copied into the frame's `Arc`), built on the
//! public per-pixel functions; "now" is the crate's. Both run in the same
//! process, one after the other, and their bytes are compared at full
//! size before anything is timed.
//!
//! The last three rows go through a scene: a chroma key then a colour
//! correction on one layer and a mask on another, filtered by
//! `filter_scene` (nothing kept), by `CpuSceneFilterer` called again on
//! the same frames, as the program preview does between two frames of a
//! source, and by `CpuSceneFilterer` given another buffer of the camera
//! each time (three in turn), as a live source gives it: every call
//! filters, into buffers of copies the caller has let go of. Their
//! reference column filters the scene's three copies with the first
//! implementation.
//!
//! The table is printed in Markdown with the minimum and the median of
//! the timed runs, in milliseconds per frame.

use std::hint::black_box;
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::compositor::{LayerFilter, Rect, SceneFilterer};
use openrecord_compositor::filters::{
    chroma_key, color_correct, correct_color, filter_scene, image_mask, key_pixel, mask_texel,
    mask_value, quantize, unit, ChromaKey, ColorCorrection, ImageMask, MaskChannel,
};
use openrecord_compositor::{CpuSceneFilterer, Layer, Scene};
use openrecord_domain::scene::{
    ChromaKey as SceneKey, ColorCorrection as SceneCorrection, MaskChannel as SceneChannel,
};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

const SIZES: [(&str, u32, u32); 3] = [
    ("720p", 1280, 720),
    ("1080p", 1920, 1080),
    ("1440p", 2560, 1440),
];

/// Runs timed per row, after one run to warm up.
const RUNS: usize = 15;

/// A deterministic pseudo-random byte for `(x, y, salt)`.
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

/// A CPU frame of `format` whose rows are padded by 64 bytes.
fn frame(
    format: PixelFormat,
    width: u32,
    height: u32,
    pixel: impl Fn(u32, u32) -> [u8; 4],
) -> VideoFrame {
    let stride = width * 4 + 64;
    let mut data = vec![0xEE; stride as usize * height as usize];
    for y in 0..height {
        for x in 0..width {
            let [r, g, b, a] = pixel(x, y);
            let bytes = if format == PixelFormat::Bgra8 {
                [b, g, r, a]
            } else {
                [r, g, b, a]
            };
            let offset = (y * stride + x * 4) as usize;
            data[offset..offset + 4].copy_from_slice(&bytes);
        }
    }
    VideoFrame::Cpu {
        format,
        width,
        height,
        stride,
        data: Arc::from(data),
        color_space: ColorSpace::BT709_SDR,
        pts: Timestamp::from_nanos(42),
    }
}

/// A camera before a green screen.
fn camera(width: u32, height: u32) -> VideoFrame {
    frame(PixelFormat::Bgra8, width, height, |x, y| {
        let a = if y >= height * 7 / 8 { 128 } else { 255 };
        if x < width / 3 {
            [
                hash(x, y, 4) / 8,
                200 + hash(x, y, 6) / 8,
                hash(x, y, 5) / 8,
                a,
            ]
        } else {
            [hash(x, y, 1), hash(x, y, 2), hash(x, y, 3), a]
        }
    })
}

/// A luma ramp to mask with.
fn ramp() -> VideoFrame {
    frame(PixelFormat::Rgba8, 640, 360, |x, y| {
        let v = u8::try_from((x * 255 / 639 + y / 8).min(255)).unwrap();
        [v, v, v, 255]
    })
}

fn warm() -> SceneCorrection {
    SceneCorrection {
        brightness: 0.05,
        contrast: 1.3,
        saturation: 1.4,
        gamma: 1.8,
        hue_shift_degrees: 25.0,
        opacity: 1.0,
    }
}

fn key() -> SceneKey {
    SceneKey {
        key: [0, 210, 0],
        similarity: 0.3,
        smoothness: 0.1,
        spill: 0.4,
    }
}

fn luma_mask() -> ImageMask {
    ImageMask {
        channel: MaskChannel::Luma,
        invert: false,
    }
}

/// Format, size, stride and bytes of a CPU frame, rows unpadded.
fn pixels(frame: &VideoFrame) -> (PixelFormat, u32, u32, Vec<u8>) {
    let VideoFrame::Cpu {
        format,
        width,
        height,
        stride,
        data,
        ..
    } = frame
    else {
        panic!("a CPU frame");
    };
    let row = *width as usize * 4;
    let mut packed = Vec::with_capacity(row * *height as usize);
    for y in 0..*height as usize {
        let start = y * *stride as usize;
        packed.extend_from_slice(&data[start..start + row]);
    }
    (*format, *width, *height, packed)
}

/// The first implementation of the filters' frame loop.
mod reference {
    use super::{Arc, PixelFormat, VideoFrame};

    pub struct Image<'a> {
        pub format: PixelFormat,
        pub width: u32,
        pub height: u32,
        pub stride: u32,
        pub data: &'a [u8],
    }

    pub fn image(frame: &VideoFrame) -> Image<'_> {
        let VideoFrame::Cpu {
            format,
            width,
            height,
            stride,
            data,
            ..
        } = frame
        else {
            panic!("a CPU frame");
        };
        Image {
            format: *format,
            width: *width,
            height: *height,
            stride: *stride,
            data,
        }
    }

    pub fn straight(image: &Image<'_>, x: u32, y: u32) -> [u8; 4] {
        let offset = y as usize * image.stride as usize + x as usize * 4;
        let pixel = &image.data[offset..offset + 4];
        if image.format == PixelFormat::Bgra8 {
            [pixel[2], pixel[1], pixel[0], pixel[3]]
        } else {
            [pixel[0], pixel[1], pixel[2], pixel[3]]
        }
    }

    pub fn map_frame(
        source: &VideoFrame,
        mut pixel: impl FnMut(u32, u32, [u8; 4]) -> [u8; 4],
    ) -> VideoFrame {
        let image = image(source);
        let VideoFrame::Cpu {
            color_space, pts, ..
        } = source
        else {
            panic!("a CPU frame");
        };
        let mut data = Vec::with_capacity(image.width as usize * image.height as usize * 4);
        for y in 0..image.height {
            for x in 0..image.width {
                let [r, g, b, a] = pixel(x, y, straight(&image, x, y));
                if image.format == PixelFormat::Bgra8 {
                    data.extend_from_slice(&[b, g, r, a]);
                } else {
                    data.extend_from_slice(&[r, g, b, a]);
                }
            }
        }
        VideoFrame::Cpu {
            format: image.format,
            width: image.width,
            height: image.height,
            stride: image.width * 4,
            data: Arc::from(data),
            color_space: *color_space,
            pts: *pts,
        }
    }
}

fn reference_color(correction: &ColorCorrection, source: &VideoFrame) -> VideoFrame {
    let constants = correction.constants().unwrap();
    reference::map_frame(source, |_, _, [r, g, b, a]| {
        let [r, g, b] = correct_color([unit(r), unit(g), unit(b)], &constants).map(quantize);
        [r, g, b, a]
    })
}

fn reference_key(key: &ChromaKey, source: &VideoFrame) -> VideoFrame {
    let constants = key.constants().unwrap();
    reference::map_frame(source, |_, _, [r, g, b, a]| {
        key_pixel([unit(r), unit(g), unit(b), unit(a)], &constants).map(quantize)
    })
}

fn reference_mask(params: ImageMask, source: &VideoFrame, mask: &VideoFrame) -> VideoFrame {
    let mask = reference::image(mask);
    let constants = params
        .constants(source.size(), (mask.width, mask.height))
        .unwrap();
    reference::map_frame(source, |x, y, [r, g, b, a]| {
        let (mx, my) = mask_texel(x, y, &constants);
        let m = mask_value(reference::straight(&mask, mx, my).map(unit), &constants);
        [r, g, b, quantize(unit(a) * m)]
    })
}

/// Minimum and median of `RUNS` timed calls of `run`, after one to warm up.
fn time<T>(mut run: impl FnMut() -> T) -> (Duration, Duration) {
    black_box(run());
    let mut times: Vec<Duration> = (0..RUNS)
        .map(|_| {
            let start = Instant::now();
            black_box(run());
            start.elapsed()
        })
        .collect();
    times.sort();
    (times[0], times[RUNS / 2])
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

/// A Markdown row: what, size, reference and now (minimum / median ms),
/// and the ratio of the medians, or "no filtering" when now is under a
/// microsecond.
fn row(what: &str, size: &str, reference: (Duration, Duration), now: (Duration, Duration)) {
    let ratio = if now.1 < Duration::from_micros(1) {
        "no filtering".to_owned()
    } else {
        format!("{:.1}x", reference.1.as_secs_f64() / now.1.as_secs_f64())
    };
    println!(
        "| {what} | {size} | {:.2} / {:.2} | {:.4} / {:.4} | {ratio} |",
        ms(reference.0),
        ms(reference.1),
        ms(now.0),
        ms(now.1),
    );
}

/// A scene with the camera keyed and corrected over the camera masked.
fn scene(width: u32, height: u32) -> (Scene, Vec<Vec<LayerFilter>>) {
    let side = |v: u32| f32::from(u16::try_from(v).unwrap());
    let full = Rect::new(0.0, 0.0, side(width), side(height));
    let scene = Scene {
        background: [0, 0, 0],
        layers: vec![Layer::new(0, full), Layer::new(0, full)],
    };
    let chains = vec![
        vec![LayerFilter::ImageMask {
            mask: 1,
            channel: SceneChannel::Luma,
            invert: false,
        }],
        vec![
            LayerFilter::ChromaKey(key()),
            LayerFilter::ColorCorrection(warm()),
        ],
    ];
    (scene, chains)
}

#[test]
#[ignore = "benchmark: run in release with --ignored --nocapture"]
fn source_filters_cost_per_frame() {
    let correction = ColorCorrection::from(warm());
    let chroma = ChromaKey::from(key());
    let mask = ramp();
    println!();
    println!(
        "| Filter | Size | Reference ms (min / median) | Now ms (min / median) | Median speed-up |"
    );
    println!("|---|---|---|---|---|");
    for (name, width, height) in SIZES {
        let source = camera(width, height);

        let expected = reference_color(&correction, &source);
        assert_eq!(
            pixels(&color_correct(&correction, &source).unwrap()),
            pixels(&expected),
            "colour correction at {name}"
        );
        row(
            "Colour correction",
            name,
            time(|| reference_color(&correction, &source)),
            time(|| color_correct(&correction, &source).unwrap()),
        );

        let expected = reference_key(&chroma, &source);
        assert_eq!(
            pixels(&chroma_key(&chroma, &source).unwrap()),
            pixels(&expected),
            "chroma key at {name}"
        );
        row(
            "Chroma key",
            name,
            time(|| reference_key(&chroma, &source)),
            time(|| chroma_key(&chroma, &source).unwrap()),
        );

        let expected = reference_mask(luma_mask(), &source, &mask);
        assert_eq!(
            pixels(&image_mask(&luma_mask(), &source, &mask).unwrap()),
            pixels(&expected),
            "image mask at {name}"
        );
        row(
            "Image mask",
            name,
            time(|| reference_mask(luma_mask(), &source, &mask)),
            time(|| image_mask(&luma_mask(), &source, &mask).unwrap()),
        );

        scene_rows(name, &source, &mask);
    }
}

/// The rows of a scene at the size of `source`.
fn scene_rows(name: &str, source: &VideoFrame, mask: &VideoFrame) {
    let correction = ColorCorrection::from(warm());
    let chroma = ChromaKey::from(key());
    let (width, height) = source.size();
    let (scene, chains) = scene(width, height);
    let sources = vec![source.clone(), mask.clone()];
    let reference_scene = || {
        let keyed = reference_key(&chroma, source);
        let corrected = reference_color(&correction, &keyed);
        let masked = reference_mask(luma_mask(), source, mask);
        (corrected, masked)
    };
    let (_, expected) = filter_scene(&scene, &chains, &sources).unwrap();
    let (corrected, masked) = reference_scene();
    assert_eq!(pixels(&expected[2]), pixels(&masked), "scene at {name}");
    assert_eq!(pixels(&expected[3]), pixels(&corrected), "scene at {name}");
    row(
        "Scene, 3 filters on 2 layers",
        name,
        time(reference_scene),
        time(|| filter_scene(&scene, &chains, &sources).unwrap()),
    );

    let kept = CpuSceneFilterer::new();
    let (_, first) = kept.filter_scene(&scene, &chains, &sources).unwrap();
    let (_, again) = kept.filter_scene(&scene, &chains, &sources).unwrap();
    for index in 2..4 {
        assert_eq!(pixels(&again[index]), pixels(&first[index]));
        assert_eq!(pixels(&again[index]), pixels(&expected[index]));
    }
    row(
        "Same scene, same frames again",
        name,
        time(reference_scene),
        time(|| kept.filter_scene(&scene, &chains, &sources).unwrap()),
    );

    // Three buffers of the camera in turn: every call filters again,
    // into the buffer of a copy the caller has let go of.
    let turns: Vec<Vec<VideoFrame>> = (0..3)
        .map(|_| vec![camera(width, height), mask.clone()])
        .collect();
    let turning = CpuSceneFilterer::new();
    let mut turn = 0;
    let mut next = || {
        turn = (turn + 1) % turns.len();
        let (_, copies) = turning.filter_scene(&scene, &chains, &turns[turn]).unwrap();
        copies
    };
    for _ in 0..4 {
        let copies = next();
        assert_eq!(pixels(&copies[2]), pixels(&expected[2]));
        assert_eq!(pixels(&copies[3]), pixels(&expected[3]));
    }
    row(
        "Same scene, a new frame each time",
        name,
        time(reference_scene),
        time(next),
    );
}
