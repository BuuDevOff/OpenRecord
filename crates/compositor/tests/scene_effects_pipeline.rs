//! A scene item's blend mode and filters, from the scene collection to the
//! CPU compositor (ADR-0127): `render_list_with_effects`, then the port's
//! `BlendMode::from` and `LayerFilter::from_scene`, then
//! `compose_filtered`. The compositor layers are built here as the program
//! preview builds them for unrotated items, one effects entry per layer
//! actually pushed.

use std::sync::Arc;

use openrecord_application::ports::compositor::{
    BlendMode, CanvasFormat, Layer, LayerFilter, Rect, Scene,
};
use openrecord_compositor::filters::{chroma_key, color_correct, image_mask, ImageMask};
use openrecord_compositor::CpuSceneCompositor;
use openrecord_domain::canvas::Size;
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::scene::{
    self as domain, render_list_with_effects, ChromaKey, ColorCorrection, ItemContent, MaskChannel,
    SceneCollection, SceneItem, SourceFilter, Transform, Vec2,
};
use openrecord_domain::source::{Source, SourceKind};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

const CANVAS: Size = Size::new(64, 36);

fn code(value: u32) -> u8 {
    u8::try_from(value % 256).expect("a code")
}

/// A CPU BGRA frame filled by `pixel(x, y) -> [r, g, b, a]`.
fn image(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> VideoFrame {
    let mut data = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        for x in 0..width {
            let [r, g, b, a] = pixel(x, y);
            data.extend_from_slice(&[b, g, r, a]);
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

fn warm() -> ColorCorrection {
    ColorCorrection {
        brightness: 0.05,
        contrast: 1.2,
        saturation: 1.6,
        gamma: 1.5,
        hue_shift_degrees: 40.0,
        opacity: 1.0,
    }
}

fn key() -> ChromaKey {
    ChromaKey {
        key: [0, 220, 0],
        similarity: 0.3,
        smoothness: 0.1,
        spill: 0.3,
    }
}

fn at(x: f32, y: f32) -> Transform {
    Transform {
        position: Vec2::new(x, y),
        ..Transform::IDENTITY
    }
}

fn item(id: u64, source: u64, transform: Transform) -> SceneItem {
    SceneItem {
        transform,
        ..SceneItem::new(
            SceneItemId::from_raw(id),
            ItemContent::Source(SourceId::from_raw(source)),
        )
    }
}

fn color(id: u64) -> Source {
    Source::new(
        SourceId::from_raw(id),
        "Color",
        SourceKind::Color {
            rgba: 0xFFFF_FFFF,
            size: Size::new(8, 8),
        },
    )
}

/// The frames of sources 1 and 2, then the mask image.
fn frames() -> Vec<VideoFrame> {
    vec![
        image(64, 36, |x, y| [code(x * 4), code(y * 7), 120, 255]),
        image(24, 16, |x, y| {
            if x < 8 {
                [10, 220, 10, 255]
            } else {
                [code(x * 37 + y * 11), code(x * 5), code(y * 13), 230]
            }
        }),
        image(6, 4, |x, _| {
            let v = code(x * 50);
            [v, v, v, 255]
        }),
    ]
}

#[test]
#[allow(clippy::too_many_lines)] // one scene, followed end to end
fn a_scene_items_effects_reach_the_compositor_layer_by_layer() {
    let mask_file = "masks/oval.png";
    let mut hidden = item(13, 2, at(0.0, 0.0));
    hidden.visible = false;
    hidden.blend = domain::BlendMode::Additive;
    hidden.filters = vec![SourceFilter::ColorCorrection(warm())];
    let items = vec![
        SceneItem {
            filters: vec![SourceFilter::ColorCorrection(ColorCorrection {
                saturation: 0.2,
                ..ColorCorrection::default()
            })],
            ..item(11, 1, Transform::IDENTITY)
        },
        SceneItem {
            blend: domain::BlendMode::Screen,
            filters: vec![
                SourceFilter::ChromaKey(key()),
                SourceFilter::ImageMask(domain::ImageMask {
                    file: Some(mask_file.into()),
                    channel: MaskChannel::Luma,
                    invert: false,
                }),
            ],
            ..item(12, 2, at(4.0, 6.0))
        },
        // Hidden: no layer, so its effects must not shift the others.
        hidden,
        // A source with no frame yet: the preview skips its layer.
        SceneItem {
            blend: domain::BlendMode::Multiply,
            filters: vec![SourceFilter::ColorCorrection(warm())],
            ..item(14, 3, at(2.0, 2.0))
        },
        SceneItem {
            blend: domain::BlendMode::Multiply,
            filters: vec![
                SourceFilter::ImageMask(domain::ImageMask::default()),
                SourceFilter::ColorCorrection(warm()),
            ],
            // Of the item, not of its filters (ADR-0458).
            opacity: 0.5,
            ..item(15, 2, at(36.0, 16.0))
        },
    ];
    let collection = SceneCollection::from_parts(
        "Show".into(),
        vec![color(1), color(2), color(3)],
        vec![domain::Scene {
            id: SceneId::from_raw(10),
            name: "Main".into(),
            items,
            mobile_items: None,
        }],
    )
    .unwrap();
    let frames = frames();
    let frame_index = |source: SourceId| match source.get() {
        1 => Some(0),
        2 => Some(1),
        _ => None,
    };
    let size_of = |source: SourceId| {
        frame_index(source).map(|index| {
            let (width, height) = frames[index].size();
            Size::new(width, height)
        })
    };
    let (list, effects) =
        render_list_with_effects(&collection, SceneId::from_raw(10), CANVAS, &size_of).unwrap();
    assert_eq!(list.layers.len(), effects.len());

    // As the program preview builds layers: skip what has no frame, and
    // push each layer's chain with it. Mask images are looked up by path.
    let mask_index = |file: Option<&str>| (file == Some(mask_file)).then_some(2);
    let mut scene = Scene {
        background: [0, 0, 0],
        layers: Vec::new(),
    };
    let mut chains: Vec<Vec<LayerFilter>> = Vec::new();
    for (layer, effect) in list.layers.iter().zip(&effects) {
        let Some(source) = frame_index(layer.source) else {
            continue;
        };
        let map = layer.transform;
        #[allow(clippy::cast_possible_truncation)]
        let rect = Rect::new(
            map.tx as f32,
            map.ty as f32,
            (f64::from(layer.content_size.width) * map.a) as f32,
            (f64::from(layer.content_size.height) * map.d) as f32,
        );
        scene.layers.push(Layer {
            blend: BlendMode::from(effect.blend),
            opacity: effect.opacity(),
            ..Layer::new(source, rect)
        });
        chains.push(
            effect
                .filters
                .iter()
                .filter_map(|filter| {
                    let mask = match filter {
                        SourceFilter::ImageMask(image) => mask_index(image.file.as_deref()),
                        _ => None,
                    };
                    LayerFilter::from_scene(filter, mask)
                })
                .collect(),
        );
    }

    // What the scene must be, written out by hand.
    let expected_scene = Scene {
        background: [0, 0, 0],
        layers: vec![
            Layer::new(0, Rect::new(0.0, 0.0, 64.0, 36.0)),
            Layer {
                blend: BlendMode::Screen,
                ..Layer::new(1, Rect::new(4.0, 6.0, 24.0, 16.0))
            },
            Layer {
                blend: BlendMode::Multiply,
                opacity: 0.5,
                ..Layer::new(1, Rect::new(36.0, 16.0, 24.0, 16.0))
            },
        ],
    };
    let expected_chains = vec![
        vec![LayerFilter::ColorCorrection(ColorCorrection {
            saturation: 0.2,
            ..ColorCorrection::default()
        })],
        vec![
            LayerFilter::ChromaKey(key()),
            LayerFilter::ImageMask {
                mask: 2,
                channel: MaskChannel::Luma,
                invert: false,
            },
        ],
        // The mask with no image is dropped; the correction stays.
        vec![LayerFilter::ColorCorrection(warm())],
    ];
    assert_eq!(scene, expected_scene);
    assert_eq!(chains, expected_chains);

    // And the compositor draws the sources the filters return, each layer
    // in its own mode.
    let compositor = CpuSceneCompositor::new(CanvasFormat {
        width: CANVAS.width,
        height: CANVAS.height,
        pixel_format: PixelFormat::Nv12,
        color_space: ColorSpace::BT709_SDR,
    })
    .unwrap();
    let drawn = compositor
        .compose_filtered_rgb(&scene, &chains, &frames)
        .unwrap();
    let gray = color_correct(
        &ColorCorrection {
            saturation: 0.2,
            ..ColorCorrection::default()
        }
        .into(),
        &frames[0],
    )
    .unwrap();
    let keyed = chroma_key(&key().into(), &frames[1]).unwrap();
    let keyed_masked = image_mask(
        &ImageMask {
            channel: openrecord_compositor::filters::MaskChannel::Luma,
            invert: false,
        },
        &keyed,
        &frames[2],
    )
    .unwrap();
    let warmed = color_correct(&warm().into(), &frames[1]).unwrap();
    let by_hand = Scene {
        background: [0, 0, 0],
        layers: vec![
            Layer {
                source: 0,
                ..expected_scene.layers[0]
            },
            Layer {
                source: 1,
                ..expected_scene.layers[1]
            },
            Layer {
                source: 2,
                ..expected_scene.layers[2]
            },
        ],
    };
    let expected = compositor
        .compose_rgb(&by_hand, &[gray, keyed_masked, warmed])
        .unwrap();
    assert_eq!(drawn, expected);
}
