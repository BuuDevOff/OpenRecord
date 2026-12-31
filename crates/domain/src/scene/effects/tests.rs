//! Tests of blend modes and filters on scene items.

use super::*;
use crate::canvas::Size;
use crate::ids::{SceneId, SceneItemId, SourceId};
use crate::scene::limits::{MAX_FILTERS, MAX_PATH_BYTES};
use crate::scene::{
    render_list, render_list_with_effects, ItemContent, Scene, SceneCollection, SceneError,
    SceneItem,
};
use crate::source::{Source, SourceKind};

const CANVAS: Size = Size::new(1920, 1080);

fn color(id: u64) -> Source {
    Source::new(
        SourceId::from_raw(id),
        "Color",
        SourceKind::Color {
            rgba: 0xFF00_00FF,
            size: Size::new(64, 32),
        },
    )
}

fn placed(id: u64, source: u64) -> SceneItem {
    SceneItem::new(
        SceneItemId::from_raw(id),
        ItemContent::Source(SourceId::from_raw(source)),
    )
}

fn with_effects(mut item: SceneItem, blend: BlendMode, filters: Vec<SourceFilter>) -> SceneItem {
    item.blend = blend;
    item.filters = filters;
    item
}

fn scene(id: u64, items: Vec<SceneItem>) -> Scene {
    Scene {
        id: SceneId::from_raw(id),
        name: format!("Scene {id}"),
        items,
        mobile_items: None,
    }
}

fn key() -> SourceFilter {
    SourceFilter::ChromaKey(ChromaKey::default())
}

fn warm() -> SourceFilter {
    SourceFilter::ColorCorrection(ColorCorrection {
        brightness: 0.1,
        contrast: 1.2,
        saturation: 1.5,
        gamma: 2.2,
        hue_shift_degrees: -30.0,
        opacity: 0.8,
    })
}

fn mask(file: &str) -> SourceFilter {
    SourceFilter::ImageMask(ImageMask {
        file: Some(file.to_owned()),
        channel: MaskChannel::Luma,
        invert: true,
    })
}

fn refused(items: Vec<SceneItem>) -> SceneError {
    SceneCollection::from_parts(
        "Show".into(),
        vec![color(1)],
        vec![scene(10, items), scene(20, Vec::new())],
    )
    .unwrap_err()
}

#[test]
fn defaults_are_plain() {
    let item = placed(11, 1);
    assert_eq!(item.blend, BlendMode::Normal);
    assert_eq!(item.filters, Vec::new());
    assert!(LayerEffects::default().is_plain());
    let identity = ColorCorrection::default();
    assert_eq!(
        (
            identity.brightness,
            identity.contrast,
            identity.saturation,
            identity.gamma,
            identity.hue_shift_degrees,
            identity.opacity
        ),
        (0.0, 1.0, 1.0, 1.0, 0.0, 1.0)
    );
    assert_eq!(ChromaKey::default().key, [0, 255, 0]);
    assert_eq!(MaskChannel::default(), MaskChannel::Alpha);
    assert_eq!(BlendMode::ALL.len(), 4);
}

#[test]
fn a_layers_opacity_is_that_of_its_corrections_together() {
    let faded = |opacity| {
        SourceFilter::ColorCorrection(ColorCorrection {
            opacity,
            ..ColorCorrection::default()
        })
    };
    let effects = |filters| LayerEffects {
        filters,
        ..LayerEffects::default()
    };
    assert!((LayerEffects::default().opacity() - 1.0).abs() < f32::EPSILON);
    assert!((effects(vec![key(), faded(0.5)]).opacity() - 0.5).abs() < f32::EPSILON);
    assert!((effects(vec![faded(0.5), faded(0.5)]).opacity() - 0.25).abs() < f32::EPSILON);
}

