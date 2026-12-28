//! The scale filter of an item (ADR-0293), and layers shrunk or enlarged
//! past what the area filter takes.

use openrecord_application::ports::program::PreviewRenderer;
use openrecord_compositor::{CpuSceneCompositor, Crop, Layer, Rect, Scene, WgpuPreviewRenderer};
use openrecord_domain::scene::ScaleFilter;
use openrecord_media_core::{Timestamp, VideoFrame};

use crate::common::{
    bytes, canvas, check, check_samples, compositor, devices, edge_band, hash, image, name, rgb,
};

const WIDTH: u32 = 320;
const HEIGHT: u32 = 180;
const PTS: Timestamp = Timestamp::new(5, 60);

/// An opaque noise, and the same with every alpha.
fn sources() -> Vec<VideoFrame> {
    vec![
        image(300, 170, hash),
        image(160, 90, |x, y| {
            let [red, green, blue, _] = hash(x, y);
            let alpha = u8::try_from((x * 5 + y * 3) % 256).expect("a code");
            [red, green, blue, alpha]
        }),
    ]
}

/// The scene of `d3d11_scale_filter`: reduced, enlarged, enlarged from a
/// crop, turned, and turned, mirrored and leaning.
fn scene(filter: ScaleFilter) -> Scene {
    let layers = [
        Layer::new(0, Rect::new(0.0, 0.0, 320.0, 180.0)),
        Layer::new(0, Rect::new(3.25, 5.5, 97.0, 61.0)),
        Layer::new(1, Rect::new(110.0, 4.0, 201.5, 80.25)),
        Layer {
            crop: Some(Crop {
                x: 20,
                y: 11,
                width: 23,
                height: 17,
            }),
            ..Layer::new(1, Rect::new(6.0, 80.0, 120.0, 90.0))
        },
        Layer {
            rotation_degrees: 23.0,
            ..Layer::new(1, Rect::new(160.0, 85.0, 130.0, 70.0))
        },
        Layer {
            rotation_degrees: -40.0,
            mirrored: true,
            skew: 0.4,
            ..Layer::new(1, Rect::new(120.0, 90.0, 50.0, 40.0))
        },
    ];
    Scene {
        background: [20, 40, 60],
        layers: layers
            .into_iter()
            .map(|layer| Layer {
                scale_filter: filter,
                ..layer
            })
            .collect(),
    }
}

#[test]
fn the_program_and_the_preview_sample_each_filter_as_the_cpu_reference() {
    let reference = CpuSceneCompositor::new(canvas(WIDTH, HEIGHT)).expect("reference");
    let sources = sources();
    for device in devices() {
        let mut compositor = compositor(&device, canvas(WIDTH, HEIGHT));
        let preview = WgpuPreviewRenderer::new(device.clone()).expect("renderer");
        let mut drawn: Vec<Vec<u8>> = Vec::new();
        for filter in ScaleFilter::ALL {
            let scene = scene(filter);
            let band = edge_band(&scene, WIDTH, HEIGHT);
            let want = reference.compose(&scene, &sources, PTS).expect("composed");
            let got = compositor.compose(&scene, &sources, PTS).expect("composed");
            check(
                &format!("{}: program, {filter:?}", name(&device)),
                &band,
                &got,
                &want,
            );
            let got = bytes(&got).to_vec();
            assert!(!drawn.contains(&got), "{filter:?} draws as another filter");
            drawn.push(got);

            let want = reference.compose_rgb(&scene, &sources).expect("composed");
            let rows = preview
                .render(&scene, &sources, WIDTH, HEIGHT)
                .expect("drawn");
            let samples: Vec<(u8, bool)> = rgb(&rows)
                .iter()
                .zip(want.as_flattened())
                .enumerate()
                .map(|(index, (got, want))| (got.abs_diff(*want), band[index / 3]))
                .collect();
            check_samples(&format!("{}: preview, {filter:?}", name(&device)), &samples);
        }
    }
}

#[test]
fn a_layer_shrunk_past_the_area_filter_keeps_the_frame() {
    let sources = [
        image(16, 9, |_, _| [255; 4]),
        image(3_840, 2_160, |_, _| [128, 128, 128, 255]),
    ];
    for device in devices() {
        let mut compositor = compositor(&device, canvas(WIDTH, HEIGHT));
        for scale_filter in [ScaleFilter::Automatic, ScaleFilter::Area] {
            for rotation_degrees in [0.0, 30.0] {
                let shrunk = Layer {
                    scale_filter,
                    rotation_degrees,
                    // 1920 by 1080 texels under a pixel.
                    ..Layer::new(1, Rect::new(0.0, 0.0, 2.0, 2.0))
                };
                let scene = Scene {
                    background: [0, 0, 0],
                    layers: vec![Layer::new(0, Rect::new(160.0, 0.0, 160.0, 180.0)), shrunk],
                };
                let frame = compositor.compose(&scene, &sources, PTS).expect("composed");
                let luma = bytes(&frame);
                // Limited-range luma: 128 gives 126, black 16, white 235.
                assert_eq!(
                    [luma[1], luma[100], luma[200]],
                    [126, 16, 235],
                    "{}: {scale_filter:?}, {rotation_degrees} degrees",
                    name(&device)
                );
            }
        }
    }
}

/// An enlargement whose pixels each cover less than an `f32` tells apart at
/// their place in the source: the average has no weight there.
#[test]
fn an_extreme_enlargement_by_area_has_no_hole() {
    let source = [image(9_001, 1, |x, _| {
        [if x == 9_000 { 200 } else { 0 }, 0, 0, 255]
    })];
    let scene = Scene {
        background: [0, 0, 0],
        layers: vec![Layer {
            crop: Some(Crop {
                x: 9_000,
                y: 0,
                width: 1,
                height: 1,
            }),
            scale_filter: ScaleFilter::Area,
            ..Layer::new(0, Rect::new(0.0, 0.0, 16_000.0, 16_000.0))
        }],
    };
    for device in devices() {
        let frame = compositor(&device, canvas(WIDTH, HEIGHT))
            .compose(&scene, &source, PTS)
            .expect("composed");
        let luma = &bytes(&frame)[..(WIDTH * HEIGHT) as usize];
        assert!(luma[0] > 16, "the layer is drawn");
        assert!(luma.iter().all(|value| *value == luma[0]));
    }
}
