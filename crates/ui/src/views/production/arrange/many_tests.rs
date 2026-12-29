//! Tests of several items arranged together (ADR-0272): which items a
//! selection acts on, and the moves, alignments, stretches and drags of
//! all of them, checked on the boxes laid out again.

use openrecord_domain::canvas::Size;
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::scene::{
    Alignment, Bounds, BoundsFit, ItemContent, PointF, RectF, Scene, SceneCollection, SceneItem,
    Transform, Vec2,
};
use openrecord_domain::source::{Source, SourceKind};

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

fn at(x: f32, y: f32) -> Transform {
    Transform {
        position: Vec2::new(x, y),
        ..Transform::IDENTITY
    }
}

fn item(raw: u64, transform: Transform) -> SceneItem {
    SceneItem {
        transform,
        ..SceneItem::new(id(raw), ItemContent::Source(SourceId::from_raw(1000 + raw)))
    }
}

/// Item 1 at (100, 100), item 2 at (500, 300) turned 30°, item 3 locked
/// at (900, 600), all 200 × 100; group 4 holds item 5 (100 × 100) at
/// (1200, 100); item 6 is hidden.
fn show() -> SceneCollection {
    let sources = (1..=6)
        .map(|raw| {
            if raw == 5 {
                color(raw, 100, 100)
            } else {
                color(raw, 200, 100)
            }
        })
        .collect();
    let turned = Transform {
        rotation_deg: 30.0,
        ..at(500.0, 300.0)
    };
    let items = vec![
        item(1, at(100.0, 100.0)),
        item(2, turned),
        SceneItem {
            locked: true,
            ..item(3, at(900.0, 600.0))
        },
        SceneItem {
            transform: at(1200.0, 100.0),
            ..SceneItem::new(
                id(4),
                ItemContent::Group(vec![item(5, Transform::IDENTITY)]),
            )
        },
        SceneItem {
            visible: false,
            ..item(6, at(10.0, 10.0))
        },
    ];
    let scene = Scene {
        id: SceneId::from_raw(SCENE),
        name: "Scene".into(),
        items,
        mobile_items: None,
    };
    SceneCollection::from_parts("Show".into(), sources, vec![scene]).unwrap()
}

fn lay_out(collection: &SceneCollection) -> Layout {
    layout(collection, SceneId::from_raw(SCENE), CANVAS, &|_| None)
}

/// `collection` with `changes` made, laid out again.
fn applied(collection: &SceneCollection, changes: &[(SceneItemId, Transform)]) -> Layout {
    let mut edited = collection.clone();
    for &(item, transform) in changes {
        edited
            .set_item_transform(SceneId::from_raw(SCENE), item, transform)
            .unwrap();
    }
    lay_out(&edited)
}

fn rect_of(layout: &Layout, raw: u64) -> RectF {
    let placed = layout.item(id(raw)).unwrap();
    extent_of(&[placed]).unwrap()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= EPSILON
}

fn same_rect(a: RectF, b: RectF) -> bool {
    close(a.x, b.x) && close(a.y, b.y) && close(a.width, b.width) && close(a.height, b.height)
}

fn ids(items: &[&Placed]) -> Vec<u64> {
    items.iter().map(|placed| placed.id.get()).collect()
}

#[test]
fn a_selection_acts_on_its_shown_items_once_and_members_go_with_their_group() {
    let layout = lay_out(&show());
    let all = [id(1), id(2), id(3), id(4), id(5), id(6)];
    assert_eq!(ids(&chosen(&layout, &all)), [1, 2, 3, 4]);
    // A member alone is acted on; an unknown item is not.
    assert_eq!(ids(&chosen(&layout, &[id(5), id(1), id(77)])), [1, 5]);
}

#[test]
fn a_move_moves_every_unlocked_item_by_the_same_canvas_distance() {
    let collection = show();
    let layout = lay_out(&collection);
    let items = chosen(&layout, &[id(1), id(2), id(3), id(5)]);
    let changes = shifted(&items, PointF::new(25.0, -10.0));
    let moved: Vec<u64> = changes.iter().map(|(item, _)| item.get()).collect();
    assert_eq!(moved, [1, 2, 5], "the locked item stays");
    let after = applied(&collection, &changes);
    for raw in [1, 2, 5] {
        let (before, now) = (rect_of(&layout, raw), rect_of(&after, raw));
        assert!(close(now.x - before.x, 25.0) && close(now.y - before.y, -10.0));
    }
    assert!(same_rect(rect_of(&after, 3), rect_of(&layout, 3)));
}

