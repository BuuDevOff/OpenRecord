//! Transitions and stingers against the CPU reference.

use std::time::Duration;

use openrecord_application::ports::compositor::{ProgramTransition, TransitionComposer};
use openrecord_compositor::{
    CpuSceneCompositor, Layer, Rect, Scene, Stinger, TransitionKind, WipeDirection,
};
use openrecord_domain::studio::Transition;
use openrecord_media_core::{FrameRate, Timestamp, VideoFrame};

use crate::common::{
    byte, bytes, canvas, close, compositor, devices, f32_of, gradient, hash, image, name,
};

const SIZES: [(u32, u32); 2] = [(64, 36), (36, 64)];
const PTS: Timestamp = Timestamp::new(7, 60);

/// A hash pattern, a gradient and a half-transparent ramp; the outgoing
/// scene, the pattern under the ramp; the incoming one, the gradient on
/// part of the canvas over a background of its own.
fn scenes(width: u32, height: u32) -> (Vec<VideoFrame>, Scene, Scene) {
    let sources = vec![
        image(width, height, hash),
        image(width, height, gradient(width, height)),
        image(16, 16, |x, y| {
            [byte(x * 16), 200, byte(y * 16), byte(x * 8 + 64)]
        }),
    ];
    let (w, h) = (f32_of(width), f32_of(height));
    let from = Scene {
        background: [10, 20, 30],
        layers: vec![
            Layer::new(0, Rect::new(0.0, 0.0, w, h)),
            Layer {
                opacity: 0.7,
                ..Layer::new(2, Rect::new(w / 4.0, 2.0, w / 2.0, h / 2.0))
            },
        ],
    };
    let to = Scene {
        background: [240, 200, 16],
        layers: vec![Layer::new(1, Rect::new(2.0, 1.0, w - 6.0, h - 3.0))],
    };
    (sources, from, to)
}

fn cases() -> Vec<(TransitionKind, f32)> {
    let mut cases = vec![(TransitionKind::Cut, 0.4)];
    for progress in [0.0, 0.1, 0.5, 0.75, 1.0] {
        cases.push((TransitionKind::Fade, progress));
    }
    for direction in [
        WipeDirection::Right,
        WipeDirection::Left,
        WipeDirection::Down,
        WipeDirection::Up,
    ] {
        for softness in [0.0, 0.25] {
            for progress in [0.0, 0.3, 0.6, 1.0] {
                let kind = TransitionKind::Wipe {
                    direction,
                    softness,
                };
                cases.push((kind, progress));
            }
        }
    }
    cases
}

#[test]
fn transitions_match_the_cpu_reference() {
    for (width, height) in SIZES {
        let (sources, from, to) = scenes(width, height);
        let cpu = CpuSceneCompositor::new(canvas(width, height)).expect("reference");
        for device in devices() {
            let mut gpu = compositor(&device, canvas(width, height));
            let alone = [&from, &to].map(|scene| {
                let frame = gpu.compose(scene, &sources, PTS).expect("composed");
                bytes(&frame).to_vec()
            });
            for (kind, progress) in cases() {
                let want = cpu
                    .compose_transition(kind, progress, &from, &to, &sources, PTS)
                    .expect("composed");
                let got = gpu
                    .compose_transition(kind, progress, &from, &to, &sources, PTS)
                    .expect("composed");
                assert_eq!(got.pts(), PTS);
                let label = format!("{}: {width}x{height} {kind:?} at {progress}", name(&device));
                close(&label, bytes(&got), bytes(&want));
                // Either end is one scene alone.
                if progress.to_bits() == 0.0_f32.to_bits() {
                    assert!(bytes(&got) == alone[0], "{label}");
                } else if progress >= 1.0 || kind == TransitionKind::Cut {
                    assert!(bytes(&got) == alone[1], "{label}");
                } else {
                    assert!(alone.iter().all(|alone| bytes(&got) != alone), "{label}");
                }
            }
            assert!(gpu
                .compose_transition(TransitionKind::Fade, 1.5, &from, &to, &sources, PTS)
                .is_err());
        }
    }
}

#[test]
fn studio_transitions_are_placed_by_the_timestamps() {
    let at = |ms| Timestamp::new(ms, 1_000);
    let (sources, from, to) = scenes(64, 36);
    let frame = |transition| ProgramTransition {
        from: &from,
        to: &to,
        transition,
        start: at(100),
    };
    let mut cpu = CpuSceneCompositor::new(canvas(64, 36)).expect("reference");
    for device in devices() {
        let mut gpu = compositor(&device, canvas(64, 36));
        for transition in [
            Transition::fade(1_000).expect("valid"),
            Transition::wipe(1_000).expect("valid"),
        ] {
            for ms in [100, 350, 600, 1_100] {
                let frame = frame(transition);
                let want =
                    TransitionComposer::compose_transition(&mut cpu, &frame, &sources, at(ms))
                        .expect("composed");
                let got =
                    TransitionComposer::compose_transition(&mut gpu, &frame, &sources, at(ms))
                        .expect("composed");
                assert_eq!(got.pts(), at(ms));
                let label = format!("{}: {transition:?} at {ms} ms", name(&device));
                close(&label, bytes(&got), bytes(&want));
            }
        }
        let stinger = frame(Transition::stinger(1_000, 500).expect("valid"));
        assert!(
            TransitionComposer::compose_transition(&mut gpu, &stinger, &sources, at(200)).is_err()
        );
    }
}

#[test]
fn stingers_match_the_cpu_reference() {
    for (width, height) in SIZES {
        let (sources, from, to) = scenes(width, height);
        let cpu = CpuSceneCompositor::new(canvas(width, height)).expect("reference");
        for size in [(width, height), (20, 12)] {
            let frames = (0..6_u32)
                .map(|index| {
                    image(size.0, size.1, |x, y| {
                        [
                            byte((x * 9 + index * 40) % 256),
                            byte((y * 11 + 30) % 256),
                            byte(200 - index * 20),
                            byte((x + index * 5) * 255 / (size.0 + 25)),
                        ]
                    })
                })
                .collect();
            let stinger = Stinger::new(frames, FrameRate::FPS_30, Duration::from_millis(100))
                .expect("a stinger");
            for device in devices() {
                let mut gpu = compositor(&device, canvas(width, height));
                // Before the cut, on it (6), after it and past the last
                // stinger frame (12 on).
                for index in [0, 1, 5, 6, 7, 11, 12, 14] {
                    let start = FrameRate::FPS_60.pts(240);
                    let now = FrameRate::FPS_60.pts(240 + index);
                    let want = cpu
                        .compose_stinger(&stinger, start, now, &from, &to, &sources)
                        .expect("composed");
                    let got = gpu
                        .compose_stinger(&stinger, start, now, &from, &to, &sources)
                        .expect("composed");
                    let label = format!(
                        "{}: {width}x{height}, stinger of {size:?}, frame {index}",
                        name(&device)
                    );
                    close(&label, bytes(&got), bytes(&want));
                }
            }
        }
    }
}
