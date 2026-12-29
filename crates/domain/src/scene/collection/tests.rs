//! Tests of the collection invariants and mutators.

use super::*;
use crate::canvas::Size;
use crate::scene::check::{Limit, NameProblem, SourceProblem, TransformProblem};
use crate::scene::limits::{MAX_ITEMS_PER_SCENE, MAX_NESTING_DEPTH, MAX_SCENES};
use crate::scene::transform::{Alignment, Bounds, BoundsFit, Crop, Vec2};
use crate::source::{CaptureTarget, SourceKindTag, TextAlign, TextOutline};

fn source(id: u64, name: &str, tag: SourceKindTag) -> Source {
    Source::new(SourceId::from_raw(id), name, tag.default_kind())
}

fn placed(id: u64, source: u64) -> SceneItem {
    SceneItem::new(
        SceneItemId::from_raw(id),
        ItemContent::Source(SourceId::from_raw(source)),
    )
}

fn nested(id: u64, scene: u64) -> SceneItem {
    SceneItem::new(
        SceneItemId::from_raw(id),
        ItemContent::Scene(SceneId::from_raw(scene)),
    )
}

fn group(id: u64, members: Vec<SceneItem>) -> SceneItem {
    SceneItem::new(SceneItemId::from_raw(id), ItemContent::Group(members))
}

fn scene(id: u64, name: &str, items: Vec<SceneItem>) -> Scene {
    Scene {
        id: SceneId::from_raw(id),
        name: name.to_owned(),
        items,
        mobile_items: None,
    }
}

/// Sources 1 to 3; scene 10 places source 1, a group of sources 2 and 1,
/// and scene 20; scene 20 places source 3; scene 30 is empty.
fn parts() -> (Vec<Source>, Vec<Scene>) {
    let sources = vec![
        source(1, "Backdrop", SourceKindTag::Color),
        source(2, "Screen", SourceKindTag::Display),
        source(3, "Title", SourceKindTag::Text),
    ];
    let scenes = vec![
        scene(
            10,
            "Main",
            vec![
                placed(11, 1),
                group(12, vec![placed(13, 2), placed(14, 1)]),
                nested(15, 20),
            ],
        ),
        scene(20, "Overlay", vec![placed(21, 3)]),
        scene(30, "Empty", vec![]),
    ];
    (sources, scenes)
}

fn build(sources: Vec<Source>, scenes: Vec<Scene>) -> Result<SceneCollection, SceneError> {
    SceneCollection::from_parts("Show".to_owned(), sources, scenes)
}

fn fixture() -> SceneCollection {
    let (sources, scenes) = parts();
    build(sources, scenes).unwrap()
}

/// `from_parts` on the fixture after `change`.
fn with(
    change: impl FnOnce(&mut Vec<Source>, &mut Vec<Scene>),
) -> Result<SceneCollection, SceneError> {
    let (mut sources, mut scenes) = parts();
    change(&mut sources, &mut scenes);
    build(sources, scenes)
}

const fn sid(id: u64) -> SceneId {
    SceneId::from_raw(id)
}

const fn iid(id: u64) -> SceneItemId {
    SceneItemId::from_raw(id)
}

#[test]
fn a_valid_collection_is_accepted_and_queried() {
    let collection = fixture();
    assert_eq!(collection.name(), "Show");
    assert_eq!(collection.sources().len(), 3);
    assert_eq!(collection.scenes().len(), 3);
    assert_eq!(collection.item_count(), 6);
    assert_eq!(collection.max_id(), 30);
    assert_eq!(
        collection.references_to_source(SourceId::from_raw(1)),
        [
            Placement {
                scene: sid(10),
                item: iid(11)
            },
            Placement {
                scene: sid(10),
                item: iid(14)
            }
        ]
    );
    assert_eq!(
        collection.references_to_scene(sid(20)),
        [Placement {
            scene: sid(10),
            item: iid(15)
        }]
    );
    assert!(collection.is_source_placed(SourceId::from_raw(3)));
    assert!(collection.item(sid(10), iid(13)).is_some());
    assert!(collection.scene_name_taken("Overlay", None));
    assert!(!collection.scene_name_taken("Overlay", Some(sid(20))));
    assert!(!collection.scene_name_taken("overlay", None));
    let (name, sources, scenes) = collection.clone().into_parts();
    assert_eq!(build(sources, scenes).unwrap(), collection);
    assert_eq!(name, "Show");
}

