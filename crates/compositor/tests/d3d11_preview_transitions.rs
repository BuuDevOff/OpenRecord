//! A fade and a wipe drawn by `D3d11PreviewRenderer` as a preview
//! transition renderer (ADR-0195) against `CpuPreviewRenderer`, on WARP
//! only.
//!
//! Tolerance, stated before measuring: that of `d3d11_preview_parity`
//! against the CPU preview for layers drawn 1:1 on whole pixels or
//! enlarged, |Δ| ≤ 1 on every R', G' and B' sample. The CPU preview mixes
//! the two scenes after rounding each to 8 bits and rounds again; the GPU
//! mixes the float canvases and rounds once, so a half-transparent layer
//! may differ by one. Alpha is 255 everywhere. The ends of each
//! transition are one scene drawn alone, byte for byte as `render`.
//!
//! ```text
//! cargo test -p openrecord-compositor --test d3d11_preview_transitions -- --nocapture
//! ```

#![cfg(windows)]

use std::sync::Arc;

use openrecord_application::ports::compositor::{
    Layer, PreviewTransition, PreviewTransitionRenderer, Rect, Scene,
};
use openrecord_application::ports::program::PreviewRenderer;
use openrecord_compositor::{CpuPreviewRenderer, D3d11PreviewRenderer};
use openrecord_domain::studio::Transition;
use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

/// The software adapter: this test never uses a hardware GPU.
fn warp() -> D3d11PreviewRenderer {
    let device = D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
    D3d11PreviewRenderer::new(device).expect("renderer")
}

/// A 2 × 2 frame of one straight-alpha colour, R, G, B, A.
fn solid([r, g, b, a]: [u8; 4]) -> VideoFrame {
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: 2,
        height: 2,
        stride: 8,
        data: Arc::from([b, g, r, a].repeat(4).into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::new(0, 1_000),
    }
}

/// A layer of source `source` over the whole pixels `x, y, width,
/// height`, at `opacity`.
#[allow(clippy::cast_precision_loss)]
fn layer(source: usize, [x, y, width, height]: [u32; 4], opacity: f32) -> Layer {
    let mut layer = Layer::new(
        source,
        Rect::new(x as f32, y as f32, width as f32, height as f32),
    );
    layer.opacity = opacity;
    layer
}

/// The outgoing and incoming scenes on a `width` × `height` canvas: each
/// a layer with a smaller one over it, half transparent in the first.
/// Both have the one background the preview gives every scene, so the
/// weights outside the canvas, which the wipe extends past it, do not
/// show.
fn scenes(width: u32, height: u32) -> (Scene, Scene) {
    let from = Scene {
        background: [10, 30, 50],
        layers: vec![
            layer(0, [0, 0, width, height], 1.0),
            layer(1, [width / 4, height / 4, width / 2, height / 2], 0.5),
        ],
    };
    let to = Scene {
        background: [10, 30, 50],
        layers: vec![
            layer(2, [0, 0, width, height / 2], 1.0),
            layer(3, [width / 8, height / 3, width / 3, height / 2], 0.75),
        ],
    };
    (from, to)
}

fn sources() -> Vec<VideoFrame> {
    vec![
        solid([220, 20, 20, 255]),
        solid([40, 230, 90, 255]),
        solid([20, 20, 220, 255]),
        solid([250, 210, 10, 200]),
    ]
}

/// Largest |Δ| of R', G' and B' between two BGRA frames; alpha must be
/// 255 in both.
fn worst(gpu: &[u8], cpu: &[u8]) -> u8 {
    assert_eq!(gpu.len(), cpu.len());
    let mut off = 0;
    for (index, (g, c)) in gpu.iter().zip(cpu).enumerate() {
        if index % 4 == 3 {
            assert_eq!((*g, *c), (255, 255), "alpha at byte {index}");
        } else {
            off = off.max(g.abs_diff(*c));
        }
    }
    off
}

#[test]
fn fades_and_wipes_draw_on_warp_as_on_the_cpu() {
    let gpu = warp();
    let cpu = CpuPreviewRenderer::new();
    let sources = sources();
    let start = Timestamp::new(2_000, 1_000);
    // A 16:9 and a 9:16 canvas filling the preview, and a 16:9 canvas
    // drawn at the top of a taller preview and at the left of a wider
    // one, which the leftward wipe crosses up to the canvas's edge only.
    let cases = [
        ((192, 108), (192, 108)),
        ((108, 192), (108, 192)),
        ((192, 150), (192, 108)),
        ((240, 108), (192, 108)),
    ];
    let transitions = [
        Transition::fade(1_000).unwrap(),
        Transition::wipe(1_000).unwrap(),
    ];
    let mut measured = 0;
    let mut worst_seen = 0;
    for ((width, height), canvas) in cases {
        let (from, to) = scenes(canvas.0, canvas.1);
        let alone_from = gpu.render(&from, &sources, width, height).unwrap();
        let alone_to = gpu.render(&to, &sources, width, height).unwrap();
        for transition in transitions {
            for ms in [0, 200, 500, 800, 1_000] {
                let frame = PreviewTransition {
                    from: &from,
                    to: &to,
                    transition,
                    start,
                    now: Timestamp::new(2_000 + ms, 1_000),
                    canvas,
                };
                let mixed = gpu
                    .render_transition(&frame, &sources, width, height)
                    .unwrap();
                let reference = cpu
                    .render_transition(&frame, &sources, width, height)
                    .unwrap();
                let off = worst(&mixed, &reference);
                println!(
                    "{width}x{height} (canvas {canvas:?}) {:?} at {ms} ms: max |d| {off}",
                    transition.kind()
                );
                assert!(off <= 1, "off by {off}");
                worst_seen = worst_seen.max(off);
                measured += 1;
                match ms {
                    0 => assert_eq!(mixed, alone_from, "the outgoing scene alone"),
                    1_000 => assert_eq!(mixed, alone_to, "the incoming scene alone"),
                    _ => assert!(mixed != alone_from && mixed != alone_to, "mixed"),
                }
            }
        }
    }
    println!("{measured} transition frames on WARP: max |d| {worst_seen}");
}

#[test]
fn a_stinger_is_refused_and_the_renderer_draws_on() {
    let gpu = warp();
    let sources = sources();
    let (from, to) = scenes(64, 36);
    let frame = PreviewTransition {
        from: &from,
        to: &to,
        transition: Transition::stinger(1_000, 500).unwrap(),
        start: Timestamp::new(0, 1_000),
        now: Timestamp::new(500, 1_000),
        canvas: (64, 36),
    };
    assert!(gpu.render_transition(&frame, &sources, 64, 36).is_err());
    let fade = PreviewTransition {
        transition: Transition::fade(1_000).unwrap(),
        ..frame
    };
    let mixed = gpu.render_transition(&fade, &sources, 64, 36).unwrap();
    let reference = CpuPreviewRenderer::new()
        .render_transition(&fade, &sources, 64, 36)
        .unwrap();
    assert!(worst(&mixed, &reference) <= 1);
    // CPU frames were uploaded once each and kept while drawn again.
    let again = gpu.render_transition(&fade, &sources, 64, 36).unwrap();
    assert_eq!(again, mixed);
    assert_eq!(gpu.stats().uploaded, 4);
}
