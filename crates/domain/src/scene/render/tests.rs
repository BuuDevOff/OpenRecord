//! Tests of the render list.

use super::*;
use crate::scene::transform::{Alignment, Bounds, BoundsFit, PointF, Transform, Vec2};
use crate::source::{Source, SourceKind, SourceKindTag};

const CANVAS: Size = Size::new(1920, 1080);

fn color(id: u64, width: u32, height: u32) -> Source {
    Source::new(
        SourceId::from_raw(id),
        "Color",
        SourceKind::Color {
            rgba: 0,
            size: Size::new(width, height),
        },
    )
}

fn placed(id: u64, source: u64, transform: Transform) -> SceneItem {
    SceneItem {
        transform,
        ..SceneItem::new(
            SceneItemId::from_raw(id),
            ItemContent::Source(SourceId::from_raw(source)),
        )
    }
}

fn nested(id: u64, scene: u64, transform: Transform) -> SceneItem {
    SceneItem {
        transform,
        ..SceneItem::new(
            SceneItemId::from_raw(id),
            ItemContent::Scene(SceneId::from_raw(scene)),
        )
    }
}

fn group(id: u64, transform: Transform, members: Vec<SceneItem>) -> SceneItem {
    SceneItem {
        transform,
        ..SceneItem::new(SceneItemId::from_raw(id), ItemContent::Group(members))
    }
}

fn scene(id: u64, items: Vec<SceneItem>) -> Scene {
    Scene {
        id: SceneId::from_raw(id),
        name: format!("Scene {id}"),
        items,
    }
}

fn collection(sources: Vec<Source>, scenes: Vec<Scene>) -> SceneCollection {
    SceneCollection::from_parts("Show".into(), sources, scenes).unwrap()
}

fn no_sizes(_: SourceId) -> Option<Size> {
    None
}

fn render(collection: &SceneCollection, scene: u64) -> RenderList {
    render_list(collection, SceneId::from_raw(scene), CANVAS, &no_sizes).unwrap()
}

fn paths(list: &RenderList) -> Vec<Vec<u64>> {
    list.layers
        .iter()
        .map(|layer| layer.path.iter().map(|id| id.get()).collect())
        .collect()
}

fn at(x: f32, y: f32) -> Transform {
    Transform {
        position: Vec2::new(x, y),
        ..Transform::IDENTITY
    }
}

#[test]
fn an_identity_item_is_the_identity_layer() {
    let collection = collection(
        vec![color(1, 100, 50)],
        vec![scene(10, vec![placed(11, 1, Transform::IDENTITY)])],
    );
    let list = render(&collection, 10);
    assert_eq!(list.canvas, CANVAS);
    assert!(!list.truncated);
    assert_eq!(list.unsized_sources, Vec::<SourceId>::new());
    assert_eq!(
        list.layers,
        [RenderLayer {
            path: vec![SceneItemId::from_raw(11)],
            source: SourceId::from_raw(1),
            source_size: Size::new(100, 50),
            crop: Crop::NONE,
            content_size: Size::new(100, 50),
            transform: Affine2::IDENTITY,
            clips: Vec::new(),
            scale_filter: ScaleFilter::Automatic,
        }]
    );
}

#[test]
fn layers_keep_draw_order_and_their_translation() {
    let collection = collection(
        vec![color(1, 100, 50), color(2, 10, 10)],
        vec![scene(
            10,
            vec![placed(11, 1, at(10.0, 20.0)), placed(12, 2, at(-5.0, 7.5))],
        )],
    );
    let list = render(&collection, 10);
    assert_eq!(paths(&list), [vec![11], vec![12]]);
    assert_eq!(list.layers[0].transform, Affine2::translation(10.0, 20.0));
    assert_eq!(list.layers[1].transform, Affine2::translation(-5.0, 7.5));
}

#[test]
fn rotation_turns_about_the_anchor() {
    let transform = Transform {
        position: Vec2::new(960.0, 540.0),
        alignment: Alignment::Center,
        rotation_deg: 90.0,
        ..Transform::IDENTITY
    };
    let collection = collection(
        vec![color(1, 200, 100)],
        vec![scene(10, vec![placed(11, 1, transform)])],
    );
    let layer = &render(&collection, 10).layers[0];
    // translate(960, 540) · R90 · translate(-100, -50)
    let expected = Affine2 {
        a: 0.0,
        b: 1.0,
        c: -1.0,
        d: 0.0,
        tx: 1010.0,
        ty: 440.0,
    };
    assert_eq!(layer.transform, expected);
    assert_eq!(
        layer.transform.apply(PointF::new(100.0, 50.0)),
        PointF::new(960.0, 540.0)
    );
}

