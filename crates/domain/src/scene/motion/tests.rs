//! Tests of the poses between two scenes: exact ends, no jump when a motion
//! is interrupted or turned back, what pairs, how each part of a place
//! moves, and what comes and goes.

use super::*;
use crate::canvas::Size;
use crate::ids::SourceId;
use crate::scene::{
    Alignment, BlendMode, Bounds, BoundsFit, ColorCorrection, Crop, PointF, Scene, SceneItem,
    Transform, Vec2,
};
use crate::source::{Source, SourceKind};
use crate::studio::{Bezier, Easing, Passage, Side, Turn};

const CANVAS: Size = Size::new(1920, 1080);
const SOURCE: Size = Size::new(640, 360);
const LINEAR: Motion = Motion {
    easing: Easing::Linear,
    turn: Turn::Shortest,
    enter: Passage::Fade,
    leave: Passage::Fade,
    delay_ms: 0,
};

/// An item `id` showing the source `source`, changed by `change`.
fn item(id: u64, source: u64, change: impl FnOnce(&mut SceneItem)) -> SceneItem {
    let content = ItemContent::Source(SourceId::from_raw(source));
    let mut item = SceneItem::new(SceneItemId::from_raw(id), content);
    change(&mut item);
    item
}

fn at(x: f32, y: f32) -> impl FnOnce(&mut SceneItem) {
    move |item| item.transform.position = Vec2::new(x, y)
}

/// The collection of `scenes`, numbered from 1, with every source they use.
fn collection(scenes: Vec<Vec<SceneItem>>) -> SceneCollection {
    let sources = (1..=9)
        .map(|id| {
            Source::new(
                SourceId::from_raw(1000 + id),
                format!("Source {id}"),
                SourceKind::Color {
                    rgba: 0,
                    size: SOURCE,
                },
            )
        })
        .collect();
    let scenes = scenes
        .into_iter()
        .zip(1..)
        .map(|(items, id)| {
            let mut scene = Scene::new(SceneId::from_raw(100 + id), format!("Scene {id}"));
            scene.items = items;
            scene
        })
        .collect();
    SceneCollection::from_parts("Test".to_owned(), sources, scenes).expect("a valid collection")
}

fn pose(collection: &SceneCollection, scene: u64) -> Pose {
    let scene = SceneId::from_raw(100 + scene);
    let laid = crate::scene::render_list_with_effects(collection, scene, CANVAS, &|_| Some(SOURCE));
    Pose::of(collection, scene, laid.expect("a scene"))
}

/// The poses of two scenes of `one` and `two`.
fn poses(one: Vec<SceneItem>, two: Vec<SceneItem>) -> (Pose, Pose) {
    let collection = collection(vec![one, two]);
    (pose(&collection, 1), pose(&collection, 2))
}

/// Where the corners of the content of layer `index` are.
fn corners(pose: &Pose, index: usize) -> [(f64, f64); 4] {
    let layer = &pose.list.layers[index];
    let (width, height) = (
        f64::from(layer.content_size.width),
        f64::from(layer.content_size.height),
    );
    [(0.0, 0.0), (width, 0.0), (width, height), (0.0, height)].map(|(x, y)| {
        let at = layer.transform.apply(PointF::new(x, y));
        (at.x, at.y)
    })
}

/// A layer as a viewer sees it: its source, its corners and its opacity.
type Seen = (SourceId, [(f64, f64); 4], f32);

/// What a viewer could tell one pose from another by: for each layer that
/// can be seen, its source, its corners and its opacity.
fn seen(pose: &Pose) -> Vec<Seen> {
    let within = |corners: &[(f64, f64); 4]| {
        let outside = |far: fn(&(f64, f64)) -> bool| corners.iter().all(far);
        !(outside(|at| at.0 <= 0.5)
            || outside(|at| at.0 >= 1919.5)
            || outside(|at| at.1 <= 0.5)
            || outside(|at| at.1 >= 1079.5))
    };
    (0..pose.list.layers.len())
        .map(|index| {
            let source = pose.list.layers[index].source;
            (source, corners(pose, index), pose.effects[index].opacity())
        })
        .filter(|(_, corners, opacity)| {
            let across = (corners[1].0 - corners[0].0).hypot(corners[1].1 - corners[0].1);
            *opacity > 0.01 && within(corners) && across > 1.0
        })
        .collect()
}

