//! Tests of the arrangement geometry: layout, hit testing, and the
//! invariants of moving, resizing, cropping and snapping.

use openrecord_domain::canvas::Size;
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::scene::{
    render_list, Affine2, Alignment, Bounds, BoundsFit, Crop, ItemContent, PointF, Scene,
    SceneCollection, SceneItem, Transform, Vec2,
};
use openrecord_domain::source::{Source, SourceKind};

use super::edit::Handle;
use super::edit::{cropped, handle_at, resized, Side, MIN_SIDE};
use super::snap::upright;
use super::*;

const CANVAS: Size = Size::new(1920, 1080);
const SCENE: u64 = 100;
const EPSILON: f64 = 1e-3;

fn id(raw: u64) -> SceneItemId {
    SceneItemId::from_raw(raw)
}

fn color(raw: u64, width: u32, height: u32) -> Source {
    Source::new(
        SourceId::from_raw(1000 + raw),
        "Color",
        SourceKind::Color {
            rgba: 0,
            size: Size::new(width, height),
        },
    )
}

fn item(raw: u64, source: u64, transform: Transform) -> SceneItem {
    SceneItem {
        transform,
        ..SceneItem::new(
            id(raw),
            ItemContent::Source(SourceId::from_raw(1000 + source)),
        )
    }
}

fn group(raw: u64, transform: Transform, members: Vec<SceneItem>) -> SceneItem {
    SceneItem {
        transform,
        ..SceneItem::new(id(raw), ItemContent::Group(members))
    }
}

fn collection(sources: Vec<Source>, items: Vec<SceneItem>) -> SceneCollection {
    let scene = Scene {
        id: SceneId::from_raw(SCENE),
        name: "Scene".into(),
        items,
        mobile_items: None,
    };
    SceneCollection::from_parts("Show".into(), sources, vec![scene]).unwrap()
}

fn no_sizes(_: SourceId) -> Option<Size> {
    None
}

fn lay_out(collection: &SceneCollection) -> Layout {
    layout(collection, SceneId::from_raw(SCENE), CANVAS, &no_sizes)
}

/// A 200 × 100 colour as item 1, alone in the scene.
fn single(transform: Transform) -> Placed {
    let collection = collection(vec![color(1, 200, 100)], vec![item(1, 1, transform)]);
    lay_out(&collection).item(id(1)).unwrap().clone()
}

/// A 200 × 100 colour as item 1 inside group 2, turned and scaled evenly.
fn grouped(transform: Transform) -> Placed {
    let group_transform = Transform {
        position: Vec2::new(300.0, 200.0),
        rotation_deg: 30.0,
        scale: Vec2::new(1.5, 1.5),
        ..Transform::IDENTITY
    };
    let collection = collection(
        vec![color(1, 200, 100)],
        vec![group(2, group_transform, vec![item(1, 1, transform)])],
    );
    lay_out(&collection).item(id(1)).unwrap().clone()
}

fn transform(
    alignment: Alignment,
    rotation: f32,
    scale: Vec2,
    bounds: Option<Bounds>,
) -> Transform {
    Transform {
        position: Vec2::new(640.0, 360.0),
        alignment,
        scale,
        rotation_deg: rotation,
        crop: Crop {
            left: 10,
            top: 5,
            right: 20,
            bottom: 0,
        },
        bounds,
    }
}

/// Every combination the invariants are checked on.
fn variants() -> Vec<Transform> {
    let bounds = [
        None,
        Some(Bounds {
            size: Vec2::new(400.0, 300.0),
            fit: BoundsFit::Contain,
            align: Alignment::Center,
        }),
        Some(Bounds {
            size: Vec2::new(150.0, 400.0),
            fit: BoundsFit::Cover,
            align: Alignment::BottomRight,
        }),
        Some(Bounds {
            size: Vec2::new(500.0, 120.0),
            fit: BoundsFit::Stretch,
            align: Alignment::TopLeft,
        }),
    ];
    let scales = [
        Vec2::new(1.0, 1.0),
        Vec2::new(-2.0, 0.5),
        Vec2::new(1.5, -1.5),
    ];
    let mut all = Vec::new();
    for alignment in Alignment::ALL {
        for rotation in [0.0, 90.0, 37.0] {
            for scale in scales {
                for bounds in bounds {
                    all.push(transform(alignment, rotation, scale, bounds));
                }
            }
        }
    }
    all
}

fn close(a: PointF, b: PointF) -> bool {
    (a.x - b.x).abs() < EPSILON && (a.y - b.y).abs() < EPSILON
}

fn assert_close(a: PointF, b: PointF, what: &str) {
    assert!(close(a, b), "{what}: {a:?} != {b:?}");
}

/// The canvas point of the source pixel corner `(u, v)`, before any crop,
/// as the preview draws it.
fn source_point(placed: &Placed, transform: &Transform, u: f64, v: f64) -> PointF {
    let content = placed.content.unwrap();
    let cropped = transform.crop.apply(content.uncropped).unwrap();
    let map = placed
        .parent
        .compose(transform.matrix((f64::from(cropped.width), f64::from(cropped.height))));
    map.apply(PointF::new(
        u - f64::from(transform.crop.left),
        v - f64::from(transform.crop.top),
    ))
}

fn relaid(placed: &Placed, transform: Transform) -> Placed {
    placed.with_transform(transform).unwrap()
}

// ---------------------------------------------------------------------
// Layout and hit testing
// ---------------------------------------------------------------------

