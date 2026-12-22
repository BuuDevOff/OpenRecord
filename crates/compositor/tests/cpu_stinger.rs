//! The stinger on the CPU reference compositor (TASK.md 5.7b, ADR-0141):
//! the cut point lands on the exact canvas frame, the stinger's alpha
//! lies over the outgoing scene before it and over the incoming one
//! from it on, its frames follow media time on 30 and 60 fps canvases,
//! and studio mode drives it per canvas through the program track.
//!
//! The scenes are solid colors over the whole canvas. Each stinger frame
//! has the canvas's size (so no resampling blurs its columns) and three
//! bands: an opaque left band whose green value names the frame, a white
//! middle band at alpha 128, and a fully transparent right band.

use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::compositor::CanvasFormat;
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::studio::{ProgramFrame, ProgramTrack, StudioService};
use openrecord_compositor::{CpuSceneCompositor, Layer, Rect, Scene, Stinger};
use openrecord_domain::studio::{
    CanvasTarget, StingerSettings, StudioCanvas, TransitionKind as StudioKind,
};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, Timestamp, VideoFrame};

const OUTGOING: [u8; 3] = [200, 40, 0];
const INCOMING: [u8; 3] = [0, 90, 230];

/// The green value of stinger frame `index` in its opaque band.
fn mark(index: usize) -> u8 {
    u8::try_from(10 + index * 7).expect("a small index")
}

fn canvas(width: u32, height: u32) -> CpuSceneCompositor {
    CpuSceneCompositor::new(CanvasFormat {
        width,
        height,
        pixel_format: PixelFormat::Nv12,
        color_space: ColorSpace::BT709_SDR,
    })
    .expect("a canvas")
}

/// An RGBA frame filled by `pixel(x, y)`.
fn rgba(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> VideoFrame {
    let mut data = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        for x in 0..width {
            data.extend_from_slice(&pixel(x, y));
        }
    }
    VideoFrame::Cpu {
        format: PixelFormat::Rgba8,
        width,
        height,
        stride: width * 4,
        data: Arc::from(data.into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::new(0, 60),
    }
}

/// Which band column `x` of a `width` canvas is in: 0 opaque, 1 half, 2
/// transparent.
fn band(x: u32, width: u32) -> u32 {
    x * 3 / width
}

fn stinger_frames(count: usize, width: u32, height: u32) -> Vec<VideoFrame> {
    (0..count)
        .map(|index| {
            rgba(width, height, |x, _| match band(x, width) {
                0 => [30, mark(index), 60, 255],
                1 => [255, 255, 255, 128],
                _ => [255, 0, 255, 0],
            })
        })
        .collect()
}

fn f32_of(value: u32) -> f32 {
    #[allow(clippy::cast_precision_loss)] // small canvases
    let value = value as f32;
    value
}

/// Two solid sources and the scene of each over the whole canvas.
fn scenes(width: u32, height: u32) -> (Vec<VideoFrame>, Scene, Scene) {
    let [r, g, b] = OUTGOING;
    let [r2, g2, b2] = INCOMING;
    let sources = vec![
        rgba(2, 2, |_, _| [r, g, b, 255]),
        rgba(2, 2, |_, _| [r2, g2, b2, 255]),
    ];
    let full = Rect::new(0.0, 0.0, f32_of(width), f32_of(height));
    let scene = |source| Scene {
        background: [0, 0, 0],
        layers: vec![Layer::new(source, full)],
    };
    (sources, scene(0), scene(1))
}

/// White at alpha 128 over `under`, as the premultiplied blend gives it
/// before quantization.
fn half_white_over(under: [u8; 3]) -> [f64; 3] {
    let alpha = 128.0 / 255.0;
    under.map(|channel| 255.0 * alpha + f64::from(channel) * (1.0 - alpha))
}

/// What a canvas row says: the frame shown (from the opaque band) and
/// the scene under the stinger (from the transparent band).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shown {
    /// The stinger frame `index` over the outgoing scene.
    OverOutgoing(usize),
    /// The stinger frame `index` over the incoming scene.
    OverIncoming(usize),
    /// The incoming scene alone.
    Incoming,
}