#[test]
fn identifiers_are_unique_across_sources_scenes_and_items() {
    assert_eq!(
        with(|sources, _| sources[1].id = SourceId::from_raw(10)).unwrap_err(),
        SceneError::DuplicateId(10)
    );
    assert_eq!(
        with(|_, scenes| scenes[1].items[0].id = iid(13)).unwrap_err(),
        SceneError::DuplicateId(13)
    );
    assert_eq!(
        with(|_, scenes| scenes[2].id = sid(1)).unwrap_err(),
        SceneError::DuplicateId(1)
    );
}

#[test]
fn every_reference_must_resolve() {
    assert_eq!(
        with(|_, scenes| scenes[1].items.push(placed(40, 99))).unwrap_err(),
        SceneError::UnknownSource(SourceId::from_raw(99))
    );
    assert_eq!(
        with(|_, scenes| scenes[2].items.push(nested(40, 99))).unwrap_err(),
        SceneError::UnknownScene(sid(99))
    );
    assert_eq!(
        with(|sources, _| {
            sources.remove(2);
        })
        .unwrap_err(),
        SceneError::UnknownSource(SourceId::from_raw(3))
    );
}

#[test]
fn nested_scenes_never_form_a_cycle() {
    // A scene placing itself.
    assert_eq!(
        with(|_, scenes| scenes[2].items.push(nested(40, 30))).unwrap_err(),
        SceneError::Cycle
    );
    // Main places Overlay; Overlay placing Main closes the loop.
    assert_eq!(
        with(|_, scenes| scenes[1].items.push(nested(40, 10))).unwrap_err(),
        SceneError::Cycle
    );
    // The same loop through a group.
    assert_eq!(
        with(|_, scenes| scenes[1].items.push(group(40, vec![nested(41, 10)]))).unwrap_err(),
        SceneError::Cycle
    );
}

fn chain(length: usize) -> Result<SceneCollection, SceneError> {
    // Scene k places scene k + 1, for k in 0..length.
    let base = 1000u64;
    let scenes = (0..=length as u64)
        .map(|k| {
            let items = if k < length as u64 {
                vec![nested(base + 100 + k, base + k + 1)]
            } else {
                Vec::new()
            };
            scene(base + k, &format!("S{k}"), items)
        })
        .collect();
    build(Vec::new(), scenes)
}

#[test]
fn nesting_is_at_most_eight_levels_deep() {
    assert!(chain(MAX_NESTING_DEPTH).is_ok());
    assert_eq!(
        chain(MAX_NESTING_DEPTH + 1).unwrap_err(),
        SceneError::NestingTooDeep
    );
}

#[test]
fn groups_hold_no_group_and_have_no_crop_bounds_or_anchor() {
    assert_eq!(
        with(|_, scenes| scenes[2].items.push(group(40, vec![group(41, vec![])]))).unwrap_err(),
        SceneError::GroupInGroup
    );
    let refused = |change: fn(&mut Transform)| {
        with(|_, scenes| change(&mut scenes[0].items[1].transform)).unwrap_err()
    };
    let group_problem = SceneError::InvalidTransform(TransformProblem::Group);
    assert_eq!(refused(|t| t.crop.left = 1), group_problem);
    assert_eq!(
        refused(|t| {
            t.bounds = Some(Bounds {
                size: Vec2::new(10.0, 10.0),
                fit: BoundsFit::Contain,
                align: Alignment::TopLeft,
            });
        }),
        group_problem
    );
    assert_eq!(refused(|t| t.alignment = Alignment::Center), group_problem);
    // An item may have all three.
    assert!(with(|_, scenes| {
        let transform = &mut scenes[0].items[0].transform;
        transform.crop.left = 1;
        transform.alignment = Alignment::Center;
        transform.bounds = Some(Bounds {
            size: Vec2::new(10.0, 10.0),
            fit: BoundsFit::Cover,
            align: Alignment::Bottom,
        });
    })
    .is_ok());
}

