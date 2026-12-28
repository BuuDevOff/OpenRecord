//! Filter chains of layers (ADR-0127), run by the CPU reference.

use openrecord_application::ports::compositor::{BlendMode, LayerFilter};
use openrecord_compositor::filters::filter_scene;
use openrecord_compositor::{CpuSceneCompositor, Layer, Rect, Scene, TransitionKind};
use openrecord_domain::scene::{ChromaKey, ColorCorrection, MaskChannel};
use openrecord_media_core::{Timestamp, VideoFrame};

use crate::common::{
    byte, bytes, canvas, check, compositor, devices, edge_band, hash, image, name,
};

const PTS: Timestamp = Timestamp::new(9, 60);

/// A ramp, a "camera" half of which is a green screen, and a mask.
fn sources() -> Vec<VideoFrame> {
    vec![
        image(640, 360, |x, y| {
            [byte(x * 255 / 639), byte(y * 255 / 359), 160, 255]
        }),
        image(320, 180, |x, y| {
            let [red, green, blue, _] = hash(x, y);
            if x < 160 {
                [red / 10, 200 + green / 10, blue / 10, 255]
            } else {
                [red, green, blue, 255]
            }
        }),
        image(64, 48, |x, y| {
            let v = byte(x * 4);
            [v, v, v, byte(255 - y * 5)]
        }),
    ]
}

fn scene(turn: f32) -> (Scene, Vec<Vec<LayerFilter>>) {
    let scene = Scene {
        background: [20, 40, 60],
        layers: vec![
            Layer::new(0, Rect::new(0.0, 0.0, 320.0, 180.0)),
            Layer {
                rotation_degrees: turn,
                blend: BlendMode::Screen,
                ..Layer::new(1, Rect::new(40.0, 20.0, 240.0, 135.0))
            },
        ],
    };
    let chains = vec![
        vec![LayerFilter::ColorCorrection(ColorCorrection {
            saturation: 0.3,
            ..ColorCorrection::default()
        })],
        vec![
            LayerFilter::ChromaKey(ChromaKey {
                key: [0, 210, 0],
                ..ChromaKey::default()
            }),
            LayerFilter::ImageMask {
                mask: 2,
                channel: MaskChannel::Luma,
                invert: false,
            },
        ],
    ];
    (scene, chains)
}

#[test]
fn filtered_scenes_and_a_fade_between_them_match_the_cpu_reference() {
    let sources = sources();
    let ((from, from_chains), (to, to_chains)) = (scene(20.0), scene(-15.0));
    let cpu = CpuSceneCompositor::new(canvas(320, 180)).expect("reference");
    for device in devices() {
        let mut gpu = compositor(&device, canvas(320, 180));
        let want = cpu
            .compose_filtered(&from, &from_chains, &sources, PTS)
            .expect("composed");
        let got = gpu
            .compose_filtered(&from, &from_chains, &sources, PTS)
            .expect("composed");
        let mut band = edge_band(&from, 320, 180);
        check(&format!("{}: filtered", name(&device)), &band, &got, &want);
        let plain = gpu.compose(&from, &sources, PTS).expect("composed");
        assert!(bytes(&plain) != bytes(&got), "the filters show");

        let (cpu_from, all) = filter_scene(&from, &from_chains, &sources).expect("filtered");
        let (cpu_to, all) = filter_scene(&to, &to_chains, &all).expect("filtered");
        let want = cpu
            .compose_transition(TransitionKind::Fade, 0.4, &cpu_from, &cpu_to, &all, PTS)
            .expect("composed");
        let (gpu_from, all) = gpu
            .filter_scene(&from, &from_chains, &sources)
            .expect("filtered");
        let (gpu_to, all) = gpu.filter_scene(&to, &to_chains, &all).expect("filtered");
        let got = gpu
            .compose_transition(TransitionKind::Fade, 0.4, &gpu_from, &gpu_to, &all, PTS)
            .expect("composed");
        for (pixel, other) in band.iter_mut().zip(edge_band(&to, 320, 180)) {
            *pixel |= other;
        }
        check(&format!("{}: fade", name(&device)), &band, &got, &want);

        let error = gpu
            .compose_filtered(&from, &from_chains[..1], &sources, PTS)
            .expect_err("one chain for two layers");
        assert!(
            error.to_string().contains("1 filter chains for 2 layers"),
            "{error}"
        );
    }
}
