//! Layers over both scenes of a fade or a wipe give the picture of those
//! layers over the mix of both scenes (ADR-0464), whatever their opacity
//! and their blend mode: every blend mode is an affine function of what lies
//! under the layer. On the CPU reference, and on Direct3D 11 over WARP.
//!
//! Tolerance, stated before measuring: both pictures are rounded once from
//! sixteen bits or more, so |Δ| ≤ 1 on every sample.

use std::sync::Arc;

use openrecord_application::ports::compositor::{
    BlendMode, CanvasFormat, ProgramTransition, TransitionComposer,
};
use openrecord_compositor::{CpuSceneCompositor, Layer, Rect, Scene};
use openrecord_domain::studio::Transition;
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

const CANVAS: CanvasFormat = CanvasFormat {
    width: 64,
    height: 36,
    pixel_format: PixelFormat::Nv12,
    color_space: ColorSpace::BT709_SDR,
};

/// The backgrounds of both scenes, and their mean.
const FROM: [u8; 3] = [20, 100, 160];
const TO: [u8; 3] = [140, 60, 40];
const MEAN: [u8; 3] = [80, 80, 100];

/// A ramp of alpha over a colour that keeps every sum under white.
fn ramp() -> VideoFrame {
    let pixels = (0..16_u8).flat_map(|_| (0..16_u8).flat_map(|x| [50, 60, 40, x * 17]));
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: 16,
        height: 16,
        stride: 64,
        data: Arc::from(pixels.collect::<Vec<u8>>().into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::new(0, 1_000),
    }
}

/// Two layers over `background`, one over the other.
fn layered(background: [u8; 3], blend: BlendMode) -> Scene {
    let mut back = Layer::new(0, Rect::new(4.0, 2.0, 40.0, 30.0));
    back.opacity = 0.7;
    let mut front = Layer::new(0, Rect::new(20.0, 10.0, 40.0, 24.0));
    front.blend = blend;
    Scene {
        background,
        layers: vec![back, front],
    }
}

/// The largest difference between the layers over both scenes, mixed half
/// way, and the layers over the mix.
fn difference(
    composer: &mut dyn TransitionComposer,
    blend: BlendMode,
    read: &dyn Fn(&VideoFrame) -> Vec<u8>,
) -> u8 {
    let sources = [ramp()];
    let half = Timestamp::new(500, 1_000);
    let (from, to) = (layered(FROM, blend), layered(TO, blend));
    let frame = ProgramTransition {
        from: &from,
        to: &to,
        transition: Transition::fade(1_000).unwrap(),
        start: Timestamp::new(0, 1_000),
    };
    let mixed = composer.compose_transition(&frame, &sources, half).unwrap();
    let over = layered(MEAN, blend);
    let over = composer.compose(&over, &sources, half).unwrap();
    let (mixed, over) = (read(&mixed), read(&over));
    assert_eq!(mixed.len(), over.len());
    // Something is drawn at all.
    assert_ne!(over.iter().min(), over.iter().max());
    let differences = mixed.iter().zip(&over).map(|(a, b)| a.abs_diff(*b));
    differences.max().unwrap()
}

const BLENDS: [BlendMode; 4] = [
    BlendMode::Normal,
    BlendMode::Additive,
    BlendMode::Multiply,
    BlendMode::Screen,
];

#[test]
fn on_the_cpu_the_layers_are_not_blended_twice() {
    let mut composer = CpuSceneCompositor::new(CANVAS).unwrap();
    for blend in BLENDS {
        let worst = difference(&mut composer, blend, &|frame| match frame {
            VideoFrame::Cpu { data, .. } => data.to_vec(),
            VideoFrame::Gpu { .. } => panic!("a CPU frame"),
        });
        assert!(worst <= 1, "{blend:?}: {worst}");
    }
}

#[cfg(windows)]
#[test]
fn on_the_card_the_layers_are_not_blended_twice() {
    use openrecord_compositor::D3d11Compositor;
    use openrecord_gpu::d3d11::{read_texture, AdapterPreference, D3d11Device, PooledTexture};

    let device = D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
    let mut composer = D3d11Compositor::new(Arc::clone(&device), CANVAS).unwrap();
    for blend in BLENDS {
        let worst = difference(&mut composer, blend, &|frame| {
            let VideoFrame::Gpu { handle, .. } = frame else {
                panic!("a texture");
            };
            let texture = PooledTexture::from_handle(handle, &device).expect("of the device");
            let image = read_texture(&device.lock_context(), texture.texture()).expect("read");
            (0..CANVAS.height * 3 / 2)
                .flat_map(|row| image.row(row).to_vec())
                .collect()
        });
        assert!(worst <= 1, "{blend:?}: {worst}");
    }
}
