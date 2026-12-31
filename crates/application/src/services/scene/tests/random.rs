//! Seeded random edit sequences (ADR-0026, verification).
//!
//! Each of 500 fixed seeds drives up to 48 random intents, valid or not,
//! with undos and redos mixed in, over a seeded collection with nested
//! scenes, a group, a shared source, a hidden and a locked item. Some of
//! them edit what one canvas shows (ADR-0419). After
//! every step the test checks that:
//!
//! - a refused intent changed nothing (collection, history, revision);
//! - a recorded entry matches the expected state stack, a merged one
//!   replaces its top, an undo or redo lands on the recorded state;
//! - the collection still passes `from_parts`, the active scene resolves,
//!   and every identifier never seen before is above all seen ones.
//!
//! At the end, undoing every entry restores each recorded state in turn
//! down to the original collection exactly, extra undos change nothing,
//! and redoing replays every state back to the end with the same
//! identifiers. Another test makes such steps between edits of one canvas
//! alone, and checks that these leave what the other canvas draws of every
//! scene. The generator is a xorshift64* written here, so no
//! property-testing crate is needed and every failure names its seed and
//! step.

use std::collections::HashSet;
use std::sync::Arc;

use openrecord_domain::canvas::Size;
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::scene::{
    render_list_with_effects, walk, Alignment, BlendMode, Bounds, BoundsFit, ChromaKey,
    ColorCorrection, Crop, ImageMask, ItemLocation, LayerEffects, MaskChannel, RenderLayer,
    SceneCollection, SceneItem, SourceFilter, Transform, Vec2,
};
use openrecord_domain::source::{
    CaptureTarget, ChatWidget, PortraitPlace, SourceKind, SourceKindTag, TextAlign, TextOutline,
};
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};

use super::super::{GestureId, SceneService};
use crate::in_memory::InMemorySceneRepository;
use crate::ports::scenes::SceneDocument;

const SEEDS: u64 = 500;
const MAX_STEPS: usize = 48;
const ACTIONS: usize = 42;

/// xorshift64* (Vigna, "An experimental exploration of Marsaglia's
/// xorshift generators, scrambled", 2016).
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    #[allow(clippy::cast_possible_truncation)] // the result is below `n`
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }

    fn pick<T: Clone>(&mut self, values: &[T]) -> Option<T> {
        if values.is_empty() {
            None
        } else {
            Some(values[self.below(values.len())].clone())
        }
    }

    #[allow(clippy::cast_precision_loss)] // small integers
    fn coordinate(&mut self) -> f32 {
        self.below(4001) as f32 - 2000.0
    }
}

/// A collection with three scenes, two of them placing a third, a group,
/// a source placed twice, a hidden item, a locked item blended in Screen
/// with two filters (the first switched off, both copied with the item)
/// and a capture source with no target, behind a fresh history.
fn seeded_service() -> SceneService {
    let setup = SceneService::in_memory();
    let main = setup.add_scene(Some("Main")).unwrap();
    let overlay = setup.add_scene(Some("Overlay")).unwrap();
    let side = setup.add_scene(Some("Side")).unwrap();
    let color = SourceKindTag::Color.default_kind();
    let (_, backdrop) = setup.add_source(main, color, Some("Backdrop")).unwrap();
    setup
        .set_item_blend(main, backdrop, BlendMode::Screen)
        .unwrap();
    for filter in [
        SourceFilter::ChromaKey(ChromaKey::default()),
        SourceFilter::ColorCorrection(ColorCorrection::default()),
    ] {
        setup.add_item_filter(main, backdrop, filter).unwrap();
    }
    setup
        .set_item_filter_enabled(main, backdrop, 0, false)
        .unwrap();
    let (_, camera) = setup
        .add_source(main, SourceKindTag::VideoDevice.default_kind(), None)
        .unwrap();
    let copy = setup.duplicate_item(main, backdrop).unwrap();
    let (_, title) = setup
        .add_source(overlay, SourceKindTag::Text.default_kind(), None)
        .unwrap();
    setup.add_nested_scene(main, overlay).unwrap();
    setup.add_nested_scene(side, overlay).unwrap();
    setup.group_items(main, &[camera, copy]).unwrap();
    setup.set_item_visible(overlay, title, false).unwrap();
    setup.set_item_locked(main, backdrop, true).unwrap();
    setup
        .add_source(side, SourceKindTag::Image.default_kind(), None)
        .unwrap();
    SceneService::new(Arc::new(InMemorySceneRepository::with(setup.document()))).unwrap()
}

fn all_ids(collection: &SceneCollection) -> HashSet<u64> {
    let mut ids: HashSet<u64> = collection.sources().iter().map(|s| s.id.get()).collect();
    for scene in collection.scenes() {
        ids.insert(scene.id.get());
        ids.extend(scene.walk().map(|item| item.id.get()));
    }
    ids
}

const BOGUS: u64 = 999_999_999;

