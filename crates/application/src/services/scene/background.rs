//! The blurred background of scene items as an undoable intent (ADR-0446).

use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::scene::SceneError;

use super::edit::Edit;
use super::history::EditLabel;
use super::service::SceneService;

impl SceneService {
    /// Fill what `item` of `scene` leaves empty of its canvas with its own
    /// picture, blurred, or no longer, as one undo step. Refused, changing
    /// nothing, when it is not in `scene`, or for a group or a nested scene.
    pub fn set_item_blurred_background(
        &self,
        scene: SceneId,
        item: SceneItemId,
        blurred: bool,
    ) -> Result<(), SceneError> {
        self.run(EditLabel::BackgroundItem, None, |_, _| {
            let edit = Edit::SetItemBlurredBackground {
                scene,
                item,
                blurred,
            };
            Ok((edit, ()))
        })
    }
}