#[allow(clippy::unnecessary_wraps)] // assigned to an `Option` field
fn wide_bounds(width: f32) -> Option<Bounds> {
    Some(Bounds {
        size: Vec2::new(width, 10.0),
        fit: BoundsFit::Stretch,
        align: Alignment::TopLeft,
    })
}

#[test]
fn floats_are_finite_and_in_range() {
    let refused = |change: fn(&mut Transform)| {
        with(|_, scenes| change(&mut scenes[0].items[0].transform)).unwrap_err()
    };
    let problem = |p| SceneError::InvalidTransform(p);
    assert_eq!(
        refused(|t| t.position.x = f32::NAN),
        problem(TransformProblem::NotFinite)
    );
    assert_eq!(
        refused(|t| t.scale.y = f32::NEG_INFINITY),
        problem(TransformProblem::NotFinite)
    );
    assert_eq!(
        refused(|t| t.position.y = 100_000.5),
        problem(TransformProblem::Position)
    );
    assert_eq!(
        refused(|t| t.scale.x = -1001.0),
        problem(TransformProblem::Scale)
    );
    assert_eq!(
        refused(|t| t.rotation_deg = 3600.5),
        problem(TransformProblem::Rotation)
    );
    assert_eq!(
        refused(|t| t.crop.bottom = 16_385),
        problem(TransformProblem::Crop)
    );
    assert_eq!(
        refused(|t| t.bounds = wide_bounds(0.5)),
        problem(TransformProblem::Bounds)
    );
    assert_eq!(
        refused(|t| t.bounds = wide_bounds(16_385.0)),
        problem(TransformProblem::Bounds)
    );
    assert_eq!(
        refused(|t| t.bounds = wide_bounds(f32::NAN)),
        problem(TransformProblem::NotFinite)
    );
    // A member of a group is checked too.
    assert_eq!(
        with(|_, scenes| {
            let ItemContent::Group(members) = &mut scenes[0].items[1].content else {
                unreachable!()
            };
            members[0].transform.rotation_deg = f32::INFINITY;
        })
        .unwrap_err(),
        problem(TransformProblem::NotFinite)
    );
}

#[test]
fn names_are_trimmed_short_and_free_of_control_characters() {
    let name = |p| SceneError::InvalidName(p);
    assert_eq!(
        with(|_, scenes| scenes[0].name = " Main".into()).unwrap_err(),
        name(NameProblem::Untrimmed)
    );
    assert_eq!(
        with(|sources, _| sources[0].name = String::new()).unwrap_err(),
        name(NameProblem::Empty)
    );
    assert_eq!(
        with(|_, scenes| scenes[0].items[0].name = Some("a\tb".into())).unwrap_err(),
        name(NameProblem::ControlCharacter)
    );
    assert_eq!(
        with(|_, scenes| scenes[1].name = "x".repeat(101)).unwrap_err(),
        name(NameProblem::TooLong)
    );
    assert_eq!(
        SceneCollection::from_parts(String::new(), Vec::new(), Vec::new()).unwrap_err(),
        name(NameProblem::Empty)
    );
    // Scene names may repeat in the domain; the application keeps them
    // unique.
    assert!(with(|_, scenes| scenes[2].name = "Main".into()).is_ok());
}