#[test]
fn bounds_and_crop_size_the_content() {
    let transform = Transform {
        crop: Crop {
            left: 100,
            top: 0,
            right: 100,
            bottom: 0,
        },
        bounds: Some(Bounds {
            size: Vec2::new(1920.0, 1080.0),
            fit: BoundsFit::Contain,
            align: Alignment::Center,
        }),
        ..Transform::IDENTITY
    };
    let collection = collection(
        vec![color(1, 1640, 1080)],
        vec![scene(10, vec![placed(11, 1, transform)])],
    );
    let layer = &render(&collection, 10).layers[0];
    assert_eq!(layer.source_size, Size::new(1640, 1080));
    assert_eq!(layer.content_size, Size::new(1440, 1080));
    // 1440×1080 contained in 1920×1080 is unscaled and centred.
    assert_eq!(layer.transform, Affine2::translation(240.0, 0.0));
}

#[test]
fn groups_compose_their_transform() {
    let group_transform = Transform {
        position: Vec2::new(100.0, 0.0),
        scale: Vec2::new(2.0, 2.0),
        ..Transform::IDENTITY
    };
    let collection = collection(
        vec![color(1, 10, 10)],
        vec![scene(
            10,
            vec![group(
                12,
                group_transform,
                vec![placed(13, 1, at(10.0, 10.0))],
            )],
        )],
    );
    let list = render(&collection, 10);
    assert_eq!(paths(&list), [vec![12, 13]]);
    assert_eq!(
        list.layers[0].transform,
        Affine2 {
            a: 2.0,
            b: 0.0,
            c: 0.0,
            d: 2.0,
            tx: 120.0,
            ty: 20.0,
        }
    );
    assert_eq!(list.layers[0].clips, Vec::<Clip>::new());
}

#[test]
fn a_cropped_nested_scene_adds_a_clip() {
    let nested_transform = Transform {
        scale: Vec2::new(0.5, 0.5),
        crop: Crop {
            left: 100,
            top: 50,
            right: 0,
            bottom: 0,
        },
        ..Transform::IDENTITY
    };
    let collection = collection(
        vec![color(1, 100, 50)],
        vec![
            scene(10, vec![nested(15, 20, nested_transform)]),
            scene(20, vec![placed(21, 1, at(300.0, 200.0))]),
        ],
    );
    let list = render(&collection, 10);
    assert_eq!(paths(&list), [vec![15, 21]]);
    // scale(0.5) · translate(-100, -50), then the item's translation.
    let to_canvas = Affine2 {
        a: 0.5,
        b: 0.0,
        c: 0.0,
        d: 0.5,
        tx: -50.0,
        ty: -25.0,
    };
    let layer = &list.layers[0];
    assert_eq!(
        layer.transform,
        to_canvas.compose(Affine2::translation(300.0, 200.0))
    );
    assert_eq!(
        layer.clips,
        [Clip {
            to_canvas,
            rect: RectF::new(100.0, 50.0, 1820.0, 1030.0),
        }]
    );
}

#[test]
fn clips_are_listed_outermost_first() {
    let collection = collection(
        vec![color(1, 10, 10)],
        vec![
            scene(10, vec![nested(11, 20, at(1.0, 0.0))]),
            scene(20, vec![nested(21, 30, at(0.0, 2.0))]),
            scene(30, vec![placed(31, 1, Transform::IDENTITY)]),
        ],
    );
    let layer = &render(&collection, 10).layers[0];
    assert_eq!(layer.path.len(), 3);
    assert_eq!(layer.clips.len(), 2);
    assert_eq!(layer.clips[0].to_canvas, Affine2::translation(1.0, 0.0));
    assert_eq!(layer.clips[1].to_canvas, Affine2::translation(1.0, 2.0));
    assert_eq!(layer.transform, Affine2::translation(1.0, 2.0));
}