/// Whether nobody could see `one` change into `other`.
fn assert_no_jump(one: &Pose, other: &Pose, what: &str) {
    let (one, other) = (seen(one), seen(other));
    let sources = |seen: &[Seen]| -> Vec<SourceId> { seen.iter().map(|layer| layer.0).collect() };
    assert_eq!(sources(&one), sources(&other), "{what}");
    for (one, other) in one.iter().zip(&other) {
        assert!((one.2 - other.2).abs() < 0.02, "{what}: opacity");
        for (from, to) in one.1.iter().zip(&other.1) {
            let far = (from.0 - to.0).hypot(from.1 - to.1);
            assert!(far < 2.5, "{what}: {far} pixels");
        }
    }
}

#[test]
fn the_ends_are_the_two_scenes() {
    let (one, two) = poses(
        vec![item(1, 1001, at(0.0, 0.0)), item(2, 1002, at(50.0, 0.0))],
        vec![item(3, 1003, at(0.0, 0.0)), item(4, 1001, at(900.0, 500.0))],
    );
    for (time, end) in [
        (-1.0, &one),
        (0.0, &one),
        (f64::NAN, &one),
        (1.0, &two),
        (7.0, &two),
    ] {
        assert_eq!(&between(&one, &two, LINEAR, time), end);
    }
    // And there is no step just before them.
    assert_no_jump(&one, &between(&one, &two, LINEAR, 0.0001), "the start");
    assert_no_jump(&two, &between(&one, &two, LINEAR, 0.9999), "the end");
}

#[test]
fn a_source_of_both_scenes_moves_whatever_places_it() {
    // At a corner by its scale; then by bounds, held by its center.
    let (one, two) = poses(
        vec![item(1, 1001, at(100.0, 50.0))],
        vec![item(2, 1001, |item| {
            item.transform = Transform {
                position: Vec2::new(1200.0, 700.0),
                alignment: Alignment::Center,
                bounds: Some(Bounds {
                    size: Vec2::new(1280.0, 720.0),
                    fit: BoundsFit::Contain,
                    align: Alignment::Center,
                }),
                ..Transform::IDENTITY
            };
        })],
    );
    let half = between(&one, &two, LINEAR, 0.5);
    assert_eq!(half.list.layers.len(), 1);
    // From (100, 50) 640 x 360 to (560, 340) 1280 x 720.
    let [first, _, last, _] = corners(&half, 0);
    assert!((first.0 - 330.0).abs() < 1e-6 && (first.1 - 195.0).abs() < 1e-6);
    assert!((last.0 - 1290.0).abs() < 1e-6 && (last.1 - 735.0).abs() < 1e-6);
}

#[test]
fn a_source_turns_and_never_flattens() {
    let turned = |degrees: f32| {
        move |item: &mut SceneItem| {
            item.transform.position = Vec2::new(960.0, 540.0);
            item.transform.alignment = Alignment::Center;
            item.transform.rotation_deg = degrees;
        }
    };
    let (one, two) = poses(
        vec![item(1, 1001, turned(-170.0))],
        vec![item(2, 1001, turned(170.0))],
    );
    let angle = |turn, time| {
        let map = between(&one, &two, Motion { turn, ..LINEAR }, time)
            .list
            .layers[0]
            .transform;
        // Its size stays the same all along: a map mixed with another
        // would shrink it.
        assert!((map.determinant() - 1.0).abs() < 1e-9);
        map.b.atan2(map.a).to_degrees().rem_euclid(360.0)
    };
    // 20 degrees by the short way, through 180; 340 by the other, through 0.
    assert!((angle(Turn::Shortest, 0.5) - 180.0).abs() < 1e-6);
    assert!((angle(Turn::Counterclockwise, 0.5) - 180.0).abs() < 1e-6);
    assert!((angle(Turn::Clockwise, 0.25) - 275.0).abs() < 1e-6);
}

