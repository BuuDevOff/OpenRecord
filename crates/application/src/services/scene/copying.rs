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
use openrecord_domain::scene::{find, SceneError, SceneItem, Transform};
use openrecord_domain::studio::StudioCanvas;

use super::edit::Edit;
use super::history::EditLabel;
use super::service::SceneService;

/// The items of `items` whose identifiers are in `wanted`, in draw order,
/// each with the transform of its group when it is in one. A member whose
/// group is wanted too comes with the group only.
///
/// # Errors
///
/// [`SceneError::UnknownItem`] when one is not in `items`, and
/// [`SceneError::NothingSelected`] without any.
pub(super) fn selected<'a>(
    items: &'a [SceneItem],
    wanted: &[SceneItemId],
) -> Result<Vec<(&'a SceneItem, Option<&'a Transform>)>, SceneError> {
    if wanted.is_empty() {
        return Err(SceneError::NothingSelected);
    }
    if let Some(gone) = wanted.iter().find(|id| find(items, **id).is_none()) {
        return Err(SceneError::UnknownItem(*gone));
    }
    let wanted: HashSet<SceneItemId> = wanted.iter().copied().collect();
    let mut found = Vec::new();
    for item in items {
        if wanted.contains(&item.id) {
            found.push((item, None));
            continue;
        }
        let members = item.members().iter();
        found.extend(
            members
                .filter(|member| wanted.contains(&member.id))
                .map(|member| (member, Some(&item.transform))),
        );
    }
    Ok(found)
}

/// Each of `items` as it would be out of its group, at the same place on
/// the canvas.
pub(super) fn out_of_groups(
    items: &[(&SceneItem, Option<&Transform>)],
) -> Result<Vec<SceneItem>, SceneError> {
    items
        .iter()
        .map(|&(item, group)| {
            let transform = match group {
                Some(frame) => item
                    .transform
                    .leave_group(frame)
                    .ok_or(SceneError::GroupNotUniform)?,
                None => item.transform,
            };
            Ok(SceneItem {
                transform,
                ..item.clone()
            })
        })
        .collect()
}

impl SceneService {
    /// Copy `copied` of the scene `from` in front of everything on the PC
    /// canvas of the scene `to`, which may be the same one, and return the
    /// copies in draw order. They show the same sources and scenes, at the
    /// place they had on the canvas; what comes from a Mobile canvas's own
    /// list starts as [`SceneService::paste_items_on`] says. Refused,
    /// changing nothing, when an item is gone, when they are not of one
    /// canvas or when `to` would contain itself.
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
        self.paste_items_on(from, copied, to, StudioCanvas::Pc)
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