fn any_scene(rng: &mut Rng, collection: &SceneCollection) -> SceneId {
    if rng.chance(5) {
        return SceneId::from_raw(BOGUS);
    }
    let ids: Vec<SceneId> = collection.scenes().iter().map(|scene| scene.id).collect();
    rng.pick(&ids).unwrap_or(SceneId::from_raw(BOGUS))
}

fn any_source(rng: &mut Rng, collection: &SceneCollection) -> SourceId {
    if rng.chance(5) {
        return SourceId::from_raw(BOGUS);
    }
    let ids: Vec<SourceId> = collection
        .sources()
        .iter()
        .map(|source| source.id)
        .collect();
    rng.pick(&ids).unwrap_or(SourceId::from_raw(BOGUS))
}

/// A random item of a random scene.
fn any_item(rng: &mut Rng, collection: &SceneCollection) -> (SceneId, SceneItemId) {
    let scene = any_scene(rng, collection);
    let items: Vec<SceneItemId> = collection
        .scene(scene)
        .map_or_else(Vec::new, |found| found.walk().map(|item| item.id).collect());
    if rng.chance(5) {
        return (scene, SceneItemId::from_raw(BOGUS));
    }
    (
        scene,
        rng.pick(&items).unwrap_or(SceneItemId::from_raw(BOGUS)),
    )
}

fn some_root_items(
    rng: &mut Rng,
    collection: &SceneCollection,
    scene: SceneId,
) -> Vec<SceneItemId> {
    let Some(found) = collection.scene(scene) else {
        return Vec::new();
    };
    found
        .items
        .iter()
        .filter(|_| rng.chance(40))
        .map(|item| item.id)
        .collect()
}

fn some_items(rng: &mut Rng, collection: &SceneCollection, scene: SceneId) -> Vec<SceneItemId> {
    let Some(found) = collection.scene(scene) else {
        return Vec::new();
    };
    found
        .walk()
        .filter(|_| rng.chance(30))
        .map(|item| item.id)
        .collect()
}

fn canvas(rng: &mut Rng) -> StudioCanvas {
    // The Mobile canvas has the most to go wrong.
    if rng.chance(65) {
        StudioCanvas::Mobile
    } else {
        StudioCanvas::Pc
    }
}

fn target(rng: &mut Rng) -> CanvasTarget {
    if rng.chance(35) {
        CanvasTarget::Both
    } else {
        canvas(rng).into()
    }
}

/// An opacity, out of its range one time in twenty.
fn percent(rng: &mut Rng) -> f32 {
    if rng.chance(5) {
        return 1.5;
    }
    #[allow(clippy::cast_precision_loss)] // 100 at most
    let hundredths = rng.below(101) as f32;
    hundredths / 100.0
}

/// A scene, a canvas and a random item it shows; one time in ten, an item
/// of either canvas.
fn shown_item(rng: &mut Rng, collection: &SceneCollection) -> (SceneId, StudioCanvas, SceneItemId) {
    let canvas = canvas(rng);
    let (scene, any) = any_item(rng, collection);
    let shown: Vec<SceneItemId> = collection.scene(scene).map_or_else(Vec::new, |found| {
        walk(found.items_on(canvas)).map(|item| item.id).collect()
    });
    let item = if rng.chance(90) {
        rng.pick(&shown).unwrap_or(any)
    } else {
        any
    };
    (scene, canvas, item)
}

/// Some items `canvas` shows in `scene`, at its root when `root`.
fn some_shown(
    rng: &mut Rng,
    collection: &SceneCollection,
    scene: SceneId,
    canvas: StudioCanvas,
    root: bool,
) -> Vec<SceneItemId> {
    let Some(found) = collection.scene(scene) else {
        return Vec::new();
    };
    let shown = found.items_on(canvas);
    let all: Vec<SceneItemId> = if root {
        shown.iter().map(|item| item.id).collect()
    } else {
        walk(shown).map(|item| item.id).collect()
    };
    all.into_iter().filter(|_| rng.chance(35)).collect()
}

/// Where an item could go in a list of `canvas` in `scene`, sometimes past
/// its end.
fn somewhere(
    rng: &mut Rng,
    collection: &SceneCollection,
    scene: SceneId,
    canvas: StudioCanvas,
) -> ItemLocation {
    let shown = collection
        .scene(scene)
        .map_or(&[][..], |found| found.items_on(canvas));
    let groups: Vec<&SceneItem> = shown.iter().filter(|item| item.is_group()).collect();
    let group = if rng.chance(50) {
        rng.pick(&groups)
    } else {
        None
    };
    let len = group.map_or(shown.len(), |group| group.members().len());
    ItemLocation {
        group: group.map(|group| group.id),
        index: rng.below(len + 2),
    }
}

