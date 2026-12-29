//! What the program compositor redoes for a source that did not change, on
//! WARP: a still image, a text and a mask image are uploaded once, and a
//! filtered CPU source is filtered once, however many frames are drawn.
//! The pictures stay those of a compositor that kept nothing.

#![cfg(windows)]

use std::sync::Arc;

use openrecord_application::ports::compositor::{CanvasFormat, Layer, LayerFilter, Rect, Scene};
use openrecord_compositor::{D3d11Compositor, TransitionKind};
use openrecord_domain::scene::{ChromaKey, MaskChannel};
use openrecord_gpu::d3d11::{
    read_texture, upload_image, AdapterPreference, D3d11Device, PooledTexture,
};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

fn warp() -> Arc<D3d11Device> {
    D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows")
}

fn compositor(device: &Arc<D3d11Device>) -> D3d11Compositor {
    let canvas = CanvasFormat {
        width: 64,
        height: 36,
        pixel_format: PixelFormat::Nv12,
        color_space: ColorSpace::BT709_SDR,
    };
    D3d11Compositor::new(Arc::clone(device), canvas).expect("compositor")
}

/// A frame of `size` whose pixels depend on `seed`, in a buffer of its
/// own.
fn picture(size: (u32, u32), seed: u32) -> VideoFrame {
    let data: Vec<u8> = (0..size.0 * size.1)
        .flat_map(|i| {
            let [b, g, r, _] = (i + seed * 977).wrapping_mul(2_654_435_761).to_le_bytes();
            [b, g, r, 255]
        })
        .collect();
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: size.0,
        height: size.1,
        stride: size.0 * 4,
        data: Arc::from(data.into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    }
}

/// Every source over the canvas, side by side.
fn scene(sources: &[usize]) -> Scene {
    let mut left = 0.0;
    let layers = sources.iter().map(|&source| {
        left += 16.0;
        Layer::new(source, Rect::new(left - 16.0, 2.0, 15.0, 30.0))
    });
    Scene {
        background: [10, 20, 30],
        layers: layers.collect(),
    }
}

fn pts(frame: u32) -> Timestamp {
    Timestamp::new(i64::from(frame), 60)
}

/// The NV12 bytes of a frame of `device`, without the row padding.
fn pixels(device: &D3d11Device, frame: &VideoFrame) -> Vec<u8> {
    let VideoFrame::Gpu { handle, .. } = frame else {
        panic!("a GPU frame");
    };
    let texture = PooledTexture::from_handle(handle, device).expect("of this device");
    let image = read_texture(&device.lock_context(), texture.texture()).expect("read back");
    (0..image.height * 3 / 2)
        .flat_map(|y| image.row(y).to_vec())
        .collect()
}

#[test]
fn a_still_source_is_uploaded_once_and_a_live_one_once_a_frame() {
    let device = warp();
    let mut kept = compositor(&device);
    let still = picture((40, 30), 1);
    let scene = scene(&[0, 1, 0]);
    let before = device.transfers();
    let mut last = None;
    for frame in 0..10 {
        // The live source lies before or after the still one in turn, as
        // the inputs of a scene come in any order.
        let sources = [picture((40, 30), 2 + frame), still.clone()];
        let (scene, sources) = if frame % 2 == 0 {
            (scene.clone(), sources.to_vec())
        } else {
            let [live, still] = sources;
            let mut swapped = scene.clone();
            for layer in &mut swapped.layers {
                layer.source = 1 - layer.source;
            }
            (swapped, vec![still, live])
        };
        let drawn = kept.compose(&scene, &sources, pts(frame)).expect("a frame");
        last = Some((scene, sources, drawn));
    }
    let run = device.transfers().since(&before);
    assert_eq!(run.uploads, 10 + 1, "{run:?}");

    let (scene, sources, drawn) = last.expect("ten frames");
    let fresh = compositor(&device)
        .compose(&scene, &sources, pts(9))
        .expect("a frame");
    assert_eq!(pixels(&device, &drawn), pixels(&device, &fresh));
}

