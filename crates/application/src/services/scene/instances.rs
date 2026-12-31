//! Instances of a source, as undoable intents (ADR-0458): the same source
//! placed again, and the opacity of one item.
//!
//! An instance is an item like any other. It names a source the collection
//! has already, so nothing more is opened: what it has of its own is its
//! place, its crop, its opacity, its blend mode and its filters. Removing
//! one leaves the others, and the source goes with the last of them
//! ([`SceneService::remove_items`]).

use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::scene::{ItemContent, SceneCollection, SceneError, SceneItem};
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};

use super::canvases::{replace, Opened, Placed};
use super::edit::Edit;
use super::history::{CoalesceTarget, EditLabel, GestureId};
use super::service::{scene_of, SceneService};

/// `source`, when the collection has it.
fn known(collection: &SceneCollection, source: SourceId) -> Result<ItemContent, SceneError> {
    match collection.source(source) {
        Some(_) => Ok(ItemContent::Source(source)),
        None => Err(SceneError::UnknownSource(source)),
    }
}

impl SceneService {
    /// Place `source`, which the collection has already, on the PC canvas of
    /// `scene`, in front of every item: one more instance of it. A Mobile
    /// canvas that follows shows it too. Returns the item.
    ///
    /// # Errors
    ///
    /// When the scene or the source is gone, or the scene is full.
    pub fn place_source(
        &self,
        scene: SceneId,
        source: SourceId,
    ) -> Result<SceneItemId, SceneError> {
        self.run(EditLabel::PlaceSource, None, |collection, ids| {
            let content = known(collection, source)?;
            let mut items = scene_of(collection, scene)?.items.clone();
            let item = ids.item();
            items.push(SceneItem::new(item, content));
            Ok((replace(scene, StudioCanvas::Pc, items), item))
        })
    }

    /// Place `source`, which the collection has already, on the canvases of
    /// `target`, as [`SceneService::add_source_to`] places a new one.
    ///
    /// # Errors
    ///
    /// As [`SceneService::place_source`].
    pub fn place_source_to(
        &self,
        scene: SceneId,
        target: CanvasTarget,
        source: SourceId,
    ) -> Result<Placed, SceneError> {
        self.run(EditLabel::PlaceSource, None, |collection, ids| {
            let content = known(collection, source)?;
            let opened = Opened::of(collection, scene, ids)?;
            let (edits, placed) = opened.placing(target, &content, ids)?;
            Ok((opened.finish(edits), placed))
        })
    }

    /// Set how much of `item` shows on `canvas`, 0 to 1. Repeated changes
    /// with one gesture merge. Returns the item, which the next change of
    /// the gesture names, as in [`SceneService::set_item_transforms_on`].
    ///
    /// Locking an item locks its transform only: its opacity, as its blend
    /// mode, stays editable.
    ///
    /// # Errors
    ///
    /// When the opacity is out of its range, or under 1 for a group or a
    /// nested scene.
    pub fn set_item_opacity_on(
        &self,
        scene: SceneId,
        canvas: StudioCanvas,
        item: SceneItemId,
        opacity: f32,
        gesture: Option<GestureId>,
    ) -> Result<SceneItemId, SceneError> {
        self.arrange_on(EditLabel::OpacityItem, scene, canvas, item, |list, _| {
            let item = list.id(item)?;
            let edit = Edit::SetItemOpacity {
                scene,
                item,
                opacity,
            };
            let key = Self::key(CoalesceTarget::Item { scene, item }, gesture);
            Ok((edit, key, item))
        })
    }
}