#[test]
fn source_settings_are_checked() {
    let refused = |kind: SourceKind| with(|sources, _| sources[0].kind = kind).unwrap_err();
    let problem = |p| SceneError::InvalidSource(p);
    let text = |text: &str, size_px: u32| SourceKind::Text {
        text: text.to_owned(),
        size_px,
        rgba: 0,
        align: TextAlign::Left,
        outline: None,
    };
    let outlined = |width_px: u32| SourceKind::Text {
        text: "ok".to_owned(),
        size_px: 12,
        rgba: 0,
        align: TextAlign::Right,
        outline: Some(TextOutline {
            width_px,
            rgba: 0x0000_00FF,
        }),
    };
    assert_eq!(
        refused(text("a\rb", 12)),
        problem(SourceProblem::TextControlCharacter)
    );
    assert_eq!(
        refused(text(&"x".repeat(4097), 12)),
        problem(SourceProblem::TextTooLong)
    );
    assert_eq!(refused(text("ok", 0)), problem(SourceProblem::TextSize));
    assert_eq!(refused(text("ok", 1025)), problem(SourceProblem::TextSize));
    assert_eq!(refused(outlined(0)), problem(SourceProblem::TextOutline));
    assert_eq!(refused(outlined(65)), problem(SourceProblem::TextOutline));
    for width_px in [1, 64] {
        assert!(with(|sources, _| sources[0].kind = outlined(width_px)).is_ok());
    }
    assert_eq!(
        refused(SourceKind::Image {
            file: Some(String::new())
        }),
        problem(SourceProblem::PathEmpty)
    );
    assert_eq!(
        refused(SourceKind::Image {
            file: Some("a".repeat(4097))
        }),
        problem(SourceProblem::PathTooLong)
    );
    assert_eq!(
        refused(SourceKind::Color {
            rgba: 0,
            size: Size::new(0, 10)
        }),
        problem(SourceProblem::Size)
    );
    let target = |key: &str, label: &str| SourceKind::Window {
        target: Some(CaptureTarget {
            key: key.to_owned(),
            label: label.to_owned(),
        }),
        cursor: false,
    };
    assert_eq!(
        refused(target("", "x")),
        problem(SourceProblem::CaptureKeyEmpty)
    );
    assert_eq!(
        refused(target(&"k".repeat(513), "x")),
        problem(SourceProblem::CaptureKeyTooLong)
    );
    assert_eq!(
        refused(target("k", &"l".repeat(257))),
        problem(SourceProblem::CaptureLabelTooLong)
    );
    assert_eq!(
        refused(target("k", "a\nb")),
        problem(SourceProblem::CaptureControlCharacter)
    );
    // A text keeps its line breaks; a target may have an empty label.
    assert!(with(|sources, _| sources[0].kind = text("two\nlines", 12)).is_ok());
    assert!(with(|sources, _| sources[0].kind = target("k", "")).is_ok());
}

#[test]
fn a_video_device_mode_is_checked() {
    use crate::canvas::FrameRate;
    use crate::source::VideoModeChoice;

    let device = |width, height, num, den| SourceKind::VideoDevice {
        device: None,
        mode: Some(VideoModeChoice {
            width,
            height,
            frame_rate: FrameRate { num, den },
        }),
    };
    let refused = |kind: SourceKind| with(|sources, _| sources[0].kind = kind).unwrap_err();
    let accepted = |kind: SourceKind| with(|sources, _| sources[0].kind = kind).is_ok();
    let problem = SceneError::InvalidSource(SourceProblem::VideoMode);
    assert!(accepted(device(1920, 1080, 30_000, 1_001)));
    assert!(accepted(device(16_384, 1, 1000, 1)));
    assert!(accepted(device(640, 480, 2000, 2)));
    assert_eq!(refused(device(0, 1080, 30, 1)), problem);
    assert_eq!(refused(device(1920, 16_385, 30, 1)), problem);
    assert_eq!(refused(device(1920, 1080, 30, 0)), problem);
    assert_eq!(refused(device(1920, 1080, 0, 1)), problem);
    assert_eq!(refused(device(1920, 1080, 1001, 1)), problem);
    assert_eq!(refused(device(1920, 1080, u32::MAX, 1)), problem);
}

