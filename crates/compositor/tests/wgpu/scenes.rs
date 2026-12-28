//! Scenes: crop, rotation, opacity, blend modes, mirrored, leaning and cut
//! layers, against `CpuSceneCompositor`.

use openrecord_application::ports::compositor::{CompositorError, FrameConverter, SceneComposer};
use openrecord_compositor::{
    ClipEdge, CpuConverter, CpuSceneCompositor, Crop, Layer, LayerBlend, LayerClip, Rect, Scene,
};
use openrecord_media_core::{MatrixCoefficients, PixelFormat, Timestamp, VideoFrame};

use crate::common::{
    byte, bytes, canvas, check, checker, compositor, devices, differing, edge_band, f32_of,
    gradient, hash, image, name, padded_rgba, planes,
};

const PTS: Timestamp = Timestamp::new(9, 60);

fn crop(x: u32, y: u32, width: u32, height: u32) -> Crop {
    Crop {
        x,
        y,
        width,
        height,
    }
}

/// The sources of the scenes of `d3d11_parity`.
pub fn scene_sources() -> Vec<VideoFrame> {
    let ramp = |x: u32, y: u32| {
        let [red, green, blue, _] = hash(x, y);
        [red, green, blue, byte(x * 255 / 639)]
    };
    vec![
        image(1920, 1080, hash),
        image(3440, 1440, gradient(3440, 1440)),
        image(640, 360, ramp),
        image(320, 180, checker(8, [255, 240, 0, 255], [20, 40, 200, 255])),
        image(
            400,
            300,
            checker(16, [250, 250, 250, 200], [10, 10, 10, 60]),
        ),
        padded_rgba(&image(640, 360, ramp)),
    ]
}

/// The scenes of `d3d11_parity`, on a 1280x720 canvas.
pub fn scene_cases() -> Vec<(&'static str, Scene)> {
    let scene = |background, layers| Scene { background, layers };
    vec![
        (
            "(a) opaque 1:1 with crop",
            scene(
                [0, 0, 0],
                vec![Layer {
                    crop: Some(crop(300, 200, 800, 450)),
                    ..Layer::new(0, Rect::new(100.0, 50.0, 800.0, 450.0))
                }],
            ),
        ),
        (
            "(b) half opacity, reduced 4x",
            scene(
                [30, 90, 160],
                vec![Layer {
                    opacity: 0.5,
                    ..Layer::new(1, Rect::new(200.0, 100.0, 860.0, 360.0))
                }],
            ),
        ),
        (
            "(c) 30 degrees, opacity 0.8, alpha ramp",
            scene(
                [200, 60, 40],
                vec![Layer {
                    rotation_degrees: 30.0,
                    opacity: 0.8,
                    ..Layer::new(2, Rect::new(300.0, 150.0, 640.0, 360.0))
                }],
            ),
        ),
        (
            "(d) four overlapping layers",
            scene(
                [16, 16, 16],
                vec![
                    Layer::new(0, Rect::new(0.0, 0.0, 1280.0, 720.0)),
                    Layer::new(3, Rect::new(80.0, 60.0, 640.0, 360.0)),
                    Layer {
                        rotation_degrees: -15.0,
                        ..Layer::new(4, Rect::new(500.0, 200.0, 400.0, 300.0))
                    },
                    Layer {
                        crop: Some(crop(1000, 500, 300, 200)),
                        opacity: 0.6,
                        ..Layer::new(0, Rect::new(900.25, 450.5, 300.0, 200.0))
                    },
                ],
            ),
        ),
        (
            "(e) RGBA, 90 and 12.5 degrees, partly off the canvas",
            scene(
                [40, 120, 60],
                vec![
                    Layer::new(0, Rect::new(-60.5, -40.0, 1280.0, 720.0)),
                    Layer {
                        rotation_degrees: 90.0,
                        opacity: 0.7,
                        ..Layer::new(5, Rect::new(400.0, 200.0, 480.0, 270.0))
                    },
                    Layer {
                        rotation_degrees: 12.5,
                        ..Layer::new(5, Rect::new(1100.0, 580.0, 320.0, 180.0))
                    },
                ],
            ),
        ),
    ]
}