#[test]
fn every_box_is_the_drawn_content() {
    let group_transform = Transform {
        position: Vec2::new(300.0, 200.0),
        rotation_deg: 30.0,
        scale: Vec2::new(1.5, 1.5),
        ..Transform::IDENTITY
    };
    for transform in variants() {
        for in_group in [false, true] {
            let member = item(1, 1, transform);
            let items = if in_group {
                vec![group(2, group_transform, vec![member])]
            } else {
                vec![member]
            };
            let collection = collection(vec![color(1, 200, 100)], items);
            let placed = lay_out(&collection).item(id(1)).unwrap().clone();
            let list =
                render_list(&collection, SceneId::from_raw(SCENE), CANVAS, &no_sizes).unwrap();
            let layer = &list.layers[0];
            let (width, height) = (
                f64::from(layer.content_size.width),
                f64::from(layer.content_size.height),
            );
            let drawn = [(0.0, 0.0), (width, 0.0), (width, height), (0.0, height)]
                .map(|(x, y)| layer.transform.apply(PointF::new(x, y)));
            for corner in placed.corners() {
                assert!(
                    drawn.iter().any(|point| close(*point, corner)),
                    "{transform:?} (in a group: {in_group}): corner {corner:?} not drawn"
                );
            }
        }
    }
}

#[test]
fn a_bounded_box_hugs_the_fitted_content() {
    // 200 × 100 contained in 400 × 300 bounds centred on (100, 50).
    let contained = single(Transform {
        position: Vec2::new(100.0, 50.0),
        alignment: Alignment::Center,
        bounds: Some(Bounds {
            size: Vec2::new(400.0, 300.0),
            fit: BoundsFit::Contain,
            align: Alignment::Center,
        }),
        ..Transform::IDENTITY
    });
    assert_eq!(contained.size, (400.0, 200.0));
    assert_close(
        contained.point((0.0, 0.0)),
        PointF::new(-100.0, -50.0),
        "top-left",
    );
    assert_close(
        contained.point((0.5, 0.5)),
        PointF::new(100.0, 50.0),
        "centre",
    );
    // Covering 100 × 100 bounds from their top-left, it overflows them.
    let covering = single(Transform {
        bounds: Some(Bounds {
            size: Vec2::new(100.0, 100.0),
            fit: BoundsFit::Cover,
            align: Alignment::TopLeft,
        }),
        ..Transform::IDENTITY
    });
    assert_eq!(covering.size, (200.0, 100.0));
    assert_close(
        covering.point((1.0, 1.0)),
        PointF::new(200.0, 100.0),
        "bottom-right",
    );
    // A press hits the picture, not the empty part of the bounds.
    let collection = collection(
        vec![color(1, 200, 100)],
        vec![item(1, 1, contained.transform)],
    );
    let layout = lay_out(&collection);
    assert_eq!(layout.hit(PointF::new(100.0, -75.0)), None);
    assert_eq!(layout.hit(PointF::new(100.0, -40.0)), Some(&[id(1)][..]));
}

#[test]
fn a_group_box_surrounds_its_members_in_its_own_axes() {
    let collection = collection(
        vec![color(1, 100, 50), color(2, 10, 10)],
        vec![group(
            3,
            Transform {
                position: Vec2::new(500.0, 500.0),
                rotation_deg: 90.0,
                ..Transform::IDENTITY
            },
            vec![
                item(1, 1, Transform::IDENTITY),
                item(
                    2,
                    2,
                    Transform {
                        position: Vec2::new(200.0, 100.0),
                        ..Transform::IDENTITY
                    },
                ),
            ],
        )],
    );
    let layout = lay_out(&collection);
    let ids: Vec<u64> = layout
        .items()
        .iter()
        .map(|placed| placed.id.get())
        .collect();
    assert_eq!(ids, [3, 1, 2], "a group comes before its members");
    let group = layout.item(id(3)).unwrap();
    assert_eq!(group.shape, Shape::Group);
    assert_eq!(group.size, (210.0, 110.0));
    // Turned a quarter clockwise about (500, 500): x runs down the canvas.
    assert_close(group.point((0.0, 0.0)), PointF::new(500.0, 500.0), "origin");
    assert_close(
        group.point((1.0, 0.0)),
        PointF::new(500.0, 710.0),
        "far end",
    );
}

#[test]
fn hidden_and_unsized_items_are_left_out() {
    let mut hidden = item(1, 1, Transform::IDENTITY);
    hidden.visible = false;
    let image = Source::new(
        SourceId::from_raw(1002),
        "Image",
        SourceKind::Image { file: None },
    );
    let collection = collection(
        vec![color(1, 100, 100), image],
        vec![hidden, item(2, 2, Transform::IDENTITY)],
    );
    assert_eq!(lay_out(&collection).items(), []);
    let sized = layout(&collection, SceneId::from_raw(SCENE), CANVAS, &|source| {
        (source == SourceId::from_raw(1002)).then_some(Size::new(64, 32))
    });
    assert_eq!(sized.item(id(2)).unwrap().size, (64.0, 32.0));
}

#[test]
fn the_front_most_box_is_hit_and_a_group_is_picked_whole() {
    let collection = collection(
        vec![color(1, 100, 100), color(2, 100, 100)],
        vec![
            item(1, 1, Transform::IDENTITY),
            group(
                3,
                Transform::IDENTITY,
                vec![item(
                    2,
                    2,
                    Transform {
                        position: Vec2::new(50.0, 50.0),
                        ..Transform::IDENTITY
                    },
                )],
            ),
        ],
    );
    let layout = lay_out(&collection);
    assert_eq!(layout.hit(PointF::new(10.0, 10.0)), Some(&[id(1)][..]));
    assert_eq!(
        layout.hit(PointF::new(75.0, 75.0)),
        Some(&[id(3), id(2)][..])
    );
    assert_eq!(layout.hit(PointF::new(500.0, 500.0)), None);
    let path = [id(3), id(2)];
    assert_eq!(pick(&path, &[]), Some(id(3)));
    assert_eq!(pick(&path, &[id(3)]), Some(id(3)));
    assert_eq!(pick(&path, &[id(2)]), Some(id(2)), "a selected member");
}

#[test]
fn a_turned_box_is_hit_inside_only() {
    let placed = single(Transform {
        position: Vec2::new(500.0, 500.0),
        alignment: Alignment::Center,
        rotation_deg: 45.0,
        ..Transform::IDENTITY
    });
    assert!(placed.contains(PointF::new(500.0, 500.0)));
    // Near the unturned box's bottom-left corner, outside the turned one.
    assert!(!placed.contains(PointF::new(405.0, 545.0)));
    assert!(placed.contains(PointF::new(405.0, 455.0)));
}