#[test]
fn slideshow_settings_are_checked() {
    use crate::scene::limits::{MAX_FADE_MS, MAX_SLIDES, MAX_SLIDE_MS, MIN_SLIDE_MS};
    use crate::source::{SlideTransition, Slides, Slideshow};

    let refused = |kind: SourceKind| with(|sources, _| sources[0].kind = kind).unwrap_err();
    let accepted = |kind: SourceKind| with(|sources, _| sources[0].kind = kind).is_ok();
    let problem = |p| SceneError::InvalidSource(p);
    let show = |change: &dyn Fn(&mut Slideshow)| {
        let mut show = Slideshow::default();
        change(&mut show);
        SourceKind::Slideshow(show)
    };
    // The default, with no image yet, is valid.
    assert!(accepted(SourceKindTag::Slideshow.default_kind()));
    let files = |count: usize| Slides::Files(vec!["slide.png".to_owned(); count]);
    assert!(accepted(show(&|s| s.slides = files(MAX_SLIDES))));
    assert_eq!(
        refused(show(&|s| s.slides = files(MAX_SLIDES + 1))),
        problem(SourceProblem::SlideCount)
    );
    assert_eq!(
        refused(show(
            &|s| s.slides = Slides::Files(vec!["a.png".into(), String::new()])
        )),
        problem(SourceProblem::PathEmpty)
    );
    assert_eq!(
        refused(show(&|s| s.slides = Slides::Folder("a\u{7}b".into()))),
        problem(SourceProblem::PathControlCharacter)
    );
    assert_eq!(
        refused(show(&|s| s.slides = Slides::Folder("f".repeat(4097)))),
        problem(SourceProblem::PathTooLong)
    );
    assert!(accepted(show(
        &|s| s.slides = Slides::Folder("Slides".into())
    )));
    for slide_ms in [MIN_SLIDE_MS - 1, MAX_SLIDE_MS + 1] {
        assert_eq!(
            refused(show(&|s| {
                s.slide_ms = slide_ms;
                s.transition = SlideTransition::Cut;
            })),
            problem(SourceProblem::SlideTiming)
        );
    }
    for ms in [0, MIN_SLIDE_MS + 1, MAX_FADE_MS + 1] {
        assert_eq!(
            refused(show(&|s| {
                s.slide_ms = if ms > MAX_FADE_MS {
                    MAX_SLIDE_MS
                } else {
                    MIN_SLIDE_MS
                };
                s.transition = SlideTransition::Fade { ms };
            })),
            problem(SourceProblem::SlideTiming)
        );
    }
    assert!(accepted(show(&|s| {
        s.slide_ms = MIN_SLIDE_MS;
        s.transition = SlideTransition::Fade { ms: MIN_SLIDE_MS };
    })));
}

#[test]
fn counts_are_limited() {
    let scenes: Vec<Scene> = (0..=MAX_SCENES as u64)
        .map(|k| scene(k + 1, &format!("S{k}"), Vec::new()))
        .collect();
    assert_eq!(
        build(Vec::new(), scenes).unwrap_err(),
        SceneError::TooMany(Limit::Scenes)
    );
    let items: Vec<SceneItem> = (0..=MAX_ITEMS_PER_SCENE as u64)
        .map(|k| placed(100 + k, 1))
        .collect();
    assert_eq!(
        build(
            vec![source(1, "Color", SourceKindTag::Color)],
            vec![scene(2, "Big", items)]
        )
        .unwrap_err(),
        SceneError::TooMany(Limit::ItemsInScene)
    );
}

/// Run `change`; it must fail with `error` and leave the collection as it
/// was.
fn refused_unchanged(
    change: impl FnOnce(&mut SceneCollection) -> Result<(), SceneError>,
    error: &SceneError,
) {
    let mut collection = fixture();
    let before = collection.clone();
    assert_eq!(change(&mut collection).as_ref().unwrap_err(), error);
    assert_eq!(collection, before);
}

#[test]
fn a_refused_mutation_changes_nothing() {
    refused_unchanged(
        |c| c.insert_scene(0, scene(11, "Clash", Vec::new())),
        &SceneError::DuplicateId(11),
    );
    refused_unchanged(
        |c| c.insert_scene(9, scene(40, "Late", Vec::new())),
        &SceneError::IndexOutOfRange,
    );
    refused_unchanged(
        |c| {
            c.replace_items(sid(20), vec![placed(21, 3), nested(40, 10)])
                .map(drop)
        },
        &SceneError::Cycle,
    );
    refused_unchanged(
        |c| {
            c.replace_items(sid(30), vec![group(40, vec![group(41, vec![])])])
                .map(drop)
        },
        &SceneError::GroupInGroup,
    );
    refused_unchanged(
        |c| c.remove_scene(sid(20)).map(drop),
        &SceneError::SceneInUse,
    );
    refused_unchanged(
        |c| c.remove_source(SourceId::from_raw(1)).map(drop),
        &SceneError::SourceInUse,
    );
    refused_unchanged(
        |c| {
            c.set_source_kind(SourceId::from_raw(1), SourceKindTag::Text.default_kind())
                .map(drop)
        },
        &SceneError::KindChanged,
    );
    refused_unchanged(
        |c| {
            let transform = Transform {
                rotation_deg: f32::NAN,
                ..Transform::IDENTITY
            };
            c.set_item_transform(sid(10), iid(13), transform).map(drop)
        },
        &SceneError::InvalidTransform(TransformProblem::NotFinite),
    );
    refused_unchanged(
        |c| {
            let transform = Transform {
                crop: Crop {
                    left: 2,
                    ..Crop::NONE
                },
                ..Transform::IDENTITY
            };
            c.set_item_transform(sid(10), iid(12), transform).map(drop)
        },
        &SceneError::InvalidTransform(TransformProblem::Group),
    );
    refused_unchanged(
        |c| c.rename_scene(sid(10), "  ").map(drop),
        &SceneError::InvalidName(NameProblem::Empty),
    );
    refused_unchanged(
        |c| c.set_item_name(sid(10), iid(11), Some("a\u{0}")).map(drop),
        &SceneError::InvalidName(NameProblem::ControlCharacter),
    );
    refused_unchanged(
        |c| c.set_item_visible(sid(10), iid(99), false).map(drop),
        &SceneError::UnknownItem(iid(99)),
    );
    refused_unchanged(
        |c| c.move_scene(sid(10), 3).map(drop),
        &SceneError::IndexOutOfRange,
    );
}

