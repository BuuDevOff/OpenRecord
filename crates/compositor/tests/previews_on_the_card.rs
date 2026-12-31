//! Previews whose captures stay on the graphics card (ADR-0355), on WARP:
//! renderers, filters and fades share one device and give the CPU's
//! pixels, and a frame the card cannot draw is read back.

#![cfg(windows)]

use std::sync::Arc;

use openrecord_application::ports::compositor::{
    LayerFilter, PreviewTransition, PreviewTransitionRenderer, SceneFilterer,
};
use openrecord_application::ports::program::PreviewRenderer;
use openrecord_compositor::{
    CpuPreviewRenderer, CpuSceneFilterer, D3d11PreviewFactory, Layer, ReadBackPreviewRenderer,
    RecoveringPreviewRenderer, Rect, Scene, SharedDeviceFilterer,
};
use openrecord_domain::scene::ColorCorrection;
use openrecord_domain::studio::Transition;
use openrecord_gpu::d3d11::{
    write_texture, AdapterPreference, D3d11Device, TexturePool, TexturePoolConfig,
};
use openrecord_gpu::{DeviceFactory, RecoveryPolicy};
use openrecord_media_core::{ColorSpace, ManualMediaClock, PixelFormat, Timestamp, VideoFrame};

const WARP: AdapterPreference = AdapterPreference::Warp;
const SIDE: u32 = 8;

fn pixels(seed: u8) -> Vec<u8> {
    (0..SIDE * SIDE)
        .flat_map(|index| {
            let at = u8::try_from(index).unwrap();
            [at.wrapping_mul(3) ^ seed, at.wrapping_add(seed), seed, 255]
        })
        .collect()
}

fn on_the_cpu(seed: u8) -> VideoFrame {
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: SIDE,
        height: SIDE,
        stride: SIDE * 4,
        data: Arc::from(pixels(seed)),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    }
}

/// The same picture as a capture delivers it, on `device`.
fn on_the_card(device: &Arc<D3d11Device>, seed: u8) -> VideoFrame {
    let pool = TexturePool::new(Arc::clone(device), TexturePoolConfig::bgra8(1)).unwrap();
    let texture = pool.acquire(SIDE, SIDE).unwrap();
    write_texture(
        &device.lock_context(),
        texture.texture(),
        &pixels(seed),
        SIDE * 4,
    )
    .unwrap();
    VideoFrame::Gpu {
        format: PixelFormat::Bgra8,
        width: SIDE,
        height: SIDE,
        handle: texture.into_handle(),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    }
}

fn scene(layers: &[usize]) -> Scene {
    Scene {
        background: [10, 20, 30],
        layers: layers
            .iter()
            .map(|&source| {
                #[allow(clippy::cast_precision_loss)] // A few pixels.
                let at = source as f32 * 8.0;
                Layer::new(source, Rect::new(at, 0.0, 8.0, 8.0))
            })
            .collect(),
    }
}

fn renderer() -> RecoveringPreviewRenderer<D3d11PreviewFactory> {
    RecoveringPreviewRenderer::new(
        D3d11PreviewFactory { preference: WARP },
        RecoveryPolicy::DEFAULT,
        Box::new(ReadBackPreviewRenderer::new(WARP)),
        Arc::new(ManualMediaClock::new()),
    )
}

/// Within one step a channel: the tolerance of ADR-0017.
fn assert_close(drawn: &[u8], expected: &[u8]) {
    assert_eq!(drawn.len(), expected.len());
    for (at, (a, b)) in drawn.iter().zip(expected).enumerate() {
        assert!(a.abs_diff(*b) <= 1, "byte {at}: {a} for {b}");
    }
}

#[test]
fn every_preview_draws_a_capture_on_one_shared_device() {
    let mut factory = D3d11PreviewFactory { preference: WARP };
    let (first, second) = (factory.create().unwrap(), factory.create().unwrap());
    let device = D3d11Device::shared(WARP).unwrap();
    assert_eq!(first.device().id(), device.id());
    assert_eq!(second.device().id(), device.id());
    let captured = [on_the_card(&device, 40), on_the_cpu(90)];
    let expected = CpuPreviewRenderer::new()
        .render(&scene(&[0, 1]), &[on_the_cpu(40), on_the_cpu(90)], 16, 8)
        .unwrap();
    for preview in [&renderer(), &renderer(), &renderer()] {
        let drawn = preview.render(&scene(&[0, 1]), &captured, 16, 8).unwrap();
        assert_close(&drawn, &expected);
        assert_eq!(preview.stats().gpu_frames, 1);
    }
    // Only the picture that was in memory goes to the card.
    for _ in 0..3 {
        first.render(&scene(&[0, 1]), &captured, 16, 8).unwrap();
    }
    assert_eq!(first.stats().uploaded, 1);
}

/// The driver gives its spare memory back while the previews go on, as when
/// a recording or a video ends (ADR-0357).
#[test]
fn a_preview_draws_the_same_after_the_driver_gave_memory_back() {
    let device = D3d11Device::shared(WARP).unwrap();
    let captured = [on_the_card(&device, 40), on_the_cpu(90)];
    let expected = CpuPreviewRenderer::new()
        .render(&scene(&[0, 1]), &[on_the_cpu(40), on_the_cpu(90)], 16, 8)
        .unwrap();
    let preview = renderer();
    for _ in 0..3 {
        let drawn = preview.render(&scene(&[0, 1]), &captured, 16, 8).unwrap();
        assert_close(&drawn, &expected);
        device.trim();
    }
    assert_eq!(preview.stats().gpu_frames, 3);
}

