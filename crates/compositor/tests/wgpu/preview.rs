//! The preview renderer against the reference and the CPU preview.

use openrecord_application::ports::compositor::{
    CompositorError, PreviewTransition, PreviewTransitionRenderer,
};
use openrecord_application::ports::program::PreviewRenderer;
use openrecord_compositor::{
    CpuPreviewRenderer, CpuSceneCompositor, Layer, Rect, Scene, WgpuPreviewRenderer,
};
use openrecord_domain::studio::Transition;
use openrecord_media_core::{Timestamp, VideoFrame};

use crate::common::{
    canvas, check_samples, close, devices, edge_band, f32_of, hash, image, name, rgb,
};
use crate::scenes::{scene_cases, scene_sources};

/// R', G', B' of `scene` as the reference composes it: on the even canvas
/// around an odd size, cut back.
fn reference(scene: &Scene, sources: &[VideoFrame], width: u32, height: u32) -> Vec<u8> {
    let even = canvas(width.next_multiple_of(2), height.next_multiple_of(2));
    CpuSceneCompositor::new(even)
        .expect("reference")
        .compose_rgb(scene, sources)
        .expect("composed")
        .chunks(even.width as usize)
        .take(height as usize)
        .flat_map(|row| row[..width as usize].as_flattened().to_vec())
        .collect()
}

#[test]
fn the_scenes_of_the_program_match_the_reference() {
    let sources = scene_sources();
    for device in devices() {
        let renderer = WgpuPreviewRenderer::new(device.clone()).expect("renderer");
        for (label, scene) in scene_cases() {
            let band = edge_band(&scene, 1280, 720);
            let rows = renderer.render(&scene, &sources, 1280, 720).expect("drawn");
            let samples: Vec<(u8, bool)> = rgb(&rows)
                .iter()
                .zip(reference(&scene, &sources, 1280, 720))
                .enumerate()
                .map(|(index, (got, want))| (got.abs_diff(want), band[index / 3]))
                .collect();
            check_samples(&format!("{}: preview {label}", name(&device)), &samples);
        }
    }
}

/// A 3440 x 1440 display across a `width` x `height` preview.
fn fitted(width: u32, height: u32) -> Scene {
    let drawn = f32_of(width) * 1440.0 / 3440.0;
    let top = (f32_of(height) - drawn) / 2.0;
    Scene {
        background: [0, 0, 0],
        layers: vec![Layer::new(0, Rect::new(0.0, top, f32_of(width), drawn))],
    }
}

#[test]
fn a_fitted_display_matches_the_reference_at_every_size() {
    let display = [image(3440, 1440, hash)];
    for device in devices() {
        // One renderer: each size replaces the buffers of the one before.
        let renderer = WgpuPreviewRenderer::new(device.clone()).expect("renderer");
        for (width, height) in [(640, 360), (1920, 1080), (641, 361), (1001, 563), (7, 5)] {
            let scene = fitted(width, height);
            let rows = renderer
                .render(&scene, &display, width, height)
                .expect("drawn");
            close(
                &format!("{}: display in {width}x{height}", name(&device)),
                &rgb(&rows),
                &reference(&scene, &display, width, height),
            );
        }
        // Past the area filter's limit it is drawn all the same.
        let plain = [image(3440, 1440, |_, _| [40, 80, 120, 255])];
        for (width, height) in [(1, 1), (2, 1), (3, 2)] {
            let rows = renderer
                .render(&fitted(width, height), &plain, width, height)
                .expect("drawn");
            assert!(rgb(&rows).chunks(3).any(|pixel| pixel == [40, 80, 120]));
        }
    }
}

#[test]
fn bad_sizes_and_missing_sources_are_refused() {
    let source = [image(4, 4, hash)];
    for device in devices() {
        let renderer = WgpuPreviewRenderer::new(device).expect("renderer");
        let scene = fitted(8, 8);
        for (width, height) in [(0, 4), (4, 0), (8_193, 4)] {
            assert!(matches!(
                renderer.render(&scene, &source, width, height),
                Err(CompositorError::Unsupported(_))
            ));
        }
        assert!(renderer.render(&scene, &[], 8, 8).is_err(), "no source 0");
        assert!(renderer.render(&scene, &source, 8, 8).is_ok());
    }
}

/// A layer of `source` over whole pixels.
fn layer(source: usize, [x, y, width, height]: [u32; 4], opacity: f32) -> Layer {
    Layer {
        opacity,
        ..Layer::new(
            source,
            Rect::new(f32_of(x), f32_of(y), f32_of(width), f32_of(height)),
        )
    }
}

#[test]
fn fades_and_wipes_are_drawn_as_on_the_cpu() {
    let sources = [
        [220, 20, 20, 255],
        [40, 230, 90, 255],
        [20, 20, 220, 255],
        [250, 210, 10, 200],
    ]
    .map(|color| image(2, 2, |_, _| color));
    let cpu = CpuPreviewRenderer::new();
    let at = |ms| Timestamp::new(ms, 1_000);
    for device in devices() {
        let gpu = WgpuPreviewRenderer::new(device.clone()).expect("renderer");
        // The canvas fills the preview, or lies at its top or left.
        for ((width, height), canvas) in [
            ((192, 108), (192, 108)),
            ((108, 192), (108, 192)),
            ((192, 150), (192, 108)),
            ((240, 108), (192, 108)),
        ] {
            let (w, h) = canvas;
            let from = Scene {
                background: [10, 30, 50],
                layers: vec![
                    layer(0, [0, 0, w, h], 1.0),
                    layer(1, [w / 4, h / 4, w / 2, h / 2], 0.5),
                ],
            };
            let to = Scene {
                background: [10, 30, 50],
                layers: vec![
                    layer(2, [0, 0, w, h / 2], 1.0),
                    layer(3, [w / 8, h / 3, w / 3, h / 2], 0.75),
                ],
            };
            let frame = |transition, ms: i64| PreviewTransition {
                from: &from,
                to: &to,
                transition,
                start: at(2_000),
                now: at(2_000 + ms),
                canvas,
            };
            for transition in [
                Transition::fade(1_000).expect("valid"),
                Transition::wipe(1_000).expect("valid"),
            ] {
                for ms in [0, 200, 500, 800, 1_000] {
                    let frame = frame(transition, ms);
                    let got = gpu
                        .render_transition(&frame, &sources, width, height)
                        .expect("drawn");
                    let want = cpu
                        .render_transition(&frame, &sources, width, height)
                        .expect("drawn");
                    close(
                        &format!(
                            "{}: {width}x{height} {transition:?} at {ms} ms",
                            name(&device)
                        ),
                        &rgb(&got),
                        &rgb(&want),
                    );
                    for (end, scene) in [(0, &from), (1_000, &to)] {
                        if ms == end {
                            let alone = gpu.render(scene, &sources, width, height);
                            assert!(got == alone.expect("drawn"), "one scene alone");
                        }
                    }
                }
            }
            let stinger = Transition::stinger(1_000, 500).expect("valid");
            assert!(gpu
                .render_transition(&frame(stinger, 500), &sources, width, height)
                .is_err());
        }
    }
}