#[test]
fn scenes_match_the_cpu_reference_within_the_stated_tolerance() {
    let sources = scene_sources();
    let cases = scene_cases();
    let mut bt601 = canvas(1280, 720);
    bt601.color_space.matrix = MatrixCoefficients::Bt601;
    let mut i420 = canvas(1280, 720);
    i420.pixel_format = PixelFormat::I420;
    for format in [canvas(1280, 720), bt601, i420] {
        let reference = CpuSceneCompositor::new(format).expect("reference");
        let expected: Vec<VideoFrame> = cases
            .iter()
            .map(|(label, scene)| {
                let drawn = reference.compose(scene, &sources, PTS).expect("composed");
                // The comparison means something only if the layers show.
                let bare = Scene {
                    layers: Vec::new(),
                    ..scene.clone()
                };
                let bare = reference.compose(&bare, &sources, PTS).expect("composed");
                assert!(
                    differing(&drawn, &bare) > 1280 * 720 / 10,
                    "{label}: layers barely drawn"
                );
                drawn
            })
            .collect();
        for device in devices() {
            let mut compositor = compositor(&device, format);
            for ((label, scene), want) in cases.iter().zip(&expected) {
                let got = SceneComposer::compose(&mut compositor, scene, &sources, PTS)
                    .expect("composed");
                assert_eq!(got.pts(), PTS);
                check(
                    &format!("{}: {:?} {label}", name(&device), format.pixel_format),
                    &edge_band(scene, 1280, 720),
                    &got,
                    want,
                );
            }
        }
    }
}

#[test]
fn a_full_canvas_layer_is_bit_exact_with_the_cpu_converter() {
    let source = image(1280, 720, hash);
    let want = CpuConverter::new(canvas(1280, 720))
        .expect("reference")
        .convert(&source)
        .expect("converted");
    let scene = Scene {
        background: [0, 0, 0],
        layers: vec![Layer::new(0, Rect::new(0.0, 0.0, 1280.0, 720.0))],
    };
    for device in devices() {
        let got = compositor(&device, canvas(1280, 720))
            .compose(&scene, std::slice::from_ref(&source), PTS)
            .expect("composed");
        assert!(bytes(&got) == bytes(&want), "{}", name(&device));
    }
}

/// The scene of `d3d11_blend`: a ramp under a turned crop, the three
/// quarter turns, opacities, and a layer off the canvas.
fn blend_scene(width: u32, height: u32) -> (Vec<VideoFrame>, Scene) {
    let sources = vec![
        image(640, 360, |x, y| {
            [byte(x * 255 / 639), byte(y * 255 / 359), 160, 255]
        }),
        image(320, 240, |x, y| {
            let [red, green, blue, _] = hash(x, y);
            [red, green, blue, byte(40 + x * 215 / 319)]
        }),
        image(96, 64, checker(8, [250, 230, 40, 255], [30, 60, 220, 255])),
        image(200, 120, hash),
    ];
    let (w, h) = (f32_of(width), f32_of(height));
    let at = |x: f32, y: f32, rw: f32, rh: f32| Rect::new(x * w, y * h, rw * w, rh * h);
    let layers = vec![
        Layer::new(0, Rect::new(0.0, 0.0, w, h)),
        Layer::new(3, Rect::new(-4.0 * w, -4.0 * h, w / 2.0, h / 2.0)),
        Layer {
            crop: Some(crop(40, 30, 240, 180)),
            rotation_degrees: 20.0,
            opacity: 0.75,
            ..Layer::new(1, at(0.05, 0.1, 0.5, 0.55))
        },
        Layer {
            rotation_degrees: 90.0,
            ..Layer::new(2, at(0.45, 0.15, 0.3, 0.3))
        },
        Layer {
            crop: Some(crop(10, 8, 60, 40)),
            rotation_degrees: 180.0,
            opacity: 0.9,
            ..Layer::new(2, at(0.6, 0.55, 0.35, 0.4))
        },
        Layer {
            rotation_degrees: 270.0,
            opacity: 0.5,
            ..Layer::new(3, at(0.2, 0.6, 0.25, 0.3))
        },
    ];
    let scene = Scene {
        background: [20, 40, 60],
        layers,
    };
    (sources, scene)
}