/// A filter, out of its ranges one time in ten.
fn filter(rng: &mut Rng) -> SourceFilter {
    let shares = [0.0, 0.25, 0.5, 1.0, 1.5, f32::NAN];
    let share = |rng: &mut Rng| {
        if rng.chance(90) {
            rng.pick(&shares[..4]).unwrap()
        } else {
            rng.pick(&shares[4..]).unwrap()
        }
    };
    match rng.below(3) {
        0 => SourceFilter::ColorCorrection(ColorCorrection {
            brightness: share(rng) - 0.5,
            contrast: share(rng) * 2.0,
            ..ColorCorrection::default()
        }),
        1 => SourceFilter::ChromaKey(ChromaKey {
            similarity: share(rng),
            spill: share(rng),
            ..ChromaKey::default()
        }),
        _ => SourceFilter::ImageMask(ImageMask {
            file: rng.chance(50).then(|| "C:/masks/oval.png".to_owned()),
            channel: MaskChannel::Luma,
            invert: rng.chance(50),
        }),
    }
}

/// An item with filters most of the time, when there is one; otherwise
/// any item.
fn filtered_item(rng: &mut Rng, collection: &SceneCollection) -> (SceneId, SceneItemId) {
    let filtered: Vec<(SceneId, SceneItemId)> = collection
        .scenes()
        .iter()
        .flat_map(|scene| {
            scene
                .walk()
                .filter(|item| !item.filters.is_empty())
                .map(|item| (scene.id, item.id))
                .collect::<Vec<_>>()
        })
        .collect();
    match rng.pick(&filtered) {
        Some(found) if rng.chance(85) => found,
        _ => any_item(rng, collection),
    }
}

/// How many filters `item` of `scene` has, plus one, for indices that
/// are sometimes past the chain.
fn filter_slots(collection: &SceneCollection, scene: SceneId, item: SceneItemId) -> usize {
    collection
        .item(scene, item)
        .map_or(0, |found| found.filters.len())
        + 1
}

fn name(rng: &mut Rng) -> String {
    let names = [
        "Main", "Overlay", "Side", "Intro", "Outro", " Padded ", "", "Bé ✓",
    ];
    if rng.chance(3) {
        return "x".repeat(101);
    }
    rng.pick(&names).unwrap().to_owned()
}

fn transform(rng: &mut Rng, for_group: bool) -> Transform {
    let scales = [0.5, 1.0, 2.0, -1.0, -0.25];
    let sx = rng.pick(&scales).unwrap();
    let sy = if for_group && rng.chance(80) {
        sx
    } else {
        rng.pick(&scales).unwrap()
    };
    let mut transform = Transform {
        position: Vec2::new(rng.coordinate(), rng.coordinate()),
        alignment: Alignment::TopLeft,
        scale: Vec2::new(sx, sy),
        rotation_deg: rng.pick(&[0.0, 90.0, 45.0, -30.0, 180.0, 1000.0]).unwrap(),
        crop: Crop::NONE,
        bounds: None,
    };
    // Groups take a crop, bounds or anchor rarely, and must refuse them.
    if !for_group || rng.chance(5) {
        transform.alignment = rng.pick(&Alignment::ALL).unwrap();
        #[allow(clippy::cast_possible_truncation)] // below 50
        let edge = |rng: &mut Rng| rng.below(50) as u32;
        transform.crop = Crop {
            left: edge(rng),
            top: edge(rng),
            right: edge(rng),
            bottom: edge(rng),
        };
        if rng.chance(30) {
            transform.bounds = Some(Bounds {
                size: Vec2::new(640.0, 360.0),
                fit: rng.pick(&BoundsFit::ALL).unwrap(),
                align: rng.pick(&Alignment::ALL).unwrap(),
            });
        }
    }
    if rng.chance(2) {
        transform.rotation_deg = f32::NAN;
    }
    transform
}

fn kind(rng: &mut Rng, current: Option<&SourceKind>) -> SourceKind {
    let tag = match current {
        Some(kind) if rng.chance(90) => kind.tag(),
        _ => rng.pick(&SourceKindTag::ALL).unwrap(),
    };
    match tag {
        SourceKindTag::Window if rng.chance(50) => SourceKind::Window {
            target: Some(CaptureTarget {
                key: format!("hwnd:{}", rng.below(1000)),
                label: "Editor".into(),
            }),
            cursor: rng.chance(50),
        },
        SourceKindTag::Color => SourceKind::Color {
            rgba: u32::try_from(rng.next() >> 32).unwrap_or_default(),
            size: Size::new(1 + u32::try_from(rng.below(4000)).unwrap(), 1080),
        },
        SourceKindTag::Text => SourceKind::Text {
            text: name(rng),
            size_px: u32::try_from(rng.below(1100)).unwrap(),
            rgba: 0xFFFF_FFFF,
            align: TextAlign::ALL[rng.below(3)],
            outline: rng.chance(50).then(|| TextOutline {
                width_px: u32::try_from(rng.below(70)).unwrap(),
                rgba: 0x0000_00FF,
            }),
        },
        SourceKindTag::ChatWidget => SourceKind::ChatWidget(ChatWidget {
            portrait: rng
                .pick(&[
                    None,
                    Some(PortraitPlace::Bottom),
                    Some(PortraitPlace::Middle),
                ])
                .flatten(),
            ..ChatWidget::default()
        }),
        other => other.default_kind(),
    }
}