// ---------------------------------------------------------------------
// Move
// ---------------------------------------------------------------------

#[test]
fn a_move_shifts_the_box_by_the_canvas_delta() {
    let delta = PointF::new(37.5, -12.25);
    for start in variants().into_iter().flat_map(|t| [single(t), grouped(t)]) {
        let after = relaid(&start, moved(&start, delta));
        for fractions in [(0.0, 0.0), (1.0, 0.3), (0.5, 1.0)] {
            let before = start.point(fractions);
            assert_close(
                after.point(fractions),
                PointF::new(before.x + delta.x, before.y + delta.y),
                "moved point",
            );
        }
    }
}

#[test]
fn a_group_moves_with_its_members() {
    let collection = collection(
        vec![color(1, 100, 50)],
        vec![group(
            2,
            Transform {
                position: Vec2::new(10.0, 10.0),
                rotation_deg: 20.0,
                ..Transform::IDENTITY
            },
            vec![item(1, 1, Transform::IDENTITY)],
        )],
    );
    let layout = lay_out(&collection);
    let group = layout.item(id(2)).unwrap();
    let after = relaid(group, moved(group, PointF::new(5.0, 7.0)));
    let before = group.point((1.0, 1.0));
    assert_close(
        after.point((1.0, 1.0)),
        PointF::new(before.x + 5.0, before.y + 7.0),
        "corner",
    );
}

// ---------------------------------------------------------------------
// Resize
// ---------------------------------------------------------------------

#[test]
fn a_resize_keeps_the_opposite_handle_in_place() {
    for start in variants().into_iter().flat_map(|t| [single(t), grouped(t)]) {
        for handle in Handle::ALL {
            let grabbed = start.point(handle.fractions());
            let pointer = PointF::new(grabbed.x + 23.0, grabbed.y + 17.0);
            for keep_aspect in [false, true] {
                let resized = resized(&start, handle, pointer, keep_aspect).unwrap();
                let after = relaid(&start, resized);
                let (hx, hy) = handle.fractions();
                assert_close(
                    after.point((1.0 - hx, 1.0 - hy)),
                    start.point((1.0 - hx, 1.0 - hy)),
                    &format!("{handle:?} of {:?}", start.transform),
                );
                assert_eq!(after.transform.scale.x < 0.0, start.transform.scale.x < 0.0);
                assert_eq!(after.transform.scale.y < 0.0, start.transform.scale.y < 0.0);
            }
        }
    }
}

#[test]
fn a_free_resize_brings_the_handle_to_the_pointer() {
    let start = single(transform(
        Alignment::Center,
        37.0,
        Vec2::new(-1.0, 1.0),
        None,
    ));
    let handle = Handle::new(Side::End, Side::End).unwrap();
    let grabbed = start.point(handle.fractions());
    let pointer = PointF::new(grabbed.x + 40.0, grabbed.y - 10.0);
    let after = relaid(&start, resized(&start, handle, pointer, false).unwrap());
    assert_close(after.point(handle.fractions()), pointer, "handle");
}

#[test]
fn a_corner_keeps_the_aspect_ratio_unless_freed() {
    let start = single(Transform::IDENTITY);
    let handle = Handle::new(Side::End, Side::End).unwrap();
    let kept = relaid(
        &start,
        resized(&start, handle, PointF::new(300.0, 120.0), true).unwrap(),
    );
    assert!(
        (kept.size.0 / kept.size.1 - 2.0).abs() < 1e-6,
        "{:?}",
        kept.size
    );
    let free = relaid(
        &start,
        resized(&start, handle, PointF::new(300.0, 120.0), false).unwrap(),
    );
    assert!((free.size.0 - 300.0).abs() < 1e-3 && (free.size.1 - 120.0).abs() < 1e-3);
}

#[test]
fn an_edge_changes_one_side() {
    let start = single(Transform::IDENTITY);
    let right = Handle::new(Side::End, Side::Middle).unwrap();
    let after = relaid(
        &start,
        resized(&start, right, PointF::new(250.0, 400.0), true).unwrap(),
    );
    assert!((after.size.0 - 250.0).abs() < 1e-3);
    assert!((after.size.1 - 100.0).abs() < 1e-3);
}

#[test]
fn a_resize_never_flips_or_vanishes() {
    let start = single(Transform::IDENTITY);
    for handle in Handle::ALL {
        let far = start.point((1.0 - handle.fractions().0, 1.0 - handle.fractions().1));
        let past = PointF::new(far.x * 3.0 - 400.0, far.y * 3.0 - 400.0);
        for keep_aspect in [false, true] {
            let after = relaid(&start, resized(&start, handle, past, keep_aspect).unwrap());
            assert!(after.size.0 >= MIN_SIDE - 1e-6 && after.size.1 >= MIN_SIDE - 1e-6);
            assert!(after.transform.scale.x > 0.0 && after.transform.scale.y > 0.0);
        }
    }
}

