//! A layer shrunk past the area filter's limit in the program (ADR-0017):
//! the Direct3D 11 compositor samples it bilinear, as the preview does,
//! and the frame is composed. On WARP only.

#![cfg(windows)]

use std::sync::Arc;

use openrecord_application::ports::compositor::CanvasFormat;
use openrecord_compositor::{D3d11Compositor, Layer, Rect, Scene};
use openrecord_gpu::d3d11::{read_texture, AdapterPreference, D3d11Device, PooledTexture};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

/// A `width` x `height` BGRA frame of one gray.
fn gray(width: u32, height: u32, level: u8) -> VideoFrame {
    let data = [level, level, level, 255].repeat(width as usize * height as usize);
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
fn a_layer_shrunk_to_two_pixels_does_not_refuse_the_frame() {
    let device = D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
    let canvas = CanvasFormat {
        width: 64,
        height: 36,
        pixel_format: PixelFormat::Nv12,
        color_space: ColorSpace::BT709_SDR,
    };
    let mut compositor = D3d11Compositor::new(Arc::clone(&device), canvas).expect("compositor");
    // 1920 x 1080 texels of the display under each pixel of its layer.
    let sources = [gray(16, 9, 255), gray(3840, 2160, 128)];
    let scene = Scene {
        background: [0, 0, 0],
        layers: vec![
            Layer::new(0, Rect::new(32.0, 0.0, 32.0, 36.0)),
            Layer::new(1, Rect::new(0.0, 0.0, 2.0, 2.0)),
        ],
    };
    let frame = compositor
        .compose(&scene, &sources, Timestamp::new(0, 60))
        .expect("the frame is composed");
    let VideoFrame::Gpu { handle, .. } = &frame else {
        panic!("a GPU frame");
    };
    let texture = PooledTexture::from_handle(handle, &device).expect("a texture of the device");
    let nv12 = read_texture(&device.lock_context(), texture.texture()).expect("read back");
    let luma = nv12.row(0);
    // Limited-range luma: 128 gives 126, white 235, black 16.
    assert_eq!(luma[0], 126, "the shrunk layer");
    assert_eq!(luma[10], 16, "the background");
    assert_eq!(luma[48], 235, "the other layer");
}
