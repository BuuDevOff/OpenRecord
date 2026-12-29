//! The items of each canvas, as undoable intents (TASK.md 5.9a,
//! ADR-0419).
//!
//! While the Mobile canvas of a scene follows the PC canvas, both show the
//! same items. It gets a list of its own, a copy of the PC one with new
//! identifiers, in the entry of the first edit that needs it:
//!
//! - an arrangement on the Mobile canvas ([`SceneService::move_item_on`],
//!   [`SceneService::set_item_transforms_on`]…), unless it changes nothing;
//! - adding to either canvas or to both ([`SceneService::add_source_to`]);
//! - removing from one of them ([`SceneService::remove_items_on`]).
//!
//! The copy draws what the canvas showed, and undoing that entry makes the
//! canvas follow again. An arrangement on the PC canvas makes no list: it
//! shows on the Mobile canvas for as long as that one follows.
//!
//! # Identifiers
//!
//! Every intent takes the identifiers the canvas shows when it is called:
//! those of the PC items while the Mobile canvas follows, its own
//! afterwards. It returns the ones that are valid once it is done, which
//! are others when it made the list, so whoever holds one (a drag, a
//! selection) goes on with what it got back. An identifier of the other
//! canvas is an [`SceneError::UnknownItem`].

use std::collections::{HashMap, HashSet};

use openrecord_domain::canvas::Size;
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::scene::{
    find, walk, ItemContent, ItemLocation, Scene, SceneCollection, SceneError, SceneItem,
    Transform, Vec2,
};
use openrecord_domain::source::{Source, SourceKind};
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};

use super::copying::{out_of_groups, selected};
use super::edit::Edit;
use super::history::{CoalesceKey, CoalesceTarget, EditLabel, GestureId};
use super::items::{self, Ids};
use super::service::{new_source_name, scene_of, unchanged, SceneService};

/// The items that show what was just added, one for each canvas it was
/// added to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Placed {
    /// The item of the PC canvas.
    pub pc: Option<SceneItemId>,
    /// The item of the Mobile canvas.
    pub mobile: Option<SceneItemId>,
}

/// The edit that makes `items` the list of `canvas` in `scene`.
pub(super) fn replace(scene: SceneId, canvas: StudioCanvas, items: Vec<SceneItem>) -> Edit {
    match canvas {
        StudioCanvas::Pc => Edit::ReplaceItems { scene, items },
        StudioCanvas::Mobile => Edit::ReplaceMobileItems {
            scene,
            items: Some(items),
        },
    }
}

/// The list of items an arrangement works in. It is one the scene has: a
/// Mobile canvas that followed got its list before.
pub(super) struct List<'a> {
    scene: &'a Scene,
    canvas: StudioCanvas,
    /// The identifiers of the copy by those of the PC items, when the list
    /// was just made.
    renamed: Option<&'a HashMap<SceneItemId, SceneItemId>>,
}

impl<'a> List<'a> {
    /// The list of `scene` that holds the item `id`.
    pub(super) fn holding(scene: &'a Scene, id: SceneItemId) -> Result<Self, SceneError> {
        Ok(Self {
            scene,
            canvas: scene.canvas_of(id).ok_or(SceneError::UnknownItem(id))?,
            renamed: None,
        })
    }