#[test]
fn a_bounded_resize_makes_the_new_box_the_bounds() {
    // 200 × 100 contained in 400 × 300: drawn 400 × 200, from y = 50.
    let start = single(Transform {
        scale: Vec2::new(-1.0, 1.0),
        bounds: Some(Bounds {
            size: Vec2::new(400.0, 300.0),
            fit: BoundsFit::Contain,
            align: Alignment::Center,
        }),
        ..Transform::IDENTITY
    });
    // A corner that keeps the aspect ratio keeps the fit.
    let corner = Handle::new(Side::End, Side::End).unwrap();
    let kept = resized(&start, corner, PointF::new(600.0, 300.0), true).unwrap();
    let bounds = kept.bounds.unwrap();
    assert_eq!(
        (bounds.fit, kept.scale),
        (BoundsFit::Contain, Vec2::new(-1.0, 1.0))
    );
    let after = relaid(&start, kept);
    assert!(
        (after.size.0 / after.size.1 - 2.0).abs() < 1e-6,
        "{after:?}"
    );
    assert!((f64::from(bounds.size.x) - after.size.0).abs() < EPSILON);
    assert!((f64::from(bounds.size.y) - after.size.1).abs() < EPSILON);
    assert_close(
        after.point((0.0, 0.0)),
        PointF::new(0.0, 50.0),
        "fixed corner",
    );
    // An edge changes the aspect ratio: the content is stretched.
    let edge = Handle::new(Side::End, Side::Middle).unwrap();
    let stretched = resized(&start, edge, PointF::new(600.0, 10.0), false).unwrap();
    let bounds = stretched.bounds.unwrap();
    assert_eq!(stretched.scale, Vec2::new(-1.0, 1.0));
    assert_eq!(bounds.size, Vec2::new(600.0, 200.0));
    assert_eq!(bounds.fit, BoundsFit::Stretch);
    let after = relaid(&start, stretched);
    assert_close(after.point((1.0, 0.5)), PointF::new(600.0, 150.0), "handle");
    assert_close(
        after.point((0.0, 0.5)),
        PointF::new(0.0, 150.0),
        "fixed edge",
    );
}

#[test]
fn a_group_has_no_handles() {
    let collection = collection(
        vec![color(1, 100, 50)],
        vec![group(
            2,
            Transform::IDENTITY,
            vec![item(1, 1, Transform::IDENTITY)],
        )],
    );
    let layout = lay_out(&collection);
    let group = layout.item(id(2)).unwrap();
    assert_eq!(handle_at(group, PointF::new(0.0, 0.0), 10.0), None);
    let corner = Handle::new(Side::End, Side::End).unwrap();
    assert_eq!(resized(group, corner, PointF::new(5.0, 5.0), false), None);
}

#[test]
fn the_nearest_handle_within_reach_is_found() {
    let start = single(Transform::IDENTITY);
    assert_eq!(
        handle_at(&start, PointF::new(198.0, 52.0), 6.0),
        Handle::new(Side::End, Side::Middle)
    );
    assert_eq!(handle_at(&start, PointF::new(150.0, 52.0), 6.0), None);
}

// ---------------------------------------------------------------------
// Crop
// ---------------------------------------------------------------------

#[test]
fn a_crop_keeps_the_remaining_pixels_in_place() {
    for start in variants().into_iter().flat_map(|t| [single(t), grouped(t)]) {
        for handle in Handle::ALL.into_iter().filter(|handle| !handle.is_corner()) {
            let grabbed = start.point(handle.fractions());
            let inward = start.point((0.5, 0.5));
            let pointer = PointF::new(
                grabbed.x + (inward.x - grabbed.x) * 0.3,
                grabbed.y + (inward.y - grabbed.y) * 0.3,
            );
            let Some(cropped) = cropped(&start, handle, pointer) else {
                panic!("no crop for {handle:?} of {:?}", start.transform);
            };
            assert!(cropped.bounds.is_none());
            assert_ne!(
                cropped.crop, start.transform.crop,
                "{handle:?} cropped nothing"
            );
            // A source pixel that survives on every side: the centre of
            // what remains.
            let crop = cropped.crop;
            let source = start.content.unwrap().uncropped;
            let u = f64::from(crop.left) + f64::from(source.width - crop.left - crop.right) / 2.0;
            let v = f64::from(crop.top) + f64::from(source.height - crop.top - crop.bottom) / 2.0;
            let before = source_point(&start, &start.transform, u, v);
            let after = relaid(&start, cropped);
            assert_close(
                source_point(&after, &cropped, u, v),
                before,
                &format!("{handle:?} of {:?}", start.transform),
            );
        }
    }
}

#[test]
fn a_crop_takes_the_edge_under_the_handle() {
    let start = single(Transform::IDENTITY);
    let left = Handle::new(Side::Start, Side::Middle).unwrap();
    let cropped_left = cropped(&start, left, PointF::new(30.4, 50.0)).unwrap();
    assert_eq!(
        cropped_left.crop,
        Crop {
            left: 30,
            ..Crop::NONE
        }
    );
    assert_close(
        relaid(&start, cropped_left).point((0.0, 0.0)),
        PointF::new(30.0, 0.0),
        "the left edge follows",
    );
    let mirrored = single(Transform {
        scale: Vec2::new(-1.0, 1.0),
        ..Transform::IDENTITY
    });
    let mirrored = cropped(&mirrored, left, PointF::new(30.0, 50.0)).unwrap();
    assert_eq!(
        mirrored.crop,
        Crop {
            right: 30,
            ..Crop::NONE
        },
        "a mirror swaps the edges"
    );
}

#[test]
fn a_crop_leaves_at_least_one_pixel_and_can_be_undone_outward() {
    let start = single(Transform {
        crop: Crop {
            left: 20,
            ..Crop::NONE
        },
        ..Transform::IDENTITY
    });
    let left = Handle::new(Side::Start, Side::Middle).unwrap();
    let all = cropped(&start, left, PointF::new(5000.0, 50.0)).unwrap();
    assert_eq!(all.crop.left, 199);
    let back = cropped(&start, left, PointF::new(-5000.0, 50.0)).unwrap();
    assert_eq!(back.crop.left, 0);
    let corner = Handle::new(Side::Start, Side::Start).unwrap();
    assert_eq!(cropped(&start, corner, PointF::new(10.0, 10.0)), None);
}

// ---------------------------------------------------------------------
// Snapping
// ---------------------------------------------------------------------

#[test]
fn a_move_snaps_to_the_canvas_centre_and_draws_its_guide() {
    let collection = collection(
        vec![color(1, 200, 100)],
        vec![item(1, 1, Transform::IDENTITY)],
    );
    let layout = lay_out(&collection);
    let start = layout.item(id(1)).unwrap().clone();
    let drag = Drag::new(
        start.clone(),
        Action::Move,
        PointF::new(10.0, 10.0),
        CANVAS,
        &layout,
    );
    // The box's centre, at (100, 50), comes 4 pixels short of 960.
    let (transform, guides) = drag.to(PointF::new(866.0, 10.0), false, 8.0).unwrap();
    assert_eq!(transform.position, Vec2::new(860.0, 0.0));
    assert_eq!(guides, [Guide::Vertical(960.0), Guide::Horizontal(0.0)]);
    let (far, none) = drag.to(PointF::new(850.0, 300.0), false, 8.0).unwrap();
    assert_eq!(far.position, Vec2::new(840.0, 290.0));
    assert_eq!(none, Vec::<Guide>::new());
}

