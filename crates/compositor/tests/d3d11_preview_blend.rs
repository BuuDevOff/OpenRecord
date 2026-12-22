//! Blend modes in the program preview: the Direct3D 11 preview against
//! `CpuPreviewRenderer` (ADR-0103, ADR-0127), on WARP only.
//!
//! Tolerance, stated before measuring: the preview test's tolerance for
//! the same sampling (`d3d11_preview_parity`), |Δ| ≤ 1 per channel. The
//! layers are axis-aligned and drawn at their source size, so both
//! renderers read exact texels, and every sum stays below white: the CPU
//! preview clamps after each layer on its 8-bit canvas, the GPU preview
//! once on its float canvas, which differ only past white.

#![cfg(windows)]

use std::sync::Arc;

use openrecord_application::ports::compositor::BlendMode;
use openrecord_application::ports::program::PreviewRenderer;
use openrecord_compositor::{CpuPreviewRenderer, D3d11PreviewRenderer, Layer, Rect, Scene};
use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

/// The software adapter: this test never uses a hardware GPU.
fn warp() -> Arc<D3d11Device> {
    D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows")
}

fn code(value: u32) -> u8 {
    u8::try_from(value).expect("a code")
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

#[test]
fn the_gpu_preview_mixes_each_mode_as_the_cpu_preview_does() {
    let renderer = D3d11PreviewRenderer::new(warp()).expect("renderer");
    let cpu = CpuPreviewRenderer::new();
    let (width, height) = (96, 54);
    let base = image(width, height, |x, y| {
        [code(x * 120 / 95), code(y * 120 / 53), 70, 255]
    });
    let top = image(48, 27, |x, y| {
        let v = (x * 37 + y * 101) % 120;
        [code(v), code((v * 3) % 120), 50, code(255 - x * 4)]
    });
    let sources = [base, top];
    for mode in [
        BlendMode::Normal,
        BlendMode::Additive,
        BlendMode::Multiply,
        BlendMode::Screen,
    ] {
        let scene = Scene {
            background: [10, 20, 30],
            layers: vec![
                Layer::new(0, Rect::new(0.0, 0.0, 96.0, 54.0)),
                Layer {
                    opacity: 0.7,
                    blend: mode,
                    ..Layer::new(1, Rect::new(20.0, 10.0, 48.0, 27.0))
                },
                Layer {
                    blend: mode,
                    ..Layer::new(1, Rect::new(40.0, 24.0, 48.0, 27.0))
                },
            ],
        };
        let expected = cpu.render(&scene, &sources, width, height).unwrap();
        let rows = renderer.render(&scene, &sources, width, height).unwrap();
        assert_eq!(rows.len(), expected.len());
        let worst = rows
            .iter()
            .zip(&expected)
            .map(|(g, c)| g.abs_diff(*c))
            .max()
            .unwrap_or(0);
        println!("{mode:?}: max |d| {worst} against the CPU preview");
        assert!(worst <= 1, "{mode:?}: off by {worst}");
        if mode != BlendMode::Normal {
            let normal = Scene {
                layers: scene
                    .layers
                    .iter()
                    .map(|layer| Layer {
                        blend: BlendMode::Normal,
                        ..*layer
                    })
                    .collect(),
                ..scene.clone()
            };
            assert_ne!(
                rows,
                renderer.render(&normal, &sources, width, height).unwrap(),
                "{mode:?} changes the preview"
            );
        }
    }
}
