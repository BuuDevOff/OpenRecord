//! Tests of what the transform editor writes and reads, and of the
//! transforms its values make.

use openrecord_domain::canvas::Size;
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::scene::{
    Alignment, Bounds, BoundsFit, Crop, ItemContent, Scene, SceneCollection, SceneItem, Transform,
    Vec2,
};
use openrecord_domain::source::{Source, SourceKind};

use super::model::{format, parse, Field, One, Target};
use crate::locale::Language;
use crate::views::production::arrange::{layout, realigned, Layout};

const SCENE: u64 = 100;
const CANVAS: Size = Size::new(1920, 1080);

fn id(raw: u64) -> SceneItemId {
    SceneItemId::from_raw(raw)
}

/// A 200 × 100 colour as item 1 with `transform`.
fn laid_out(transform: Transform) -> (SceneCollection, Layout) {
    let source = Source::new(
        SourceId::from_raw(1001),
        "Color",
        SourceKind::Color {
            rgba: 0,
            size: Size::new(200, 100),
        },
    );
    let item = SceneItem {
        transform,
        ..SceneItem::new(id(1), ItemContent::Source(SourceId::from_raw(1001)))
    };
    let scene = Scene {
        id: SceneId::from_raw(SCENE),
        name: "Scene".into(),
        items: vec![item],
        mobile_items: None,
    };
    let collection = SceneCollection::from_parts("Show".into(), vec![source], vec![scene]).unwrap();
    let layout = layout(&collection, SceneId::from_raw(SCENE), CANVAS, &|_| None);
    (collection, layout)
}

fn one(transform: Transform) -> Target {
    let (_, layout) = laid_out(transform);
    Target::One(Box::new(One {
        item: id(1),
        transform,
        group: false,
        locked: false,
        placed: layout.item(id(1)).cloned(),
    }))
}

fn edited(target: &Target, field: Field, value: f64) -> Option<Transform> {
    target
        .edit(field, value)
        .first()
        .map(|(_, transform)| *transform)
}

#[test]
fn numbers_are_written_with_the_decimal_mark_of_the_language() {
    let cases = [
        (12.5, Field::X, "12.5", "12,5"),
        (100.0, Field::Width, "100", "100"),
        (-0.004, Field::Y, "0", "0"),
        (-37.256, Field::Rotation, "-37.26", "-37,26"),
        (3.6, Field::CropLeft, "4", "4"),
        (1920.1, Field::BoundsWidth, "1920.1", "1920,1"),
    ];
    for (value, field, english, french) in cases {
        assert_eq!(format(value, field, Language::English), english);
        assert_eq!(format(value, field, Language::French), french);
    }
}

#[test]
fn numbers_are_read_in_the_language_with_or_without_a_unit() {
    assert_eq!(parse("12.5", Language::English), Some(12.5));
    assert_eq!(parse(" -40 px ", Language::English), Some(-40.0));
    assert_eq!(parse("90°", Language::English), Some(90.0));
    assert_eq!(parse("8PX", Language::English), Some(8.0));
    assert_eq!(parse("é", Language::French), None);
    assert_eq!(parse("1€", Language::English), None);
    assert_eq!(parse("12,5", Language::English), None);
    assert_eq!(parse("12,5", Language::French), Some(12.5));
    assert_eq!(parse("12.5", Language::French), Some(12.5));
    assert_eq!(parse("\u{2212}3,25 px", Language::French), Some(-3.25));
    for refused in ["", "px", "abc", "1 2", "NaN", "inf", "1e999"] {
        assert_eq!(parse(refused, Language::English), None, "{refused}");
        assert_eq!(parse(refused, Language::French), None, "{refused}");
    }
}

