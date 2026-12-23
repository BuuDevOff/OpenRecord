//! Items and filters copied from one scene to another, as undoable
//! intents.
//!
//! A copy places the same source or scene again, as
//! [`SceneService::duplicate_item`] does: a camera placed in five scenes is
//! opened once, and its settings are changed once. What an item has of its
//! own (its place, crop, blend mode and filters) is copied with it and is
//! separate from then on.

use std::collections::HashSet;

use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::scene::{
    walk, ItemContent, SceneCollection, SceneError, SceneItem, Transform,
};

use super::edit::Edit;
use super::history::EditLabel;
use super::items;
use super::service::SceneService;

/// The items of `scene` whose identifiers are in `wanted`, in draw order,
/// each as it would be out of its group. A member whose group is wanted too
/// comes with the group only.
fn out_of_groups(
    scene: &[SceneItem],
    wanted: &HashSet<SceneItemId>,
) -> Result<Vec<SceneItem>, SceneError> {
    let mut found = Vec::new();
    for item in scene {
        if wanted.contains(&item.id) {
            found.push(item.clone());
            continue;
        }
        let ItemContent::Group(members) = &item.content else {
            continue;
        };
        for member in members.iter().filter(|member| wanted.contains(&member.id)) {
            let frame: &Transform = &item.transform;
            let transform = member
                .transform
                .leave_group(frame)
                .ok_or(SceneError::GroupNotUniform)?;
            found.push(SceneItem {
                transform,
                ..member.clone()
            });
        }
    }
    Ok(found)
}

/// The items of `scene`.
fn items_of(collection: &SceneCollection, scene: SceneId) -> Result<&[SceneItem], SceneError> {
    collection
        .scene(scene)
        .map(|found| found.items.as_slice())
        .ok_or(SceneError::UnknownScene(scene))
}

impl SceneService {
    /// Copy `copied` of the scene `from` in front of everything in the
    /// scene `to`, which may be the same one, and return the copies in
    /// draw order. They show the same sources and scenes, at the place they
    /// had on the canvas. Refused, changing nothing, when an item is gone or
    /// when `to` would contain itself.
    ///
    /// # Errors
    ///
    /// Why the copies cannot be placed.
    pub fn copy_items(
        &self,
        from: SceneId,
        copied: &[SceneItemId],
        to: SceneId,
    ) -> Result<Vec<SceneItemId>, SceneError> {
        self.run(EditLabel::PasteItems, None, |collection, ids| {
            if copied.is_empty() {
                return Err(SceneError::NothingSelected);
            }
            let source = items_of(collection, from)?;
            let wanted: HashSet<SceneItemId> = copied.iter().copied().collect();
            if let Some(gone) = copied
                .iter()
                .find(|id| !walk(source).any(|item| item.id == **id))
            {
                return Err(SceneError::UnknownItem(*gone));
            }
            let originals = out_of_groups(source, &wanted)?;
            for nested in walk(&originals) {
                if let ItemContent::Scene(nested) = nested.content {
                    collection.can_nest(to, nested)?;
                }
            }
            let mut placed = items_of(collection, to)?.to_vec();
            let pasted: Vec<SceneItem> = originals
                .iter()
                .map(|item| items::with_fresh_ids(item, ids))
                .collect();
            let new = pasted.iter().map(|item| item.id).collect();
            placed.extend(pasted);
            Ok((
                Edit::ReplaceItems {
                    scene: to,
                    items: placed,
                },
                new,
            ))
        })
    }

    /// Give each item of `to`, all in the scene `scene`, the filters of
    /// `from`, in their order and with their switches, in place of its own.
    /// One undo step for all of them. Refused, changing nothing, when one
    /// of them is a group or a nested scene, which take no filter.
    ///
    /// # Errors
    ///
    /// Why the filters cannot be copied.
    pub fn copy_filters(
        &self,
        from: (SceneId, SceneItemId),
        scene: SceneId,
        to: &[SceneItemId],
    ) -> Result<(), SceneError> {
        self.run(EditLabel::PasteFilters, None, |collection, _| {
            if to.is_empty() {
                return Err(SceneError::NothingSelected);
            }
            let copied = collection
                .item(from.0, from.1)
                .ok_or(SceneError::UnknownItem(from.1))?;
            let edits = to
                .iter()
                .map(|&item| Edit::SetItemFilters {
                    scene,
                    item,
                    filters: copied.filters.clone(),
                    disabled: copied.disabled_filters,
                })
                .collect();
            Ok((Edit::Batch(edits), ()))
        })
    }
}
