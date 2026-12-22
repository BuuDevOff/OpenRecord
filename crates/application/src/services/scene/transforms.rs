//! Several items moved, resized or aligned at once, as one undo step
//! (TASK.md 5.4, ADR-0272).
//!
//! [`SceneService::set_item_transforms`] replaces the transforms of
//! several items of one scene with one [`Edit::Batch`]: they change
//! together or not at all, and one undo puts all of them back. The
//! values of one gesture (a drag, a key held down) merge into one entry,
//! as [`SceneService::set_item_transform`] does for one item.

use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::scene::{SceneError, Transform};

use super::edit::Edit;
use super::history::{CoalesceTarget, EditLabel, GestureId};
use super::service::SceneService;

impl SceneService {
    /// Give each item of `changes`, all in `scene`, its transform, as one
    /// edit. Refused, changing nothing, when one of them is locked or not
    /// in `scene`, or when an item is named twice; an empty list changes
    /// nothing.
    ///
    /// Repeated changes with one gesture merge into one undo entry, which
    /// puts back the transforms from before the gesture. A gesture must
    /// name the same items each time: an entry restores only the items its
    /// first change named.
    pub fn set_item_transforms(
        &self,
        scene: SceneId,
        changes: &[(SceneItemId, Transform)],
        gesture: Option<GestureId>,
    ) -> Result<(), SceneError> {
        if changes.is_empty() {
            return Ok(());
        }
        let key = Self::key(CoalesceTarget::Scene(scene), gesture);
        self.run(EditLabel::TransformItem, key, |collection, _| {
            let found = collection
                .scene(scene)
                .ok_or(SceneError::UnknownScene(scene))?;
            let mut edits = Vec::with_capacity(changes.len());
            for (index, &(item, transform)) in changes.iter().enumerate() {
                if changes[..index].iter().any(|(earlier, _)| *earlier == item) {
                    return Err(SceneError::DuplicateId(item.get()));
                }
                let current = found.item(item).ok_or(SceneError::UnknownItem(item))?;
                if current.locked {
                    return Err(SceneError::Locked);
                }
                edits.push(Edit::SetItemTransform {
                    scene,
                    item,
                    transform,
                });
            }
            Ok((Edit::Batch(edits), ()))
        })
    }
}