#[test]
fn a_mirrored_source_turns_over_like_a_card() {
    let scaled = |x: f32, y: f32| {
        move |item: &mut SceneItem| {
            item.transform.position = Vec2::new(960.0, 540.0);
            item.transform.alignment = Alignment::Center;
            item.transform.scale = Vec2::new(x, y);
        }
    };
    for (x, y) in [(-1.0, 1.0), (1.0, -1.0)] {
        let (one, two) = poses(
            vec![item(1, 1001, scaled(1.0, 1.0))],
            vec![item(2, 1001, scaled(x, y))],
        );
        for step in 1..100 {
            let time = f64::from(step) / 100.0;
            let map = between(&one, &two, LINEAR, time).list.layers[0].transform;
            // Along its own sides: it does not turn on itself.
            assert!(
                map.b.abs() < 1e-9 && map.c.abs() < 1e-9,
                "{x} {y} at {time}"
            );
            assert_ne!(map.determinant(), 0.0);
        }
        assert_no_jump(&one, &between(&one, &two, LINEAR, 0.001), "the start");
        assert_no_jump(&two, &between(&one, &two, LINEAR, 0.999), "the end");
    }
    // Both ways at once is a half turn.
    let (one, two) = poses(
        vec![item(1, 1001, scaled(1.0, 1.0))],
        vec![item(2, 1001, scaled(-1.0, -1.0))],
    );
    let map = between(&one, &two, LINEAR, 0.5).list.layers[0].transform;
    assert!((map.determinant() - 1.0).abs() < 1e-9);
}

#[test]
fn the_picture_under_a_moving_crop_does_not_shake() {
    let (one, two) = poses(
        vec![item(1, 1001, at(100.0, 100.0))],
        vec![item(2, 1001, |item| {
            item.transform.position = Vec2::new(400.0, 300.0);
            item.transform.scale = Vec2::new(3.0, 3.0);
            item.transform.crop = Crop {
                left: 201,
                top: 77,
                right: 33,
                bottom: 100,
            };
        })],
    );
    // Where a pixel of the source is on the canvas, whatever is cropped.
    let place = |pose: &Pose| {
        let layer = &pose.list.layers[0];
        layer.transform.apply(PointF::new(
            300.0 - f64::from(layer.crop.left),
            150.0 - f64::from(layer.crop.top),
        ))
    };
    let steps: Vec<PointF> = (0..=1000)
        .map(|step| place(&between(&one, &two, LINEAR, f64::from(step) / 1000.0)))
        .collect();
    for three in steps.windows(3) {
        // An even move: the crop, in whole pixels, adds no step to it.
        let bend = (three[2].x - 2.0 * three[1].x + three[0].x).abs();
        assert!(bend < 0.01, "{bend}");
    }
    let half = between(&one, &two, LINEAR, 0.5);
    let layer = &half.list.layers[0];
    assert_eq!(
        layer.crop.apply(layer.source_size),
        Some(layer.content_size)
    );
    assert_eq!((layer.crop.left, layer.crop.top), (101, 39));
}