/// Read `canvas`, `width` wide, checking every pixel of its first row
/// against the three bands.
fn read(canvas: &[[u8; 3]], width: u32, count: usize) -> Shown {
    let row = &canvas[..width as usize];
    let right = row[width as usize - 1];
    let under = if right == OUTGOING {
        OUTGOING
    } else {
        assert_eq!(right, INCOMING, "the transparent band shows a scene");
        INCOMING
    };
    let left = row[0];
    if left == INCOMING {
        assert_eq!(under, INCOMING);
        assert!(row.iter().all(|pixel| *pixel == INCOMING), "{row:?}");
        return Shown::Incoming;
    }
    let index = (0..count)
        .find(|index| left == [30, mark(*index), 60])
        .unwrap_or_else(|| panic!("no stinger frame has {left:?}"));
    for (x, pixel) in (0_u32..).zip(row) {
        match band(x, width) {
            0 => assert_eq!(pixel, &left, "x {x}"),
            1 => {
                let expected = half_white_over(under);
                for (got, want) in pixel.iter().zip(expected) {
                    assert!(
                        (f64::from(*got) - want).abs() <= 0.5 + 1e-9,
                        "x {x}: {pixel:?} against {expected:?}"
                    );
                }
            }
            _ => assert_eq!(pixel, &under, "x {x}"),
        }
    }
    if under == OUTGOING {
        Shown::OverOutgoing(index)
    } else {
        Shown::OverIncoming(index)
    }
}

/// Draw the canvas frames `0..frames` of `stinger` started on canvas
/// frame 0 at `canvas_rate`, and read each.
fn play(
    compositor: &CpuSceneCompositor,
    stinger: &Stinger,
    canvas_rate: FrameRate,
    frames: i64,
) -> Vec<Shown> {
    let format = compositor.canvas();
    let (sources, from, to) = scenes(format.width, format.height);
    let start = canvas_rate.pts(0);
    (0..frames)
        .map(|index| {
            let drawn = compositor
                .compose_stinger_rgb(stinger, start, canvas_rate.pts(index), &from, &to, &sources)
                .expect("a stinger frame");
            read(&drawn, format.width, stinger.len())
        })
        .collect()
}

#[test]
fn a_30_fps_stinger_on_a_60_fps_canvas_cuts_on_the_exact_frame() {
    use Shown::{Incoming, OverIncoming, OverOutgoing};
    for (width, height) in [(48, 28), (28, 48)] {
        let compositor = canvas(width, height);
        // Eight frames at 30 fps (266.7 ms), cutting at 100 ms: canvas
        // frame 6 at 60 fps.
        let stinger = Stinger::new(
            stinger_frames(8, width, height),
            FrameRate::FPS_30,
            Duration::from_millis(100),
        )
        .unwrap();
        assert_eq!(
            play(&compositor, &stinger, FrameRate::FPS_60, 18),
            [
                OverOutgoing(0),
                OverOutgoing(0),
                OverOutgoing(1),
                OverOutgoing(1),
                OverOutgoing(2),
                OverOutgoing(2),
                OverIncoming(3),
                OverIncoming(3),
                OverIncoming(4),
                OverIncoming(4),
                OverIncoming(5),
                OverIncoming(5),
                OverIncoming(6),
                OverIncoming(6),
                OverIncoming(7),
                OverIncoming(7),
                Incoming,
                Incoming,
            ],
            "{width}x{height}"
        );
    }
}

#[test]
fn a_60_fps_stinger_on_a_30_fps_canvas_skips_every_other_frame() {
    use Shown::{Incoming, OverIncoming, OverOutgoing};
    let compositor = canvas(48, 28);
    // Ten frames at 60 fps (166.7 ms), cutting at 66 ms: canvas frame 2
    // at 30 fps is 66.7 ms, frame 1 33.3 ms.
    let stinger = Stinger::new(
        stinger_frames(10, 48, 28),
        FrameRate::FPS_60,
        Duration::from_millis(66),
    )
    .unwrap();
    assert_eq!(
        play(&compositor, &stinger, FrameRate::FPS_30, 7),
        [
            OverOutgoing(0),
            OverOutgoing(2),
            OverIncoming(4),
            OverIncoming(6),
            OverIncoming(8),
            Incoming,
            Incoming,
        ]
    );
}

