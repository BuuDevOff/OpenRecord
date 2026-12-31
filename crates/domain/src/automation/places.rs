//! What a rule names in the user's project: scenes, items, filters and
//! sounds.
//!
//! Identifiers belong to one scene collection (ADR-0129), so a rule keeps
//! the collection beside them, and each reference keeps the name it was
//! chosen by: to say what is missing, and to find the same thing again in
//! another collection.

use crate::audio_routing::{BusId, InputId};
use crate::ids::{AudioTrackId, SceneId, SceneItemId};
use crate::scene::{ItemContent, SceneCollection, SceneItem, SourceFilter};

/// A scene.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SceneRef {
    /// Its identifier in the rule's collection.
    pub id: SceneId,
    /// Its name when it was chosen.
    pub name: String,
}

impl SceneRef {
    /// The scene `id` of `collection`.
    #[must_use]
    pub fn of(collection: &SceneCollection, id: SceneId) -> Option<Self> {
        collection.scene(id).map(|scene| Self {
            id,
            name: scene.name.clone(),
        })
    }

    /// The only scene of `collection` with this name.
    fn found_in(&self, collection: &SceneCollection) -> Option<Self> {
        let mut named = collection
            .scenes()
            .iter()
            .filter(|scene| scene.name == self.name);
        let found = named.next()?;
        named.next().is_none().then(|| Self {
            id: found.id,
            name: self.name.clone(),
        })
    }
}

/// An item placed in a scene.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemRef {
    /// The scene.
    pub scene: SceneRef,
    /// The item, on one of the scene's canvases.
    pub id: SceneItemId,
    /// Its name when it was chosen.
    pub name: String,
}

impl ItemRef {
    /// The item `id` of `scene` of `collection`.
    #[must_use]
    pub fn of(collection: &SceneCollection, scene: SceneId, id: SceneItemId) -> Option<Self> {
        let item = collection.item(scene, id)?;
        Some(Self {
            scene: SceneRef::of(collection, scene)?,
            id,
            name: item_name(collection, item),
        })
    }

    /// The item it names in `collection`, if it is there.
    #[must_use]
    pub fn in_collection<'a>(&self, collection: &'a SceneCollection) -> Option<&'a SceneItem> {
        collection.item(self.scene.id, self.id)
    }

    fn found_in(&self, collection: &SceneCollection) -> Option<Self> {
        let scene = self.scene.found_in(collection)?;
        let held = collection.scene(scene.id)?;
        let found = held
            .walk()
            .find(|item| item_name(collection, item) == self.name)?;
        Some(Self {
            id: found.id,
            name: self.name.clone(),
            scene,
        })
    }
}

/// A filter of an item: its place in the chain, and its kind, so that
/// another filter that took the place is not mistaken for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterRef {
    /// The item.
    pub item: ItemRef,
    /// The place in the item's chain, from 0.
    pub place: usize,
    /// What [`filter_kind`] said of it.
    pub kind: String,
}

impl FilterRef {
    /// The filter it names in `collection`, if it is still there.
    #[must_use]
    pub fn in_collection<'a>(&self, collection: &'a SceneCollection) -> Option<&'a SourceFilter> {
        self.item
            .in_collection(collection)?
            .filters
            .get(self.place)
            .filter(|filter| filter_kind(filter) == self.kind)
    }

    fn found_in(&self, collection: &SceneCollection) -> Option<Self> {
        let found = Self {
            item: self.item.found_in(collection)?,
            ..self.clone()
        };
        found.in_collection(collection)?;
        Some(found)
    }
}

/// A stable word for the kind of `filter`: the plugin's identifier for one
/// a plugin makes.
#[must_use]
pub fn filter_kind(filter: &SourceFilter) -> String {
    match filter {
        SourceFilter::ColorCorrection(_) => "color_correction".to_owned(),
        SourceFilter::ChromaKey(_) => "chroma_key".to_owned(),
        SourceFilter::ImageMask(_) => "image_mask".to_owned(),
        SourceFilter::Plugin(made) => made.plugin.to_string(),
    }
}

/// What the user calls `item`: its own name, or that of what it shows. A
/// group without a name has none.
#[must_use]
pub fn item_name(collection: &SceneCollection, item: &SceneItem) -> String {
    if let Some(name) = &item.name {
        return name.clone();
    }
    match &item.content {
        ItemContent::Source(id) => collection.source(*id).map(|source| source.name.clone()),
        ItemContent::Scene(id) => collection.scene(*id).map(|scene| scene.name.clone()),
        ItemContent::Group(_) => None,
    }
    .unwrap_or_default()
}

/// A node of the mixer with a level or a fader.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SoundTarget {
    /// An input: a device, a program or a source of a scene.
    Input(InputId),
    /// A bus, the Master one included.
    Bus(BusId),
    /// A track.
    Track(AudioTrackId),
}

/// A sound of the mixer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoundRef {
    /// The node.
    pub target: SoundTarget,
    /// Its name when it was chosen.
    pub name: String,
}

/// References that can be looked for by name in another collection.
pub(super) trait Relink {
    /// Point to the same names in `collection`. Returns whether they are
    /// all there; when they are not, nothing changes.
    fn relink(&mut self, collection: &SceneCollection) -> bool;

    /// Point to nothing, keeping the names: no scene and no item has the
    /// identifier 0.
    fn unlink(&mut self);
}

macro_rules! relink_by_name {
    ($($name:ident: |$held:ident| $unlink:block)*) => {$(
        impl Relink for $name {
            fn relink(&mut self, collection: &SceneCollection) -> bool {
                match self.found_in(collection) {
                    Some(found) => {
                        *self = found;
                        true
                    }
                    None => false,
                }
            }

            fn unlink(&mut self) {
                let $held = self;
                $unlink
            }
        }
    )*};
}
relink_by_name! {
    SceneRef: |scene| { scene.id = SceneId::from_raw(0); }
    ItemRef: |item| {
        item.scene.unlink();
        item.id = SceneItemId::from_raw(0);
    }
    FilterRef: |filter| { filter.item.unlink(); }
}