    fn items(&self) -> &'a [SceneItem] {
        self.scene.items_on(self.canvas)
    }

    /// The identifier, in this list, of the item the canvas showed as `id`.
    fn id(&self, id: SceneItemId) -> Result<SceneItemId, SceneError> {
        match self.renamed {
            Some(renamed) => renamed.get(&id).copied(),
            None => find(self.items(), id).map(|item| item.id),
        }
        .ok_or(SceneError::UnknownItem(id))
    }

    fn all_ids(&self, ids: &[SceneItemId]) -> Result<Vec<SceneItemId>, SceneError> {
        ids.iter().map(|id| self.id(*id)).collect()
    }

    /// Change the list as a whole with `change`.
    fn edit<T>(
        &self,
        change: impl FnOnce(&mut Vec<SceneItem>) -> Result<T, SceneError>,
    ) -> Result<(Edit, T), SceneError> {
        let mut items = self.items().to_vec();
        let output = change(&mut items)?;
        Ok((replace(self.scene.id, self.canvas, items), output))
    }

    /// See [`SceneService::move_item`].
    pub(super) fn moved(
        &self,
        item: SceneItemId,
        to: ItemLocation,
    ) -> Result<(Edit, SceneItemId), SceneError> {
        let item = self.id(item)?;
        let group = to.group.map(|group| self.id(group)).transpose()?;
        self.edit(|items| {
            items::relocate(items, item, ItemLocation { group, ..to })?;
            Ok(item)
        })
    }

    /// See [`SceneService::duplicate_item`].
    pub(super) fn duplicated(
        &self,
        item: SceneItemId,
        ids: &mut Ids,
    ) -> Result<(Edit, SceneItemId), SceneError> {
        let item = self.id(item)?;
        self.edit(|items| items::duplicate(items, item, ids))
    }

    /// See [`SceneService::group_items`].
    pub(super) fn grouped(
        &self,
        grouped: &[SceneItemId],
        ids: &mut Ids,
    ) -> Result<(Edit, SceneItemId), SceneError> {
        let grouped = self.all_ids(grouped)?;
        self.edit(|items| items::group(items, &grouped, ids))
    }

    /// See [`SceneService::ungroup`].
    pub(super) fn ungrouped(&self, group: SceneItemId) -> Result<(Edit, ()), SceneError> {
        let group = self.id(group)?;
        self.edit(|items| items::ungroup(items, group))
    }

    /// See [`SceneService::set_item_transforms`].
    fn transformed(
        &self,
        changes: &[(SceneItemId, Transform)],
    ) -> Result<(Edit, Vec<SceneItemId>), SceneError> {
        let mut edits = Vec::with_capacity(changes.len());
        let mut moved = Vec::with_capacity(changes.len());
        for &(asked, transform) in changes {
            let item = self.id(asked)?;
            if moved.contains(&item) {
                return Err(SceneError::DuplicateId(asked.get()));
            }
            if find(self.items(), item).is_some_and(|found| found.locked) {
                return Err(SceneError::Locked);
            }
            moved.push(item);
            edits.push(Edit::SetItemTransform {
                scene: self.scene.id,
                item,
                transform,
            });
        }
        Ok((Edit::Batch(edits), moved))
    }
}

/// A collection in which the Mobile canvas of a scene has a list of its
/// own.
struct Opened {
    collection: SceneCollection,
    scene: SceneId,
    /// The list, when it was made here because the canvas followed.
    made: Option<Vec<SceneItem>>,
    renamed: HashMap<SceneItemId, SceneItemId>,
}

impl Opened {
    /// `collection`, with the list of `scene` made if it has none.
    fn of(collection: &SceneCollection, scene: SceneId, ids: &mut Ids) -> Result<Self, SceneError> {
        let host = scene_of(collection, scene)?;
        let mut opened = Self {
            collection: collection.clone(),
            scene,
            made: None,
            renamed: HashMap::new(),
        };
        if !host.has_own_mobile_items() {
            let copy = mobile_copy(collection, &host.items, ids);
            opened.renamed = walk(&host.items)
                .zip(walk(&copy))
                .map(|(old, new)| (old.id, new.id))
                .collect();
            opened
                .collection
                .replace_mobile_items(scene, Some(copy.clone()))?;
            opened.made = Some(copy);
        }
        Ok(opened)
    }

    fn list(&self, canvas: StudioCanvas) -> Result<List<'_>, SceneError> {
        let made = canvas == StudioCanvas::Mobile && self.made.is_some();
        Ok(List {
            scene: scene_of(&self.collection, self.scene)?,
            canvas,
            renamed: made.then_some(&self.renamed),
        })
    }

    /// `edits`, which apply to the opened collection, after the one that
    /// makes the list if it had none.
    fn finish(self, edits: Vec<Edit>) -> Edit {
        let made = self.made.map(|items| Edit::ReplaceMobileItems {
            scene: self.scene,
            items: Some(items),
        });
        Edit::Batch(made.into_iter().chain(edits).collect())
    }
}