#[test]
fn a_motion_interrupted_or_turned_back_does_not_jump() {
    let warm = SourceFilter::ColorCorrection(ColorCorrection {
        brightness: 0.2,
        ..ColorCorrection::default()
    });
    let scenes = collection(vec![
        vec![
            item(1, 1001, at(0.0, 0.0)),
            item(2, 1002, at(1200.0, 100.0)),
            item(3, 1003, at(300.0, 600.0)),
        ],
        vec![
            item(4, 1002, |item| {
                item.transform.position = Vec2::new(200.0, 300.0);
                item.transform.rotation_deg = 120.0;
                item.filters = vec![warm.clone()];
            }),
            item(5, 1001, |item| {
                item.transform.position = Vec2::new(900.0, 500.0);
                item.transform.scale = Vec2::new(1.5, 1.5);
                item.opacity = 0.4;
            }),
            item(6, 1004, at(700.0, 0.0)),
        ],
        vec![
            item(7, 1004, at(0.0, 700.0)),
            item(8, 1002, |item| {
                item.transform.crop.left = 200;
                item.blend = BlendMode::Screen;
            }),
        ],
    ]);
    let [one, two, three] = [1, 2, 3].map(|scene| pose(&scenes, scene));
    for passage in Passage::ALL {
        for easing in [Easing::InOut, Easing::Curve(Bezier::PAST_THE_END)] {
            let motion = Motion {
                enter: passage,
                leave: passage,
                easing,
                ..LINEAR
            };
            for tenth in 1..10 {
                let what = format!("{motion:?} at {tenth}");
                let time = f64::from(tenth) / 10.0;
                let held = between(&one, &two, motion, time);
                // To another scene, back to the first, and changed again.
                for next in [&three, &one] {
                    let started = between(&held, next, motion, 0.0001);
                    assert_no_jump(&held, &started, &what);
                    let again = between(&held, next, motion, time);
                    let back = between(&again, &two, motion, 0.0001);
                    assert_no_jump(&again, &back, &what);
                    // And it ends where it goes, at rest.
                    assert_eq!(&between(&again, &two, motion, 1.0), &two);
                    let end = between(&again, &two, motion, 0.9999);
                    assert_no_jump(&two, &end, &what);
                }
            }
        }
    }
}

#[test]
fn turning_back_takes_the_same_item_again() {
    // Two instances of one source, in the other order in the second scene
    // and told apart by nothing: the draw order pairs them.
    let (one, two) = poses(
        vec![item(1, 1001, at(0.0, 0.0)), item(2, 1001, at(1000.0, 0.0))],
        vec![
            item(3, 1001, at(0.0, 600.0)),
            item(4, 1001, at(1000.0, 600.0)),
        ],
    );
    let held = between(&one, &two, LINEAR, 0.5);
    let back = between(&held, &one, LINEAR, 0.5);
    assert_eq!(back.list.layers.len(), 2);
    let left = corners(&back, 0)[0];
    assert!((left.0 - 0.0).abs() < 1e-6 && (left.1 - 150.0).abs() < 1e-6);
}

#[test]
fn instances_pair_by_name_before_the_order() {
    let named = |name: &str, x: f32| {
        let name = name.to_owned();
        move |item: &mut SceneItem| {
            item.name = Some(name);
            item.transform.position.x = x;
        }
    };
    let (one, two) = poses(
        vec![
            item(1, 1001, named("Face", 0.0)),
            item(2, 1001, named("Whole", 800.0)),
        ],
        vec![
            item(3, 1001, named("Whole", 800.0)),
            item(4, 1001, named("Face", 0.0)),
        ],
    );
    // Each stays where it is.
    let half = between(&one, &two, LINEAR, 0.4);
    let mut places: Vec<f64> = (0..2).map(|index| corners(&half, index)[0].0).collect();
    places.sort_by(f64::total_cmp);
    assert!(places[0].abs() < 1e-6 && (places[1] - 800.0).abs() < 1e-6);
}