#[test]
fn a_move_snaps_to_another_box_but_not_to_itself() {
    let collection = collection(
        vec![color(1, 200, 100), color(2, 50, 50)],
        vec![
            item(1, 1, Transform::IDENTITY),
            item(
                2,
                2,
                Transform {
                    position: Vec2::new(500.0, 500.0),
                    ..Transform::IDENTITY
                },
            ),
        ],
    );
    let layout = lay_out(&collection);
    let start = layout.item(id(2)).unwrap().clone();
    let drag = Drag::new(
        start,
        Action::Move,
        PointF::new(510.0, 510.0),
        CANVAS,
        &layout,
    );
    // Its left edge comes 3 pixels past item 1's right edge, at 200.
    let (transform, guides) = drag.to(PointF::new(213.0, 610.0), false, 8.0).unwrap();
    assert_eq!(transform.position.x, 200.0);
    assert!(guides.contains(&Guide::Vertical(200.0)));
}

#[test]
fn a_turned_box_does_not_snap() {
    let collection = collection(
        vec![color(1, 200, 100)],
        vec![item(
            1,
            1,
            Transform {
                rotation_deg: 37.0,
                ..Transform::IDENTITY
            },
        )],
    );
    let layout = lay_out(&collection);
    let start = layout.item(id(1)).unwrap().clone();
    assert!(upright(&start).is_none());
    let drag = Drag::new(start, Action::Move, PointF::default(), CANVAS, &layout);
    let (transform, guides) = drag.to(PointF::new(3.0, 2.0), false, 8.0).unwrap();
    assert_eq!(transform.position, Vec2::new(3.0, 2.0));
    assert_eq!(guides, Vec::<Guide>::new());
}

#[test]
fn a_resize_snaps_its_moving_edge() {
    let collection = collection(
        vec![color(1, 200, 100)],
        vec![item(1, 1, Transform::IDENTITY)],
    );
    let layout = lay_out(&collection);
    let start = layout.item(id(1)).unwrap().clone();
    let right = Handle::new(Side::End, Side::Middle).unwrap();
    let drag = Drag::new(
        start.clone(),
        Action::Resize(right),
        PointF::new(200.0, 50.0),
        CANVAS,
        &layout,
    );
    let (transform, guides) = drag.to(PointF::new(955.0, 50.0), false, 8.0).unwrap();
    let after = relaid(&start, transform);
    assert!((after.size.0 - 960.0).abs() < 1e-3, "{:?}", after.size);
    assert_eq!(guides, [Guide::Vertical(960.0)]);
    // A corner keeping the aspect ratio snaps the nearer edge.
    let corner = Handle::new(Side::End, Side::End).unwrap();
    let drag = Drag::new(
        start.clone(),
        Action::Resize(corner),
        PointF::new(200.0, 100.0),
        CANVAS,
        &layout,
    );
    let (transform, guides) = drag.to(PointF::new(1915.0, 957.5), false, 8.0).unwrap();
    let after = relaid(&start, transform);
    assert!((after.size.0 - 1920.0).abs() < 1e-3, "{:?}", after.size);
    assert!((after.size.0 / after.size.1 - 2.0).abs() < 1e-6);
    assert_eq!(guides, [Guide::Vertical(1920.0)]);
}

// ---------------------------------------------------------------------
// Press and drag
// ---------------------------------------------------------------------

#[test]
fn a_press_prefers_a_selected_handle_then_the_item_under_it() {
    let mut locked = item(
        2,
        2,
        Transform {
            position: Vec2::new(500.0, 500.0),
            ..Transform::IDENTITY
        },
    );
    locked.locked = true;
    let collection = collection(
        vec![color(1, 200, 100), color(2, 50, 50)],
        vec![item(1, 1, Transform::IDENTITY), locked],
    );
    let layout = lay_out(&collection);
    let right = Handle::new(Side::End, Side::Middle).unwrap();
    let corner = Handle::new(Side::End, Side::End).unwrap();
    let at_edge = PointF::new(201.0, 50.0);
    assert_eq!(
        press(&layout, &[id(1)], at_edge, 6.0, false, false),
        Press::Select {
            item: id(1),
            drag: Some(Action::Resize(right))
        }
    );
    assert_eq!(
        press(&layout, &[id(1)], at_edge, 6.0, false, true),
        Press::Select {
            item: id(1),
            drag: Some(Action::Crop(right))
        }
    );
    assert_eq!(
        press(
            &layout,
            &[id(1)],
            PointF::new(199.0, 99.0),
            6.0,
            false,
            true
        ),
        Press::Select {
            item: id(1),
            drag: Some(Action::Resize(corner))
        },
        "Alt does not crop from a corner"
    );
    assert_eq!(
        press(&layout, &[], at_edge, 6.0, false, false),
        Press::Clear,
        "an unselected item shows no handles"
    );
    assert_eq!(
        press(&layout, &[], PointF::new(20.0, 20.0), 6.0, false, false),
        Press::Select {
            item: id(1),
            drag: Some(Action::Move)
        }
    );
    assert_eq!(
        press(&layout, &[], PointF::new(520.0, 520.0), 6.0, false, false),
        Press::Select {
            item: id(2),
            drag: None
        },
        "a locked item is selected but not dragged"
    );
    assert_eq!(
        press(
            &layout,
            &[id(1)],
            PointF::new(520.0, 520.0),
            6.0,
            true,
            false
        ),
        Press::Toggle(id(2))
    );
    assert_eq!(
        press(
            &layout,
            &[id(1)],
            PointF::new(900.0, 900.0),
            6.0,
            true,
            false
        ),
        Press::Nothing
    );
}