#[test]
fn mutators_return_what_restores_the_collection() {
    let original = fixture();
    let mut collection = original.clone();

    let old = collection.rename_scene(sid(10), "  Live  ").unwrap();
    assert_eq!(collection.scene(sid(10)).unwrap().name, "Live");
    collection.rename_scene(sid(10), &old).unwrap();

    let from = collection.move_scene(sid(30), 0).unwrap();
    assert_eq!(collection.scene_index(sid(30)), Some(0));
    collection.move_scene(sid(30), from).unwrap();

    let (index, removed) = collection.remove_scene(sid(30)).unwrap();
    collection.insert_scene(index, removed).unwrap();

    let old_items = collection
        .replace_items(sid(20), vec![placed(40, 1)])
        .unwrap();
    // Source 3 is no longer placed, so it can be removed and restored.
    let (index, source) = collection.remove_source(SourceId::from_raw(3)).unwrap();
    collection.insert_source(index, source).unwrap();
    collection.replace_items(sid(20), old_items).unwrap();

    let old = collection
        .set_item_transform(
            sid(10),
            iid(13),
            Transform {
                position: Vec2::new(5.0, 6.0),
                ..Transform::IDENTITY
            },
        )
        .unwrap();
    collection
        .set_item_transform(sid(10), iid(13), old)
        .unwrap();
    let old = collection
        .set_item_visible(sid(10), iid(14), false)
        .unwrap();
    collection.set_item_visible(sid(10), iid(14), old).unwrap();
    let old = collection.set_item_locked(sid(10), iid(12), true).unwrap();
    collection.set_item_locked(sid(10), iid(12), old).unwrap();
    let old = collection
        .set_item_name(sid(10), iid(11), Some(" Bg "))
        .unwrap();
    assert_eq!(
        collection.item(sid(10), iid(11)).unwrap().name.as_deref(),
        Some("Bg")
    );
    collection
        .set_item_name(sid(10), iid(11), old.as_deref())
        .unwrap();
    let old = collection
        .rename_source(SourceId::from_raw(2), "Desk")
        .unwrap();
    collection
        .rename_source(SourceId::from_raw(2), &old)
        .unwrap();
    let old = collection
        .set_source_kind(
            SourceId::from_raw(2),
            SourceKind::Display {
                target: None,
                cursor: false,
            },
        )
        .unwrap();
    collection
        .set_source_kind(SourceId::from_raw(2), old)
        .unwrap();

    assert_eq!(collection, original);
}

#[test]
fn can_nest_refuses_cycles_through_groups() {
    let mut collection = fixture();
    assert_eq!(
        collection.can_nest(sid(20), sid(10)),
        Err(SceneError::Cycle)
    );
    assert_eq!(
        collection.can_nest(sid(30), sid(30)),
        Err(SceneError::Cycle)
    );
    assert_eq!(collection.can_nest(sid(30), sid(10)), Ok(()));
    assert_eq!(collection.can_nest(sid(20), sid(30)), Ok(()));
    assert_eq!(
        collection.can_nest(sid(99), sid(10)),
        Err(SceneError::UnknownScene(sid(99)))
    );
    // Main's group now places Empty, so Empty cannot place Main.
    let mut items = collection.scene(sid(10)).unwrap().items.clone();
    let ItemContent::Group(members) = &mut items[1].content else {
        unreachable!()
    };
    members.push(nested(40, 30));
    collection.replace_items(sid(10), items).unwrap();
    assert_eq!(
        collection.can_nest(sid(30), sid(10)),
        Err(SceneError::Cycle)
    );
}