#[test]
fn a_shared_nested_scene_pairs_item_by_item_and_its_clip_moves_with_it() {
    let nested = |id: u64, x: f32, scale: f32| {
        let content = ItemContent::Scene(SceneId::from_raw(103));
        let mut item = SceneItem::new(SceneItemId::from_raw(id), content);
        item.transform.position = Vec2::new(x, 0.0);
        item.transform.scale = Vec2::new(scale, scale);
        item
    };
    let scenes = collection(vec![
        vec![nested(1, 0.0, 0.5)],
        vec![nested(2, 960.0, 0.25)],
        // The first goes past the edge of its scene.
        vec![
            item(5, 1001, at(-100.0, 0.0)),
            item(6, 1002, at(500.0, 0.0)),
        ],
        vec![item(7, 1001, at(0.0, 0.0))],
    ]);
    let half = between(&pose(&scenes, 1), &pose(&scenes, 2), LINEAR, 0.5);
    assert_eq!(half.list.layers.len(), 2);
    for layer in &half.list.layers {
        assert_eq!(layer.clips.len(), 1);
        let edge = layer.clips[0].to_canvas.apply(PointF::new(0.0, 0.0));
        assert!((edge.x - 480.0).abs() < 1e-6 && edge.y.abs() < 1e-6);
    }
    // -100 in a scene at 480 drawn at 0.375 of its size.
    assert!((corners(&half, 0)[0].0 - 442.5).abs() < 1e-6);
    // Out of the nested scene, the clip opens from its edges to all.
    let (inside, outside) = (pose(&scenes, 1), pose(&scenes, 4));
    for (time, near) in [(0.001, true), (0.999, false)] {
        let layer = &between(&inside, &outside, LINEAR, time).list.layers[0];
        let clip = layer.clips[0];
        let edge = clip.to_canvas.apply(PointF::new(1920.0, 540.0)).x;
        assert_eq!(edge < 1000.0, near, "{edge}");
        assert!(near || edge > 1920.0);
    }
}

#[test]
fn a_group_comes_and_goes_as_one() {
    let group = |id: u64| {
        let members = vec![
            item(id + 1, 1001, at(0.0, 0.0)),
            item(id + 2, 1002, at(700.0, 400.0)),
        ];
        let mut group = SceneItem::new(SceneItemId::from_raw(id), ItemContent::Group(members));
        group.transform.position = Vec2::new(300.0, 200.0);
        group
    };
    let (one, two) = poses(vec![group(1)], vec![]);
    let apart = |pose: &Pose| {
        let (first, second) = (corners(pose, 0)[0], corners(pose, 1)[0]);
        (second.0 - first.0, second.1 - first.1)
    };
    let leave = |leave| Motion { leave, ..LINEAR };
    for side in [Side::Left, Side::Right, Side::Top, Side::Bottom] {
        let motion = leave(Passage::Slide(side));
        let (x, y) = apart(&between(&one, &two, motion, 0.5));
        assert!((x - 700.0).abs() < 1e-6 && (y - 400.0).abs() < 1e-6);
        let gone = between(&one, &two, motion, 0.9999);
        assert_eq!(seen(&gone), Vec::new(), "{side:?}");
        // And coming from there.
        let enter = Motion {
            enter: Passage::Slide(side),
            ..LINEAR
        };
        assert_eq!(seen(&between(&two, &one, enter, 0.0001)), Vec::new());
    }
    let (x, y) = apart(&between(&one, &two, leave(Passage::Scale), 0.5));
    assert!((x - 350.0).abs() < 1e-6 && (y - 200.0).abs() < 1e-6);
    let faded = between(&one, &two, leave(Passage::Fade), 0.25);
    assert!((faded.effects[0].opacity() - 0.75).abs() < 1e-6);
}

#[test]
fn a_blurred_background_fades_whatever_the_passage() {
    let (one, two) = poses(
        vec![item(1, 1001, |item| item.blurred_background = true)],
        vec![],
    );
    let motion = Motion {
        leave: Passage::Slide(Side::Left),
        ..LINEAR
    };
    let half = between(&one, &two, motion, 0.5);
    assert_eq!(half.list.layers.len(), 2);
    assert!(half.list.layers[0].background);
    assert_eq!(half.list.layers[0].transform, one.list.layers[0].transform);
    assert!((half.effects[0].opacity() - 0.5).abs() < 1e-6);
    assert!((half.effects[1].opacity() - 1.0).abs() < 1e-6);
}

