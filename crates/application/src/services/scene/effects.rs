//! Blend modes and filter chains of scene items as undoable intents
//! (ADR-0127, ADR-0144).
//!
//! Every intent reads the item's chain as it is and replaces it whole
//! with one [`Edit::SetItemFilters`], whose inverse restores the chain
//! and its switches exactly. Adding, removing, moving and switching a
//! filter are one undo step each; the values of one gesture on a filter
//! (a slider drag, a key held down) merge into one.
//!
//! Locking an item locks its transform only: its blend mode and filters
//! stay editable.

use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::scene::{
    BlendMode, DisabledFilters, SceneCollection, SceneError, SceneItem, SourceFilter,
};

use super::edit::Edit;
use super::history::{CoalesceTarget, EditLabel, GestureId};
use super::service::SceneService;

/// The item `item` of `scene`.
fn placed(
    collection: &SceneCollection,
    scene: SceneId,
    item: SceneItemId,
) -> Result<&SceneItem, SceneError> {
    collection
        .scene(scene)
        .ok_or(SceneError::UnknownScene(scene))?
        .item(item)
        .ok_or(SceneError::UnknownItem(item))
}

/// The edit that gives `current` the chain `filters` with the switches
/// `current` has after `switches` changes them.
fn chain_edit(
    scene: SceneId,
    current: &SceneItem,
    filters: Vec<SourceFilter>,
    switches: impl FnOnce(DisabledFilters) -> DisabledFilters,
) -> Edit {
    Edit::SetItemFilters {
        scene,
        item: current.id,
        filters,
        disabled: switches(current.disabled_filters),
    }
}

impl SceneService {
    /// Mix `item` with the items under it in `blend`. A group or a nested
    /// scene takes only [`BlendMode::Normal`].
    pub fn set_item_blend(
        &self,
        scene: SceneId,
        item: SceneItemId,
        blend: BlendMode,
    ) -> Result<(), SceneError> {
        self.run(EditLabel::BlendItem, None, |_, _| {
            Ok((Edit::SetItemBlend { scene, item, blend }, ()))
        })
    }

    /// Add `filter` at the end of `item`'s chain, switched on; returns its
    /// index. Refused for a group or a nested scene, for a full chain and
    /// for parameters out of their ranges.
    pub fn add_item_filter(
        &self,
        scene: SceneId,
        item: SceneItemId,
        filter: SourceFilter,
    ) -> Result<usize, SceneError> {
        self.run(EditLabel::AddFilter, None, |collection, _| {
            let current = placed(collection, scene, item)?;
            let index = current.filters.len();
            let mut filters = current.filters.clone();
            filters.push(filter);
            Ok((
                chain_edit(scene, current, filters, |switches| switches),
                index,
            ))
        })
    }

    /// Remove the filter at `index` from `item`'s chain.
    pub fn remove_item_filter(
        &self,
        scene: SceneId,
        item: SceneItemId,
        index: usize,
    ) -> Result<(), SceneError> {
        self.run(EditLabel::RemoveFilter, None, |collection, _| {
            let current = placed(collection, scene, item)?;
            if index >= current.filters.len() {
                return Err(SceneError::IndexOutOfRange);
            }
            let mut filters = current.filters.clone();
            filters.remove(index);
            Ok((
                chain_edit(scene, current, filters, |switches| switches.removed(index)),
                (),
            ))
        })
    }

    /// Move the filter at `from` of `item`'s chain to `to`, counted after
    /// it was taken out. It keeps its switch.
    pub fn move_item_filter(
        &self,
        scene: SceneId,
        item: SceneItemId,
        from: usize,
        to: usize,
    ) -> Result<(), SceneError> {
        self.run(EditLabel::MoveFilter, None, |collection, _| {
            let current = placed(collection, scene, item)?;
            let len = current.filters.len();
            if from >= len || to >= len {
                return Err(SceneError::IndexOutOfRange);
            }
            let mut filters = current.filters.clone();
            let moved = filters.remove(from);
            filters.insert(to, moved);
            Ok((
                chain_edit(scene, current, filters, |switches| switches.moved(from, to)),
                (),
            ))
        })
    }

    /// Replace the filter at `index` of `item`'s chain with `filter`,
    /// keeping its switch. Repeated changes of the item with one gesture
    /// merge into one undo step.
    pub fn set_item_filter(
        &self,
        scene: SceneId,
        item: SceneItemId,
        index: usize,
        filter: SourceFilter,
        gesture: Option<GestureId>,
    ) -> Result<(), SceneError> {
        let key = Self::key(CoalesceTarget::Item { scene, item }, gesture);
        self.run(EditLabel::EditFilter, key, |collection, _| {
            let current = placed(collection, scene, item)?;
            let mut filters = current.filters.clone();
            *filters.get_mut(index).ok_or(SceneError::IndexOutOfRange)? = filter;
            Ok((chain_edit(scene, current, filters, |switches| switches), ()))
        })
    }

    /// Switch the filter at `index` of `item`'s chain on or off. A filter
    /// switched off keeps its place and its settings and is not drawn.
    pub fn set_item_filter_enabled(
        &self,
        scene: SceneId,
        item: SceneItemId,
        index: usize,
        enabled: bool,
    ) -> Result<(), SceneError> {
        let label = if enabled {
            EditLabel::EnableFilter
        } else {
            EditLabel::DisableFilter
        };
        self.run(label, None, |collection, _| {
            let current = placed(collection, scene, item)?;
            if index >= current.filters.len() {
                return Err(SceneError::IndexOutOfRange);
            }
            Ok((
                chain_edit(scene, current, current.filters.clone(), |switches| {
                    switches.with(index, !enabled)
                }),
                (),
            ))
        })
    }
}
