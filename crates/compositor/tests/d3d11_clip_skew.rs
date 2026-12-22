//! Layers cut by nested scenes and layers that lean, on the Direct3D 11
//! compositor and preview against their CPU counterparts (ADR-0284). On
//! WARP only.
//!
//! Both sides decide what a layer covers from the same `f32` numbers in
//! the same order, so the frames match within one code everywhere, edges
//! included.

#![cfg(windows)]

use std::sync::Arc;

use openrecord_application::ports::compositor::CanvasFormat;
use openrecord_application::ports::program::PreviewRenderer;
use openrecord_compositor::{
    ClipEdge, CpuPreviewRenderer, CpuSceneCompositor, D3d11Compositor, D3d11PreviewRenderer, Layer,
    LayerClip, Rect, Scene,
};
use openrecord_gpu::d3d11::{read_texture, AdapterPreference, D3d11Device, PooledTexture};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

const WIDTH: u32 = 96;
const HEIGHT: u32 = 64;

fn canvas() -> CanvasFormat {
    CanvasFormat {
        width: WIDTH,
        height: HEIGHT,
        pixel_format: PixelFormat::Nv12,
        color_space: ColorSpace::BT709_SDR,
    }
}

/// A CPU BGRA frame where every pixel differs from its neighbours, so a
/// tap read from the wrong side shows.
fn hashed(width: u32, height: u32) -> VideoFrame {
    let mut data = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        for x in 0..width {
            let value = (x.wrapping_mul(7) ^ y.wrapping_mul(13)).wrapping_mul(2_654_435_761);
            let [red, green, blue, _] = value.to_le_bytes();
            data.extend_from_slice(&[blue, green, red, 255]);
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

/// The Y, Cb and Cr planes of an NV12 frame, read back from `device`
/// when it is a texture.
fn planes(device: &D3d11Device, frame: &VideoFrame) -> [Vec<u8>; 3] {
    let (luma, chroma): (Vec<u8>, Vec<u8>) = match frame {
        VideoFrame::Cpu { data, .. } => {
            let luma = (WIDTH * HEIGHT) as usize;
            (data[..luma].to_vec(), data[luma..luma * 3 / 2].to_vec())
        }
        VideoFrame::Gpu { handle, .. } => {
            let texture = PooledTexture::from_handle(handle, device).expect("texture of device");
            let image = read_texture(&device.lock_context(), texture.texture()).expect("readback");
            let luma = (0..HEIGHT).flat_map(|y| image.row(y).to_vec()).collect();
            let chroma = (HEIGHT..HEIGHT + HEIGHT / 2)
                .flat_map(|y| image.row(y).to_vec())
                .collect();
            (luma, chroma)
        }
    };
    let cb = chroma.iter().step_by(2).copied().collect();
    let cr = chroma.iter().skip(1).step_by(2).copied().collect();
    [luma, cb, cr]
}

/// The clip that keeps what is right of `left` and above the line through
/// (0, 50) falling 20 degrees to the right.
fn clip(left: f32) -> LayerClip {
    let (sin, cos) = 20.0_f32.to_radians().sin_cos();
    let mut clip = LayerClip::default();
    for edge in [
        ClipEdge {
            normal: [1.0, 0.0],
            offset: left,
        },
        ClipEdge {
            normal: [sin, -cos],
            offset: -cos * 50.0,
        },
    ] {
        assert!(clip.push(edge));
    }
    clip
}

/// A layer 1:1 and one shrunk, cut; one leaning; one leaning, turned,
/// mirrored and cut.
fn scene() -> Scene {
    Scene {
        background: [20, 40, 60],
        layers: vec![
            Layer {
                clip: clip(10.25),
                ..Layer::new(0, Rect::new(2.0, 4.0, 40.0, 30.0))
            },
            Layer {
                clip: clip(50.0),
                ..Layer::new(1, Rect::new(40.0, 4.0, 50.0, 30.0))
            },
            Layer {
                skew: 0.6,
                ..Layer::new(0, Rect::new(10.0, 36.0, 30.0, 24.0))
            },
            Layer {
                skew: -0.35,
                rotation_degrees: 25.0,
                mirrored: true,
                clip: clip(56.0),
                ..Layer::new(1, Rect::new(50.0, 26.0, 40.0, 34.0))
            },
        ],
    }
}

#[test]
fn cut_and_leaning_layers_match_the_cpu_compositor() {
    let device = D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
    let mut gpu = D3d11Compositor::new(Arc::clone(&device), canvas()).expect("GPU compositor");
    let cpu = CpuSceneCompositor::new(canvas()).expect("CPU compositor");
    let sources = [hashed(40, 30), hashed(200, 120)];
    let pts = Timestamp::new(1, 60);
    let compose = |gpu: &mut D3d11Compositor, scene: &Scene| {
        planes(&device, &gpu.compose(scene, &sources, pts).expect("frame"))
    };
    let drawn = compose(&mut gpu, &scene());
    let wanted = planes(
        &device,
        &cpu.compose(&scene(), &sources, pts).expect("CPU frame"),
    );
    for (plane, (got, want)) in ["Y", "Cb", "Cr"].iter().zip(drawn.iter().zip(&wanted)) {
        for (index, (got, want)) in got.iter().zip(want).enumerate() {
            assert!(
                got.abs_diff(*want) <= 1,
                "{plane} sample {index} is {got} on the GPU and {want} on the CPU"
            );
        }
    }
    // The clips and the lean do change the picture.
    let plain = Scene {
        layers: scene()
            .layers
            .into_iter()
            .map(|layer| Layer {
                clip: LayerClip::default(),
                skew: 0.0,
                ..layer
            })
            .collect(),
        ..scene()
    };
    assert_ne!(compose(&mut gpu, &plain), drawn);
}

#[test]
fn cut_and_leaning_layers_match_the_cpu_preview() {
    let device = D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
    let gpu = D3d11PreviewRenderer::new(device).expect("GPU preview");
    // Sources drawn 1:1, which both previews sample alike.
    let sources = [hashed(40, 30), hashed(50, 30)];
    let mut scene = scene();
    scene.layers.truncate(2);
    let drawn = gpu
        .render(&scene, &sources, WIDTH, HEIGHT)
        .expect("GPU rows");
    let wanted = CpuPreviewRenderer::new()
        .render(&scene, &sources, WIDTH, HEIGHT)
        .expect("CPU rows");
    for (index, (got, want)) in drawn.iter().zip(&wanted).enumerate() {
        assert!(got.abs_diff(*want) <= 1, "byte {index}: {got}, {want}");
    }
}