/// How often each kind of step happened, over every seed.
#[derive(Debug, Default)]
struct Stats {
    recorded: usize,
    merged: usize,
    merged_in_bursts: usize,
    no_ops: usize,
    refused: usize,
    undone: usize,
    redone: usize,
    unwound: usize,
    /// Entries that gave a Mobile canvas its list.
    split: usize,
    /// One count for each action.
    actions: Vec<usize>,
    succeeded: Vec<usize>,
}

/// Run one edit of a burst; count it when it merged into the last entry.
fn counting_merges(
    service: &SceneService,
    stats: &mut Stats,
    edit: impl FnOnce() -> Result<(), openrecord_domain::scene::SceneError>,
) -> bool {
    let depth = service.undo_depth();
    let revision = service.revision();
    let ok = edit().is_ok();
    if ok && service.undo_depth() == depth && service.revision() != revision {
        stats.merged_in_bursts += 1;
    }
    ok
}

/// What a step did, for the checks.
enum Step {
    Edit(bool),
    Active,
    Undo(bool),
    Redo(bool),
}

#[allow(clippy::too_many_lines)] // one arm per intent
fn act(
    service: &SceneService,
    rng: &mut Rng,
    gesture: &mut Option<GestureId>,
    file: &SceneDocument,
    stats: &mut Stats,
) -> (usize, Step) {
    let snapshot = service.snapshot();
    let c = &*snapshot;
    // Redo right after undos, as a user stepping back and forth would.
    if service.redo_depth() > 0 && rng.chance(40) {
        return (21, Step::Redo(service.redo().unwrap().is_some()));
    }
    let action = rng.below(ACTIONS);
    let mut keyed = |rng: &mut Rng| {
        if rng.chance(30) {
            if let Some(open) = gesture.take() {
                service.end_gesture(open);
            }
        }
        if rng.chance(60) {
            Some(*gesture.get_or_insert_with(|| service.begin_gesture()))
        } else {
            None
        }
    };
    let ok = match action {
        0 => {
            let name = rng.chance(50).then(|| name(rng));
            service.add_scene(name.as_deref()).is_ok()
        }
        1 => service.duplicate_scene(any_scene(rng, c)).is_ok(),
        2 => service.remove_scene(any_scene(rng, c)).is_ok(),
        3 => service.rename_scene(any_scene(rng, c), &name(rng)).is_ok(),
        4 => {
            let to = rng.below(c.scenes().len() + 2);
            let key = keyed(rng);
            service.move_scene(any_scene(rng, c), to, key).is_ok()
        }
        5 => {
            let scene = any_scene(rng, c);
            let kind = kind(rng, None);
            let name = rng.chance(30).then(|| name(rng));
            service.add_source(scene, kind, name.as_deref()).is_ok()
        }
        6 => service
            .add_nested_scene(any_scene(rng, c), any_scene(rng, c))
            .is_ok(),
        7 => {
            let scene = any_scene(rng, c);
            service
                .remove_items(scene, &some_items(rng, c, scene))
                .is_ok()
        }
        8 => {
            let (scene, item) = any_item(rng, c);
            let name = rng.chance(70).then(|| name(rng));
            service.rename_item(scene, item, name.as_deref()).is_ok()
        }
        9 => {
            let (scene, item) = any_item(rng, c);
            service.duplicate_item(scene, item).is_ok()
        }
        10 => {
            let (scene, item) = any_item(rng, c);
            let groups: Vec<SceneItemId> = c.scene(scene).map_or_else(Vec::new, |found| {
                found
                    .items
                    .iter()
                    .filter(|item| item.is_group())
                    .map(|item| item.id)
                    .collect()
            });
            let group = if rng.chance(50) {
                rng.pick(&groups)
            } else {
                None
            };
            let len = c.scene(scene).map_or(0, |found| match group {
                Some(id) => found.item(id).map_or(0, |g| g.members().len()),
                None => found.items.len(),
            });
            let to = ItemLocation {
                group,
                index: rng.below(len + 2),
            };
            let key = keyed(rng);
            service.move_item(scene, item, to, key).is_ok()
        }
        11 => {
            let (scene, item) = any_item(rng, c);
            service
                .set_item_visible(scene, item, rng.chance(50))
                .is_ok()
        }
        12 => {
            let (scene, item) = any_item(rng, c);
            service.set_item_locked(scene, item, rng.chance(40)).is_ok()
        }
        13 | 14 => {
            let (scene, item) = any_item(rng, c);
            let is_group = c.item(scene, item).is_some_and(SceneItem::is_group);
            let transform = transform(rng, is_group);
            let key = keyed(rng);
            service
                .set_item_transform(scene, item, transform, key)
                .is_ok()
        }
        15 => {
            let scene = any_scene(rng, c);
            service
                .group_items(scene, &some_root_items(rng, c, scene))
                .is_ok()
        }
        16 => {
            // Mostly a real group, sometimes any item.
            let groups: Vec<(SceneId, SceneItemId)> = c
                .scenes()
                .iter()
                .flat_map(|scene| {
                    scene
                        .items
                        .iter()
                        .filter(|item| item.is_group())
                        .map(|item| (scene.id, item.id))
                })
                .collect();
            let (scene, item) = match rng.pick(&groups) {
                Some(group) if rng.chance(80) => group,
                _ => any_item(rng, c),
            };
            service.ungroup(scene, item).is_ok()
        }
        17 => service
            .rename_source(any_source(rng, c), &name(rng))
            .is_ok(),
        18 => {
            let source = any_source(rng, c);
            let kind = kind(rng, c.source(source).map(|found| &found.kind));
            let key = keyed(rng);
            service.set_source_kind(source, kind, key).is_ok()
        }
        19 if rng.chance(25) => service.import(file).is_ok(),
        19 => {
            let _ = service.set_active(any_scene(rng, c));
            return (action, Step::Active);
        }
        20 => return (action, Step::Undo(service.undo().unwrap().is_some())),
        21 => return (action, Step::Redo(service.redo().unwrap().is_some())),
        22 => {
            // A drag: several transforms of one item with one gesture.
            let (scene, item) = any_item(rng, c);
            let is_group = c.item(scene, item).is_some_and(SceneItem::is_group);
            let key = Some(*gesture.get_or_insert_with(|| service.begin_gesture()));
            let mut any = false;
            for _ in 0..2 + rng.below(4) {
                let transform = transform(rng, is_group);
                any |= counting_merges(service, stats, || {
                    service.set_item_transform(scene, item, transform, key)
                });
            }
            any
        }
        23 => service.rename_collection(&name(rng)).is_ok(),
        25 => {
            let (scene, item) = any_item(rng, c);
            let blend = rng.pick(&BlendMode::ALL).unwrap();
            service.set_item_blend(scene, item, blend).is_ok()
        }
        26 => {
            let (scene, item) = any_item(rng, c);
            service.add_item_filter(scene, item, filter(rng)).is_ok()
        }
        27 => {
            let (scene, item) = filtered_item(rng, c);
            let index = rng.below(filter_slots(c, scene, item));
            service.remove_item_filter(scene, item, index).is_ok()
        }
        28 => {
            let (scene, item) = filtered_item(rng, c);
            let slots = filter_slots(c, scene, item);
            let (from, to) = (rng.below(slots), rng.below(slots));
            if rng.chance(50) {
                service.move_item_filter(scene, item, from, to).is_ok()
            } else {
                service
                    .set_item_filter_enabled(scene, item, from, rng.chance(50))
                    .is_ok()
            }
        }
        29 => {
            // A slider drag on one filter: several values, one gesture.
            let (scene, item) = filtered_item(rng, c);
            let index = rng.below(filter_slots(c, scene, item));
            let key = Some(*gesture.get_or_insert_with(|| service.begin_gesture()));
            let mut any = false;
            for _ in 0..=rng.below(4) {
                let value = filter(rng);
                any |= counting_merges(service, stats, || {
                    service.set_item_filter(scene, item, index, value, key)
                });
            }
            any
        }
        30 => {
            let kind = kind(rng, None);
            service
                .add_source_to(any_scene(rng, c), target(rng), kind, None)
                .is_ok()
        }
        31 => service
            .add_nested_scene_to(any_scene(rng, c), target(rng), any_scene(rng, c))
            .is_ok(),
        32 => {
            let (scene, to) = (any_scene(rng, c), canvas(rng));
            let items = some_shown(rng, c, scene, to.other(), false);
            service.put_items_on(scene, &items, to).is_ok()
        }
        33 => {
            let (scene, canvas) = (any_scene(rng, c), canvas(rng));
            let items = some_shown(rng, c, scene, canvas, false);
            service.remove_items_on(scene, canvas, &items).is_ok()
        }
        34 => {
            // A drag of one or two items on one canvas, with a gesture of
            // its own: each step names what the one before returned.
            let (scene, canvas, item) = shown_item(rng, c);
            let mut items = vec![item];
            items.extend(
                some_shown(rng, c, scene, canvas, false)
                    .into_iter()
                    .find(|other| *other != item && rng.chance(50)),
            );
            let groups: Vec<bool> = items
                .iter()
                .map(|item| c.item(scene, *item).is_some_and(SceneItem::is_group))
                .collect();
            let gesture = service.begin_gesture();
            let mut any = false;
            for _ in 0..2 + rng.below(4) {
                let changes: Vec<(SceneItemId, Transform)> = items
                    .iter()
                    .zip(&groups)
                    .map(|(item, group)| (*item, transform(rng, *group)))
                    .collect();
                any |= counting_merges(service, stats, || {
                    items =
                        service.set_item_transforms_on(scene, canvas, &changes, Some(gesture))?;
                    Ok(())
                });
            }
            any
        }
        35 => {
            let (scene, canvas, item) = shown_item(rng, c);
            let value = rng.chance(50);
            if rng.chance(50) {
                service
                    .set_item_visible_on(scene, canvas, item, value)
                    .is_ok()
            } else {
                service
                    .set_item_locked_on(scene, canvas, item, value)
                    .is_ok()
            }
        }
        36 => {
            let (scene, canvas, item) = shown_item(rng, c);
            let to = somewhere(rng, c, scene, canvas);
            let key = keyed(rng);
            service.move_item_on(scene, canvas, item, to, key).is_ok()
        }
        37 => {
            let (scene, canvas, item) = shown_item(rng, c);
            service.duplicate_item_on(scene, canvas, item).is_ok()
        }
        38 => {
            let (scene, canvas, item) = shown_item(rng, c);
            if rng.chance(60) {
                let items = some_shown(rng, c, scene, canvas, true);
                service.group_items_on(scene, canvas, &items).is_ok()
            } else {
                let group = c.scene(scene).and_then(|found| {
                    let mut shown = found.items_on(canvas).iter();
                    shown.find(|item| item.is_group())
                });
                let group = group.map_or(item, |group| group.id);
                service.ungroup_on(scene, canvas, group).is_ok()
            }
        }
        39 => {
            let (from, canvas) = (any_scene(rng, c), canvas(rng));
            let items = some_shown(rng, c, from, canvas, false);
            let (to, on) = (any_scene(rng, c), self::canvas(rng));
            service.paste_items_on(from, &items, to, on).is_ok()
        }
        40 => {
            let (scene, source) = (any_scene(rng, c), any_source(rng, c));
            if rng.chance(50) {
                service.place_source(scene, source).is_ok()
            } else {
                service.place_source_to(scene, target(rng), source).is_ok()
            }
        }
        41 => {
            // A slider drag: each value names what the one before returned.
            let (scene, canvas, mut item) = shown_item(rng, c);
            let gesture = service.begin_gesture();
            let mut any = false;
            for _ in 0..2 + rng.below(4) {
                let value = percent(rng);
                any |= counting_merges(service, stats, || {
                    item =
                        service.set_item_opacity_on(scene, canvas, item, value, Some(gesture))?;
                    Ok(())
                });
            }
            any
        }
        _ => {
            // Alt+Up or Alt+Down held: several moves of one scene.
            let scene = any_scene(rng, c);
            let key = Some(*gesture.get_or_insert_with(|| service.begin_gesture()));
            let mut any = false;
            for _ in 0..2 + rng.below(3) {
                let to = rng.below(c.scenes().len() + 1);
                any |= counting_merges(service, stats, || service.move_scene(scene, to, key));
            }
            any
        }
    };
    (action, Step::Edit(ok))
}