#[test]
fn grabbing_a_handle_off_centre_does_not_jump() {
    let collection = collection(
        vec![color(1, 200, 100)],
        vec![item(1, 1, Transform::IDENTITY)],
    );
    let layout = lay_out(&collection);
    let start = layout.item(id(1)).unwrap().clone();
    let right = Handle::new(Side::End, Side::Middle).unwrap();
    let drag = Drag::new(
        start.clone(),
        Action::Resize(right),
        PointF::new(204.0, 47.0),
        CANVAS,
        &layout,
    );
    let (transform, _) = drag.to(PointF::new(204.0, 47.0), false, 0.0).unwrap();
    assert_eq!(relaid(&start, transform).size, start.size);
}

// ---------------------------------------------------------------------
// Placing on the canvas
// ---------------------------------------------------------------------

#[test]
fn centring_puts_the_box_centre_on_the_canvas_centre() {
    for start in variants().into_iter().flat_map(|t| [single(t), grouped(t)]) {
        let after = relaid(&start, centered(&start, CANVAS));
        assert_close(after.point((0.5, 0.5)), PointF::new(960.0, 540.0), "centre");
    }
}

#[test]
fn filling_fits_the_canvas_even_inside_a_turned_group() {
    for start in [single(Transform::IDENTITY), grouped(Transform::IDENTITY)] {
        for fit in [BoundsFit::Contain, BoundsFit::Stretch] {
            let after = relaid(&start, filled(start.transform, start.parent, CANVAS, fit));
            // The 2:1 content fits the canvas's width, centred; stretched,
            // it covers the canvas.
            let (top, bottom) = match fit {
                BoundsFit::Contain => (60.0, 1020.0),
                _ => (0.0, 1080.0),
            };
            assert_close(after.point((0.0, 0.0)), PointF::new(0.0, top), "top-left");
            assert_close(
                after.point((1.0, 1.0)),
                PointF::new(1920.0, bottom),
                "bottom-right",
            );
            assert_eq!(after.transform.crop, start.transform.crop);
            assert_eq!(after.transform.bounds.unwrap().fit, fit);
        }
    }
    // At the root, the same transform the menu has always given.
    let root = filled(
        Transform::IDENTITY,
        Affine2::IDENTITY,
        CANVAS,
        BoundsFit::Contain,
    );
    assert_eq!(root.position, Vec2::ZERO);
    assert_eq!(root.rotation_deg, 0.0);
    // Saved as 0, not -0.
    assert!(root.rotation_deg.is_sign_positive());
    assert_eq!(root.bounds.unwrap().size, Vec2::new(1920.0, 1080.0));
}

#[test]
fn the_parent_of_a_member_is_its_group() {
    let group_transform = Transform {
        position: Vec2::new(300.0, 200.0),
        rotation_deg: 30.0,
        ..Transform::IDENTITY
    };
    let collection = collection(
        vec![color(1, 10, 10), color(2, 10, 10)],
        vec![
            item(1, 1, Transform::IDENTITY),
            group(3, group_transform, vec![item(2, 2, Transform::IDENTITY)]),
        ],
    );
    let scene = collection.scene(SceneId::from_raw(SCENE)).unwrap();
    assert_eq!(parent_of(scene, id(1)), Some(Affine2::IDENTITY));
    assert_eq!(parent_of(scene, id(3)), Some(Affine2::IDENTITY));
    assert_eq!(
        parent_of(scene, id(2)),
        Some(group_transform.group_matrix())
    );
    assert_eq!(parent_of(scene, id(9)), None);
}

// ---------------------------------------------------------------------
// Rotation
// ---------------------------------------------------------------------

/// `point` turned about `centre` by `degrees`, clockwise on screen.
fn turned_about(point: PointF, centre: PointF, degrees: f64) -> PointF {
    Affine2::translation(centre.x, centre.y)
        .compose(Affine2::rotation_deg(degrees))
        .compose(Affine2::translation(-centre.x, -centre.y))
        .apply(point)
}

/// The spot 20 px beyond the middle of the top edge of `placed`, where
/// its knob sits when it is on the canvas.
fn above(placed: &Placed) -> PointF {
    let (top, centre) = (placed.point((0.5, 0.0)), placed.point((0.5, 0.5)));
    let (dx, dy) = (top.x - centre.x, top.y - centre.y);
    let length = dx.hypot(dy);
    PointF::new(top.x + dx / length * 20.0, top.y + dy / length * 20.0)
}

/// A 200 × 100 colour as item 1 inside group 2, mirrored left to right.
fn mirrored(transform: Transform) -> Placed {
    let group_transform = Transform {
        position: Vec2::new(900.0, 300.0),
        rotation_deg: -20.0,
        scale: Vec2::new(-1.5, 1.5),
        ..Transform::IDENTITY
    };
    let collection = collection(
        vec![color(1, 200, 100)],
        vec![group(2, group_transform, vec![item(1, 1, transform)])],
    );
    lay_out(&collection).item(id(1)).unwrap().clone()
}

#[test]
fn a_turn_keeps_the_centre_and_brings_the_knob_onto_the_pointer() {
    use super::rotate::rotated;

    let starts = variants()
        .into_iter()
        .flat_map(|t| [single(t), grouped(t), mirrored(t)]);
    for start in starts {
        let centre = start.point((0.5, 0.5));
        let from = above(&start);
        for sweep in [30.0, -75.0, 179.0] {
            let to = turned_about(from, centre, sweep);
            let transform = rotated(&start, from, to, None).unwrap();
            let after = relaid(&start, transform);
            assert_close(after.point((0.5, 0.5)), centre, "centre");
            // The size does not change, so the knob lands on the pointer.
            assert_close(above(&after), to, "knob");
            assert!(transform.rotation_deg > -180.0 && transform.rotation_deg <= 180.0);
            assert_eq!(transform.scale, start.transform.scale);
            assert_eq!(transform.crop, start.transform.crop);
            assert_eq!(transform.bounds, start.transform.bounds);
        }
    }
}

