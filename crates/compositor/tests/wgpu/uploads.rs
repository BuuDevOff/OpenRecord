//! Frames drawn again are not uploaded again.

use openrecord_application::ports::program::PreviewRenderer;
use openrecord_compositor::{Layer, Rect, Scene, TransitionKind, WgpuPreviewRenderer};
use openrecord_media_core::{Timestamp, VideoFrame};

use crate::common::{bytes, canvas, compositor, devices, f32_of, hash, image};

fn picture(seed: u32) -> VideoFrame {
    image(40, 30, move |x, y| hash(x + seed * 40, y))
}

/// The sources side by side, each a little lower than the one before.
fn scene(sources: &[usize]) -> Scene {
    let place = |(index, source): (u32, &usize)| {
        let at = f32_of(index);
        Layer::new(*source, Rect::new(at * 30.0, at * 4.0, 40.0, 30.0))
    };
    Scene {
        background: [10, 20, 30],
        layers: (0..).zip(sources).map(place).collect(),
    }
}

fn pts(frame: u32) -> Timestamp {
    Timestamp::new(i64::from(frame), 60)
}

#[test]
fn a_still_source_is_uploaded_once_and_a_live_one_once_a_frame() {
    let still = picture(1);
    for device in devices() {
        let mut kept = compositor(&device, canvas(128, 72));
        let before = device.transfers();
        for frame in 0..10 {
            // The live source lies before or after the still one in turn.
            let live = picture(2 + frame);
            let (scene, sources) = if frame % 2 == 0 {
                (scene(&[0, 1, 0]), [live, still.clone()])
            } else {
                (scene(&[1, 0, 1]), [still.clone(), live])
            };
            let drawn = kept.compose(&scene, &sources, pts(frame)).expect("drawn");
            let fresh = compositor(&device, canvas(128, 72))
                .compose(&scene, &sources, pts(frame))
                .expect("drawn");
            assert!(bytes(&drawn) == bytes(&fresh), "frame {frame}");
        }
        let run = device.transfers().since(&before);
        // The fresh compositors upload both sources of each frame.
        assert_eq!(run.uploads, (10 + 1) + 20, "{run:?}");
        assert_eq!(run.readbacks, 20, "{run:?}");
    }
}

#[test]
fn both_scenes_of_a_fade_keep_their_stills() {
    // The same size, so that one could take the other's texture.
    let sources = [picture(1), picture(2), picture(3)];
    let (from, to) = (scene(&[0, 1]), scene(&[2, 0]));
    for device in devices() {
        let mut kept = compositor(&device, canvas(128, 72));
        let before = device.transfers();
        for frame in 0..6 {
            let progress = f32_of(frame + 1) / 8.0;
            kept.compose_transition(
                TransitionKind::Fade,
                progress,
                &from,
                &to,
                &sources,
                pts(frame),
            )
            .expect("drawn");
        }
        let run = device.transfers().since(&before);
        assert_eq!(run.uploads, 3, "{run:?}");
    }
}

#[test]
fn the_preview_lets_go_what_it_no_longer_draws() {
    let (picture, color) = (image(8, 8, hash), image(4, 4, |_, _| [200, 10, 10, 255]));
    // The same source twice is uploaded once.
    let both = scene(&[0, 1, 1]);
    for device in devices() {
        let renderer = WgpuPreviewRenderer::new(device).expect("renderer");
        let counts = |renderer: &WgpuPreviewRenderer| {
            let stats = renderer.stats();
            (stats.uploaded, stats.reused, stats.cached)
        };
        let sources = [picture.clone(), color.clone()];
        let first = renderer.render(&both, &sources, 97, 41).expect("drawn");
        assert_eq!(counts(&renderer), (2, 0, 2));
        // Equal bytes in another buffer are another frame.
        let sources = [image(8, 8, hash), color.clone()];
        let again = renderer.render(&both, &sources, 97, 41).expect("drawn");
        assert!(again == first);
        assert_eq!(counts(&renderer), (3, 1, 2));
        renderer
            .render(&scene(&[0]), std::slice::from_ref(&color), 97, 41)
            .expect("drawn");
        assert_eq!(counts(&renderer), (3, 2, 1));
    }
}