#[test]
fn can_nest_refuses_nesting_too_deep() {
    let mut collection = chain(MAX_NESTING_DEPTH - 1).unwrap();
    let first = sid(1000);
    let last = sid(1000 + MAX_NESTING_DEPTH as u64 - 1);
    collection
        .insert_scene(0, scene(5000, "Top", Vec::new()))
        .unwrap();
    // The chain is 7 levels deep; one more is allowed, two are not.
    assert_eq!(collection.can_nest(sid(5000), first), Ok(()));
    collection
        .replace_items(sid(5000), vec![nested(5001, first.get())])
        .unwrap();
    collection
        .insert_scene(0, scene(6000, "Above", Vec::new()))
        .unwrap();
    assert_eq!(
        collection.can_nest(sid(6000), sid(5000)),
        Err(SceneError::NestingTooDeep)
    );
    assert_eq!(collection.can_nest(sid(6000), last), Ok(()));
}

#[test]
fn a_change_copies_only_the_scene_it_touches() {
    let original = fixture();
    let mut changed = original.clone();
    changed.set_item_visible(sid(20), iid(21), false).unwrap();
    assert!(Arc::ptr_eq(&original.scenes()[0], &changed.scenes()[0]));
    assert!(!Arc::ptr_eq(&original.scenes()[1], &changed.scenes()[1]));
    assert!(Arc::ptr_eq(&original.scenes()[2], &changed.scenes()[2]));
}

/// The collection of [`parts`], its first scene with `mobile` as the items
/// of the Mobile canvas.
fn with_mobile(mobile: Vec<SceneItem>) -> Result<SceneCollection, SceneError> {
    let (sources, mut scenes) = parts();
    scenes[0].mobile_items = Some(mobile);
    SceneCollection::from_parts("Show".into(), sources, scenes)
}

#[test]
fn the_items_of_the_mobile_canvas_are_checked_like_the_others() {
    assert!(with_mobile(vec![placed(41, 2), group(42, vec![placed(43, 1)])]).is_ok());
    assert!(with_mobile(Vec::new()).is_ok());
    assert_eq!(
        with_mobile(vec![placed(11, 1)]),
        Err(SceneError::DuplicateId(11)),
        "an identifier is in one list only"
    );
    assert_eq!(
        with_mobile(vec![placed(41, 99)]),
        Err(SceneError::UnknownSource(SourceId::from_raw(99)))
    );
    assert_eq!(
        with_mobile(vec![nested(41, 99)]),
        Err(SceneError::UnknownScene(SceneId::from_raw(99)))
    );
    assert_eq!(
        with_mobile(vec![group(41, vec![group(42, vec![])])]),
        Err(SceneError::GroupInGroup)
    );
    let mut far = placed(41, 1);
    far.transform.position = Vec2::new(f32::NAN, 0.0);
    assert!(matches!(
        with_mobile(vec![far]),
        Err(SceneError::InvalidTransform(_))
    ));
}

#[test]
fn a_cycle_through_one_list_then_the_other_is_refused() {
    // Main places Overlay on the PC canvas; Overlay places Main on the
    // Mobile one.
    let (sources, mut scenes) = parts();
    scenes[1].mobile_items = Some(vec![nested(41, 10)]);
    assert_eq!(
        SceneCollection::from_parts("Show".into(), sources, scenes),
        Err(SceneError::Cycle)
    );
    // And asked before the change: Side is placed on Mobile only.
    let collection = with_mobile(vec![nested(41, 30)]).unwrap();
    assert_eq!(
        collection.can_nest(SceneId::from_raw(30), SceneId::from_raw(10)),
        Err(SceneError::Cycle)
    );
    assert_eq!(
        collection.references_to_scene(SceneId::from_raw(30)),
        [Placement {
            scene: SceneId::from_raw(10),
            item: SceneItemId::from_raw(41)
        }]
    );
    assert_eq!(collection.max_id(), 41);
}