fn assert_valid(service: &SceneService, context: &str) {
    let snapshot = service.snapshot();
    let (name, sources, scenes) = SceneCollection::clone(&snapshot).into_parts();
    SceneCollection::from_parts(name, sources, scenes)
        .unwrap_or_else(|error| panic!("{context}: invalid collection: {error}"));
    match service.active() {
        None => assert!(snapshot.scenes().is_empty(), "{context}: no active scene"),
        Some(active) => assert!(
            snapshot.scene(active).is_some(),
            "{context}: dangling active scene"
        ),
    }
}

#[allow(clippy::too_many_lines)] // one sequence, checked at every step
fn run(seed: u64, stats: &mut Stats) {
    let mut rng = Rng::new(seed);
    let service = seeded_service();
    let file = seeded_service().document();
    let original = service.snapshot();
    let mut undo_states: Vec<Arc<SceneCollection>> = vec![Arc::clone(&original)];
    let mut redo_states: Vec<Arc<SceneCollection>> = Vec::new();
    let mut known = all_ids(&original);
    let mut max_known = original.max_id();
    let mut gesture = None;
    let steps = 1 + rng.below(MAX_STEPS);
    for step in 0..steps {
        let before = service.snapshot();
        let depth = service.undo_depth();
        let revision = service.revision();
        let (action, outcome) = act(&service, &mut rng, &mut gesture, &file, stats);
        let after = service.snapshot();
        let context = format!("seed {seed}, step {step}, action {action}");
        stats.actions[action] += 1;
        if matches!(
            outcome,
            Step::Edit(true) | Step::Undo(true) | Step::Redo(true)
        ) {
            stats.succeeded[action] += 1;
        }
        match outcome {
            Step::Edit(false) => {
                stats.refused += 1;
                assert_eq!(
                    *after, *before,
                    "{context}: a refused intent changed the collection"
                );
                assert_eq!(service.undo_depth(), depth, "{context}: history changed");
                assert_eq!(service.revision(), revision, "{context}: revision changed");
            }
            Step::Edit(true) => {
                let new_depth = service.undo_depth();
                if new_depth == depth + 1 {
                    stats.recorded += 1;
                    stats.split += usize::from(after.scenes().iter().any(|scene| {
                        scene.has_own_mobile_items()
                            && before
                                .scene(scene.id)
                                .is_some_and(|old| !old.has_own_mobile_items())
                    }));
                    undo_states.push(Arc::clone(&after));
                    redo_states.clear();
                } else {
                    assert_eq!(new_depth, depth, "{context}: unexpected history depth");
                    if service.revision() == revision {
                        stats.no_ops += 1;
                        assert_eq!(*after, *before, "{context}: a no-op changed something");
                    } else {
                        // Merged into the last entry (a burst may even
                        // end where it started).
                        stats.merged += 1;
                        *undo_states.last_mut().unwrap() = Arc::clone(&after);
                        redo_states.clear();
                    }
                }
            }
            Step::Active => {
                assert_eq!(
                    *after, *before,
                    "{context}: the active scene changed the collection"
                );
                assert_eq!(
                    service.undo_depth(),
                    depth,
                    "{context}: active entered history"
                );
            }
            Step::Undo(done) => {
                assert_eq!(done, depth > 0, "{context}");
                if done {
                    stats.undone += 1;
                    let undone = undo_states.pop().unwrap();
                    assert_eq!(
                        *after,
                        **undo_states.last().unwrap(),
                        "{context}: undo did not restore the recorded state"
                    );
                    redo_states.push(undone);
                } else {
                    assert_eq!(*after, *before, "{context}");
                }
            }
            Step::Redo(done) => {
                assert_eq!(done, !redo_states.is_empty(), "{context}");
                if done {
                    stats.redone += 1;
                    let redone = redo_states.pop().unwrap();
                    assert_eq!(*after, *redone, "{context}: redo did not replay the state");
                    undo_states.push(redone);
                } else {
                    assert_eq!(*after, *before, "{context}");
                }
            }
        }
        assert_eq!(service.undo_depth() + 1, undo_states.len(), "{context}");
        assert_eq!(service.redo_depth(), redo_states.len(), "{context}");
        assert_valid(&service, &context);
        for id in all_ids(&after) {
            if known.insert(id) {
                assert!(id > max_known, "{context}: identifier {id} reused");
            }
        }
        max_known = max_known.max(after.max_id());
        assert!(service.document().next_id > max_known, "{context}");
    }

    // Undo everything, checking every state on the way down.
    let depth = service.undo_depth();
    stats.unwound += depth;
    for k in (0..depth).rev() {
        assert!(service.undo().unwrap().is_some());
        assert_eq!(
            *service.snapshot(),
            *undo_states[k],
            "seed {seed}: undo {} of {depth}",
            depth - k
        );
    }
    assert_eq!(
        *service.snapshot(),
        *original,
        "seed {seed}: not the original"
    );
    let revision = service.revision();
    assert_eq!(service.undo(), Ok(None));
    assert_eq!(service.undo(), Ok(None));
    assert_eq!(*service.snapshot(), *original);
    assert_eq!(service.revision(), revision);

    // Redo everything: the recorded states, then what was undone before
    // the sequence ended.
    let forward: Vec<Arc<SceneCollection>> = undo_states
        .iter()
        .skip(1)
        .chain(redo_states.iter().rev())
        .cloned()
        .collect();
    for (k, state) in forward.iter().enumerate() {
        assert!(service.redo().unwrap().is_some());
        assert_eq!(*service.snapshot(), **state, "seed {seed}: redo {}", k + 1);
        if k + 1 == depth {
            assert_eq!(
                *service.snapshot(),
                *undo_states[depth],
                "seed {seed}: redo did not return to the final state"
            );
        }
    }
    assert_eq!(service.redo(), Ok(None));
}

