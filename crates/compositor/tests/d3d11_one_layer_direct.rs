//! A scene of one layer is converted with no canvas (ADR-0472), to the bytes
//! the canvas gives: the same scene with a second layer that shows nothing
//! goes through the canvas, and the two pictures are compared, on WARP and on
//! the default hardware adapter. The preview does the same at any scale.

#![cfg(windows)]

use std::sync::Arc;

use openrecord_application::ports::compositor::{BlendMode, CanvasFormat};
use openrecord_application::ports::program::PreviewRenderer;
use openrecord_compositor::{
    ClipEdge, Crop, D3d11Compositor, D3d11PreviewRenderer, Layer, LayerClip, Rect, Scene,
};
use openrecord_domain::scene::ScaleFilter;
use openrecord_gpu::d3d11::{
    read_texture, upload_image, AdapterPreference, D3d11Device, PooledTexture,
};
use openrecord_media_core::{
    ColorRange, ColorSpace, MatrixCoefficients, PixelFormat, Timestamp, VideoFrame,
};

const PTS: Timestamp = Timestamp::from_nanos(0);

/// WARP always; the default hardware adapter when it can be created.
fn devices() -> Vec<Arc<D3d11Device>> {
    let mut devices =
        vec![D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows")];
    match D3d11Device::create(AdapterPreference::Default) {
        Ok(device) => devices.push(device),
        Err(error) => println!("no hardware device ({error}): hardware variant skipped"),
    }
    devices
}

/// A picture whose every byte differs from its neighbours, alpha included.
fn picture(device: &Arc<D3d11Device>, width: u32, height: u32, salt: u32) -> VideoFrame {
    let data: Vec<u8> = (0..width * height * 4)
        .map(|i| u8::try_from(i.wrapping_mul(salt).wrapping_add(i / 7) % 256).unwrap())
        .collect();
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

fn pixels(device: &Arc<D3d11Device>, frame: &VideoFrame) -> Vec<u8> {
    let VideoFrame::Gpu { handle, .. } = frame else {
        panic!("a GPU frame");
    };
    let texture = PooledTexture::from_handle(handle, device).unwrap();
    read_texture(&device.lock_context(), texture.texture())
        .unwrap()
        .data
}

fn holds_a_canvas(compositor: &D3d11Compositor) -> bool {
    let state = format!("{compositor:?}");
    assert!(state.contains("scene_canvas: "), "{state}");
    state.contains("scene_canvas: true")
}

/// The layers that go with no canvas, by name.
fn direct_layers() -> Vec<(&'static str, Layer)> {
    let at = |x, y, width, height| Layer::new(0, Rect::new(x, y, width, height));
    vec![
        ("at its own size", at(4.0, 2.0, 16.0, 8.0)),
        ("over the whole canvas", at(0.0, 0.0, 32.0, 18.0)),
        ("between pixels", at(3.25, 1.5, 16.0, 8.0)),
        (
            "half seen through and turned",
            Layer {
                opacity: 0.6,
                rotation_degrees: 17.0,
                ..at(6.0, 3.0, 20.0, 11.0)
            },
        ),
        (
            "mirrored and past the edge",
            Layer {
                mirrored: true,
                ..at(-7.0, -3.0, 24.0, 12.0)
            },
        ),
        (
            "leaning",
            Layer {
                skew: 0.3,
                ..at(5.0, 4.0, 18.0, 9.0)
            },
        ),
        (
            "a part of it",
            Layer {
                crop: Some(Crop {
                    x: 3,
                    y: 1,
                    width: 9,
                    height: 5,
                }),
                ..at(4.0, 3.0, 18.0, 10.0)
            },
        ),
        (
            "cut along two lines",
            Layer {
                clip: cut(),
                ..at(2.0, 1.0, 24.0, 12.0)
            },
        ),
        (
            "nearest texel",
            Layer {
                scale_filter: ScaleFilter::Nearest,
                rotation_degrees: -8.0,
                ..at(3.0, 2.0, 22.0, 11.0)
            },
        ),
        (
            "bicubic",
            Layer {
                scale_filter: ScaleFilter::Bicubic,
                opacity: 0.8,
                ..at(1.5, 2.5, 27.0, 13.0)
            },
        ),
    ]
}

/// What is right of x = 9 and above a line falling to the right.
fn cut() -> LayerClip {
    let (sin, cos) = 20.0_f32.to_radians().sin_cos();
    let mut clip = LayerClip::default();
    for edge in [
        ClipEdge {
            normal: [1.0, 0.0],
            offset: 9.0,
        },
        ClipEdge {
            normal: [sin, -cos],
            offset: -cos * 9.0,
        },
    ] {
        assert!(clip.push(edge));
    }
    clip
}

#[test]
fn one_layer_alone_gives_the_bytes_of_the_canvas() {
    for color_space in [
        ColorSpace::BT709_SDR,
        ColorSpace {
            matrix: MatrixCoefficients::Bt601,
            range: ColorRange::Full,
            ..ColorSpace::BT709_SDR
        },
    ] {
        one_layer_alone_in(color_space);
    }
}

fn one_layer_alone_in(color_space: ColorSpace) {
    let canvas = CanvasFormat {
        width: 32,
        height: 18,
        pixel_format: PixelFormat::Nv12,
        color_space,
    };
    for device in devices() {
        let adapter = device.adapter().description.clone();
        let sources = [picture(&device, 16, 8, 37), picture(&device, 8, 4, 11)];
        // Shows nothing, and keeps the scene on the canvas.
        let unseen = Layer {
            opacity: 0.0,
            ..Layer::new(1, Rect::new(1.0, 1.0, 8.0, 4.0))
        };
        for (name, layer) in direct_layers() {
            let alone = Scene {
                background: [200, 30, 90],
                layers: vec![layer],
            };
            let on_canvas = Scene {
                background: alone.background,
                layers: vec![layer, unseen],
            };
            let mut compositor = D3d11Compositor::new(Arc::clone(&device), canvas).unwrap();
            let direct = compositor.compose(&alone, &sources, PTS).unwrap();
            assert!(!holds_a_canvas(&compositor), "{name} on {adapter}");
            let direct = pixels(&device, &direct);
            let drawn = compositor.compose(&on_canvas, &sources, PTS).unwrap();
            assert!(holds_a_canvas(&compositor), "{name} on {adapter}");
            assert_eq!(direct, pixels(&device, &drawn), "{name} on {adapter}");
            // Back to one layer: the canvas is let go, the picture stays.
            let again = compositor.compose(&alone, &sources, PTS).unwrap();
            assert!(!holds_a_canvas(&compositor), "{name} on {adapter}");
            assert_eq!(direct, pixels(&device, &again), "{name} on {adapter}");
        }
    }
}

#[test]
fn a_shrunk_or_mixed_layer_keeps_its_canvas() {
    let canvas = CanvasFormat {
        width: 32,
        height: 18,
        pixel_format: PixelFormat::Nv12,
        color_space: ColorSpace::BT709_SDR,
    };
    let device = D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
    let sources = [picture(&device, 16, 8, 37)];
    let shrunk = Layer::new(0, Rect::new(2.0, 2.0, 15.0, 8.0));
    let added = Layer {
        blend: BlendMode::Additive,
        ..Layer::new(0, Rect::new(2.0, 2.0, 16.0, 8.0))
    };
    for (name, layer) in [("shrunk", shrunk), ("added", added)] {
        let scene = Scene {
            background: [1, 2, 3],
            layers: vec![layer],
        };
        let mut compositor = D3d11Compositor::new(Arc::clone(&device), canvas).unwrap();
        compositor.compose(&scene, &sources, PTS).unwrap();
        assert!(holds_a_canvas(&compositor), "{name}");
    }
}

#[test]
fn the_preview_of_one_layer_gives_the_rows_of_the_canvas() {
    let (width, height) = (32, 18);
    for device in devices() {
        let adapter = device.adapter().description.clone();
        let sources = [picture(&device, 16, 8, 37), picture(&device, 8, 4, 11)];
        let unseen = Layer {
            opacity: 0.0,
            ..Layer::new(1, Rect::new(1.0, 1.0, 8.0, 4.0))
        };
        let mut layers = direct_layers();
        // The preview is smaller than what it shows, most of the time.
        layers.push(("shrunk", Layer::new(0, Rect::new(2.5, 2.0, 11.0, 5.0))));
        for (name, layer) in layers {
            let alone = Scene {
                background: [200, 30, 90],
                layers: vec![layer],
            };
            let on_canvas = Scene {
                background: alone.background,
                layers: vec![layer, unseen],
            };
            let renderer = D3d11PreviewRenderer::new(Arc::clone(&device)).expect("a renderer");
            let direct = renderer.render(&alone, &sources, width, height).unwrap();
            assert!(!renderer.holds_canvas(), "{name} on {adapter}");
            let drawn = renderer
                .render(&on_canvas, &sources, width, height)
                .unwrap();
            assert!(renderer.holds_canvas(), "{name} on {adapter}");
            assert_eq!(direct, drawn, "{name} on {adapter}");
            let again = renderer.render(&alone, &sources, width, height).unwrap();
            assert!(!renderer.holds_canvas(), "{name} on {adapter}");
            assert_eq!(direct, again, "{name} on {adapter}");
        }
    }
}

#[test]
fn a_mixed_layer_keeps_the_canvas_of_the_preview() {
    let device = D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
    let sources = [picture(&device, 16, 8, 37)];
    let scene = Scene {
        background: [1, 2, 3],
        layers: vec![Layer {
            blend: BlendMode::Additive,
            ..Layer::new(0, Rect::new(2.0, 2.0, 16.0, 8.0))
        }],
    };
    let renderer = D3d11PreviewRenderer::new(Arc::clone(&device)).expect("a renderer");
    renderer.render(&scene, &sources, 32, 18).unwrap();
    assert!(renderer.holds_canvas());
}
