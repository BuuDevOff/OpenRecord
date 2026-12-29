//! What the frame a canvas shows was drawn from (ADR-0029, ADR-0419): the
//! outlines are drawn from it, so that they move with the picture.

use std::collections::HashMap;
use std::sync::Arc;

use openrecord_application::ports::program::DrawnFrame;
use openrecord_application::services::scene::renamed_ids;
use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::scene::SceneCollection;
use openrecord_domain::studio::StudioCanvas;

use super::super::arrange::{self, Layout};
use super::super::measures::Sizes;

/// The scenes and sizes a frame was drawn from, laid out.
#[derive(Debug, Clone)]
pub(in crate::views::production) struct Drawn {
    collection: Arc<SceneCollection>,
    scene: Option<SceneId>,
    /// Revision of the scenes.
    pub(in crate::views::production) revision: u64,
    /// The sizes the sources were drawn at.
    pub(in crate::views::production) sizes: Sizes,
    /// The scene as it was drawn.
    pub(in crate::views::production) layout: Layout,
}

impl Drawn {
    /// What `drawn`, a frame of `canvas`, was drawn from.
    pub(in crate::views::production) fn of(drawn: &DrawnFrame, canvas: StudioCanvas) -> Self {
        let layout = drawn.scene.map_or_else(Layout::default, |scene| {
            arrange::layout(&drawn.collection, scene, canvas.stage(), &|source| {
                drawn.sizes.get(&source).copied()
            })
        });
        Self {
            collection: Arc::clone(&drawn.collection),
            scene: drawn.scene,
            revision: drawn.revision,
            sizes: Arc::clone(&drawn.sizes),
            layout,
        }
    }

    /// Whether something laid out from `other` is laid out the same here.
    pub(in crate::views::production) fn is_as(&self, other: &Self) -> bool {
        self.revision == other.revision
            && self.layout == other.layout
            && (Arc::ptr_eq(&self.sizes, &other.sizes) || self.sizes == other.sizes)
    }

    /// The identifiers `now` gives the items of a Mobile canvas that got a
    /// list of its own since the frame was drawn, or follows the PC one
    /// again. Empty otherwise.
    pub(super) fn renamed(&self, now: &SceneCollection) -> HashMap<SceneItemId, SceneItemId> {
        self.scene
            .and_then(|scene| Some((self.collection.scene(scene)?, now.scene(scene)?)))
            .map_or_default(|(before, after)| renamed_ids(before, after))
    }
}
