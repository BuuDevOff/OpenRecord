//! What the graphics card still holds after a scene changed, a source was
//! removed and an output stopped (ADR-0475): the textures alive on the
//! device are counted with `live_textures`, which lists a texture until
//! Direct3D destroys it, whoever still refers to it.

#![cfg(windows)]

use std::sync::Arc;

use openrecord_application::ports::compositor::CanvasFormat;
use openrecord_compositor::{D3d11Compositor, Layer, Rect, Scene};
use openrecord_gpu::d3d11::{
    live_textures, upload_image, AdapterPreference, D3d11Device, LiveTexture,
};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

const PTS: Timestamp = Timestamp::from_nanos(0);
const CANVAS: CanvasFormat = CanvasFormat {
    width: 64,
    height: 36,
    pixel_format: PixelFormat::Nv12,
    color_space: ColorSpace::BT709_SDR,
};

fn picture(device: &Arc<D3d11Device>, width: u32, height: u32) -> VideoFrame {
    let data = vec![0x80_u8; (width * height * 4) as usize];
    let texture = upload_image(
        &device.lock_context(),
        width,
        height,
        PixelFormat::Bgra8,
        &data,
        width * 4,
    )
    .expect("an upload");
    VideoFrame::Gpu {
        format: PixelFormat::Bgra8,
        width,
        height,
        handle: texture.into_handle(),
        color_space: ColorSpace::SRGB,
        pts: PTS,
    }
}

/// The video memory textures of `device` that are alive, once the commands
/// that let go of the others were sent.
fn alive(device: &Arc<D3d11Device>) -> Vec<LiveTexture> {
    device.lock_context().flush();
    live_textures()
        .into_iter()
        .filter(|texture| texture.device == device.id() && !texture.staging)
        .collect()
}

fn count(alive: &[LiveTexture], width: u32, height: u32, format: i32) -> usize {
    alive
        .iter()
        .filter(|texture| {
            (texture.width, texture.height, texture.format) == (width, height, format)
        })
        .count()
}

/// `DXGI_FORMAT_R32G32B32A32_FLOAT`, the canvas; `DXGI_FORMAT_NV12`, what is
/// encoded; `DXGI_FORMAT_B8G8R8A8_UNORM`, a source.
const FLOAT: i32 = 2;
const NV12: i32 = 103;
const BGRA: i32 = 87;

#[test]
fn nothing_of_a_scene_outlives_its_change_nor_an_output_its_stop() {
    let device = D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
    assert_eq!(alive(&device), []);

    let display = picture(&device, 64, 36);
    let logo = picture(&device, 16, 8);
    assert_eq!(alive(&device).len(), 2);

    let one = Scene {
        background: [0, 0, 0],
        layers: vec![Layer::new(0, Rect::new(0.0, 0.0, 64.0, 36.0))],
    };
    let two = Scene {
        background: [0, 0, 0],
        layers: vec![
            Layer::new(0, Rect::new(0.0, 0.0, 64.0, 36.0)),
            Layer::new(1, Rect::new(4.0, 4.0, 16.0, 8.0)),
        ],
    };
    let mut compositor = D3d11Compositor::new(Arc::clone(&device), CANVAS).unwrap();

    // One display that fills the picture: no canvas (ADR-0473), and one
    // picture to encode for as long as its frame is held.
    let frame = compositor
        .compose(&one, std::slice::from_ref(&display), PTS)
        .unwrap();
    let now = alive(&device);
    assert_eq!(count(&now, 64, 36, FLOAT), 0, "{now:#?}");
    assert_eq!(count(&now, 64, 36, NV12), 1, "{now:#?}");
    let with_one = now.len();

    // A second source: the canvas is made, and nothing else.
    let sources = [display.clone(), logo.clone()];
    drop(frame);
    let frame = compositor.compose(&two, &sources, PTS).unwrap();
    let now = alive(&device);
    assert_eq!(count(&now, 64, 36, FLOAT), 1, "{now:#?}");
    assert_eq!(now.len(), with_one + 1, "{now:#?}");

    // The source is removed and its last frame dropped: its texture and the
    // canvas go with it.
    drop((frame, sources, logo));
    let frame = compositor
        .compose(&one, std::slice::from_ref(&display), PTS)
        .unwrap();
    let now = alive(&device);
    assert_eq!(count(&now, 16, 8, BGRA), 0, "{now:#?}");
    assert_eq!(count(&now, 64, 36, FLOAT), 0, "{now:#?}");
    assert_eq!(now.len(), with_one - 1, "{now:#?}");

    // A hundred more frames, each dropped before the next: the pool of
    // pictures to encode does not grow.
    drop(frame);
    for _ in 0..100 {
        compositor
            .compose(&one, std::slice::from_ref(&display), PTS)
            .unwrap();
    }
    let now = alive(&device);
    assert_eq!(count(&now, 64, 36, NV12), 1, "{now:#?}");

    // The output stops: only the source, which the scene still shows, is
    // left; then nothing.
    drop(compositor);
    let now = alive(&device);
    assert_eq!(now.len(), 1, "{now:#?}");
    assert_eq!(count(&now, 64, 36, BGRA), 1, "{now:#?}");
    drop(display);
    assert_eq!(alive(&device), []);
}
