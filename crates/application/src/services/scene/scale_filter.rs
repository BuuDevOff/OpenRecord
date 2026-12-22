//! The scale filter of scene items as an undoable intent (TASK.md 5.4,
//! ADR-0293).

use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::scene::{ScaleFilter, SceneError};

use super::edit::Edit;
use super::history::EditLabel;
use super::service::SceneService;

impl SceneService {
    /// Sample the sources of `items`, all in `scene`, with `filter` when
    /// they are drawn at another size, as one undo step. Refused, changing
    /// nothing, when one of them is not in `scene`, or is a group or a
    /// nested scene and `filter` is not Automatic.
    ///
    /// Locking an item locks its transform only: its scale filter, as its
    /// blend mode, stays editable.
    pub fn set_item_scale_filter(
        &self,
        scene: SceneId,
        items: &[SceneItemId],
        filter: ScaleFilter,
    ) -> Result<(), SceneError> {
        if items.is_empty() {
            return Ok(());
        }
        self.run(EditLabel::ScaleItem, None, |_, _| {
            let edits = items
                .iter()
                .map(|&item| Edit::SetItemScaleFilter {
                    scene,
                    item,
                    filter,
                })
                .collect();
            Ok((Edit::Batch(edits), ()))
        })
    }
}