#[test]
fn the_render_list_gives_each_layer_its_own_items_effects() {
    let collection = SceneCollection::from_parts(
        "Show".into(),
        vec![color(1), color(2)],
        vec![
            scene(
                10,
                vec![
                    with_effects(placed(11, 1), BlendMode::Multiply, vec![warm(), key()]),
                    SceneItem {
                        visible: false,
                        ..with_effects(placed(12, 2), BlendMode::Screen, vec![key()])
                    },
                    SceneItem::new(
                        SceneItemId::from_raw(13),
                        ItemContent::Group(vec![
                            placed(14, 2),
                            with_effects(placed(15, 1), BlendMode::Additive, vec![mask("m.png")]),
                        ]),
                    ),
                    SceneItem::new(
                        SceneItemId::from_raw(16),
                        ItemContent::Scene(SceneId::from_raw(20)),
                    ),
                ],
            ),
            scene(
                20,
                vec![with_effects(placed(21, 2), BlendMode::Screen, Vec::new())],
            ),
        ],
    )
    .unwrap();
    let no_sizes = |_: SourceId| None;
    let (list, effects) =
        render_list_with_effects(&collection, SceneId::from_raw(10), CANVAS, &no_sizes).unwrap();
    assert_eq!(
        list,
        render_list(&collection, SceneId::from_raw(10), CANVAS, &no_sizes).unwrap()
    );
    let leaves: Vec<u64> = list
        .layers
        .iter()
        .map(|layer| layer.path.last().unwrap().get())
        .collect();
    // Item 12 is hidden: no layer, no effects.
    assert_eq!(leaves, [11, 14, 15, 21]);
    assert_eq!(
        effects,
        [
            LayerEffects {
                blend: BlendMode::Multiply,
                filters: vec![warm(), key()],
                ..LayerEffects::default()
            },
            LayerEffects::default(),
            LayerEffects {
                blend: BlendMode::Additive,
                filters: vec![mask("m.png")],
                ..LayerEffects::default()
            },
            LayerEffects {
                blend: BlendMode::Screen,
                filters: Vec::new(),
                ..LayerEffects::default()
            },
        ]
    );
}

#[test]
fn groups_and_nested_scenes_keep_normal_and_no_filter() {
    let not_a_source = SceneError::InvalidEffect(EffectProblem::NotASource);
    let group = |blend, filters| {
        with_effects(
            SceneItem::new(
                SceneItemId::from_raw(11),
                ItemContent::Group(vec![placed(12, 1)]),
            ),
            blend,
            filters,
        )
    };
    let nested = |blend, filters| {
        with_effects(
            SceneItem::new(
                SceneItemId::from_raw(11),
                ItemContent::Scene(SceneId::from_raw(20)),
            ),
            blend,
            filters,
        )
    };
    assert_eq!(
        refused(vec![group(BlendMode::Screen, Vec::new())]),
        not_a_source
    );
    assert_eq!(
        refused(vec![group(BlendMode::Normal, vec![key()])]),
        not_a_source
    );
    assert_eq!(
        refused(vec![nested(BlendMode::Additive, Vec::new())]),
        not_a_source
    );
    assert_eq!(
        refused(vec![nested(BlendMode::Normal, vec![warm()])]),
        not_a_source
    );

    let mut collection = SceneCollection::from_parts(
        "Show".into(),
        vec![color(1)],
        vec![
            scene(10, vec![group(BlendMode::Normal, Vec::new())]),
            scene(20, Vec::new()),
        ],
    )
    .unwrap();
    let before = collection.clone();
    let (host, item) = (SceneId::from_raw(10), SceneItemId::from_raw(11));
    assert_eq!(
        collection.set_item_blend(host, item, BlendMode::Multiply),
        Err(not_a_source.clone())
    );
    assert_eq!(
        collection.set_item_filters(host, item, vec![key()]),
        Err(not_a_source)
    );
    assert_eq!(collection, before);
    // Clearing is always allowed.
    assert_eq!(
        collection.set_item_blend(host, item, BlendMode::Normal),
        Ok(BlendMode::Normal)
    );
    assert_eq!(
        collection.set_item_filters(host, item, Vec::new()),
        Ok(Vec::new())
    );
    // A member of the group is a source item.
    let member = SceneItemId::from_raw(12);
    assert_eq!(
        collection.set_item_blend(host, member, BlendMode::Screen),
        Ok(BlendMode::Normal)
    );
    assert_eq!(
        collection.item(host, member).unwrap().blend,
        BlendMode::Screen
    );
}