#[test]
fn a_turn_follows_the_pointer_wherever_it_is_grabbed() {
    use super::rotate::rotated;

    let start = single(transform(
        Alignment::TopLeft,
        0.0,
        Vec2::new(1.0, 1.0),
        None,
    ));
    let centre = start.point((0.5, 0.5));
    // Grabbed off the knob, far out to the right: a quarter turn of the
    // pointer is a quarter turn of the box, with no jump at the start.
    let from = PointF::new(centre.x + 500.0, centre.y + 3.0);
    assert_eq!(
        rotated(&start, from, from, None).unwrap(),
        start.transform,
        "no sweep, no change"
    );
    let to = turned_about(from, centre, 90.0);
    let turned = rotated(&start, from, to, None).unwrap();
    assert!((turned.rotation_deg - 90.0).abs() < 1e-3);
    assert_close(relaid(&start, turned).point((0.5, 0.5)), centre, "centre");
    // The pointer on the centre gives no angle.
    assert_eq!(rotated(&start, from, centre, None), None);
}

#[test]
fn shift_turns_in_steps_and_a_quarter_turn_snaps_again() {
    use super::rotate::{rotated, ROTATE_STEP};

    let start = single(transform(Alignment::Center, 0.0, Vec2::new(1.0, 1.0), None));
    let centre = start.point((0.5, 0.5));
    let from = above(&start);
    for (sweep, expected) in [
        (8.0, 15.0),
        (6.0, 0.0),
        (88.0, 90.0),
        (-91.0, -90.0),
        (-178.0, 180.0),
        (-44.0, -45.0),
    ] {
        let to = turned_about(from, centre, sweep);
        let transform = rotated(&start, from, to, Some(ROTATE_STEP)).unwrap();
        assert_eq!(transform.rotation_deg, expected, "sweep {sweep}");
        assert!(transform.rotation_deg.is_sign_positive() || expected < 0.0);
    }
    // Stored exactly, a quarter turn is upright: it snaps and is
    // outlined as a rectangle again.
    let to = turned_about(from, centre, 87.0);
    let quarter = rotated(&start, from, to, Some(ROTATE_STEP)).unwrap();
    assert!(upright(&relaid(&start, quarter)).is_some());
    // A drag with Shift does the same.
    let layout = Layout {
        items: vec![start.clone()],
    };
    let drag = Drag::new(start.clone(), Action::Rotate, from, CANVAS, &layout);
    let (dragged, guides) = drag.to(to, true, 8.0).unwrap();
    assert_eq!(dragged, quarter);
    assert_eq!(guides, Vec::new());
    let (free, _) = drag.to(to, false, 8.0).unwrap();
    assert!((free.rotation_deg - 87.0).abs() < 1e-3);
}

#[test]
fn turns_wrap_into_a_half_turn_either_way() {
    use super::rotate::rotated;

    let start = single(transform(
        Alignment::Center,
        170.0,
        Vec2::new(1.0, 1.0),
        None,
    ));
    let centre = start.point((0.5, 0.5));
    let from = above(&start);
    let to = turned_about(from, centre, 20.0);
    let transform = rotated(&start, from, to, None).unwrap();
    assert!((transform.rotation_deg + 170.0).abs() < 1e-3);
}

#[test]
fn only_selected_unlocked_boxes_have_a_knob_to_grab() {
    use super::rotate::knob;

    let mut locked = item(3, 1, Transform::IDENTITY);
    locked.locked = true;
    let collection = collection(
        vec![color(1, 200, 100)],
        vec![
            item(
                1,
                1,
                transform(Alignment::TopLeft, 0.0, Vec2::new(1.0, 1.0), None),
            ),
            group(
                2,
                Transform::IDENTITY,
                vec![item(4, 1, Transform::IDENTITY)],
            ),
            locked,
        ],
    );
    let layout = lay_out(&collection);
    let first = layout.item(id(1)).unwrap();
    let (edge, at) = knob(first, 20.0, CANVAS).unwrap();
    assert_close(edge, first.point((0.5, 0.0)), "stem");
    // 20 px above the middle of the top edge of the box at (640, 360),
    // 170 px wide once cropped.
    assert_close(at, PointF::new(725.0, 340.0), "knob");
    assert_eq!(
        knob_under(&layout, &[id(1)], at, 6.0, 20.0, CANVAS),
        Some(id(1))
    );
    assert_eq!(knob_under(&layout, &[], at, 6.0, 20.0, CANVAS), None);
    let near = PointF::new(at.x + 5.0, at.y);
    assert_eq!(
        knob_under(&layout, &[id(1)], near, 6.0, 20.0, CANVAS),
        Some(id(1))
    );
    let far = PointF::new(at.x + 7.0, at.y);
    assert_eq!(knob_under(&layout, &[id(1)], far, 6.0, 20.0, CANVAS), None);
    // A group has no knob; a locked box shows none to grab.
    assert_eq!(knob(layout.item(id(2)).unwrap(), 20.0, CANVAS), None);
    let locked = layout.item(id(3)).unwrap();
    let (_, locked_knob) = knob(locked, 20.0, CANVAS).unwrap();
    assert_eq!(
        knob_under(&layout, &[id(3)], locked_knob, 6.0, 20.0, CANVAS),
        None
    );
}