#[test]
fn other_filters_give_way_without_a_hole() {
    let hidden = ColorCorrection {
        opacity: 0.0,
        ..ColorCorrection::default()
    };
    let gray = ColorCorrection {
        saturation: 0.0,
        ..ColorCorrection::default()
    };
    let filtered = |correction: ColorCorrection| {
        move |item: &mut SceneItem| {
            item.filters = vec![SourceFilter::ColorCorrection(correction)];
        }
    };
    let (one, two) = poses(
        vec![item(1, 1001, |_| {})],
        vec![item(2, 1001, filtered(gray))],
    );
    for step in 1..100 {
        let pose = between(&one, &two, LINEAR, f64::from(step) / 100.0);
        assert_eq!(pose.list.layers.len(), 2);
        assert_eq!(pose.list.layers[0].transform, pose.list.layers[1].transform);
        let covered = 1.0 - (1.0 - pose.effects[0].opacity()) * (1.0 - pose.effects[1].opacity());
        assert!((covered - 1.0).abs() < 1e-6, "{covered} at {step}");
    }
    // Only the opacity differs: one layer, even from a filter that hides it.
    let (one, two) = poses(
        vec![item(1, 1001, filtered(hidden))],
        vec![item(2, 1001, filtered(ColorCorrection::default()))],
    );
    let half = between(&one, &two, LINEAR, 0.5);
    assert_eq!(half.list.layers.len(), 1);
    assert!((half.effects[0].opacity() - 0.5).abs() < 1e-6);
    let back = between(&two, &one, LINEAR, 0.5);
    assert!((back.effects[0].opacity() - 0.5).abs() < 1e-6);
}

#[test]
fn the_order_changes_once_half_way() {
    let (one, two) = poses(
        vec![
            item(1, 1001, |_| {}),
            item(2, 1002, |_| {}),
            item(3, 1003, |_| {}),
        ],
        vec![
            item(4, 1002, |_| {}),
            item(5, 1004, |_| {}),
            item(6, 1001, |_| {}),
        ],
    );
    let order = |time| -> Vec<u64> {
        let pose = between(&one, &two, LINEAR, time);
        let layers = pose.list.layers.iter();
        layers.map(|layer| layer.source.get() - 1000).collect()
    };
    // What comes or goes stays over its neighbor.
    assert_eq!(order(0.4), [1, 2, 4, 3]);
    assert_eq!(order(0.6), [2, 3, 4, 1]);
}

#[test]
fn a_curve_past_its_end_keeps_every_layer_drawable() {
    let (one, two) = poses(
        vec![item(1, 1001, |item| {
            item.transform.scale = Vec2::new(3.0, 3.0);
            item.transform.crop.left = 600;
        })],
        vec![item(2, 1001, |item| {
            item.transform.scale = Vec2::new(0.001, 0.001);
            item.opacity = 0.1;
        })],
    );
    let motion = Motion {
        easing: Easing::Curve(Bezier::new([0, 2000, 1000, 2000]).unwrap()),
        ..LINEAR
    };
    for step in 1..100 {
        let pose = between(&one, &two, motion, f64::from(step) / 100.0);
        let layer = &pose.list.layers[0];
        assert!(layer.transform.determinant() > 0.0);
        assert_eq!(layer.crop.apply(SOURCE), Some(layer.content_size));
        assert!((0.0..=1.0).contains(&pose.effects[0].opacity()));
    }
}

#[test]
fn many_changes_of_mind_do_not_pile_up_layers() {
    let filtered = |brightness: f32| {
        move |item: &mut SceneItem| {
            let correction = ColorCorrection {
                brightness,
                ..ColorCorrection::default()
            };
            item.filters = vec![SourceFilter::ColorCorrection(correction)];
        }
    };
    let scenes = collection(vec![
        vec![item(1, 1001, filtered(0.1))],
        vec![item(2, 1001, filtered(0.2))],
        vec![item(3, 1001, filtered(0.3))],
    ]);
    let ends = [1, 2, 3].map(|scene| pose(&scenes, scene));
    let mut held = ends[0].clone();
    for turn in 0..200 {
        held = between(&held, &ends[(turn + 1) % 3], LINEAR, 0.55);
        assert!(held.list.layers.len() <= 12, "{}", held.list.layers.len());
    }
}
