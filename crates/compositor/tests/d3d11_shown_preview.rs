//! The program preview shown from the graphics card (ADR-0474) against the
//! one read back: the same pixels.
//!
//! A frame kept on the card is presented to a swap chain the window shows,
//! and its rows are read only if someone asks for them. Three things are
//! held here, on WARP, which every Windows installation has, and on the
//! default hardware adapter when one can be created:
//!
//! - the rows of a frame shown are, byte for byte, those `render` reads
//!   back for the same scene;
//! - the surface holds those bytes too (alpha aside, which a surface that
//!   ignores alpha does not keep);
//! - the card keeps one picture, the latest: a frame read at once has its
//!   own pixels and keeps them, a frame read after later ones has theirs,
//!   and no texture is made for a frame.
//!
//! Inputs are synthetic.

#![cfg(windows)]

use std::sync::Arc;

use openrecord_application::ports::program::{PreviewRenderer, Rendered};
use openrecord_compositor::{D3d11PreviewRenderer, Layer, Rect, Scene};
use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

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

/// A CPU BGRA frame whose pixels depend on their place and on `seed`.
fn image(width: u32, height: u32, seed: u32) -> VideoFrame {
    let mut data = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        for x in 0..width {
            let v = (x.wrapping_mul(0x9E37_79B9) ^ y.wrapping_mul(0x85EB_CA6B))
                .wrapping_add(seed.wrapping_mul(0xC2B2_AE35));
            let [b, g, r, _] = (v ^ (v >> 15)).to_le_bytes();
            data.extend_from_slice(&[b, g, r, 255]);
        }
    }
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width,
        height,
        stride: width * 4,
        data: Arc::from(data.into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    }
}

/// Two layers over a colour: one drawn 1:1, one enlarged and turned.
fn scene() -> Scene {
    let mut turned = Layer::new(0, Rect::new(70.0, 20.0, 48.0, 40.0));
    turned.rotation_degrees = 30.0;
    Scene {
        background: [12, 80, 160],
        layers: vec![Layer::new(0, Rect::new(4.0, 6.0, 32.0, 24.0)), turned],
    }
}

/// The rows of a frame kept on the card.
fn kept(drawn: Rendered) -> Vec<u8> {
    match drawn {
        Rendered::Kept(rows) => {
            assert!(rows.surface().is_some(), "a frame shown names its surface");
            rows.to_vec()
        }
        Rendered::Rows(_) => panic!("the renderer read the frame back"),
    }
}

/// `rows` with every alpha byte at 255.
fn opaque(mut rows: Vec<u8>) -> Vec<u8> {
    for pixel in rows.as_chunks_mut::<4>().0 {
        pixel[3] = 255;
    }
    rows
}

#[test]
fn a_frame_shown_has_the_pixels_of_one_read_back() {
    for device in devices() {
        let name = device.adapter().description.clone();
        let renderer = D3d11PreviewRenderer::new(Arc::clone(&device)).expect("renderer");
        // An odd size too: its rows are shorter than the texture's pitch.
        for (width, height) in [(128, 72), (131, 77)] {
            let sources = [image(32, 24, 1)];
            let read = renderer
                .render(&scene(), &sources, width, height)
                .expect("read back");
            let shown = kept(
                renderer
                    .render_kept(&scene(), &sources, width, height)
                    .expect("shown"),
            );
            assert_eq!(read.len(), width as usize * height as usize * 4);
            assert!(
                shown == read,
                "{name} {width}x{height}: a frame shown differs from one read back"
            );
            // The same frame again: the first is then in the buffer that
            // is drawn to next, and can be read.
            kept(
                renderer
                    .render_kept(&scene(), &sources, width, height)
                    .expect("shown twice"),
            );
            let surface = renderer
                .surface_before_last()
                .expect("a surface")
                .expect("its buffer");
            assert!(
                opaque(surface) == opaque(read),
                "{name} {width}x{height}: the surface differs from the rows read back"
            );
        }
    }
}

#[test]
fn a_frame_read_at_once_is_its_own_and_one_read_late_is_the_latest() {
    for device in devices() {
        let name = device.adapter().description.clone();
        let renderer = D3d11PreviewRenderer::new(Arc::clone(&device)).expect("renderer");
        let (width, height) = (96, 54);
        let expected: Vec<Vec<u8>> = (0..3)
            .map(|seed| {
                renderer
                    .render(&scene(), &[image(32, 24, seed)], width, height)
                    .expect("read back")
            })
            .collect();
        assert_ne!(expected[0], expected[2], "the frames differ");
        let show = |seed: u32| match renderer
            .render_kept(&scene(), &[image(32, 24, seed)], width, height)
            .expect("shown")
        {
            Rendered::Kept(rows) => rows,
            Rendered::Rows(_) => panic!("the renderer read the frame back"),
        };
        // Read at once, as a screenshot reads the latest frame: its own
        // picture, which it keeps whatever is drawn afterwards.
        let first = show(0);
        assert!(
            first[..] == expected[0][..],
            "{name}: the frame read at once"
        );
        let second = show(1);
        let third = show(2);
        assert!(first[..] == expected[0][..], "{name}: a frame read changed");
        // Never read while it was the latest: the card has one picture.
        assert!(second[..] == expected[2][..], "{name}: a frame read late");
        assert!(third[..] == expected[2][..], "{name}: the latest frame");
    }
}

#[test]
fn no_texture_is_made_for_a_frame() {
    let device = D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
    let renderer = D3d11PreviewRenderer::new(device).expect("renderer");
    let sources = [image(32, 24, 7)];
    // Every frame is held while the next is drawn, as the preview holds
    // its latest.
    let mut held = Vec::new();
    for _ in 0..3 {
        held.push(
            renderer
                .render_kept(&scene(), &sources, 96, 54)
                .expect("shown"),
        );
    }
    let settled = renderer.stats().engine;
    for _ in 0..60 {
        held.push(
            renderer
                .render_kept(&scene(), &sources, 96, 54)
                .expect("shown"),
        );
    }
    let after = renderer.stats().engine;
    assert_eq!(after.allocations, settled.allocations);
    assert_eq!(after.shown, 63);
    assert_eq!(after.read, 0, "nothing was read back");
}
