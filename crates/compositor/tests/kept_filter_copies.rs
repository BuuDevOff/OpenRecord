//! The copies `CpuSceneFilterer` keeps and the buffers it reuses
//! (ADR-0198) draw what filtering every frame anew draws, through the CPU
//! preview renderer and, on Windows, the Direct3D 11 one on WARP: a live
//! source that changes buffer on every frame, keyed then corrected, beside
//! a still source masked by a still image, the results dropped after each
//! frame as the preview drops them.

use std::sync::Arc;

use openrecord_application::ports::compositor::{LayerFilter, Rect, SceneFilterer};
use openrecord_application::ports::program::PreviewRenderer;
use openrecord_compositor::filters::filter_scene;
use openrecord_compositor::{CpuPreviewRenderer, CpuSceneFilterer, Layer, Scene};
use openrecord_domain::scene::{ChromaKey, ColorCorrection, MaskChannel};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

const WIDTH: u32 = 96;
const HEIGHT: u32 = 54;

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

/// A BGRA8 frame with padded rows, green on its left third.
fn camera(width: u32, height: u32, salt: u32) -> VideoFrame {
    let stride = width * 4 + 16;
    let mut data = vec![0_u8; stride as usize * height as usize];
    for y in 0..height {
        for x in 0..width {
            let rgb = if x < width / 3 {
                [hash(x, y, salt) / 8, 200 + hash(x, y, salt + 1) / 8, 10]
            } else {
                [hash(x, y, salt), hash(x, y, salt + 1), hash(x, y, salt + 2)]
            };
            let offset = (y * stride + x * 4) as usize;
            data[offset..offset + 4].copy_from_slice(&[rgb[2], rgb[1], rgb[0], 255]);
        }
    }
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width,
        height,
        stride,
        data: Arc::from(data),
        color_space: ColorSpace::BT709_SDR,
        pts: Timestamp::from_nanos(i64::from(salt)),
    }
}

/// A luma ramp to mask with.
fn ramp() -> VideoFrame {
    let (width, height) = (16_u32, 9_u32);
    let mut data = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let v = u8::try_from(x * 16 + y).unwrap();
            data.extend_from_slice(&[v, v, v, 255]);
        }
    }
    VideoFrame::Cpu {
        format: PixelFormat::Rgba8,
        width,
        height,
        stride: width * 4,
        data: Arc::from(data),
        color_space: ColorSpace::BT709_SDR,
        pts: Timestamp::from_nanos(0),
    }
}

/// The live source (0) keyed and corrected on the left, the still one (1)
/// masked by the ramp (2) on the right.
fn scene() -> (Scene, Vec<Vec<LayerFilter>>) {
    let scene = Scene {
        background: [30, 30, 90],
        layers: vec![
            Layer::new(0, Rect::new(0.0, 0.0, 60.0, 54.0)),
            Layer::new(1, Rect::new(40.0, 4.0, 52.0, 46.0)),
        ],
    };
    let chains = vec![
        vec![
            LayerFilter::ChromaKey(ChromaKey {
                key: [0, 210, 0],
                similarity: 0.3,
                smoothness: 0.1,
                spill: 0.4,
            }),
            LayerFilter::ColorCorrection(ColorCorrection {
                gamma: 1.8,
                hue_shift_degrees: 25.0,
                saturation: 1.4,
                ..ColorCorrection::default()
            }),
        ],
        vec![LayerFilter::ImageMask {
            mask: 2,
            channel: MaskChannel::Luma,
            invert: true,
        }],
    ];
    (scene, chains)
}

/// Eight frames through `renderer`, each filtered by one filterer and by
/// `filter_scene` afresh, compared byte for byte.
fn draw_the_same(renderer: &dyn PreviewRenderer) {
    let filterer = CpuSceneFilterer::new();
    let (scene, chains) = scene();
    let still = camera(48, 40, 7);
    let mask = ramp();
    for salt in 0..8 {
        // Three live buffers in turn, then new ones.
        let live = camera(64, 48, 100 + salt % 3 + salt / 6 * 10);
        let sources = vec![live, still.clone(), mask.clone()];
        let (kept_scene, kept) = filterer.filter_scene(&scene, &chains, &sources).unwrap();
        let (fresh_scene, fresh) = filter_scene(&scene, &chains, &sources).unwrap();
        assert_eq!(kept_scene, fresh_scene);
        let drawn = renderer.render(&kept_scene, &kept, WIDTH, HEIGHT).unwrap();
        let expected = renderer
            .render(&fresh_scene, &fresh, WIDTH, HEIGHT)
            .unwrap();
        assert_eq!(drawn, expected, "frame {salt}");
    }
}

#[test]
fn kept_copies_draw_as_fresh_ones_on_the_cpu() {
    draw_the_same(&CpuPreviewRenderer::new());
}

#[cfg(windows)]
#[test]
fn kept_copies_draw_as_fresh_ones_on_warp() {
    use openrecord_compositor::D3d11PreviewRenderer;
    use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device};

    let device = D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
    let renderer = D3d11PreviewRenderer::new(device).unwrap();
    draw_the_same(&renderer);
}