#[test]
fn a_scene_nested_twice_gives_distinct_paths() {
    let collection = collection(
        vec![color(1, 10, 10)],
        vec![
            scene(
                10,
                vec![
                    nested(15, 20, Transform::IDENTITY),
                    nested(16, 20, at(500.0, 0.0)),
                ],
            ),
            scene(20, vec![placed(21, 1, Transform::IDENTITY)]),
        ],
    );
    let list = render(&collection, 10);
    assert_eq!(paths(&list), [vec![15, 21], vec![16, 21]]);
    assert_eq!(list.layers[1].transform, Affine2::translation(500.0, 0.0));
}

#[test]
fn hidden_items_drop_their_whole_subtree() {
    let hide = |mut item: SceneItem| {
        item.visible = false;
        item
    };
    let collection = collection(
        vec![color(1, 10, 10)],
        vec![
            scene(
                10,
                vec![
                    hide(placed(11, 1, Transform::IDENTITY)),
                    hide(group(
                        12,
                        Transform::IDENTITY,
                        vec![placed(13, 1, Transform::IDENTITY)],
                    )),
                    hide(nested(14, 20, Transform::IDENTITY)),
                    group(
                        15,
                        Transform::IDENTITY,
                        vec![
                            hide(placed(16, 1, Transform::IDENTITY)),
                            placed(17, 1, Transform::IDENTITY),
                        ],
                    ),
                ],
            ),
            scene(20, vec![placed(21, 1, Transform::IDENTITY)]),
        ],
    );
    assert_eq!(paths(&render(&collection, 10)), [vec![15, 17]]);
}

#[test]
fn sources_without_a_size_are_listed_once() {
    let display = Source::new(
        SourceId::from_raw(2),
        "Screen",
        SourceKindTag::Display.default_kind(),
    );
    let collection = collection(
        vec![color(1, 10, 10), display],
        vec![scene(
            10,
            vec![
                placed(11, 2, Transform::IDENTITY),
                placed(12, 1, Transform::IDENTITY),
                placed(13, 2, Transform::IDENTITY),
            ],
        )],
    );
    let list = render(&collection, 10);
    assert_eq!(paths(&list), [vec![12]]);
    assert_eq!(list.unsized_sources, [SourceId::from_raw(2)]);
    // The resolver sizes the display, and overrides the colour's own size.
    let sized = render_list(&collection, SceneId::from_raw(10), CANVAS, &|id| {
        Some(if id.get() == 2 {
            Size::new(800, 600)
        } else {
            Size::new(20, 20)
        })
    })
    .unwrap();
    assert_eq!(paths(&sized), [vec![11], vec![12], vec![13]]);
    assert_eq!(sized.layers[0].source_size, Size::new(800, 600));
    assert_eq!(sized.layers[1].source_size, Size::new(20, 20));
    assert_eq!(sized.unsized_sources, Vec::<SourceId>::new());
}

#[test]
fn empty_and_flattened_layers_are_skipped() {
    let cropped_away = Transform {
        crop: Crop {
            left: 6,
            right: 4,
            ..Crop::NONE
        },
        ..Transform::IDENTITY
    };
    let flattened = Transform {
        scale: Vec2::new(0.0, 1.0),
        ..Transform::IDENTITY
    };
    let collection = collection(
        vec![color(1, 10, 10)],
        vec![scene(
            10,
            vec![
                placed(11, 1, cropped_away),
                placed(12, 1, flattened),
                group(13, flattened, vec![placed(14, 1, Transform::IDENTITY)]),
                placed(15, 1, Transform::IDENTITY),
            ],
        )],
    );
    let list = render(&collection, 10);
    assert_eq!(paths(&list), [vec![15]]);
    // Its source is still one of the scene's, told once.
    assert_eq!(list.undrawn_sources, [SourceId::from_raw(1)]);
}