#[test]
fn the_knob_stays_on_the_canvas() {
    use super::rotate::knob;

    // At the top of the canvas: the knob goes below the bottom edge.
    let top = single(Transform::IDENTITY);
    let (edge, at) = knob(&top, 20.0, CANVAS).unwrap();
    assert_close(edge, PointF::new(100.0, 100.0), "bottom edge");
    assert_close(at, PointF::new(100.0, 120.0), "below");
    // As large as the canvas: inside, below the top edge.
    let full = single(Transform {
        scale: Vec2::new(9.6, 10.8),
        ..Transform::IDENTITY
    });
    let (edge, at) = knob(&full, 20.0, CANVAS).unwrap();
    assert_close(edge, PointF::new(960.0, 0.0), "top edge");
    assert_close(at, PointF::new(960.0, 20.0), "inside");
    // Turned upside down at the bottom of the canvas: its top edge faces
    // down, off the canvas, so the knob goes beyond its bottom edge,
    // which faces up.
    let flipped = single(Transform {
        position: Vec2::new(500.0, 1075.0),
        rotation_deg: 180.0,
        ..Transform::IDENTITY
    });
    let (edge, at) = knob(&flipped, 20.0, CANVAS).unwrap();
    assert_close(edge, PointF::new(400.0, 975.0), "bottom edge, turned");
    assert_close(at, PointF::new(400.0, 955.0), "above, turned");
    // A press there grabs it.
    let layout = Layout {
        items: vec![top.clone()],
    };
    assert_eq!(
        knob_under(
            &layout,
            &[id(1)],
            PointF::new(100.0, 121.0),
            6.0,
            20.0,
            CANVAS
        ),
        Some(id(1))
    );
    assert_eq!(
        knob_under(
            &layout,
            &[id(1)],
            PointF::new(100.0, -20.0),
            6.0,
            20.0,
            CANVAS
        ),
        None
    );
}

#[test]
fn a_move_snaps_to_the_safe_areas_only_while_they_are_shown() {
    let start = single(Transform {
        position: Vec2::new(300.0, 300.0),
        ..Transform::IDENTITY
    });
    let layout = Layout {
        items: vec![start.clone()],
    };
    // Title safe's left edge is at 96 on a 1920-wide canvas: the box's
    // left edge, at 300, moved by -200 comes 4 px short of it.
    let from = PointF::new(400.0, 350.0);
    let to = PointF::new(200.0, 350.0);
    let plain = Drag::new(start.clone(), Action::Move, from, CANVAS, &layout);
    let (transform, guides) = plain.to(to, false, 8.0).unwrap();
    assert_eq!(transform.position.x, 100.0);
    assert_eq!(guides, Vec::new());
    let safe = Drag::new(start, Action::Move, from, CANVAS, &layout).with_safe_areas(CANVAS);
    let (transform, guides) = safe.to(to, false, 8.0).unwrap();
    assert_eq!(transform.position.x, 96.0);
    assert_eq!(guides, vec![Guide::Vertical(96.0)]);
}

/// A tall canvas is laid out from the Mobile list, and a chat widget with
/// a place of its own is where that list puts it before it is made too.
#[test]
fn a_tall_canvas_is_laid_out_from_the_mobile_list() {
    use openrecord_application::services::scene::SceneService;
    use openrecord_domain::source::{PortraitPlace, SourceKindTag};

    let tall = StudioCanvas::Mobile.stage();
    let service = SceneService::in_memory();
    let scene = service.add_scene(None).unwrap();
    let SourceKind::ChatWidget(mut widget) = SourceKindTag::ChatWidget.default_kind() else {
        panic!("a chat widget");
    };
    widget.portrait = Some(PortraitPlace::Top);
    let place = widget.place_on(tall).unwrap();
    let (source, chat) = service
        .add_source(scene, SourceKind::ChatWidget(widget), None)
        .unwrap();
    let (_, other) = service
        .add_source(scene, SourceKindTag::Color.default_kind(), None)
        .unwrap();

    let followed = layout(&service.snapshot(), scene, tall, &no_sizes);
    let placed = followed.item(chat).unwrap();
    let corner = placed.point((0.0, 0.0));
    assert_eq!(
        (corner.x, corner.y),
        (f64::from(place.x), f64::from(place.y))
    );
    assert_eq!(
        placed.size,
        (f64::from(place.size.width), f64::from(place.size.height))
    );

    service
        .remove_items_on(scene, StudioCanvas::Mobile, &[other])
        .unwrap();
    let own = layout(&service.snapshot(), scene, tall, &no_sizes);
    let [copy] = own.items() else {
        panic!("the widget alone: {own:?}");
    };
    assert_eq!(copy.point((0.0, 0.0)), corner);
    assert_eq!(copy.size, placed.size);

    // The PC canvas keeps both, the widget at its own size.
    let wide = layout(&service.snapshot(), scene, CANVAS, &no_sizes);
    assert!(wide.item(other).is_some());
    assert_ne!(wide.item(chat).unwrap().size, placed.size);
    assert!(service.snapshot().source(source).is_some());
}

#[test]
fn a_box_larger_than_the_canvas_keeps_its_handles_within_reach() {
    let canvas = Size::new(1080, 1920);
    let at = |placed: &Placed| shown_handles(placed, canvas, 10.0, 20.0);
    // A PC picture on a tall canvas: from its left edge to well beyond the
    // right one.
    let wide = |x: f32, scale: f32| {
        single(Transform {
            position: Vec2::new(x, 0.0),
            scale: Vec2::new(scale, 10.8),
            ..Transform::IDENTITY
        })
    };
    let shown = at(&wide(0.0, 9.6));
    let corners: Vec<_> = shown
        .iter()
        .filter(|(handle, _)| handle.is_corner())
        .map(|(_, at)| (at.x.round(), at.y.round()))
        .collect();
    assert_eq!(
        corners,
        [
            (10.0, 10.0),
            (10.0, 1080.0),
            (1070.0, 10.0),
            (1070.0, 1080.0)
        ]
    );
    assert!(shown
        .iter()
        .any(|(_, at)| (at.x.round(), at.y.round()) == (1070.0, 540.0)));
    assert!(shown
        .iter()
        .all(|(_, at)| (10.0..=1070.0).contains(&at.x) && (10.0..=1910.0).contains(&at.y)));

    // Handles brought to the same place: the corners are kept.
    let shown = at(&wide(0.0, 20.0));
    assert_eq!(shown.len(), 6);
    assert_eq!(
        shown
            .iter()
            .filter(|(handle, _)| handle.is_corner())
            .count(),
        4
    );

    // Nothing of it is on the canvas: they stay with the box.
    assert!(at(&wide(1100.0, 9.6)).iter().all(|(_, at)| at.x >= 1100.0));
}