#[test]
fn stingers_at_the_canvas_rate_show_one_frame_per_canvas_frame() {
    use Shown::{Incoming, OverIncoming, OverOutgoing};
    for rate in [FrameRate::FPS_30, FrameRate::FPS_60] {
        let compositor = canvas(30, 18);
        // Cut exactly on frame 3 of either rate.
        let cut = Duration::from_nanos(3_000_000_000 / u64::from(rate.num));
        let stinger = Stinger::new(stinger_frames(5, 30, 18), rate, cut).unwrap();
        assert_eq!(
            play(&compositor, &stinger, rate, 6),
            [
                OverOutgoing(0),
                OverOutgoing(1),
                OverOutgoing(2),
                OverIncoming(3),
                OverIncoming(4),
                Incoming,
            ],
            "{rate:?}"
        );
    }
}

#[test]
fn past_the_last_frame_the_canvas_is_the_incoming_scene_byte_for_byte() {
    let compositor = canvas(32, 18);
    let (sources, from, to) = scenes(32, 18);
    let stinger =
        Stinger::new(stinger_frames(3, 32, 18), FrameRate::FPS_30, Duration::ZERO).unwrap();
    let start = FrameRate::FPS_60.pts(100);
    let now = FrameRate::FPS_60.pts(106);
    let done = compositor
        .compose_stinger(&stinger, start, now, &from, &to, &sources)
        .unwrap();
    let alone = compositor.compose(&to, &sources, now).unwrap();
    assert_eq!(done.pts(), now);
    match (&done, &alone) {
        (VideoFrame::Cpu { data: a, .. }, VideoFrame::Cpu { data: b, .. }) => assert_eq!(a, b),
        _ => panic!("CPU frames"),
    }
}

#[test]
fn a_stinger_smaller_than_the_canvas_is_stretched_over_it() {
    let compositor = canvas(32, 18);
    let (sources, from, to) = scenes(32, 18);
    // One opaque 2 x 2 frame: it covers the canvas whole.
    let frame = rgba(2, 2, |_, _| [9, 99, 199, 255]);
    let stinger = Stinger::new(vec![frame], FrameRate::FPS_30, Duration::ZERO).unwrap();
    let start = FrameRate::FPS_60.pts(0);
    let drawn = compositor
        .compose_stinger_rgb(&stinger, start, start, &from, &to, &sources)
        .unwrap();
    assert!(drawn.iter().all(|pixel| *pixel == [9, 99, 199]));
}