#[test]
fn items_align_on_each_line_of_their_extent_and_one_item_on_the_canvas() {
    let collection = show();
    let layout = lay_out(&collection);
    let items = chosen(&layout, &[id(1), id(2), id(3)]);
    let target = align_target(&items, CANVAS).unwrap();
    assert!(same_rect(target, extent_of(&items).unwrap()));
    for align in Align::ALL {
        let after = applied(&collection, &aligned(&items, align, target));
        for raw in [1, 2] {
            let rect = rect_of(&after, raw);
            let ok = match align {
                Align::Left => close(rect.x, target.x),
                Align::Center => close(rect.x + rect.width / 2.0, target.x + target.width / 2.0),
                Align::Right => close(rect.x + rect.width, target.x + target.width),
                Align::Top => close(rect.y, target.y),
                Align::Middle => close(rect.y + rect.height / 2.0, target.y + target.height / 2.0),
                Align::Bottom => close(rect.y + rect.height, target.y + target.height),
            };
            assert!(ok, "{align:?} of item {raw}: {rect:?} in {target:?}");
        }
        assert!(same_rect(rect_of(&after, 3), rect_of(&layout, 3)));
    }
    // One item aligns on the canvas.
    let one = chosen(&layout, &[id(1)]);
    let canvas = align_target(&one, CANVAS).unwrap();
    let after = applied(&collection, &aligned(&one, Align::Right, canvas));
    let rect = rect_of(&after, 1);
    assert!(close(rect.x + rect.width, 1920.0));
    // Items already on the line are left out.
    let lined = applied(&collection, &aligned(&one, Align::Left, canvas));
    let lined_items = chosen(&lined, &[id(1)]);
    assert_eq!(aligned(&lined_items, Align::Left, canvas), []);
}

#[test]
fn stretching_the_extent_resizes_and_spreads_the_items_onto_the_new_one() {
    let bounded = Transform {
        bounds: Some(Bounds {
            size: Vec2::new(300.0, 300.0),
            fit: BoundsFit::Contain,
            align: Alignment::Center,
        }),
        alignment: Alignment::Center,
        ..at(800.0, 500.0)
    };
    let scene = Scene {
        id: SceneId::from_raw(SCENE),
        name: "Scene".into(),
        items: vec![item(1, at(100.0, 100.0)), item(2, bounded)],
        mobile_items: None,
    };
    let collection = SceneCollection::from_parts(
        "Show".into(),
        vec![color(1, 200, 100), color(2, 200, 100)],
        vec![scene],
    )
    .unwrap();
    let layout = lay_out(&collection);
    let items = chosen(&layout, &[id(1), id(2)]);
    let from = extent_of(&items).unwrap();
    for (kx, ky) in [(2.0, 2.0), (0.5, 0.5), (1.5, 0.75)] {
        let to = RectF::new(40.0, 60.0, from.width * kx, from.height * ky);
        let after = applied(&collection, &rescaled(&items, from, to));
        let moved = chosen(&after, &[id(1), id(2)]);
        assert!(same_rect(extent_of(&moved).unwrap(), to), "{kx} × {ky}");
        for raw in [1, 2] {
            let (before, now) = (rect_of(&layout, raw), rect_of(&after, raw));
            assert!(close(now.width, before.width * kx) && close(now.height, before.height * ky));
        }
    }
    assert_eq!(rescaled(&items, from, RectF::new(0.0, 0.0, 0.0, 10.0)), []);
}

#[test]
fn a_group_in_a_stretch_scales_with_the_others() {
    let collection = show();
    let layout = lay_out(&collection);
    let items = chosen(&layout, &[id(1), id(4)]);
    let from = extent_of(&items).unwrap();
    let to = RectF::new(from.x, from.y, from.width * 0.5, from.height * 0.5);
    let after = applied(&collection, &rescaled(&items, from, to));
    let group = after.item(id(4)).unwrap();
    assert_eq!(group.transform.scale, Vec2::new(0.5, 0.5));
    assert!(same_rect(
        extent_of(&chosen(&after, &[id(1), id(4)])).unwrap(),
        to
    ));
}

#[test]
fn a_herd_drags_the_unlocked_items_and_snaps_their_extent() {
    let collection = show();
    let layout = lay_out(&collection);
    let selected = [id(1), id(3), id(4)];
    let herd = Herd::new(&layout, &selected, PointF::new(150.0, 150.0), CANVAS).unwrap();
    let from = extent_of(&chosen(&layout, &[id(1), id(4)])).unwrap();
    // Dragged 97 px left: the extent's left edge comes within reach of
    // the canvas's left edge (at 3 px) and snaps onto it.
    let (changes, guides) = herd.to(PointF::new(53.0, 150.0), 8.0);
    let moved: Vec<u64> = changes.iter().map(|(item, _)| item.get()).collect();
    assert_eq!(moved, [1, 4], "the locked item is not dragged");
    assert_eq!(guides, [Guide::Vertical(0.0)]);
    let after = applied(&collection, &changes);
    let now = extent_of(&chosen(&after, &[id(1), id(4)])).unwrap();
    assert!(close(now.x, 0.0) && close(now.y, from.y));
    // Out of reach, it follows the pointer exactly.
    let (changes, guides) = herd.to(PointF::new(170.0, 177.0), 1.0);
    assert_eq!(guides, []);
    let after = applied(&collection, &changes);
    let now = extent_of(&chosen(&after, &[id(1), id(4)])).unwrap();
    assert!(close(now.x, from.x + 20.0) && close(now.y, from.y + 27.0));
    // Fewer than two items that can move: no herd.
    assert!(Herd::new(&layout, &[id(1), id(3)], PointF::default(), CANVAS).is_none());
}