#[test]
fn the_sources_of_a_scene_do_not_depend_on_their_sizes() {
    let capture = |id: u64| {
        Source::new(
            SourceId::from_raw(id),
            "Screen",
            SourceKindTag::Display.default_kind(),
        )
    };
    let cropped = Transform {
        crop: Crop {
            left: 800,
            ..Crop::NONE
        },
        ..Transform::IDENTITY
    };
    let collection = collection(
        vec![capture(1), capture(2)],
        vec![scene(
            10,
            vec![
                placed(11, 1, cropped),
                placed(12, 1, cropped),
                placed(13, 2, Transform::IDENTITY),
            ],
        )],
    );
    // Not opened yet, large enough for the crop, then smaller than it.
    for size in [
        None,
        Some(Size::new(1600, 900)),
        Some(Size::new(700, 900)),
        Some(Size::new(800, 900)),
    ] {
        let list =
            render_list(&collection, SceneId::from_raw(10), CANVAS, &|_| size).expect("a list");
        let mut sources: Vec<_> = list.sources().collect();
        sources.sort_unstable();
        sources.dedup();
        assert_eq!(
            sources,
            [SourceId::from_raw(1), SourceId::from_raw(2)],
            "{size:?}"
        );
    }
}

#[test]
fn an_unknown_scene_is_an_error() {
    let collection = collection(Vec::new(), vec![scene(10, Vec::new())]);
    assert_eq!(
        render_list(&collection, SceneId::from_raw(99), CANVAS, &no_sizes),
        Err(SceneError::UnknownScene(SceneId::from_raw(99)))
    );
    assert_eq!(render(&collection, 10).layers, Vec::<RenderLayer>::new());
}

#[test]
fn the_layer_count_is_capped() {
    let items: Vec<SceneItem> = (0..1000)
        .map(|k| placed(100 + k, 1, Transform::IDENTITY))
        .collect();
    let copies: Vec<SceneItem> = (0..5)
        .map(|k| nested(5000 + k, 20, Transform::IDENTITY))
        .collect();
    let collection = collection(
        vec![color(1, 10, 10)],
        vec![scene(10, copies), scene(20, items)],
    );
    let list = render(&collection, 10);
    assert_eq!(list.layers.len(), MAX_RENDER_LAYERS);
    assert!(list.truncated);
    assert_eq!(list.layers[1000].path[0].get(), 5001);
}

#[test]
fn the_work_is_capped_even_when_nothing_is_drawn() {
    // Three levels of 100 nested copies place an unsized source a million
    // times; the walk stops after the visit cap.
    let display = Source::new(
        SourceId::from_raw(1),
        "Screen",
        SourceKindTag::Display.default_kind(),
    );
    let level = |base: u64, inner: Option<u64>| -> Vec<SceneItem> {
        (0..100)
            .map(|k| match inner {
                Some(scene) => nested(base + k, scene, Transform::IDENTITY),
                None => placed(base + k, 1, Transform::IDENTITY),
            })
            .collect()
    };
    let collection = collection(
        vec![display],
        vec![
            scene(10, level(1000, Some(20))),
            scene(20, level(2000, Some(30))),
            scene(30, level(3000, None)),
        ],
    );
    let list = render(&collection, 10);
    assert!(list.truncated);
    assert_eq!(list.layers, Vec::<RenderLayer>::new());
    assert_eq!(list.unsized_sources, [SourceId::from_raw(1)]);
}

#[test]
fn a_chat_widget_with_a_layout_for_tall_canvases_takes_its_place_there() {
    use crate::source::{ChatWidget, PortraitPlace};

    let widget = |id: u64, portrait| {
        let widget = ChatWidget {
            portrait,
            ..ChatWidget::default()
        };
        Source::new(
            SourceId::from_raw(id),
            "Chat",
            SourceKind::ChatWidget(widget),
        )
    };
    let cropped = Transform {
        crop: Crop {
            left: 100,
            ..Crop::default()
        },
        ..at(1400.0, 40.0)
    };
    let collection = collection(
        vec![widget(10, Some(PortraitPlace::Top)), widget(11, None)],
        vec![scene(
            1,
            vec![placed(20, 10, cropped), placed(21, 11, cropped)],
        )],
    );
    let drawn = |canvas| {
        let list = render_list(&collection, SceneId::from_raw(1), canvas, &no_sizes).unwrap();
        list.layers
            .iter()
            .map(|layer| {
                let corner = layer.transform.apply(PointF::new(0.0, 0.0));
                (layer.content_size, (corner.x, corner.y))
            })
            .collect::<Vec<_>>()
    };
    let by_item = (Size::new(380, 720), (1400.0, 40.0));
    assert_eq!(drawn(CANVAS), [by_item, by_item]);
    assert_eq!(
        drawn(Size::new(1080, 1920)),
        [(Size::new(972, 640), (54.0, 54.0)), by_item]
    );
}