#[test]
fn any_sequence_of_edits_undoes_and_redoes_exactly() {
    let mut stats = Stats {
        actions: vec![0; ACTIONS],
        succeeded: vec![0; ACTIONS],
        ..Stats::default()
    };
    for seed in 1..=SEEDS {
        run(seed, &mut stats);
    }
    // Shown with --nocapture; the bounds keep the test from passing
    // without exercising each path.
    println!("{stats:?}");
    assert!(stats.recorded > 1000, "{stats:?}");
    assert!(stats.merged + stats.merged_in_bursts > 100, "{stats:?}");
    assert!(stats.no_ops > 20, "{stats:?}");
    assert!(stats.refused > 500, "{stats:?}");
    assert!(stats.undone > 100 && stats.redone > 100, "{stats:?}");
    assert!(stats.unwound > 1000, "{stats:?}");
    assert!(stats.split > 100, "{stats:?}");
    assert!(stats.actions.iter().all(|&count| count > 50), "{stats:?}");
    // Every intent but `set_active` (19 without an import) succeeds often.
    for (action, &count) in stats.succeeded.iter().enumerate() {
        assert!(count > 20, "action {action} rarely succeeds: {stats:?}");
    }
}

/// What `canvas` draws of every scene of `collection`, by scene, without the
/// identifiers of the items.
fn pictures(
    collection: &SceneCollection,
    canvas: StudioCanvas,
) -> Vec<(SceneId, Vec<RenderLayer>, Vec<LayerEffects>)> {
    let size_of = |_| Some(Size::new(400, 300));
    let scenes = collection.scenes().iter();
    scenes
        .map(|scene| {
            let (list, effects) =
                render_list_with_effects(collection, scene.id, canvas.stage(), &size_of).unwrap();
            let layers = list.layers.into_iter().map(|layer| RenderLayer {
                path: Vec::new(),
                ..layer
            });
            (scene.id, layers.collect(), effects)
        })
        .collect()
}