/// `items` of the PC canvas as the Mobile canvas's own, which draw the same
/// there. A chat widget with a place of its own on a tall canvas gets it as
/// the position of its item, since the item says where from now on.
fn mobile_copy(collection: &SceneCollection, items: &[SceneItem], ids: &mut Ids) -> Vec<SceneItem> {
    #[allow(clippy::cast_precision_loss)] // within the stage
    fn settle(collection: &SceneCollection, item: &mut SceneItem) {
        match &mut item.content {
            ItemContent::Group(members) => {
                for member in members {
                    settle(collection, member);
                }
            }
            ItemContent::Source(source) => {
                let place = match collection.source(*source).map(|source| &source.kind) {
                    Some(SourceKind::ChatWidget(widget)) => {
                        widget.place_on(StudioCanvas::Mobile.stage())
                    }
                    _ => None,
                };
                if let Some(place) = place {
                    item.transform = Transform {
                        position: Vec2::new(place.x as f32, place.y as f32),
                        ..Transform::IDENTITY
                    };
                }
            }
            ItemContent::Scene(_) => {}
        }
    }
    items
        .iter()
        .map(|item| {
            let mut copy = items::with_fresh_ids(item, ids);
            settle(collection, &mut copy);
            copy
        })
        .collect()
}

/// The identifiers a Mobile canvas that followed in `before` gave its items
/// when it got the list it has in `after`, by those of the PC items it
/// showed: for whoever kept some that no intent gave back (the rest of a
/// selection, folded groups). An item removed since is left out. Empty when
/// the canvas did not get a list between the two.
#[must_use]
pub fn copied_ids(before: &Scene, after: &Scene) -> HashMap<SceneItemId, SceneItemId> {
    let none = HashMap::new();
    if before.has_own_mobile_items() || !after.has_own_mobile_items() {
        return none;
    }
    let shown: Vec<&SceneItem> = walk(&before.items).collect();
    let own: HashMap<u64, &SceneItem> = walk(after.items_on(StudioCanvas::Mobile))
        .map(|item| (item.id.get(), item))
        .collect();
    let Some(lowest) = own.keys().min() else {
        return none;
    };
    // A copy is numbered in the order of the list, before anything the edit
    // adds. Its first items may be the ones the edit removed.
    let alike = |one: &SceneItem, other: &SceneItem| {
        one.content == other.content || (one.is_group() && other.is_group())
    };
    // With the number of items the edit left as they were.
    let copies = |first: u64| -> Option<(usize, HashMap<SceneItemId, SceneItemId>)> {
        let mut copies = HashMap::new();
        let mut same = 0;
        for (item, id) in shown.iter().zip(first..) {
            if let Some(copy) = own.get(&id) {
                if !alike(item, copy) {
                    return None;
                }
                let untouched = SceneItem {
                    id: item.id,
                    ..(*copy).clone()
                };
                same += usize::from(untouched == **item);
                copies.insert(item.id, copy.id);
            }
        }
        Some((same, copies))
    };
    // When several items show the same source, those left alone tell which
    // one was removed.
    let removed = (shown.len() as u64).saturating_sub(own.len() as u64);
    let mut best: Option<(usize, HashMap<SceneItemId, SceneItemId>)> = None;
    for gone in 0..shown.len() as u64 {
        if gone > removed && best.is_some() {
            break;
        }
        let found = lowest.checked_sub(gone).and_then(copies);
        if let Some(found) = found {
            if best.as_ref().is_none_or(|best| found.0 > best.0) {
                best = Some(found);
            }
        }
    }
    best.map_or(none, |(_, copies)| copies)
}

/// The identifiers the items the Mobile canvas showed in `before` have in
/// `after`: those of a list just made ([`copied_ids`]), or those of the PC
/// items once the edit that made it is undone. Empty when neither happened.
#[must_use]
pub fn renamed_ids(before: &Scene, after: &Scene) -> HashMap<SceneItemId, SceneItemId> {
    if before.has_own_mobile_items() && !after.has_own_mobile_items() {
        copied_ids(after, before)
            .into_iter()
            .map(|(shown, copy)| (copy, shown))
            .collect()
    } else {
        copied_ids(before, after)
    }
}

/// Where a source or a nested scene starts on `canvas`: at the top left
/// corner at its size on the PC canvas, as wide as the canvas and centred
/// on the Mobile one.
fn start_on(canvas: StudioCanvas) -> Transform {
    match canvas {
        StudioCanvas::Pc => Transform::IDENTITY,
        StudioCanvas::Mobile => Transform::fitted_to_width(canvas.stage()),
    }
}