#[test]
fn both_scenes_of_a_fade_keep_their_stills() {
    let device = warp();
    let mut kept = compositor(&device);
    // The same size, so that one could take the other's texture.
    let sources = [
        picture((40, 30), 1),
        picture((40, 30), 2),
        picture((40, 30), 3),
    ];
    let (from, to) = (scene(&[0, 1]), scene(&[2, 0]));
    let before = device.transfers();
    let mut last = None;
    for frame in 0..6 {
        #[allow(clippy::cast_precision_loss)] // below six
        let progress = (frame + 1) as f32 / 8.0;
        last = Some(
            kept.compose_transition(
                TransitionKind::Fade,
                progress,
                &from,
                &to,
                &sources,
                pts(frame),
            )
            .expect("a frame"),
        );
    }
    let run = device.transfers().since(&before);
    assert_eq!(run.uploads, 3, "{run:?}");
    let fresh = compositor(&device)
        .compose_transition(
            TransitionKind::Fade,
            6.0 / 8.0,
            &from,
            &to,
            &sources,
            pts(5),
        )
        .expect("a frame");
    assert_eq!(
        pixels(&device, &last.expect("six frames")),
        pixels(&device, &fresh)
    );
}

fn key() -> LayerFilter {
    LayerFilter::ChromaKey(ChromaKey::default())
}

fn mask(source: usize) -> LayerFilter {
    LayerFilter::ImageMask {
        mask: source,
        channel: MaskChannel::Luma,
        invert: false,
    }
}

fn buffer(frame: &VideoFrame) -> &Arc<[u8]> {
    let VideoFrame::Cpu { data, .. } = frame else {
        panic!("a CPU frame");
    };
    data
}

#[test]
fn a_cpu_source_is_filtered_again_only_when_it_changes() {
    let device = warp();
    let mut kept = compositor(&device);
    let (camera, image) = (picture((40, 30), 1), picture((8, 8), 2));
    let scene = scene(&[0]);
    let chains = [vec![key(), mask(1)]];
    let sources = [camera, image.clone()];
    let (_, first) = kept.filter_scene(&scene, &chains, &sources).expect("drawn");
    // The next slot of the canvas: the camera has no new frame.
    let again = [sources[0].with_pts(pts(1)), image.clone()];
    let (_, second) = kept.filter_scene(&scene, &chains, &again).expect("drawn");
    assert!(Arc::ptr_eq(buffer(&first[2]), buffer(&second[2])));
    assert_eq!(second[2].pts(), pts(1));

    let next = [picture((40, 30), 5), image];
    let (_, third) = kept.filter_scene(&scene, &chains, &next).expect("drawn");
    let (_, fresh) = compositor(&device)
        .filter_scene(&scene, &chains, &next)
        .expect("drawn");
    assert_ne!(buffer(&third[2]), buffer(&second[2]));
    assert_eq!(buffer(&third[2]), buffer(&fresh[2]));
}

#[test]
fn the_mask_images_of_captures_are_uploaded_once() {
    let device = warp();
    let mut kept = compositor(&device);
    let VideoFrame::Cpu { data, .. } = picture((40, 30), 1) else {
        unreachable!("a CPU frame");
    };
    let texture = upload_image(
        &device.lock_context(),
        40,
        30,
        PixelFormat::Bgra8,
        &data,
        160,
    )
    .expect("upload");
    let capture = VideoFrame::Gpu {
        format: PixelFormat::Bgra8,
        width: 40,
        height: 30,
        handle: texture.into_handle(),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    };
    let sources = [capture, picture((8, 8), 2), picture((8, 8), 3)];
    let scene = scene(&[0, 0]);
    let chains = [vec![mask(1)], vec![key(), mask(2)]];
    let before = device.transfers();
    let mut last = None;
    for frame in 0..5 {
        last = Some(
            kept.compose_filtered(&scene, &chains, &sources, pts(frame))
                .expect("a frame"),
        );
    }
    let run = device.transfers().since(&before);
    assert_eq!(run.uploads, 2, "{run:?}");
    let fresh = compositor(&device)
        .compose_filtered(&scene, &chains, &sources, pts(4))
        .expect("a frame");
    assert_eq!(
        pixels(&device, &last.expect("five frames")),
        pixels(&device, &fresh)
    );

    // Unused for 120 scenes, a mask is let go: used again, it is uploaded.
    let plain = [vec![key()], vec![key()]];
    for frame in 5..126 {
        kept.compose_filtered(&scene, &plain, &sources, pts(frame))
            .expect("a frame");
    }
    let before = device.transfers();
    kept.compose_filtered(&scene, &chains, &sources, pts(126))
        .expect("a frame");
    assert_eq!(device.transfers().since(&before).uploads, 2);
}