#[test]
fn blend_modes_match_the_cpu_reference_at_three_sizes() {
    use LayerBlend::{Additive, Multiply, Normal, Screen};
    let mut cases: Vec<(String, Vec<LayerBlend>)> = LayerBlend::ALL
        .into_iter()
        .map(|mode| {
            (
                format!("{mode:?}"),
                vec![Normal, mode, mode, mode, mode, mode],
            )
        })
        .collect();
    cases.push((
        "mixed".into(),
        vec![Normal, Screen, Multiply, Additive, Screen, Multiply],
    ));
    for (width, height) in [(256, 144), (1280, 720), (360, 640)] {
        let (sources, scene) = blend_scene(width, height);
        let band = edge_band(&scene, width, height);
        let reference = CpuSceneCompositor::new(canvas(width, height)).expect("reference");
        let normal = reference.compose(&scene, &sources, PTS).expect("composed");
        for device in devices() {
            let mut compositor = compositor(&device, canvas(width, height));
            for (label, blends) in &cases {
                let label = format!("{}: {width}x{height} {label}", name(&device));
                let want = reference
                    .compose_blended(&scene, blends, &sources, PTS)
                    .expect("composed");
                // Every mode but Normal changes the picture widely.
                let changed = differing(&want, &normal);
                assert_eq!(changed == 0, label.ends_with("Normal"), "{label}");
                assert!(changed == 0 || changed > (width * height / 10) as usize);
                let got = compositor
                    .compose_blended(&scene, blends, &sources, PTS)
                    .expect("composed");
                check(&label, &band, &got, &want);
            }
            let error = compositor
                .compose_blended(&scene, &[Screen], &sources, PTS)
                .expect_err("one mode for six layers");
            assert!(error.to_string().contains("blend modes"), "{error}");
        }
    }
}

#[test]
fn additive_sums_above_white_clamp_as_on_the_cpu() {
    let bright = [image(64, 64, |x, y| {
        [200, byte(120 + x), byte(100 + y), 255]
    })];
    let layer = |opacity, x, y, width, height| Layer {
        opacity,
        ..Layer::new(0, Rect::new(x, y, width, height))
    };
    let scene = Scene {
        background: [180, 180, 180],
        layers: vec![
            layer(1.0, 0.0, 0.0, 128.0, 72.0),
            layer(0.8, 16.0, 8.0, 96.0, 56.0),
            // Both read sums above 255 from the canvas.
            layer(1.0, 30.0, 20.0, 40.0, 30.0),
            layer(0.6, 60.0, 30.0, 40.0, 30.0),
        ],
    };
    let blends = [
        LayerBlend::Normal,
        LayerBlend::Additive,
        LayerBlend::Multiply,
        LayerBlend::Screen,
    ];
    let want = CpuSceneCompositor::new(canvas(128, 72))
        .expect("reference")
        .compose_blended(&scene, &blends, &bright, PTS)
        .expect("composed");
    for device in devices() {
        let got = compositor(&device, canvas(128, 72))
            .compose_blended(&scene, &blends, &bright, PTS)
            .expect("composed");
        let label = format!("{}: additive overflow", name(&device));
        check(&label, &[false; 128 * 72], &got, &want);
    }
}

/// The clip that keeps what is right of `left` and above the line through
/// (0, 50) falling 20 degrees to the right.
fn clip(left: f32) -> LayerClip {
    let (sin, cos) = 20.0_f32.to_radians().sin_cos();
    let mut clip = LayerClip::default();
    for (normal, offset) in [([1.0, 0.0], left), ([sin, -cos], -cos * 50.0)] {
        assert!(clip.push(ClipEdge { normal, offset }));
    }
    clip
}