#[test]
fn typed_values_set_the_transform_about_its_position() {
    let start = Transform {
        position: Vec2::new(300.0, 200.0),
        alignment: Alignment::Center,
        scale: Vec2::new(-1.0, 1.0),
        ..Transform::IDENTITY
    };
    let target = one(start);
    assert_eq!(target.read(Field::Width), Some(200.0));
    assert_eq!(target.read(Field::Height), Some(100.0));

    let wide = edited(&target, Field::Width, 500.0).unwrap();
    assert_eq!(wide.scale, Vec2::new(-2.5, 1.0), "the mirror is kept");
    assert_eq!(wide.position, start.position, "it grows about its position");
    let tall = edited(&target, Field::Height, 50.0).unwrap();
    assert_eq!(tall.scale, Vec2::new(-1.0, 0.5));
    assert_eq!(edited(&target, Field::X, 12.5).unwrap().position.x, 12.5);
    assert_eq!(
        edited(&target, Field::Rotation, 45.0).unwrap().rotation_deg,
        45.0
    );
    let cropped = edited(&target, Field::CropRight, 20.4).unwrap();
    assert_eq!(cropped.crop.right, 20);
    // Out of what the item can take.
    for (field, value) in [
        (Field::Width, 0.0),
        (Field::Height, -5.0),
        (Field::Width, 1e9),
        (Field::CropLeft, -1.0),
        (Field::CropLeft, 200.0),
        (Field::BoundsWidth, 300.0),
    ] {
        assert!(edited(&target, field, value).is_none(), "{field:?} {value}");
    }
}

#[test]
fn bounds_take_their_own_size_and_leave_the_size_fields_alone() {
    let start = Transform {
        bounds: Some(Bounds {
            size: Vec2::new(400.0, 400.0),
            fit: BoundsFit::Contain,
            align: Alignment::Center,
        }),
        ..Transform::IDENTITY
    };
    let target = one(start);
    assert_eq!(target.read(Field::BoundsWidth), Some(400.0));
    assert_eq!(target.read(Field::Width), Some(400.0));
    assert_eq!(target.read(Field::Height), Some(200.0));
    assert!(!target.editable(Field::Width));
    let bounds = edited(&target, Field::BoundsHeight, 120.0)
        .unwrap()
        .bounds
        .unwrap();
    assert_eq!(bounds.size, Vec2::new(400.0, 120.0));
    assert!(edited(&target, Field::BoundsHeight, 0.5).is_none());
}

#[test]
fn a_new_alignment_keeps_the_item_where_it_is() {
    let start = Transform {
        position: Vec2::new(300.0, 200.0),
        rotation_deg: 30.0,
        crop: Crop {
            left: 10,
            ..Crop::NONE
        },
        ..Transform::IDENTITY
    };
    let (collection, before) = laid_out(start);
    let placed = before.item(id(1)).unwrap();
    for alignment in Alignment::ALL {
        let transform = realigned(placed, alignment).unwrap();
        assert_eq!(transform.alignment, alignment);
        let mut moved = collection.clone();
        moved
            .set_item_transform(SceneId::from_raw(SCENE), id(1), transform)
            .unwrap();
        let after = layout(&moved, SceneId::from_raw(SCENE), CANVAS, &|_| None);
        for (a, b) in placed
            .corners()
            .iter()
            .zip(after.item(id(1)).unwrap().corners())
        {
            assert!((a.x - b.x).abs() < 1e-3 && (a.y - b.y).abs() < 1e-3);
        }
    }
}

#[test]
fn a_locked_or_hidden_item_takes_only_what_it_can() {
    let mut locked = match one(Transform::IDENTITY) {
        Target::One(one) => one,
        Target::Several(_) => unreachable!(),
    };
    locked.locked = true;
    let locked = Target::One(locked);
    assert!(Field::ALL.iter().all(|field| !locked.editable(*field)));
    assert_eq!(locked.edit(Field::X, 5.0), []);

    let hidden = Target::One(Box::new(One {
        item: id(1),
        transform: Transform::IDENTITY,
        group: false,
        locked: false,
        placed: None,
    }));
    assert_eq!(hidden.read(Field::Width), None);
    assert!(!hidden.editable(Field::Width));
    assert!(hidden.editable(Field::X) && hidden.editable(Field::CropTop));
    assert_eq!(
        edited(&hidden, Field::CropTop, 8.0).unwrap().crop.top,
        8,
        "without its size, the scene checks the crop"
    );
}