#[test]
fn a_fade_between_captures_is_drawn_on_the_card() {
    let device = D3d11Device::shared(WARP).unwrap();
    let (from, to) = (scene(&[0]), scene(&[1]));
    let fade = PreviewTransition {
        from: &from,
        to: &to,
        transition: Transition::fade(1_000).unwrap(),
        start: Timestamp::from_nanos(0),
        now: Timestamp::from_nanos(400_000_000),
        canvas: (16, 8),
    };
    let expected = CpuPreviewRenderer::new()
        .render_transition(&fade, &[on_the_cpu(40), on_the_cpu(90)], 16, 8)
        .unwrap();
    let captured = [on_the_card(&device, 40), on_the_card(&device, 90)];
    let preview = renderer();
    assert_close(
        &preview.render_transition(&fade, &captured, 16, 8).unwrap(),
        &expected,
    );
    assert_eq!(preview.stats().gpu_frames, 1);
    assert_close(
        &ReadBackPreviewRenderer::new(WARP)
            .render_transition(&fade, &captured, 16, 8)
            .unwrap(),
        &expected,
    );
}

#[test]
fn a_filtered_capture_is_filtered_on_the_card_and_drawn() {
    let device = D3d11Device::shared(WARP).unwrap();
    let grey = LayerFilter::ColorCorrection(ColorCorrection {
        saturation: 0.0,
        ..ColorCorrection::default()
    });
    let chains = [vec![grey], Vec::new()];
    let filters = SharedDeviceFilterer::new(WARP);
    let draw = |filterer: &dyn SceneFilterer, sources: &[VideoFrame]| {
        let (scene, frames) = filterer
            .filter_scene(&scene(&[0, 1]), &chains, sources)
            .unwrap();
        renderer().render(&scene, &frames, 16, 8).unwrap()
    };
    let expected = draw(&CpuSceneFilterer::new(), &[on_the_cpu(40), on_the_cpu(90)]);
    let captured = [on_the_card(&device, 40), on_the_cpu(90)];
    assert_close(&draw(&filters, &captured), &expected);
    // Without a capture nothing goes through the card.
    assert_close(
        &draw(&filters, &[on_the_cpu(40), on_the_cpu(90)]),
        &expected,
    );
}

#[test]
fn the_card_is_given_back_once_no_scene_needs_it() {
    let device = D3d11Device::shared(WARP).unwrap();
    let grey = LayerFilter::ColorCorrection(ColorCorrection {
        saturation: 0.0,
        ..ColorCorrection::default()
    });
    let chains = [vec![grey], Vec::new()];
    let kept_for = std::time::Duration::from_secs(2);
    let filters = SharedDeviceFilterer::keeping(WARP, kept_for);
    let draw = |sources: &[VideoFrame]| {
        filters
            .filter_scene(&scene(&[0, 1]), &chains, sources)
            .unwrap();
    };
    let cpu = [on_the_cpu(40), on_the_cpu(90)];
    draw(&cpu);
    assert!(!filters.holds_the_card(), "nothing needed it");
    draw(&[on_the_card(&device, 40), on_the_cpu(90)]);
    assert!(filters.holds_the_card());
    // The capture is gone and a filter is still drawn: kept a moment for
    // a capture that opens again, then given back.
    draw(&cpu);
    assert!(filters.holds_the_card());
    std::thread::sleep(kept_for);
    draw(&cpu);
    assert!(!filters.holds_the_card());
}

#[test]
fn without_the_card_a_capture_is_read_back_and_a_lost_one_left_out() {
    let device = D3d11Device::shared(WARP).unwrap();
    // As after a loss: a texture of a device that is not the shared one.
    let gone = D3d11Device::create(WARP).unwrap();
    let cpu = CpuPreviewRenderer::new();
    let fallback = ReadBackPreviewRenderer::new(WARP);
    let sources = [on_the_card(&device, 40), on_the_cpu(90)];
    assert_eq!(
        fallback.render(&scene(&[0, 1]), &sources, 16, 8).unwrap(),
        cpu.render(&scene(&[0, 1]), &[on_the_cpu(40), on_the_cpu(90)], 16, 8)
            .unwrap()
    );
    let sources = [on_the_card(&gone, 40), on_the_cpu(90)];
    let left = cpu
        .render(&scene(&[1]), &[on_the_cpu(40), on_the_cpu(90)], 16, 8)
        .unwrap();
    assert_eq!(
        fallback.render(&scene(&[0, 1]), &sources, 16, 8).unwrap(),
        left
    );
    // The preview says nothing worse of it: the same picture, drawn by its
    // fallback.
    let preview = renderer();
    assert_eq!(
        preview.render(&scene(&[0, 1]), &sources, 16, 8).unwrap(),
        left
    );
    assert_eq!(preview.stats().fallback_frames, 1);
}
