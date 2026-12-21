//! Cut, fade and wipe on the CPU scene compositor: pixel values at
//! progress 0, midway and 1 for each kind, and progress from media time.

use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::compositor::CanvasFormat;
use openrecord_compositor::{
    CpuSceneCompositor, Layer, Rect, Scene, Transition, TransitionKind, WipeDirection,
};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

const WIDTH: u32 = 8;
const HEIGHT: u32 = 4;

/// The outgoing scene's color.
const A: [u8; 3] = [200, 40, 0];
/// The incoming scene's color.
const B: [u8; 3] = [0, 240, 100];

fn compositor() -> CpuSceneCompositor {
    CpuSceneCompositor::new(CanvasFormat {
        width: WIDTH,
        height: HEIGHT,
        pixel_format: PixelFormat::Nv12,
        color_space: ColorSpace::BT709_SDR,
    })
    .unwrap()
}

/// An opaque BGRA frame filled by `pixel(x, y) -> [r, g, b]`.
fn image(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 3]) -> VideoFrame {
    let mut data = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let [r, g, b] = pixel(x, y);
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
        pts: Timestamp::new(0, 60),
    }
}

/// Source 0 is all `A`, source 1 all `B`, source 2 a pattern.
fn sources() -> Vec<VideoFrame> {
    vec![
        image(2, 2, |_, _| A),
        image(2, 2, |_, _| B),
        image(WIDTH, HEIGHT, |x, y| {
            let value = (x * 37 + y * 91) % 256;
            #[allow(clippy::cast_possible_truncation)] // below 256
            let byte = value as u8;
            [byte, 255 - byte, byte / 2]
        }),
    ]
}

/// A scene showing `source` over the whole canvas.
fn full(source: usize) -> Scene {
    Scene {
        background: [0, 0, 0],
        layers: vec![Layer::new(
            source,
            Rect::new(0.0, 0.0, f32_of(WIDTH), f32_of(HEIGHT)),
        )],
    }
}

/// A scene where not every pixel is the same: the pattern, half
/// transparent, over a background.
fn patterned() -> Scene {
    let mut layer = Layer::new(2, Rect::new(1.0, 0.5, 6.0, 3.0));
    layer.opacity = 0.6;
    Scene {
        background: [30, 60, 90],
        layers: vec![layer],
    }
}

#[allow(clippy::cast_precision_loss)]
fn f32_of(value: u32) -> f32 {
    value as f32
}

fn mix(kind: TransitionKind, progress: f32) -> Vec<[u8; 3]> {
    compositor()
        .compose_transition_rgb(kind, progress, &full(0), &full(1), &sources())
        .unwrap()
}

fn at(rgb: &[[u8; 3]], x: u32, y: u32) -> [u8; 3] {
    rgb[(y * WIDTH + x) as usize]
}

/// `rgb` has `expected(x, y)` at every pixel.
fn assert_pixels(rgb: &[[u8; 3]], expected: impl Fn(u32, u32) -> [u8; 3], what: &str) {
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            assert_eq!(at(rgb, x, y), expected(x, y), "{what}: pixel {x},{y}");
        }
    }
}

/// Whether the pixel at `(x, y)` shows the incoming scene.
type IncomingAt = fn(u32, u32) -> bool;

fn hard_wipe(direction: WipeDirection) -> TransitionKind {
    TransitionKind::Wipe {
        direction,
        softness: 0.0,
    }
}

#[test]
fn a_cut_shows_the_incoming_scene_at_every_progress() {
    for progress in [0.0, 0.5, 1.0] {
        assert_pixels(&mix(TransitionKind::Cut, progress), |_, _| B, "cut");
    }
}

#[test]
fn a_fade_mixes_the_two_scenes_evenly() {
    assert_pixels(&mix(TransitionKind::Fade, 0.0), |_, _| A, "fade at 0");
    // 200·0.5, 40·0.5 + 240·0.5, 100·0.5.
    assert_pixels(
        &mix(TransitionKind::Fade, 0.5),
        |_, _| [100, 140, 50],
        "fade at 0.5",
    );
    // 200·0.75, 40·0.75 + 240·0.25, 100·0.25.
    assert_pixels(
        &mix(TransitionKind::Fade, 0.25),
        |_, _| [150, 90, 25],
        "fade at 0.25",
    );
    assert_pixels(&mix(TransitionKind::Fade, 1.0), |_, _| B, "fade at 1");
}

