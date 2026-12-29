//! The canvases a Direct3D 11 compositor holds, on WARP: those of a fit
//! only once it fits, and those of a transition only while one is drawn.
//! What it draws is the same either way.

#![cfg(windows)]

use std::sync::Arc;

use openrecord_application::ports::compositor::{CanvasFormat, FrameConverter};
use openrecord_compositor::{D3d11Compositor, Layer, Rect, Scene, TransitionKind};
use openrecord_gpu::d3d11::{
    read_texture, upload_image, AdapterPreference, D3d11Device, PooledTexture,
};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

const PTS: Timestamp = Timestamp::from_nanos(0);

fn picture(device: &Arc<D3d11Device>, salt: u8) -> VideoFrame {
    let data: Vec<u8> = (0..64_u8 * 2).map(|i| i.wrapping_mul(salt)).collect();
    let texture = upload_image(&device.lock_context(), 8, 4, PixelFormat::Bgra8, &data, 32)
        .expect("an upload");
    VideoFrame::Gpu {
        format: PixelFormat::Bgra8,
        width: 8,
        height: 4,
        handle: texture.into_handle(),
        color_space: ColorSpace::SRGB,
        pts: PTS,
    }
}

fn pixels(device: &Arc<D3d11Device>, frame: &VideoFrame) -> Vec<u8> {
    let VideoFrame::Gpu { handle, .. } = frame else {
        panic!("a GPU frame");
    };
    let texture = PooledTexture::from_handle(handle, device).unwrap();
    read_texture(&device.lock_context(), texture.texture())
        .unwrap()
        .data
}

fn holds(compositor: &D3d11Compositor, canvas: &str) -> bool {
    let state = format!("{compositor:?}");
    assert!(state.contains(&format!("{canvas}: ")), "{state}");
    state.contains(&format!("{canvas}: true"))
}

#[test]
fn canvases_are_held_only_by_what_draws_on_them() {
    let device = D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
    let canvas = CanvasFormat {
        width: 32,
        height: 18,
        pixel_format: PixelFormat::Nv12,
        color_space: ColorSpace::BT709_SDR,
    };
    let make = || D3d11Compositor::new(Arc::clone(&device), canvas).unwrap();
    let sources = [picture(&device, 3), picture(&device, 7)];
    let scene = |source| Scene {
        background: [10, 20, 30],
        layers: vec![Layer::new(source, Rect::new(2.0, 1.0, 20.0, 12.0))],
    };
    let mut compositor = make();
    let fade = |compositor: &mut D3d11Compositor| {
        let mixed = compositor
            .compose_transition(
                TransitionKind::Fade,
                0.5,
                &scene(0),
                &scene(1),
                &sources,
                PTS,
            )
            .unwrap();
        pixels(&device, &mixed)
    };

    let before = compositor.compose(&scene(1), &sources, PTS).unwrap();
    let before = pixels(&device, &before);
    assert!(!holds(&compositor, "fit_canvas"));
    assert!(!holds(&compositor, "transition_canvases"));

    let mixed = fade(&mut compositor);
    assert!(holds(&compositor, "transition_canvases"));
    assert_ne!(mixed, before);

    // The first picture after it.
    let after = compositor.compose(&scene(1), &sources, PTS).unwrap();
    assert!(!holds(&compositor, "transition_canvases"));
    assert_eq!(pixels(&device, &after), before);
    // And another transition.
    assert_eq!(fade(&mut compositor), mixed);

    let fitted = compositor.convert(&sources[0]).unwrap();
    assert!(holds(&compositor, "fit_canvas"));
    let alone = make().convert(&sources[0]).unwrap();
    assert_eq!(pixels(&device, &fitted), pixels(&device, &alone));
}