#[test]
fn mutators_return_what_they_replace_and_refuse_bad_chains_unchanged() {
    let mut collection = SceneCollection::from_parts(
        "Show".into(),
        vec![color(1)],
        vec![scene(10, vec![placed(11, 1)])],
    )
    .unwrap();
    let (host, item) = (SceneId::from_raw(10), SceneItemId::from_raw(11));
    assert_eq!(
        collection.set_item_blend(host, item, BlendMode::Additive),
        Ok(BlendMode::Normal)
    );
    assert_eq!(
        collection.set_item_blend(host, item, BlendMode::Screen),
        Ok(BlendMode::Additive)
    );
    assert_eq!(
        collection.set_item_filters(host, item, vec![warm(), key()]),
        Ok(Vec::new())
    );
    let before = collection.clone();
    let bad = SourceFilter::ChromaKey(ChromaKey {
        spill: 1.5,
        ..ChromaKey::default()
    });
    assert_eq!(
        collection.set_item_filters(host, item, vec![warm(), bad]),
        Err(SceneError::InvalidEffect(EffectProblem::Spill))
    );
    assert_eq!(
        collection.set_item_filters(host, item, vec![key(); MAX_FILTERS + 1]),
        Err(SceneError::InvalidEffect(EffectProblem::TooManyFilters))
    );
    assert_eq!(
        collection.set_item_filters(host, SceneItemId::from_raw(99), Vec::new()),
        Err(SceneError::UnknownItem(SceneItemId::from_raw(99)))
    );
    assert_eq!(collection, before);
    assert_eq!(
        collection.set_item_filters(host, item, vec![key(); MAX_FILTERS]),
        Ok(vec![warm(), key()])
    );
}

#[test]
fn every_parameter_is_checked_against_its_range() {
    let corrected = |change: fn(&mut ColorCorrection)| {
        let mut value = ColorCorrection::default();
        change(&mut value);
        SourceFilter::ColorCorrection(value)
    };
    let keyed = |change: fn(&mut ChromaKey)| {
        let mut value = ChromaKey::default();
        change(&mut value);
        SourceFilter::ChromaKey(value)
    };
    let cases: Vec<(SourceFilter, EffectProblem)> = vec![
        (
            corrected(|c| c.brightness = 1.01),
            EffectProblem::Brightness,
        ),
        (
            corrected(|c| c.brightness = -1.01),
            EffectProblem::Brightness,
        ),
        (corrected(|c| c.contrast = -0.01), EffectProblem::Contrast),
        (corrected(|c| c.contrast = 4.01), EffectProblem::Contrast),
        (corrected(|c| c.saturation = 4.5), EffectProblem::Saturation),
        (corrected(|c| c.gamma = 0.09), EffectProblem::Gamma),
        (corrected(|c| c.gamma = 10.5), EffectProblem::Gamma),
        (
            corrected(|c| c.hue_shift_degrees = 180.5),
            EffectProblem::HueShift,
        ),
        (corrected(|c| c.opacity = -0.01), EffectProblem::Opacity),
        (corrected(|c| c.opacity = 1.01), EffectProblem::Opacity),
        (corrected(|c| c.gamma = f32::NAN), EffectProblem::NotFinite),
        (
            corrected(|c| c.brightness = f32::INFINITY),
            EffectProblem::NotFinite,
        ),
        (keyed(|k| k.similarity = 1.5), EffectProblem::Similarity),
        (keyed(|k| k.smoothness = -0.5), EffectProblem::Smoothness),
        (keyed(|k| k.spill = f32::NAN), EffectProblem::NotFinite),
        (mask(""), EffectProblem::MaskPathEmpty),
        (mask("a\u{7}b"), EffectProblem::MaskPathControlCharacter),
        (
            mask(&"x".repeat(MAX_PATH_BYTES + 1)),
            EffectProblem::MaskPathTooLong,
        ),
    ];
    for (filter, problem) in cases {
        assert_eq!(
            refused(vec![with_effects(
                placed(11, 1),
                BlendMode::Normal,
                vec![filter]
            )]),
            SceneError::InvalidEffect(problem),
            "{problem:?}"
        );
    }
    // The ends of every range are accepted, and a mask with no image yet.
    let ends = vec![
        corrected(|c| {
            c.brightness = -1.0;
            c.contrast = 4.0;
            c.saturation = 0.0;
            c.gamma = 0.1;
            c.hue_shift_degrees = 180.0;
            c.opacity = 0.0;
        }),
        corrected(|c| {
            c.brightness = 1.0;
            c.contrast = 0.0;
            c.saturation = 4.0;
            c.gamma = 10.0;
            c.hue_shift_degrees = -180.0;
        }),
        keyed(|k| {
            k.similarity = 0.0;
            k.smoothness = 0.0;
            k.spill = 0.0;
        }),
        keyed(|k| {
            k.similarity = 1.0;
            k.smoothness = 1.0;
            k.spill = 1.0;
        }),
        SourceFilter::ImageMask(ImageMask::default()),
        mask("C:/masks/oval.png"),
    ];
    SceneCollection::from_parts(
        "Show".into(),
        vec![color(1)],
        vec![scene(
            10,
            vec![with_effects(placed(11, 1), BlendMode::Screen, ends)],
        )],
    )
    .unwrap();
}