#[test]
fn a_hard_wipe_reveals_the_incoming_scene_in_each_direction() {
    let cases: [(WipeDirection, IncomingAt); 4] = [
        (WipeDirection::Right, |x, _| x < WIDTH / 2),
        (WipeDirection::Left, |x, _| x >= WIDTH / 2),
        (WipeDirection::Down, |_, y| y < HEIGHT / 2),
        (WipeDirection::Up, |_, y| y >= HEIGHT / 2),
    ];
    for (direction, incoming_at_half) in cases {
        let kind = hard_wipe(direction);
        assert_pixels(&mix(kind, 0.0), |_, _| A, &format!("{direction:?} at 0"));
        assert_pixels(
            &mix(kind, 0.5),
            |x, y| if incoming_at_half(x, y) { B } else { A },
            &format!("{direction:?} at 0.5"),
        );
        assert_pixels(&mix(kind, 1.0), |_, _| B, &format!("{direction:?} at 1"));
    }
}

#[test]
fn a_soft_wipe_ramps_across_its_band() {
    let kind = TransitionKind::Wipe {
        direction: WipeDirection::Right,
        softness: 0.5,
    };
    assert_pixels(&mix(kind, 0.0), |_, _| A, "soft wipe at 0");
    // Width 8: a band of 4 pixels, the front at 0.5 · (8 + 4) = 6. Pixel
    // centers 2.5 to 5.5 get the incoming weights 0.875, 0.625, 0.375 and
    // 0.125; A · (1 − w) + B · w is rounded half up.
    let ramp = [
        B,
        B,
        [25, 215, 88],
        [75, 165, 63],
        [125, 115, 38],
        [175, 65, 13],
        A,
        A,
    ];
    assert_pixels(&mix(kind, 0.5), |x, _| ramp[x as usize], "soft wipe at 0.5");
    assert_pixels(&mix(kind, 1.0), |_, _| B, "soft wipe at 1");
}

#[test]
fn the_ends_of_every_kind_equal_the_scenes_exactly() {
    let compositor = compositor();
    let sources = sources();
    let pts = Timestamp::new(42, 60);
    let (from, to) = (patterned(), full(2));
    let alone = |scene: &Scene| compositor.compose(scene, &sources, pts).unwrap();
    let kinds = [
        TransitionKind::Fade,
        hard_wipe(WipeDirection::Left),
        TransitionKind::Wipe {
            direction: WipeDirection::Up,
            softness: 0.3,
        },
    ];
    for kind in kinds {
        for (progress, scene) in [(0.0, &from), (1.0, &to)] {
            let mixed = compositor
                .compose_transition(kind, progress, &from, &to, &sources, pts)
                .unwrap();
            assert_eq!(
                planes(&mixed),
                planes(&alone(scene)),
                "{kind:?} at {progress}"
            );
            assert_eq!(mixed.pts(), pts);
        }
    }
}

#[test]
fn media_time_drives_the_frames_of_a_fade() {
    let compositor = compositor();
    let sources = sources();
    let fade = Transition::fade(Duration::from_millis(500));
    let start = Timestamp::new(600, 60);
    let frame = |index: i64| {
        let pts = Timestamp::new(600 + index, 60);
        let progress = fade.progress(start, pts).unwrap();
        compositor
            .compose_transition_rgb(fade.kind, progress, &full(0), &full(1), &sources)
            .unwrap()
    };
    assert_pixels(&frame(0), |_, _| A, "first frame");
    assert_pixels(&frame(15), |_, _| [100, 140, 50], "frame 15 of 30");
    assert_pixels(&frame(30), |_, _| B, "frame 30 of 30");
    assert_pixels(&frame(31), |_, _| B, "after the end");
}

#[test]
fn invalid_transitions_and_scenes_are_rejected() {
    let compositor = compositor();
    let sources = sources();
    let missing = Scene {
        background: [0; 3],
        layers: vec![Layer::new(9, Rect::new(0.0, 0.0, 2.0, 2.0))],
    };
    assert!(compositor
        .compose_transition_rgb(TransitionKind::Fade, 1.5, &full(0), &full(1), &sources)
        .is_err());
    let too_soft = TransitionKind::Wipe {
        direction: WipeDirection::Down,
        softness: 2.0,
    };
    assert!(compositor
        .compose_transition_rgb(too_soft, 0.5, &full(0), &full(1), &sources)
        .is_err());
    let error = compositor
        .compose_transition_rgb(TransitionKind::Fade, 0.5, &missing, &full(1), &sources)
        .unwrap_err();
    assert!(error.to_string().contains("layer 0"), "{error}");
}

fn planes(frame: &VideoFrame) -> &[u8] {
    let VideoFrame::Cpu { data, .. } = frame else {
        panic!("a CPU frame expected");
    };
    data
}