#[test]
fn each_canvas_has_the_full_number_of_items() {
    let many = |first: u64, count: usize| -> Vec<SceneItem> {
        (first..).take(count).map(|id| placed(id, 1)).collect()
    };
    let build = |pc, mobile| {
        let mut main = scene(10, "Main", many(1_000, pc));
        main.mobile_items = Some(many(10_000, mobile));
        SceneCollection::from_parts(
            "Show".into(),
            vec![source(1, "Backdrop", SourceKindTag::Color)],
            vec![main],
        )
    };
    let full = build(MAX_ITEMS_PER_SCENE, MAX_ITEMS_PER_SCENE).unwrap();
    assert_eq!(full.item_count(), 2 * MAX_ITEMS_PER_SCENE);
    let refused = Err(SceneError::TooMany(Limit::ItemsInScene));
    assert_eq!(build(0, MAX_ITEMS_PER_SCENE + 1), refused);
    assert_eq!(build(MAX_ITEMS_PER_SCENE + 1, 0), refused);
}

#[test]
fn mobile_items_are_replaced_and_edited_without_touching_the_others() {
    let (sources, scenes) = parts();
    let mut collection = SceneCollection::from_parts("Show".into(), sources, scenes).unwrap();
    let original = collection.clone();
    let main = SceneId::from_raw(10);
    let id = SceneItemId::from_raw;
    let own = vec![placed(41, 2), group(42, vec![placed(43, 1)])];
    assert_eq!(
        collection.replace_mobile_items(main, Some(own.clone())),
        Ok(None)
    );
    let moved = Transform {
        position: Vec2::new(7.0, 8.0),
        ..Transform::IDENTITY
    };
    collection.set_item_transform(main, id(43), moved).unwrap();
    collection.set_item_visible(main, id(41), false).unwrap();
    let scene = collection.scene(main).unwrap();
    assert_eq!(scene.items, original.scene(main).unwrap().items);
    assert_eq!(scene.item(id(43)).unwrap().transform, moved);
    assert!(!scene.item(id(41)).unwrap().visible);

    // A refused list changes nothing.
    let before = collection.clone();
    assert_eq!(
        collection.replace_mobile_items(main, Some(vec![placed(11, 1)])),
        Err(SceneError::DuplicateId(11))
    );
    assert_eq!(collection, before);

    // A source only the Mobile canvas places is placed.
    collection.replace_items(main, Vec::new()).unwrap();
    assert_eq!(
        collection.remove_source(SourceId::from_raw(2)),
        Err(SceneError::SourceInUse)
    );
    let taken = collection.replace_mobile_items(main, None).unwrap();
    assert_eq!(taken.map(|items| items.len()), Some(2));
    assert!(!collection.scene(main).unwrap().has_own_mobile_items());
}

#[test]
fn a_scene_shows_mobile_items_when_one_it_shows_has_some() {
    let (main, overlay) = (SceneId::from_raw(10), SceneId::from_raw(20));
    let mut collection = fixture();
    assert!(!collection.shows_own_mobile_items(main));
    // Main shows Overlay. An empty list is one of its own.
    collection
        .replace_mobile_items(overlay, Some(Vec::new()))
        .unwrap();
    assert!(collection.shows_own_mobile_items(overlay));
    assert!(collection.shows_own_mobile_items(main));
    assert!(!collection.shows_own_mobile_items(SceneId::from_raw(30)));
    // Hidden, alone or with its group, it shows nothing of it.
    collection
        .set_item_visible(main, SceneItemId::from_raw(15), false)
        .unwrap();
    assert!(!collection.shows_own_mobile_items(main));
    let mut hidden = group(12, vec![nested(15, 20)]);
    collection
        .replace_items(main, vec![hidden.clone()])
        .unwrap();
    assert!(collection.shows_own_mobile_items(main));
    hidden.visible = false;
    collection.replace_items(main, vec![hidden]).unwrap();
    assert!(!collection.shows_own_mobile_items(main));
    // Its own list counts first, and an unknown scene shows nothing.
    collection
        .replace_mobile_items(main, Some(Vec::new()))
        .unwrap();
    assert!(collection.shows_own_mobile_items(main));
    assert!(!collection.shows_own_mobile_items(SceneId::from_raw(99)));
}