#[test]
fn cut_leaning_and_mirrored_layers_match_the_cpu_reference() {
    let sources = [image(40, 30, hash), image(200, 120, hash)];
    let cut = Scene {
        background: [20, 40, 60],
        layers: vec![
            Layer {
                clip: clip(10.25),
                ..Layer::new(0, Rect::new(2.0, 4.0, 40.0, 30.0))
            },
            Layer {
                clip: clip(50.0),
                ..Layer::new(1, Rect::new(40.0, 4.0, 50.0, 30.0))
            },
            Layer {
                skew: 0.6,
                ..Layer::new(0, Rect::new(10.0, 36.0, 30.0, 24.0))
            },
            Layer {
                skew: -0.35,
                rotation_degrees: 25.0,
                mirrored: true,
                clip: clip(56.0),
                ..Layer::new(1, Rect::new(50.0, 26.0, 40.0, 34.0))
            },
        ],
    };
    let mirrored = Scene {
        background: [20, 40, 60],
        layers: vec![
            Layer {
                crop: Some(crop(7, 5, 30, 20)),
                mirrored: true,
                ..Layer::new(0, Rect::new(4.0, 6.0, 30.0, 20.0))
            },
            Layer {
                mirrored: true,
                ..Layer::new(1, Rect::new(40.0, 2.0, 50.0, 30.0))
            },
            Layer {
                mirrored: true,
                rotation_degrees: 180.0,
                ..Layer::new(0, Rect::new(40.0, 34.0, 48.0, 28.0))
            },
        ],
    };
    let reference = CpuSceneCompositor::new(canvas(96, 64)).expect("reference");
    for device in devices() {
        let mut compositor = compositor(&device, canvas(96, 64));
        for (label, scene) in [("cut and leaning", &cut), ("mirrored", &mirrored)] {
            let want = reference.compose(scene, &sources, PTS).expect("composed");
            let got = compositor.compose(scene, &sources, PTS).expect("composed");
            // Coverage comes from the same numbers on both sides; a driver
            // that fuses a multiply and an add may still move an edge pixel
            // of the turned layer.
            let label = format!("{}: {label}", name(&device));
            check(&label, &edge_band(scene, 96, 64), &got, &want);
        }

        let source = [image(96, 64, hash)];
        let mut layer = Layer::new(0, Rect::new(0.0, 0.0, 96.0, 64.0));
        let mut luma = |layer| {
            let scene = Scene {
                background: [0, 0, 0],
                layers: vec![layer],
            };
            let frame = compositor.compose(&scene, &source, PTS).expect("composed");
            let [luma, ..] = planes(&frame);
            luma
        };
        let plain = luma(layer);
        layer.mirrored = true;
        let read_back: Vec<u8> = luma(layer)
            .chunks(96)
            .flat_map(|row| row.iter().rev().copied())
            .collect();
        assert!(read_back == plain, "{}: read right to left", name(&device));
    }
}

#[test]
fn a_missing_source_is_refused_and_more_layers_than_slots_are_drawn() {
    let source = [image(4, 4, |_, _| [200, 100, 50, 255])];
    for device in devices() {
        let mut compositor = compositor(&device, canvas(64, 36));
        let scene = |source| Scene {
            background: [0, 0, 0],
            layers: vec![Layer::new(source, Rect::new(0.0, 0.0, 8.0, 8.0))],
        };
        assert!(matches!(
            compositor.compose(&scene(1), &source, PTS),
            Err(CompositorError::Unsupported(message)) if message == "layer 0: source 1 of 1"
        ));
        // More layers than the first constants buffer has room for.
        let many = Scene {
            background: [0, 0, 0],
            layers: (0..40)
                .map(|index| {
                    let at = f32_of(index);
                    Layer::new(0, Rect::new(at, at / 2.0, 3.5, 3.0))
                })
                .collect(),
        };
        let want = CpuSceneCompositor::new(canvas(64, 36))
            .expect("reference")
            .compose(&many, &source, PTS)
            .expect("composed");
        let got = compositor.compose(&many, &source, PTS).expect("composed");
        check(name(&device), &[false; 64 * 36], &got, &want);
    }
}