#[test]
fn errors_never_print_a_mask_path() {
    let marker = "zq-marker";
    for file in [
        format!("{marker}\u{1}"),
        format!("{marker}{}", "y".repeat(5000)),
    ] {
        let error = refused(vec![with_effects(
            placed(11, 1),
            BlendMode::Normal,
            vec![mask(&file)],
        )]);
        assert!(!error.to_string().contains(marker), "{error}");
    }
}

fn switches(off: &[usize]) -> DisabledFilters {
    off.iter().fold(DisabledFilters::NONE, |switches, &index| {
        switches.with(index, true)
    })
}

fn off(switches: DisabledFilters) -> Vec<usize> {
    (0..16).filter(|&index| switches.contains(index)).collect()
}

#[test]
fn switches_follow_their_filters_through_inserts_removals_and_moves() {
    assert!(DisabledFilters::default().is_none());
    let start = switches(&[0, 2, 5]);
    assert_eq!(start.bits(), 0b10_0101);
    assert_eq!(DisabledFilters::from_bits(0b10_0101), start);
    assert_eq!(off(start.with(2, false)), [0, 5]);
    assert_eq!(off(start.with(99, true)), [0, 2, 5]);
    assert!(!start.contains(99));
    // Inserting at 2 pushes the filters at 2 and past up by one.
    assert_eq!(off(start.inserted(2)), [0, 3, 6]);
    assert_eq!(off(start.inserted(0)), [1, 3, 6]);
    assert_eq!(off(start.inserted(6)), [0, 2, 5]);
    // A filter pushed past the last index loses its switch.
    assert_eq!(off(switches(&[15]).inserted(0)), Vec::<usize>::new());
    // Removing 2 takes its switch and pulls the later ones down.
    assert_eq!(off(start.removed(2)), [0, 4]);
    assert_eq!(off(start.removed(1)), [0, 1, 4]);
    assert_eq!(off(start.removed(15)), [0, 2, 5]);
    // Moves behave like Vec::remove then Vec::insert.
    for (from, to) in [(0, 3), (5, 0), (2, 2), (1, 4), (4, 1)] {
        let mut flags: Vec<bool> = (0..6).map(|index| start.contains(index)).collect();
        let flag = flags.remove(from);
        flags.insert(to, flag);
        let expected: Vec<usize> = (0..6).filter(|&index| flags[index]).collect();
        assert_eq!(off(start.moved(from, to)), expected, "{from} to {to}");
    }
    assert!(start.fits(6));
    assert!(!start.fits(5));
    assert!(DisabledFilters::NONE.fits(0));
    assert!(switches(&[15]).fits(16));
}