/// Studio mode with a stinger on the PC canvas and a fade on the Mobile
/// one: each canvas's program track runs its own transition, and the
/// PC track ends the stinger on the canvas frame its length covers.
#[test]
fn studio_mode_plays_the_pc_canvas_stinger_through_the_program_track() {
    let scenes_service = Arc::new(SceneService::in_memory());
    let live = scenes_service.add_scene(Some("Live")).unwrap();
    let next = scenes_service.add_scene(Some("Next")).unwrap();
    let studio = StudioService::new(Arc::clone(&scenes_service));
    let (width, height) = (32, 18);
    let compositor = canvas(width, height);
    let (sources, live_scene, next_scene) = scenes(width, height);
    let scene_of = |id| if id == live { &live_scene } else { &next_scene };

    // Twelve frames at 30 fps: 400 ms, cutting at 200 ms.
    let settings = StingerSettings::new("stingers/pc", FrameRate::FPS_30, 200).unwrap();
    let transition = settings.transition(12).unwrap();
    assert_eq!(transition.kind(), StudioKind::Stinger);
    assert_eq!(transition.duration_ms(), 400);
    let stinger = Stinger::new(
        stinger_frames(12, width, height),
        settings.frame_rate(),
        transition.cut_point().unwrap(),
    )
    .unwrap();
    assert!(studio.set_canvas_transition(CanvasTarget::One(StudioCanvas::Pc), transition));

    let rate = FrameRate::FPS_60;
    let mut pc = ProgramTrack::new(StudioCanvas::Pc, &studio);
    let mut mobile = ProgramTrack::new(StudioCanvas::Mobile, &studio);
    studio.enter();
    studio.set_preview(CanvasTarget::Both, next).unwrap();
    studio.transition(CanvasTarget::Both).unwrap();

    let mut shown = Vec::new();
    let mut mobile_kinds = Vec::new();
    for index in 0..30 {
        let now = rate.pts(1_000 + index);
        match mobile.frame(&studio, now) {
            ProgramFrame::Transition { transition, .. } => mobile_kinds.push(transition.kind()),
            ProgramFrame::Scene(scene) => assert_eq!(scene, next),
            ProgramFrame::Empty => panic!("the Mobile canvas has a Program"),
        }
        let drawn = match pc.frame(&studio, now) {
            ProgramFrame::Transition {
                from,
                to,
                transition,
                start,
            } => {
                assert_eq!(transition.kind(), StudioKind::Stinger);
                compositor
                    .compose_stinger_rgb(
                        &stinger,
                        start,
                        now,
                        scene_of(from),
                        scene_of(to),
                        &sources,
                    )
                    .unwrap()
            }
            ProgramFrame::Scene(scene) => {
                compositor.compose_rgb(scene_of(scene), &sources).unwrap()
            }
            ProgramFrame::Empty => panic!("the PC canvas has a Program"),
        };
        shown.push(read(&drawn, width, stinger.len()));
    }
    // 400 ms is 24 canvas frames; the cut, 200 ms, is frame 12.
    let expected: Vec<Shown> = (0..30_usize)
        .map(|index| match index {
            0..12 => Shown::OverOutgoing(index / 2),
            12..24 => Shown::OverIncoming(index / 2),
            _ => Shown::Incoming,
        })
        .collect();
    assert_eq!(shown, expected);
    assert!(!pc.is_transitioning());
    // The Mobile canvas faded with the default 300 ms: 18 frames.
    assert_eq!(mobile_kinds, vec![StudioKind::Fade; 18]);
}

/// Scenes whose layers carry filter chains (ADR-0127) take the stinger
/// after `filter_scene`, which appends the filtered sources: the overlay
/// names the stinger frame after all of them. Fully transparent stinger
/// frames then leave each filtered scene exactly as `compose_filtered`
/// draws it, so a wrong source index would show.
#[test]
fn filtered_scenes_take_the_stinger_after_their_filters() {
    use openrecord_application::ports::compositor::LayerFilter;
    use openrecord_compositor::filters::filter_scene;
    use openrecord_domain::scene::ColorCorrection;

    let (width, height) = (32, 18);
    let compositor = canvas(width, height);
    let (sources, from, to) = scenes(width, height);
    let grey = vec![vec![LayerFilter::ColorCorrection(ColorCorrection {
        saturation: 0.0,
        ..ColorCorrection::default()
    })]];
    let brighter = vec![vec![LayerFilter::ColorCorrection(ColorCorrection {
        brightness: 0.2,
        ..ColorCorrection::default()
    })]];
    let (filtered_from, after_from) = filter_scene(&from, &grey, &sources).unwrap();
    let (filtered_to, all) = filter_scene(&to, &brighter, &after_from).unwrap();
    assert!(all.len() > sources.len(), "filtered sources are appended");

    let clear = (0..4)
        .map(|_| rgba(width, height, |_, _| [255, 255, 255, 0]))
        .collect();
    let stinger = Stinger::new(clear, FrameRate::FPS_30, Duration::from_millis(50)).unwrap();
    let alone_from = compositor
        .compose_filtered_rgb(&from, &grey, &sources)
        .unwrap();
    let alone_to = compositor
        .compose_filtered_rgb(&to, &brighter, &sources)
        .unwrap();
    assert_ne!(alone_from, alone_to);
    let start = FrameRate::FPS_60.pts(0);
    // At 60 fps the cut, 50 ms, is canvas frame 3; the end, 133 ms,
    // frame 8.
    for (index, expected) in [
        (0, &alone_from),
        (2, &alone_from),
        (3, &alone_to),
        (7, &alone_to),
        (8, &alone_to),
    ] {
        let drawn = compositor
            .compose_stinger_rgb(
                &stinger,
                start,
                FrameRate::FPS_60.pts(index),
                &filtered_from,
                &filtered_to,
                &all,
            )
            .unwrap();
        assert_eq!(&drawn, expected, "canvas frame {index}");
    }
}
