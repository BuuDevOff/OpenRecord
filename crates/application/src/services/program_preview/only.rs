//! A preview of one scene, or on another canvas than the default one, for
//! the fullscreen projectors (TASK.md 5.7, ADR-0334).

use openrecord_domain::canvas::Size;
use openrecord_domain::ids::SceneId;

use super::program::Shot;
use super::{PreviewConfig, ProgramPreviewService};
use crate::services::studio::CollectionOnAir;

/// The one scene a preview shows, whichever is active.
#[derive(Debug, Clone, Copy)]
pub(super) struct OnlyScene {
    scene: SceneId,
    /// The scene service's `opened` the identifier is of: identifiers are
    /// per collection (ADR-0129).
    opened: u64,
}

impl OnlyScene {
    /// What to draw: the scene, while it is in the `collection` it was named in; none
    /// once it is removed or another collection is open.
    pub(super) fn shot(&self, collection: &CollectionOnAir) -> Shot {
        let there =
            collection.opened == self.opened && collection.scenes.scene(self.scene).is_some();
        Shot {
            scene: there.then_some(self.scene),
            ..Shot::default()
        }
    }
}

impl ProgramPreviewService {
    /// The same preview, showing `scene` whichever scene is active, and
    /// nothing once `scene` is removed or another collection is open. A
    /// Program given by [`with_program`](Self::with_program) is shown
    /// instead. A running preview is stopped first.
    #[must_use]
    pub fn with_scene(mut self, scene: SceneId) -> Self {
        let inner = self.inner_mut();
        inner.only = Some(OnlyScene {
            scene,
            opened: inner.scenes.opened(),
        });
        self
    }

    /// The same preview, its scenes laid out on a canvas of `size` and
    /// drawn at most that large. A running preview is stopped first.
    #[must_use]
    pub fn with_canvas(mut self, size: Size) -> Self {
        let inner = self.inner_mut();
        inner.config = PreviewConfig {
            canvas: size,
            max_size: size,
            ..inner.config
        };
        self
    }
}
