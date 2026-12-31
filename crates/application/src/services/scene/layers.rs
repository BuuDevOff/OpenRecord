//! The layers over all scenes, as undoable intents (ADR-0464).
//!
//! A layer shows a scene of the collection over the others. Taking a layer
//! away leaves its scene; removing the scene takes its layer with it.

use openrecord_domain::ids::SceneId;
use openrecord_domain::scene::{
    normalize_name, Scene, SceneCollection, SceneError, SceneLayer, MAX_LAYERS,
};

use super::edit::Edit;
use super::history::{CoalesceKey, CoalesceTarget, EditLabel, GestureId};
use super::items;
use super::service::SceneService;

/// The layer that shows `scene`, by its place among `layers`.
fn place_of(layers: &[SceneLayer], scene: SceneId) -> Result<usize, SceneError> {
    layers
        .iter()
        .position(|layer| layer.scene == scene)
        .ok_or(SceneError::UnknownScene(scene))
}

/// The edit that takes `scene` out of the layers of `collection`, as what
/// one shows or leaves out; `None` when none names it.
pub(super) fn without(collection: &SceneCollection, scene: SceneId) -> Option<Edit> {
    let layers = collection.layers();
    if !layers.iter().any(|layer| layer.names(scene)) {
        return None;
    }
    let mut layers = layers.to_vec();
    layers.retain(|layer| layer.scene != scene);
    for layer in &mut layers {
        layer.excluded.retain(|excluded| *excluded != scene);
    }
    Some(Edit::SetLayers { layers })
}

/// The edit that has the layers of `collection` that leave `original` out
/// leave its `copy` out too; `None` when none does.
pub(super) fn copied(
    collection: &SceneCollection,
    original: SceneId,
    copy: SceneId,
) -> Option<Edit> {
    let mut layers = collection.layers().to_vec();
    let mut changed = false;
    for layer in &mut layers {
        if layer.excluded.contains(&original) {
            layer.excluded.push(copy);
            changed = true;
        }
    }
    changed.then_some(Edit::SetLayers { layers })
}

/// The edit that brings the layers of `incoming` in front of those of
/// `current`, `id_of` giving the identifiers its scenes got. They stay over
/// the scenes they came with; past the most a collection has, the front ones
/// are left out.
pub(super) fn imported(
    current: &SceneCollection,
    incoming: &SceneCollection,
    id_of: impl Fn(SceneId) -> SceneId,
) -> Option<Edit> {
    let mut layers = current.layers().to_vec();
    let before = layers.len();
    let room = MAX_LAYERS.saturating_sub(before);
    layers.extend(incoming.layers().iter().take(room).map(|layer| {
        let own = layer.excluded.iter().map(|scene| id_of(*scene));
        let here = current.scenes().iter().map(|scene| scene.id);
        SceneLayer {
            scene: id_of(layer.scene),
            excluded: own.chain(here).collect(),
            ..layer.clone()
        }
    }));
    (layers.len() > before).then_some(Edit::SetLayers { layers })
}

impl SceneService {
    /// Change the layers by `change`, as one undo step called `label`.
    fn change_layers(
        &self,
        label: EditLabel,
        key: Option<CoalesceKey>,
        change: impl FnOnce(&mut Vec<SceneLayer>) -> Result<(), SceneError>,
    ) -> Result<(), SceneError> {
        self.run(label, key, |collection, _| {
            let mut layers = collection.layers().to_vec();
            change(&mut layers)?;
            Ok((Edit::SetLayers { layers }, ()))
        })
    }

    /// Show `scene` over all the others, in front of every layer.
    ///
    /// # Errors
    ///
    /// When the scene is gone or a layer already, or there are as many
    /// layers as a collection has.
    pub fn add_layer(&self, scene: SceneId) -> Result<(), SceneError> {
        self.change_layers(EditLabel::AddLayer, None, |layers| {
            layers.push(SceneLayer::new(scene));
            Ok(())
        })
    }

    /// Add an empty scene called `name`, or `name 2`, `name 3`… when it is
    /// taken, and show it over all the others, in front of every layer.
    /// Returns the scene.
    ///
    /// # Errors
    ///
    /// When the name cannot be one, or there are as many layers or scenes as
    /// a collection has.
    pub fn add_layer_scene(&self, name: &str) -> Result<SceneId, SceneError> {
        self.run(EditLabel::AddLayer, None, |collection, ids| {
            let name = normalize_name(name).map_err(SceneError::InvalidName)?;
            let taken = |candidate: &str| collection.scene_name_taken(candidate, None);
            let id = ids.scene();
            let mut layers = collection.layers().to_vec();
            layers.push(SceneLayer::new(id));
            let scene = Scene::new(id, items::unique_name(&name, taken));
            let index = collection.scenes().len();
            Ok((
                Edit::Batch(vec![
                    Edit::InsertScene { index, scene },
                    Edit::SetLayers { layers },
                ]),
                id,
            ))
        })
    }

    /// Show `scene` over the others no more. The scene stays.
    ///
    /// # Errors
    ///
    /// When it is no layer.
    pub fn remove_layer(&self, scene: SceneId) -> Result<(), SceneError> {
        self.change_layers(EditLabel::RemoveLayer, None, |layers| {
            layers.remove(place_of(layers, scene)?);
            Ok(())
        })
    }

    /// Move the layer that shows `scene` to `to` among the layers, from the
    /// back, counted once it was taken out.
    ///
    /// # Errors
    ///
    /// When it is no layer, or there is no such place.
    pub fn move_layer(&self, scene: SceneId, to: usize) -> Result<(), SceneError> {
        self.change_layers(EditLabel::MoveLayer, None, |layers| {
            let layer = layers.remove(place_of(layers, scene)?);
            if to > layers.len() {
                return Err(SceneError::IndexOutOfRange);
            }
            layers.insert(to, layer);
            Ok(())
        })
    }

    /// Switch the layer that shows `scene` on or off. It comes or goes by its
    /// own transition, on air at once in studio mode too.
    ///
    /// # Errors
    ///
    /// When it is no layer.
    pub fn set_layer_visible(&self, scene: SceneId, visible: bool) -> Result<(), SceneError> {
        let label = if visible {
            EditLabel::ShowLayer
        } else {
            EditLabel::HideLayer
        };
        self.change_layers(label, None, |layers| {
            let at = place_of(layers, scene)?;
            layers[at].visible = visible;
            Ok(())
        })
    }

    /// Replace the settings of the layer that shows the scene of `layer`,
    /// but for whether it is on. Repeated changes with one gesture merge.
    ///
    /// # Errors
    ///
    /// When it is no layer, or a setting is refused.
    pub fn edit_layer(
        &self,
        layer: SceneLayer,
        gesture: Option<GestureId>,
    ) -> Result<(), SceneError> {
        let key = Self::key(CoalesceTarget::Scene(layer.scene), gesture);
        self.change_layers(EditLabel::EditLayer, key, |layers| {
            let at = place_of(layers, layer.scene)?;
            let visible = layers[at].visible;
            layers[at] = SceneLayer { visible, ..layer };
            Ok(())
        })
    }
}