/// One edit of `canvas` alone, on a random scene; whether it was accepted.
/// The arrangements are of the Mobile canvas: one of the PC canvas shows on
/// a Mobile canvas that follows.
fn edit_one_canvas(service: &SceneService, rng: &mut Rng, canvas: StudioCanvas) -> bool {
    let snapshot = service.snapshot();
    let c = &*snapshot;
    let scene = any_scene(rng, c);
    let kinds = if canvas == StudioCanvas::Mobile {
        12
    } else {
        4
    };
    let action = rng.below(kinds);
    let items = some_shown(rng, c, scene, canvas, action == 9);
    let item = rng.pick(&items).unwrap_or(SceneItemId::from_raw(BOGUS));
    match action {
        0 if rng.chance(50) => service
            .place_source_to(scene, canvas.into(), any_source(rng, c))
            .is_ok(),
        0 => {
            let kind = kind(rng, None);
            service
                .add_source_to(scene, canvas.into(), kind, None)
                .is_ok()
        }
        1 => service
            .add_nested_scene_to(scene, canvas.into(), any_scene(rng, c))
            .is_ok(),
        2 => {
            let items = some_shown(rng, c, scene, canvas.other(), false);
            service.put_items_on(scene, &items, canvas).is_ok()
        }
        3 => service.remove_items_on(scene, canvas, &items).is_ok(),
        4 => {
            let to = transform(rng, c.item(scene, item).is_some_and(SceneItem::is_group));
            let changes = [(item, to)];
            service
                .set_item_transforms_on(scene, canvas, &changes, None)
                .is_ok()
        }
        5 => service
            .set_item_visible_on(scene, canvas, item, rng.chance(50))
            .is_ok(),
        6 => {
            let to = somewhere(rng, c, scene, canvas);
            service.move_item_on(scene, canvas, item, to, None).is_ok()
        }
        7 => service.duplicate_item_on(scene, canvas, item).is_ok(),
        8 => {
            let from = any_scene(rng, c);
            let on = self::canvas(rng);
            let copied = some_shown(rng, c, from, on, false);
            service.paste_items_on(from, &copied, scene, canvas).is_ok()
        }
        9 => service.group_items_on(scene, canvas, &items).is_ok(),
        10 => service
            .set_item_opacity_on(scene, canvas, item, percent(rng), None)
            .is_ok(),
        _ => service.ungroup_on(scene, canvas, item).is_ok(),
    }
}