/// `item` of the other canvas as it starts on `canvas`: shown, unlocked,
/// with its name and effects. A group has no size of its own to fit, so it
/// is scaled as a whole and moved so that the canvas it comes from fits in
/// the middle of this one.
fn arriving_on(canvas: StudioCanvas, item: &SceneItem) -> SceneItem {
    let transform = if item.is_group() {
        let from: Size = canvas.other().stage();
        let to: Size = canvas.stage();
        let edge = |pixels: u32| f64::from(pixels);
        let scale = (edge(to.width) / edge(from.width)).min(edge(to.height) / edge(from.height));
        #[allow(clippy::cast_possible_truncation)] // back to the stored f32
        let moved = |at: f32, from: u32, to: u32| {
            (f64::from(at) * scale + (edge(to) - edge(from) * scale) / 2.0) as f32
        };
        #[allow(clippy::cast_possible_truncation)]
        let scaled = |factor: f32| (f64::from(factor) * scale) as f32;
        let Vec2 { x, y } = item.transform.position;
        Transform {
            position: Vec2::new(
                moved(x, from.width, to.width),
                moved(y, from.height, to.height),
            ),
            scale: Vec2::new(
                scaled(item.transform.scale.x),
                scaled(item.transform.scale.y),
            ),
            ..item.transform
        }
    } else {
        start_on(canvas)
    };
    SceneItem {
        transform,
        visible: true,
        locked: false,
        ..item.clone()
    }
}

/// The edits that remove `items`, of either list of `scene`, and the
/// sources no item places any more.
pub(super) fn removal(
    collection: &SceneCollection,
    scene: SceneId,
    items: &[SceneItemId],
) -> Result<Vec<Edit>, SceneError> {
    let host = scene_of(collection, scene)?;
    if items.is_empty() {
        return Err(SceneError::NothingSelected);
    }
    for id in items {
        host.item(*id).ok_or(SceneError::UnknownItem(*id))?;
    }
    let wanted: HashSet<SceneItemId> = items.iter().copied().collect();
    let mut edits = Vec::new();
    let mut removed = Vec::new();
    let mut still_here = Vec::new();
    for canvas in StudioCanvas::ALL {
        if canvas == StudioCanvas::Mobile && !host.has_own_mobile_items() {
            continue;
        }
        let mut kept = host.items_on(canvas).to_vec();
        let gone = items::remove(&mut kept, &wanted);
        still_here.extend(items::placed_sources(&kept));
        if !gone.is_empty() {
            removed.extend(gone);
            edits.push(replace(scene, canvas, kept));
        }
    }
    for source in items::placed_sources(&removed) {
        let elsewhere = still_here.contains(&source)
            || collection.scenes().iter().any(|other| {
                other.id != scene && other.placed_sources().any(|placed| placed == source)
            });
        if !elsewhere {
            edits.push(Edit::RemoveSource { source });
        }
    }
    Ok(edits)
}

/// The item of the other canvas's list that stands for `item`: it shows the
/// same source or scene under the same name. When several do, the one that
/// comes in the same order among them.
pub(super) fn twin(scene: &Scene, item: SceneItemId) -> Option<SceneItemId> {
    if !scene.has_own_mobile_items() {
        return None;
    }
    let canvas = scene.canvas_of(item)?;
    let named = scene.item(item)?;
    if named.is_group() {
        return None;
    }
    let alike = |canvas| {
        walk(scene.items_on(canvas))
            .filter(|other| other.content == named.content && other.name == named.name)
            .map(|other| other.id)
    };
    let order = alike(canvas).position(|id| id == item)?;
    alike(canvas.other()).nth(order)
}

