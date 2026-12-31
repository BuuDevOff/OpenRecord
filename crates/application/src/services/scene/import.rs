//! Merging an imported collection into the current one (ADR-0026).
//!
//! Every source, scene and item of the imported collection gets a fresh
//! identifier, and every reference follows. A scene whose name is taken
//! gets the first free `name 2`, `name 3`…. The merge is one batch:
//! sources, then empty scenes, then their items, so each step is valid on
//! its own (a scene may place an imported scene inserted after it), and
//! the inverse removes everything in the reverse order.

use std::collections::{HashMap, HashSet};

use openrecord_domain::ids::{SceneId, SourceId};
use openrecord_domain::scene::{ItemContent, Scene, SceneCollection, SceneError, SceneItem};
use openrecord_domain::source::Source;

use super::edit::Edit;
use super::items::{link_as, next_free_name, Ids};
use super::layers;

struct Remap {
    sources: HashMap<SourceId, SourceId>,
    scenes: HashMap<SceneId, SceneId>,
}

impl Remap {
    fn items(&self, items: &[SceneItem], ids: &mut Ids) -> Result<Vec<SceneItem>, SceneError> {
        items
            .iter()
            .map(|item| {
                let id = ids.item();
                let content = match &item.content {
                    ItemContent::Source(source) => ItemContent::Source(
                        *self
                            .sources
                            .get(source)
                            .ok_or(SceneError::UnknownSource(*source))?,
                    ),
                    ItemContent::Scene(scene) => ItemContent::Scene(
                        *self
                            .scenes
                            .get(scene)
                            .ok_or(SceneError::UnknownScene(*scene))?,
                    ),
                    ItemContent::Group(members) => ItemContent::Group(self.items(members, ids)?),
                };
                Ok(SceneItem {
                    id,
                    content,
                    ..item.clone()
                })
            })
            .collect()
    }
}

/// The batch that merges `incoming` into `current`, and the identifiers
/// the imported scenes get, in their order.
pub(super) fn plan(
    current: &SceneCollection,
    incoming: &SceneCollection,
    ids: &mut Ids,
) -> Result<(Edit, Vec<SceneId>), SceneError> {
    let remap = Remap {
        sources: incoming
            .sources()
            .iter()
            .map(|source| (source.id, ids.source()))
            .collect(),
        scenes: incoming
            .scenes()
            .iter()
            .map(|scene| (scene.id, ids.scene()))
            .collect(),
    };
    let mut edits = Vec::new();
    for (offset, source) in incoming.sources().iter().enumerate() {
        edits.push(Edit::InsertSource {
            index: current.sources().len() + offset,
            source: Source {
                id: remap.sources[&source.id],
                ..source.clone()
            },
        });
    }
    let mut taken: HashSet<String> = current
        .scenes()
        .iter()
        .map(|scene| scene.name.clone())
        .collect();
    let mut created = Vec::with_capacity(incoming.scenes().len());
    for (offset, scene) in incoming.scenes().iter().enumerate() {
        let name = if taken.contains(&scene.name) {
            next_free_name(&scene.name, |candidate| taken.contains(candidate))
        } else {
            scene.name.clone()
        };
        taken.insert(name.clone());
        let id = remap.scenes[&scene.id];
        created.push(id);
        edits.push(Edit::InsertScene {
            index: current.scenes().len() + offset,
            scene: Scene::new(id, name),
        });
    }
    for scene in incoming.scenes() {
        let host = remap.scenes[&scene.id];
        let mut items = remap.items(&scene.items, ids)?;
        let own = scene.mobile_items.as_deref();
        let mut own = own.map(|own| remap.items(own, ids)).transpose()?;
        link_as(scene, &mut items, own.as_deref_mut());
        if !items.is_empty() {
            edits.push(Edit::ReplaceItems { scene: host, items });
        }
        // A list of the Mobile canvas's own is kept even when it is empty.
        if own.is_some() {
            edits.push(Edit::ReplaceMobileItems {
                scene: host,
                items: own,
            });
        }
    }
    edits.extend(layers::imported(current, incoming, |scene| {
        remap.scenes[&scene]
    }));
    Ok((Edit::Batch(edits), created))
}