#[test]
fn a_switched_off_filter_keeps_its_place_and_leaves_the_render_list() {
    let mut collection = SceneCollection::from_parts(
        "Show".into(),
        vec![color(1)],
        vec![scene(10, vec![placed(11, 1)])],
    )
    .unwrap();
    let (host, item) = (SceneId::from_raw(10), SceneItemId::from_raw(11));
    assert_eq!(
        collection.set_item_filter_chain(host, item, vec![warm(), key()], switches(&[0])),
        Ok((Vec::new(), DisabledFilters::NONE))
    );
    let placed_item = collection.item(host, item).unwrap();
    assert_eq!(placed_item.filters, [warm(), key()]);
    assert_eq!(placed_item.enabled_filters().collect::<Vec<_>>(), [&key()]);
    let no_sizes = |_: SourceId| None;
    let (_, effects) = render_list_with_effects(&collection, host, CANVAS, &no_sizes).unwrap();
    assert_eq!(effects[0].filters, [key()]);

    // A switch past the chain is refused and changes nothing.
    let before = collection.clone();
    let past = SceneError::InvalidEffect(EffectProblem::SwitchPastChain);
    assert_eq!(
        collection.set_item_filter_chain(host, item, vec![warm()], switches(&[1])),
        Err(past.clone())
    );
    assert_eq!(collection, before);
    // Replacing the chain alone switches every filter on, and says what
    // it replaced.
    assert_eq!(
        collection.set_item_filters(host, item, vec![key()]),
        Ok(vec![warm(), key()])
    );
    assert!(collection
        .item(host, item)
        .unwrap()
        .disabled_filters
        .is_none());

    // A document is checked the same way.
    let mut stored = placed(11, 1);
    stored.filters = vec![warm()];
    stored.disabled_filters = switches(&[1]);
    assert_eq!(refused(vec![stored]), past);
    let mut grouped = SceneItem::new(
        SceneItemId::from_raw(11),
        ItemContent::Group(vec![placed(12, 1)]),
    );
    grouped.disabled_filters = switches(&[0]);
    assert_eq!(refused(vec![grouped]), past);
    assert_ne!(past.to_string(), "");
}

#[test]
fn an_items_opacity_is_its_own_and_times_that_of_its_filters() {
    let faded = SceneItem {
        opacity: 0.5,
        ..placed(11, 1)
    };
    let mut both = with_effects(placed(12, 1), BlendMode::Normal, vec![warm()]);
    both.opacity = 0.5;
    let collection = SceneCollection::from_parts(
        "Show".into(),
        vec![color(1)],
        vec![scene(10, vec![faded, both, placed(13, 1)])],
    )
    .unwrap();
    let (_, effects) =
        render_list_with_effects(&collection, SceneId::from_raw(10), CANVAS, &|_| None).unwrap();
    let drawn: Vec<f32> = effects.iter().map(LayerEffects::opacity).collect();
    assert_eq!(drawn, [0.5, 0.4, 1.0]);
    assert!(!effects[0].is_plain());
    assert_eq!(effects[0].filters, []);
}

#[test]
fn the_opacity_of_an_item_is_checked_and_given_back() {
    let (main, item) = (SceneId::from_raw(10), SceneItemId::from_raw(11));
    let group = SceneItem::new(
        SceneItemId::from_raw(12),
        ItemContent::Group(vec![placed(13, 1)]),
    );
    let mut collection = SceneCollection::from_parts(
        "Show".into(),
        vec![color(1)],
        vec![scene(10, vec![placed(11, 1), group.clone()])],
    )
    .unwrap();
    assert_eq!(collection.set_item_opacity(main, item, 0.25), Ok(1.0));
    assert_eq!(collection.set_item_opacity(main, item, 0.0), Ok(0.25));
    let before = collection.clone();
    for (value, problem) in [
        (-0.1, EffectProblem::Opacity),
        (1.1, EffectProblem::Opacity),
        (f32::NAN, EffectProblem::NotFinite),
    ] {
        let refused_here = Err(SceneError::InvalidEffect(problem));
        assert_eq!(collection.set_item_opacity(main, item, value), refused_here);
        let bad = SceneItem {
            opacity: value,
            ..placed(11, 1)
        };
        assert_eq!(refused(vec![bad]), SceneError::InvalidEffect(problem));
    }
    // The render list is flat: a group has no picture of its own to fade.
    let not_a_source = SceneError::InvalidEffect(EffectProblem::NotASource);
    assert_eq!(
        collection.set_item_opacity(main, group.id, 0.5),
        Err(not_a_source.clone())
    );
    assert_eq!(collection.set_item_opacity(main, group.id, 1.0), Ok(1.0));
    let faded = SceneItem {
        opacity: 0.5,
        ..group
    };
    assert_eq!(refused(vec![faded]), not_a_source);
    assert_eq!(collection, before);
}