impl SceneService {
    /// Run an arrangement of what `canvas` shows in `scene`: `plan` reads
    /// the list and returns the edit, its key and the result. A Mobile
    /// canvas that follows gets its list in the same entry, unless the edit
    /// changes nothing: then nothing is made and the result is `same`.
    fn arrange_on<T>(
        &self,
        label: EditLabel,
        scene: SceneId,
        canvas: StudioCanvas,
        same: T,
        plan: impl FnOnce(&List<'_>, &mut Ids) -> Result<(Edit, Option<CoalesceKey>, T), SceneError>,
    ) -> Result<T, SceneError> {
        self.run_keyed(label, |collection, ids| {
            let host = scene_of(collection, scene)?;
            if canvas == StudioCanvas::Pc || host.has_own_mobile_items() {
                let list = List {
                    scene: host,
                    canvas,
                    renamed: None,
                };
                return plan(&list, ids);
            }
            let mut fresh = *ids;
            let opened = Opened::of(collection, scene, &mut fresh)?;
            let (edit, key, output) = plan(&opened.list(canvas)?, &mut fresh)?;
            let mut after = opened.collection.clone();
            edit.clone().apply(&mut after)?;
            if unchanged(&opened.collection, &after) {
                return Ok((Edit::Batch(Vec::new()), None, same));
            }
            *ids = fresh;
            Ok((opened.finish(vec![edit]), key, output))
        })
    }

    /// Add a new source of `kind` to `scene`, in front of every item of the
    /// canvases of `target`, as one undo entry; named as
    /// [`SceneService::add_source`] does. On the PC canvas it starts at the
    /// top left corner at its size, on the Mobile canvas as wide as the
    /// canvas and centred. The Mobile canvas follows the PC one no more.
    pub fn add_source_to(
        &self,
        scene: SceneId,
        target: CanvasTarget,
        kind: SourceKind,
        name: Option<&str>,
    ) -> Result<(SourceId, Placed), SceneError> {
        self.run(EditLabel::AddSource, None, |collection, ids| {
            let opened = Opened::of(collection, scene, ids)?;
            let name = new_source_name(collection, &kind, name)?;
            let source = ids.source();
            let mut edits = vec![Edit::InsertSource {
                index: collection.sources().len(),
                source: Source::new(source, name, kind),
            }];
            let (placing, placed) = opened.placing(target, &ItemContent::Source(source), ids)?;
            edits.extend(placing);
            Ok((opened.finish(edits), (source, placed)))
        })
    }

    /// Place the scene `nested` in `host`, in front of every item of the
    /// canvases of `target`, as [`SceneService::add_source_to`] does.
    /// Refused when it would form a cycle, through either canvas, or nest
    /// too deep.
    pub fn add_nested_scene_to(
        &self,
        host: SceneId,
        target: CanvasTarget,
        nested: SceneId,
    ) -> Result<Placed, SceneError> {
        self.run(EditLabel::AddNestedScene, None, |collection, ids| {
            collection.can_nest(host, nested)?;
            let opened = Opened::of(collection, host, ids)?;
            let (edits, placed) = opened.placing(target, &ItemContent::Scene(nested), ids)?;
            Ok((opened.finish(edits), placed))
        })
    }

    /// Show on `to` the sources and scenes that `items`, of the other
    /// canvas, show there, in front of every item. Each new item has the
    /// name, blend mode and filters of its original, is visible and
    /// unlocked, and starts where a new one does, without its crop.
    ///
    /// What `to` shows already stays as it is: its item is returned, and
    /// when that is so for all of them, or while the Mobile canvas follows,
    /// nothing changes. A group is always copied, with its members, scaled
    /// as a whole to fit in the middle of the canvas.
    ///
    /// Returns the items of `to`, once each, in the draw order of the
    /// originals.
    pub fn put_items_on(
        &self,
        scene: SceneId,
        items: &[SceneItemId],
        to: StudioCanvas,
    ) -> Result<Vec<SceneItemId>, SceneError> {
        self.run(EditLabel::PutOnCanvas, None, |collection, ids| {
            let host = scene_of(collection, scene)?;
            let originals = selected(host.items_on(to.other()), items)?;
            if !host.has_own_mobile_items() {
                let shown = originals.iter().map(|(item, _)| item.id).collect();
                return Ok((Edit::Batch(Vec::new()), shown));
            }
            let mut placed = host.items_on(to).to_vec();
            let mut shown: Vec<SceneItemId> = Vec::with_capacity(originals.len());
            for (original, _) in originals {
                let there = walk(&placed)
                    .find(|item| !item.is_group() && item.content == original.content)
                    .map(|item| item.id);
                let id = there.unwrap_or_else(|| {
                    let new = items::with_fresh_ids(&arriving_on(to, original), ids);
                    let id = new.id;
                    placed.push(new);
                    id
                });
                if !shown.contains(&id) {
                    shown.push(id);
                }
            }
            Ok((replace(scene, to, placed), shown))
        })
    }

    /// Remove `items` from `canvas` only (a group takes its members): the
    /// other canvas keeps showing what it shows. A source leaves the
    /// collection when no item of either canvas, in any scene, places it.
    pub fn remove_items_on(
        &self,
        scene: SceneId,
        canvas: StudioCanvas,
        items: &[SceneItemId],
    ) -> Result<(), SceneError> {
        self.run(EditLabel::RemoveItems, None, |collection, ids| {
            let opened = Opened::of(collection, scene, ids)?;
            let items = opened.list(canvas)?.all_ids(items)?;
            let edits = removal(&opened.collection, scene, &items)?;
            Ok((opened.finish(edits), ()))
        })
    }

    /// [`SceneService::set_item_transforms`] for the items `canvas` shows.
    /// Returns them in the order of `changes`: the next change of the same
    /// gesture names what this one returned.
    ///
    /// As there, a gesture must name the same items each time. The entry of
    /// a gesture that made the Mobile canvas's list makes the canvas follow
    /// again when it is undone.
    pub fn set_item_transforms_on(
        &self,
        scene: SceneId,
        canvas: StudioCanvas,
        changes: &[(SceneItemId, Transform)],
        gesture: Option<GestureId>,
    ) -> Result<Vec<SceneItemId>, SceneError> {
        if changes.is_empty() {
            return Ok(Vec::new());
        }
        let same = changes.iter().map(|(item, _)| *item).collect();
        self.arrange_on(EditLabel::TransformItem, scene, canvas, same, |list, _| {
            let (edit, moved) = list.transformed(changes)?;
            let target = match (canvas, moved.as_slice()) {
                (StudioCanvas::Pc, _) => CoalesceTarget::Scene(scene),
                (StudioCanvas::Mobile, &[item]) => CoalesceTarget::Item { scene, item },
                (StudioCanvas::Mobile, _) => CoalesceTarget::Mobile(scene),
            };
            Ok((edit, Self::key(target, gesture), moved))
        })
    }

    /// Show or hide `item` on `canvas`. Returns the item.
    pub fn set_item_visible_on(
        &self,
        scene: SceneId,
        canvas: StudioCanvas,
        item: SceneItemId,
        visible: bool,
    ) -> Result<SceneItemId, SceneError> {
        let label = EditLabel::of_visibility(visible);
        self.arrange_on(label, scene, canvas, item, |list, _| {
            let item = list.id(item)?;
            let edit = Edit::SetItemVisible {
                scene,
                item,
                visible,
            };
            Ok((edit, None, item))
        })
    }

    /// Lock or unlock `item` on `canvas`. Returns the item.
    pub fn set_item_locked_on(
        &self,
        scene: SceneId,
        canvas: StudioCanvas,
        item: SceneItemId,
        locked: bool,
    ) -> Result<SceneItemId, SceneError> {
        let label = EditLabel::of_lock(locked);
        self.arrange_on(label, scene, canvas, item, |list, _| {
            let item = list.id(item)?;
            let edit = Edit::SetItemLocked {
                scene,
                item,
                locked,
            };
            Ok((edit, None, item))
        })
    }

    /// [`SceneService::move_item`] on `canvas`; the group of `to` is one of
    /// that canvas too. Returns the item.
    pub fn move_item_on(
        &self,
        scene: SceneId,
        canvas: StudioCanvas,
        item: SceneItemId,
        to: ItemLocation,
        gesture: Option<GestureId>,
    ) -> Result<SceneItemId, SceneError> {
        self.arrange_on(EditLabel::MoveItem, scene, canvas, item, |list, _| {
            let (edit, item) = list.moved(item, to)?;
            let key = Self::key(CoalesceTarget::Item { scene, item }, gesture);
            Ok((edit, key, item))
        })
    }

    /// [`SceneService::duplicate_item`] on `canvas`. Returns the copy.
    pub fn duplicate_item_on(
        &self,
        scene: SceneId,
        canvas: StudioCanvas,
        item: SceneItemId,
    ) -> Result<SceneItemId, SceneError> {
        self.arrange_on(
            EditLabel::DuplicateItem,
            scene,
            canvas,
            item,
            |list, ids| {
                let (edit, copy) = list.duplicated(item, ids)?;
                Ok((edit, None, copy))
            },
        )
    }

    /// [`SceneService::group_items`] on `canvas`. Returns the group.
    pub fn group_items_on(
        &self,
        scene: SceneId,
        canvas: StudioCanvas,
        items: &[SceneItemId],
    ) -> Result<SceneItemId, SceneError> {
        let same = *items.first().ok_or(SceneError::NothingSelected)?;
        self.arrange_on(EditLabel::Group, scene, canvas, same, |list, ids| {
            let (edit, group) = list.grouped(items, ids)?;
            Ok((edit, None, group))
        })
    }

    /// [`SceneService::ungroup`] on `canvas`.
    pub fn ungroup_on(
        &self,
        scene: SceneId,
        canvas: StudioCanvas,
        group: SceneItemId,
    ) -> Result<(), SceneError> {
        self.arrange_on(EditLabel::Ungroup, scene, canvas, (), |list, _| {
            let (edit, ()) = list.ungrouped(group)?;
            Ok((edit, None, ()))
        })
    }

    /// Copy `copied` of the scene `from` in front of everything `canvas`
    /// shows in the scene `to`, which may be the same one, and return the
    /// copies in draw order. They show the same sources and scenes.
    ///
    /// `copied` are all of one canvas's list; the items of a scene whose
    /// Mobile canvas follows are the PC canvas's. Pasted on the same
    /// canvas, they keep their place; on the other, they start as
    /// [`SceneService::put_items_on`] says. Refused, changing nothing, when
    /// an item is gone or when `to` would contain itself.
    ///
    /// Pasting on the PC canvas is an arrangement of it: a Mobile canvas
    /// that follows shows the copies too.
    pub fn paste_items_on(
        &self,
        from: SceneId,
        copied: &[SceneItemId],
        to: SceneId,
        canvas: StudioCanvas,
    ) -> Result<Vec<SceneItemId>, SceneError> {
        self.run(EditLabel::PasteItems, None, |collection, ids| {
            let source = scene_of(collection, from)?;
            let first = *copied.first().ok_or(SceneError::NothingSelected)?;
            let origin = source
                .canvas_of(first)
                .ok_or(SceneError::UnknownItem(first))?;
            let originals = selected(source.items_on(origin), copied)?;
            let originals: Vec<SceneItem> = if origin == canvas {
                out_of_groups(&originals)?
            } else {
                originals
                    .iter()
                    .map(|(item, _)| arriving_on(canvas, item))
                    .collect()
            };
            for item in walk(&originals) {
                if let ItemContent::Scene(nested) = item.content {
                    collection.can_nest(to, nested)?;
                }
            }
            let host = scene_of(collection, to)?;
            let opened = if canvas == StudioCanvas::Mobile {
                Some(Opened::of(collection, to, ids)?)
            } else {
                None
            };
            let mut placed = match &opened {
                Some(opened) => opened.list(canvas)?.items().to_vec(),
                None => host.items.clone(),
            };
            let pasted: Vec<SceneItem> = originals
                .iter()
                .map(|item| items::with_fresh_ids(item, ids))
                .collect();
            let new = pasted.iter().map(|item| item.id).collect();
            placed.extend(pasted);
            let edit = replace(to, canvas, placed);
            Ok((
                match opened {
                    Some(opened) => opened.finish(vec![edit]),
                    None => edit,
                },
                new,
            ))
        })
    }
}

impl Opened {
    /// The edits that put a new item showing `content` in front of every
    /// item of the canvases of `target`, and those items.
    fn placing(
        &self,
        target: CanvasTarget,
        content: &ItemContent,
        ids: &mut Ids,
    ) -> Result<(Vec<Edit>, Placed), SceneError> {
        let mut edits = Vec::new();
        let mut placed = Placed {
            pc: None,
            mobile: None,
        };
        for canvas in target.canvases() {
            let id = ids.item();
            let mut items = self.list(canvas)?.items().to_vec();
            items.push(SceneItem {
                transform: start_on(canvas),
                ..SceneItem::new(id, content.clone())
            });
            edits.push(replace(self.scene, canvas, items));
            match canvas {
                StudioCanvas::Pc => placed.pc = Some(id),
                StudioCanvas::Mobile => placed.mobile = Some(id),
            }
        }
        Ok((edits, placed))
    }
}
