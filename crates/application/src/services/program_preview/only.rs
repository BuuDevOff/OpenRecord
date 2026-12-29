//! A preview of one scene, or on another canvas than the default one, for
//! the fullscreen projectors (TASK.md 5.7, ADR-0334); or of the scene
//! being prepared for a canvas of the studio, for the stage's Mobile
//! canvas (ADR-0291).

use std::sync::Arc;

use openrecord_domain::canvas::Size;
use openrecord_domain::ids::SceneId;
use openrecord_domain::studio::StudioCanvas;

use super::program::Shot;
use super::{PreviewConfig, ProgramPreviewService};
use crate::services::scene_sources::stage::Layout;
use crate::services::studio::{CollectionOnAir, StudioService};

/// The scene a preview shows instead of the active one.
#[derive(Debug, Clone)]
pub(super) enum Only {
    /// One scene, whichever is active.
    Scene(OnlyScene),
    /// The Preview of a canvas in studio mode, the active scene out of it.
    Prepared(Arc<StudioService>, StudioCanvas),
}

impl Only {
    /// What to draw of `collection`, whose active scene is `active`.
    pub(super) fn shot(&self, active: Option<SceneId>, collection: &CollectionOnAir) -> Shot {
        let (studio, canvas) = match self {
            Self::Scene(only) => return only.shot(collection),
            Self::Prepared(studio, canvas) => (studio, *canvas),
        };
        // Read with the studio brought to the open collection, whose
        // scenes may have the numbers of the former one's.
        let (prepared, _) = studio.on_air(canvas, || studio.preview(canvas));
        let prepared = prepared.filter(|scene| collection.scenes.scene(*scene).is_some());
        Shot {
            scene: prepared.or(active),
            ..Shot::default()
        }
    }
}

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
        inner.only = Some(Only::Scene(OnlyScene {
            scene,
            opened: inner.scenes.opened(),
        }));
        self
    }

    /// The same preview, showing the scene prepared for `canvas` in
    /// `studio`: its Preview in studio mode, the active scene out of it. A
    /// Program given by [`with_program`](Self::with_program) is shown
    /// instead. A running preview is stopped first.
    #[must_use]
    pub fn with_prepared(mut self, studio: Arc<StudioService>, canvas: StudioCanvas) -> Self {
        self.inner_mut().only = Some(Only::Prepared(studio, canvas));
        self
    }

    /// The same preview, of a canvas of `size` and drawn at most that
    /// large, its scenes laid out as that canvas records them. A running
    /// preview is stopped first.
    #[must_use]
    pub fn with_canvas(mut self, size: Size) -> Self {
        let canvas = Layout::of_stage(size).size;
        let inner = self.inner_mut();
        inner.config = PreviewConfig {
            canvas,
            max_size: size,
            ..inner.config
        };
        // Chat widgets may have a size of their own on this canvas.
        if let Some(chat) = &mut inner.chat {
            chat.canvas = canvas;
        }
        self
    }
}