#[test]
fn an_edit_of_one_canvas_leaves_every_picture_of_the_other() {
    let (mut accepted, mut split) = ([0_usize; 2], 0_usize);
    for seed in 1..=SEEDS {
        let mut rng = Rng::new(seed);
        let service = seeded_service();
        let file = service.document();
        // In every scene, a chat widget with a place of its own on a tall
        // canvas, in a group in one of them: a list made later keeps it there.
        let widget = SourceKind::ChatWidget(ChatWidget {
            portrait: Some(PortraitPlace::Bottom),
            ..ChatWidget::default()
        });
        for (index, scene) in service.snapshot().scenes().iter().enumerate() {
            let (_, item) = service.add_source(scene.id, widget.clone(), None).unwrap();
            if index == 0 {
                service.group_items(scene.id, &[item]).unwrap();
            }
        }
        let mut gesture = None;
        let mut stats = Stats::default();
        for step in 0..12 {
            for _ in 0..rng.below(4) {
                act(&service, &mut rng, &mut gesture, &file, &mut stats);
            }
            let edited = canvas(&mut rng);
            let before = service.snapshot();
            if !edit_one_canvas(&service, &mut rng, edited) {
                continue;
            }
            let after = service.snapshot();
            let other = edited.other();
            assert_eq!(
                pictures(&after, other),
                pictures(&before, other),
                "seed {seed}, step {step}: an edit of {edited:?} changed {other:?}"
            );
            // Nor does it leave a source nothing places any more.
            for source in after.sources() {
                let kept = before.source(source.id).is_none_or(|_| {
                    after.is_source_placed(source.id) || !before.is_source_placed(source.id)
                });
                assert!(kept, "seed {seed}, step {step}: a source left behind");
            }
            accepted[usize::from(edited == StudioCanvas::Mobile)] += 1;
            let own = |c: &SceneCollection| {
                let scenes = c.scenes().iter();
                scenes.filter(|scene| scene.has_own_mobile_items()).count()
            };
            split += usize::from(own(&after) > own(&before));
        }
    }
    assert!(accepted.iter().all(|&count| count > 500), "{accepted:?}");
    assert!(split > 200, "{split}");
}

#[test]
fn the_generator_is_deterministic() {
    let mut first = Rng::new(42);
    let mut second = Rng::new(42);
    let a: Vec<u64> = (0..8).map(|_| first.next()).collect();
    let b: Vec<u64> = (0..8).map(|_| second.next()).collect();
    assert_eq!(a, b);
    assert_ne!(a[0], a[1]);
}
