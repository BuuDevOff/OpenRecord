//! The scene collection and its atomic mutators (ADR-0026).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::ids::{SceneId, SceneItemId, SourceId};
use crate::source::{Source, SourceKind, SourceRegion};
use crate::studio::StudioCanvas;

use super::check::{self, SceneError};
use super::effects::{BlendMode, DisabledFilters, EffectProblem, SourceFilter};
use super::item::{walk, ItemContent, Scene, SceneItem};
use super::layers::{self, SceneLayer};
use super::scale_filter::ScaleFilter;
use super::timeline::{self, Timeline};
use super::transform::Transform;

/// Shared source definitions and ordered scenes: everything a user
/// arranged for one show.
///
/// The fields are private: [`SceneCollection::from_parts`] and every
/// mutator check the invariants of [`super::check`] before anything is
/// written, so a value of this type is always valid and a refused change
/// leaves it as it was. Mutators return what they replaced, which is
/// what an undo needs.
///
/// Scenes are shared through [`Arc`], so a clone costs one pointer per
/// scene and a change copies only the scene it touches.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneCollection {
    name: String,
    sources: Vec<Source>,
    scenes: Vec<Arc<Scene>>,
    /// The scenes shown over the others, back to front (ADR-0464).
    layers: Arc<Vec<SceneLayer>>,
}

/// One place where a scene or a source is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Placement {
    /// The scene holding the item.
    pub scene: SceneId,
    /// The item.
    pub item: SceneItemId,
}

impl SceneCollection {
    /// An empty collection named `name` (trimmed and checked).
    pub fn empty(name: &str) -> Result<Self, SceneError> {
        let name = check::normalize_name(name).map_err(SceneError::InvalidName)?;
        Self::from_parts(name, Vec::new(), Vec::new())
    }

    /// A collection from its parts, without layers over its scenes
    /// ([`set_layers`](Self::set_layers)), if they satisfy every invariant.
    pub fn from_parts(
        name: String,
        sources: Vec<Source>,
        scenes: Vec<Scene>,
    ) -> Result<Self, SceneError> {
        let scenes: Vec<Arc<Scene>> = scenes.into_iter().map(Arc::new).collect();
        let collection = Self {
            name,
            sources,
            scenes,
            layers: Arc::default(),
        };
        collection.check()?;
        Ok(collection)
    }

    /// The parts of the collection, but for its [`layers`](Self::layers).
    #[must_use]
    pub fn into_parts(self) -> (String, Vec<Source>, Vec<Scene>) {
        let scenes = self.scenes.into_iter().map(Arc::unwrap_or_clone).collect();
        (self.name, self.sources, scenes)
    }

    fn check(&self) -> Result<(), SceneError> {
        let scenes: Vec<&Scene> = self.scenes.iter().map(AsRef::as_ref).collect();
        check::collection(&self.name, &self.sources, &scenes)?;
        layers::check(&self.layers, |scene| self.scene_index(scene).is_some())
    }

    /// Apply `change` to a copy, check the copy, and keep it only if it is
    /// valid.
    fn commit<T>(
        &mut self,
        change: impl FnOnce(&mut Self) -> Result<T, SceneError>,
    ) -> Result<T, SceneError> {
        let mut candidate = self.clone();
        let output = change(&mut candidate)?;
        candidate.check()?;
        *self = candidate;
        Ok(output)
    }

    /// Name of the collection.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Every source, in the order they were added.
    #[must_use]
    pub fn sources(&self) -> &[Source] {
        &self.sources
    }

    /// Every scene, in the order the user arranged them.
    #[must_use]
    pub fn scenes(&self) -> &[Arc<Scene>] {
        &self.scenes
    }

    /// The scenes shown over the others, back to front (ADR-0464).
    #[must_use]
    pub fn layers(&self) -> &[SceneLayer] {
        &self.layers
    }

    /// Replace the layers over all scenes; returns the previous ones. This
    /// is how they are added, removed, reordered, shown and hidden.
    pub fn set_layers(&mut self, layers: Vec<SceneLayer>) -> Result<Vec<SceneLayer>, SceneError> {
        layers::check(&layers, |scene| self.scene_index(scene).is_some())?;
        let before = std::mem::replace(&mut self.layers, Arc::new(layers));
        Ok(Arc::unwrap_or_clone(before))
    }

    /// The scene `id`.
    #[must_use]
    pub fn scene(&self, id: SceneId) -> Option<&Scene> {
        self.scenes
            .iter()
            .find(|scene| scene.id == id)
            .map(AsRef::as_ref)
    }

    /// Position of the scene `id`.
    #[must_use]
    pub fn scene_index(&self, id: SceneId) -> Option<usize> {
        self.scenes.iter().position(|scene| scene.id == id)
    }

    /// The source `id`.
    #[must_use]
    pub fn source(&self, id: SourceId) -> Option<&Source> {
        self.sources.iter().find(|source| source.id == id)
    }

    /// Position of the source `id`.
    #[must_use]
    pub fn source_index(&self, id: SourceId) -> Option<usize> {
        self.sources.iter().position(|source| source.id == id)
    }

    /// The item `item` of the scene `scene`.
    #[must_use]
    pub fn item(&self, scene: SceneId, item: SceneItemId) -> Option<&SceneItem> {
        self.scene(scene)?.item(item)
    }

    /// Number of items in every scene, on both canvases, members of groups
    /// included.
    #[must_use]
    pub fn item_count(&self) -> usize {
        self.scenes.iter().map(|scene| scene.item_count()).sum()
    }

    /// Largest identifier in use, or 0 when the collection is empty. One
    /// that only a link names ([`SceneItem::stands_for`]) counts, so that no
    /// new item takes it.
    #[must_use]
    pub fn max_id(&self) -> u64 {
        let sources = self.sources.iter().map(|source| source.id.get());
        let scenes = self.scenes.iter().flat_map(|scene| {
            let items = scene
                .walk()
                .flat_map(|item| [Some(item.id), item.stands_for]);
            std::iter::once(scene.id.get()).chain(items.flatten().map(SceneItemId::get))
        });
        sources.chain(scenes).max().unwrap_or(0)
    }

    /// Every item that places the scene `id`, in collection order.
    #[must_use]
    pub fn references_to_scene(&self, id: SceneId) -> Vec<Placement> {
        self.placements(|content| matches!(content, ItemContent::Scene(nested) if *nested == id))
    }

    /// Every item that places the source `id`, in collection order.
    #[must_use]
    pub fn references_to_source(&self, id: SourceId) -> Vec<Placement> {
        self.placements(|content| matches!(content, ItemContent::Source(source) if *source == id))
    }

    /// How many instances each placed source has in every scene together. An
    /// item of the PC canvas and the one of the Mobile canvas that stands
    /// for it are one instance, seen on two canvases (ADR-0458).
    #[must_use]
    pub fn source_instances(&self) -> HashMap<SourceId, usize> {
        fn count(items: &[SceneItem]) -> HashMap<SourceId, usize> {
            let mut found = HashMap::new();
            for item in walk(items) {
                if let ItemContent::Source(source) = item.content {
                    *found.entry(source).or_default() += 1;
                }
            }
            found
        }
        let mut all: HashMap<SourceId, usize> = HashMap::new();
        for scene in &self.scenes {
            let mut here = count(&scene.items);
            // Every instance of the canvas that has fewer is paired.
            for (source, own) in count(scene.mobile_items.as_deref().unwrap_or_default()) {
                let most = here.entry(source).or_default();
                *most = own.max(*most);
            }
            for (source, instances) in here {
                *all.entry(source).or_default() += instances;
            }
        }
        all
    }

    /// Whether any item places the source `id`.
    #[must_use]
    pub fn is_source_placed(&self, id: SourceId) -> bool {
        self.scenes
            .iter()
            .any(|scene| scene.placed_sources().any(|placed| placed == id))
    }

    fn placements(&self, matches: impl Fn(&ItemContent) -> bool) -> Vec<Placement> {
        self.scenes
            .iter()
            .flat_map(|scene| {
                scene
                    .walk()
                    .filter(|item| matches(&item.content))
                    .map(|item| Placement {
                        scene: scene.id,
                        item: item.id,
                    })
            })
            .collect()
    }

    /// Whether the Mobile canvas shows items of its own for `scene`: that
    /// scene has some, or one it shows inside it does, or a layer over it
    /// does or is on that canvas alone (ADR-0464). While none has, that
    /// canvas shows what the PC canvas shows of it (ADR-0419).
    #[must_use]
    pub fn shows_own_mobile_items(&self, scene: SceneId) -> bool {
        let mut left = vec![scene];
        for layer in self.layers_over(scene, StudioCanvas::Mobile) {
            if !layer.on_pc {
                return true;
            }
            left.push(layer.scene);
        }
        // A scene may be shown several times.
        let mut seen = HashSet::new();
        while let Some(id) = left.pop() {
            let Some(scene) = self.scene(id).filter(|_| seen.insert(id)) else {
                continue;
            };
            if scene.has_own_mobile_items() {
                return true;
            }
            let shown = scene.items.iter().filter(|item| item.visible);
            left.extend(
                shown
                    .flat_map(|item| std::iter::once(item).chain(item.members()))
                    .filter(|item| item.visible)
                    .filter_map(|item| match item.content {
                        ItemContent::Scene(nested) => Some(nested),
                        ItemContent::Source(_) | ItemContent::Group(_) => None,
                    }),
            );
        }
        false
    }

    /// Whether `host` may place `nested`: both exist, and the result has
    /// no cycle and no nesting deeper than the limit.
    pub fn can_nest(&self, host: SceneId, nested: SceneId) -> Result<(), SceneError> {
        if self.scene_index(host).is_none() {
            return Err(SceneError::UnknownScene(host));
        }
        if self.scene_index(nested).is_none() {
            return Err(SceneError::UnknownScene(nested));
        }
        if host == nested {
            return Err(SceneError::Cycle);
        }
        let scenes: Vec<&Scene> = self.scenes.iter().map(AsRef::as_ref).collect();
        check::nesting(&scenes, Some((host, nested)))
    }

    /// Whether a scene other than `except` is named `name` exactly.
    #[must_use]
    pub fn scene_name_taken(&self, name: &str, except: Option<SceneId>) -> bool {
        self.scenes
            .iter()
            .any(|scene| Some(scene.id) != except && scene.name == name)
    }

    /// Rename the collection; returns the previous name.
    pub fn rename(&mut self, name: &str) -> Result<String, SceneError> {
        let name = check::normalize_name(name).map_err(SceneError::InvalidName)?;
        Ok(std::mem::replace(&mut self.name, name))
    }

    /// Insert `scene` at `index`.
    pub fn insert_scene(&mut self, index: usize, scene: Scene) -> Result<(), SceneError> {
        if index > self.scenes.len() {
            return Err(SceneError::IndexOutOfRange);
        }
        self.commit(|candidate| {
            candidate.scenes.insert(index, Arc::new(scene));
            Ok(())
        })
    }

    /// Remove the scene `id`, which no item may place and no layer name;
    /// returns where it was and the scene.
    pub fn remove_scene(&mut self, id: SceneId) -> Result<(usize, Scene), SceneError> {
        let index = self.scene_index(id).ok_or(SceneError::UnknownScene(id))?;
        let named = self.layers.iter().any(|layer| layer.names(id));
        if named || !self.references_to_scene(id).is_empty() {
            return Err(SceneError::SceneInUse);
        }
        let scene = self.scenes.remove(index);
        Ok((index, Arc::unwrap_or_clone(scene)))
    }

    /// Move the scene `id` to `to`, counted after it was taken out;
    /// returns where it was.
    pub fn move_scene(&mut self, id: SceneId, to: usize) -> Result<usize, SceneError> {
        let from = self.scene_index(id).ok_or(SceneError::UnknownScene(id))?;
        if to >= self.scenes.len() {
            return Err(SceneError::IndexOutOfRange);
        }
        let scene = self.scenes.remove(from);
        self.scenes.insert(to, scene);
        Ok(from)
    }

    /// Rename the scene `id` (the name is trimmed and checked); returns
    /// the previous name. Names need not be unique here: the application
    /// decides.
    pub fn rename_scene(&mut self, id: SceneId, name: &str) -> Result<String, SceneError> {
        let index = self.scene_index(id).ok_or(SceneError::UnknownScene(id))?;
        let name = check::normalize_name(name).map_err(SceneError::InvalidName)?;
        let scene = Arc::make_mut(&mut self.scenes[index]);
        Ok(std::mem::replace(&mut scene.name, name))
    }

    /// Insert `source` at `index`.
    pub fn insert_source(&mut self, index: usize, source: Source) -> Result<(), SceneError> {
        if index > self.sources.len() {
            return Err(SceneError::IndexOutOfRange);
        }
        self.commit(|candidate| {
            candidate.sources.insert(index, source);
            Ok(())
        })
    }

    /// Remove the source `id`, which no item may place; returns where it
    /// was and the source.
    pub fn remove_source(&mut self, id: SourceId) -> Result<(usize, Source), SceneError> {
        let index = self.source_index(id).ok_or(SceneError::UnknownSource(id))?;
        if self.is_source_placed(id) {
            return Err(SceneError::SourceInUse);
        }
        Ok((index, self.sources.remove(index)))
    }

    /// Rename the source `id` (the name is trimmed and checked); returns
    /// the previous name.
    pub fn rename_source(&mut self, id: SourceId, name: &str) -> Result<String, SceneError> {
        let index = self.source_index(id).ok_or(SceneError::UnknownSource(id))?;
        let name = check::normalize_name(name).map_err(SceneError::InvalidName)?;
        Ok(std::mem::replace(&mut self.sources[index].name, name))
    }

    /// Replace the settings of the source `id`; the kind itself cannot
    /// change. Returns the previous settings.
    pub fn set_source_kind(
        &mut self,
        id: SourceId,
        kind: SourceKind,
    ) -> Result<SourceKind, SceneError> {
        let index = self.source_index(id).ok_or(SceneError::UnknownSource(id))?;
        if self.sources[index].kind.tag() != kind.tag() {
            return Err(SceneError::KindChanged);
        }
        check::source_kind(&kind)?;
        Ok(std::mem::replace(&mut self.sources[index].kind, kind))
    }

    /// Keep only `region` of the display the source `id` captures, or the
    /// whole display with `None` (ADR-0196). Only a display source can
    /// keep a region. Returns the previous region.
    pub fn set_source_region(
        &mut self,
        id: SourceId,
        region: Option<SourceRegion>,
    ) -> Result<Option<SourceRegion>, SceneError> {
        let index = self.source_index(id).ok_or(SceneError::UnknownSource(id))?;
        check::source_region(&self.sources[index].kind, region)?;
        Ok(std::mem::replace(&mut self.sources[index].region, region))
    }

    /// Replace every item of the PC canvas in the scene `scene`; returns
    /// the previous items. This is how items are added, removed, reordered,
    /// grouped and ungrouped.
    pub fn replace_items(
        &mut self,
        scene: SceneId,
        items: Vec<SceneItem>,
    ) -> Result<Vec<SceneItem>, SceneError> {
        let index = self
            .scene_index(scene)
            .ok_or(SceneError::UnknownScene(scene))?;
        self.commit(|candidate| {
            let target = Arc::make_mut(&mut candidate.scenes[index]);
            Ok(std::mem::replace(&mut target.items, items))
        })
    }

    /// Replace the Mobile canvas's own items in the scene `scene`, or make
    /// it follow the PC canvas with `None`; returns what it had (ADR-0419).
    pub fn replace_mobile_items(
        &mut self,
        scene: SceneId,
        items: Option<Vec<SceneItem>>,
    ) -> Result<Option<Vec<SceneItem>>, SceneError> {
        let index = self
            .scene_index(scene)
            .ok_or(SceneError::UnknownScene(scene))?;
        self.commit(|candidate| {
            let target = Arc::make_mut(&mut candidate.scenes[index]);
            Ok(std::mem::replace(&mut target.mobile_items, items))
        })
    }

    /// The item `id` of either canvas, once `check` accepted it.
    fn item_mut(
        &mut self,
        scene: SceneId,
        id: SceneItemId,
        check: impl FnOnce(&SceneItem) -> Result<(), SceneError>,
    ) -> Result<&mut SceneItem, SceneError> {
        let index = self
            .scene_index(scene)
            .ok_or(SceneError::UnknownScene(scene))?;
        let current = self.scenes[index]
            .item(id)
            .ok_or(SceneError::UnknownItem(id))?;
        check(current)?;
        let target = Arc::make_mut(&mut self.scenes[index]);
        find_mut(&mut target.items, id)
            .or_else(|| find_mut(target.mobile_items.as_deref_mut()?, id))
            .ok_or(SceneError::UnknownItem(id))
    }

    /// Name the item, or clear its name with `None`; returns the previous
    /// name.
    pub fn set_item_name(
        &mut self,
        scene: SceneId,
        item: SceneItemId,
        name: Option<&str>,
    ) -> Result<Option<String>, SceneError> {
        let name = name
            .map(check::normalize_name)
            .transpose()
            .map_err(SceneError::InvalidName)?;
        let target = self.item_mut(scene, item, |_| Ok(()))?;
        Ok(std::mem::replace(&mut target.name, name))
    }

    /// Show or hide the item; returns the previous value.
    pub fn set_item_visible(
        &mut self,
        scene: SceneId,
        item: SceneItemId,
        visible: bool,
    ) -> Result<bool, SceneError> {
        let target = self.item_mut(scene, item, |_| Ok(()))?;
        Ok(std::mem::replace(&mut target.visible, visible))
    }

    /// Lock or unlock the item; returns the previous value.
    pub fn set_item_locked(
        &mut self,
        scene: SceneId,
        item: SceneItemId,
        locked: bool,
    ) -> Result<bool, SceneError> {
        let target = self.item_mut(scene, item, |_| Ok(()))?;
        Ok(std::mem::replace(&mut target.locked, locked))
    }

    /// Replace the transform of the item; returns the previous one. The
    /// lock flag is not checked here: the application refuses user edits
    /// of locked items, while an undo must always apply.
    pub fn set_item_transform(
        &mut self,
        scene: SceneId,
        item: SceneItemId,
        transform: Transform,
    ) -> Result<Transform, SceneError> {
        let target = self.item_mut(scene, item, |current| {
            if current.is_group() {
                check::group_transform(&transform)
            } else {
                check::transform(&transform)
            }
        })?;
        Ok(std::mem::replace(&mut target.transform, transform))
    }

    /// Set how the item is mixed with the items under it; returns the
    /// previous mode. A group or a nested scene takes only Normal
    /// (ADR-0127).
    pub fn set_item_blend(
        &mut self,
        scene: SceneId,
        item: SceneItemId,
        blend: BlendMode,
    ) -> Result<BlendMode, SceneError> {
        let target = self.item_mut(scene, item, |current| {
            if blend == BlendMode::Normal || matches!(current.content, ItemContent::Source(_)) {
                Ok(())
            } else {
                Err(SceneError::InvalidEffect(EffectProblem::NotASource))
            }
        })?;
        Ok(std::mem::replace(&mut target.blend, blend))
    }

    /// Set how the item's source is sampled when it is drawn at another
    /// size; returns the previous filter. A group or a nested scene takes
    /// only Automatic (ADR-0293).
    pub fn set_item_scale_filter(
        &mut self,
        scene: SceneId,
        item: SceneItemId,
        filter: ScaleFilter,
    ) -> Result<ScaleFilter, SceneError> {
        let target = self.item_mut(scene, item, |current| {
            if filter == ScaleFilter::Automatic || matches!(current.content, ItemContent::Source(_))
            {
                Ok(())
            } else {
                Err(SceneError::InvalidEffect(EffectProblem::NotASource))
            }
        })?;
        Ok(std::mem::replace(&mut target.scale_filter, filter))
    }

    /// Fill what the item leaves empty of its canvas with its own picture,
    /// blurred, or no longer; returns what it was. A group or a nested
    /// scene takes no background (ADR-0446).
    pub fn set_item_blurred_background(
        &mut self,
        scene: SceneId,
        item: SceneItemId,
        blurred: bool,
    ) -> Result<bool, SceneError> {
        let target = self.item_mut(scene, item, |current| {
            if !blurred || matches!(current.content, ItemContent::Source(_)) {
                Ok(())
            } else {
                Err(SceneError::InvalidEffect(EffectProblem::NotASource))
            }
        })?;
        Ok(std::mem::replace(&mut target.blurred_background, blurred))
    }

    /// Set how much of the item shows, 0 to 1; returns the previous opacity.
    /// A group or a nested scene stays opaque (ADR-0458).
    pub fn set_item_opacity(
        &mut self,
        scene: SceneId,
        item: SceneItemId,
        opacity: f32,
    ) -> Result<f32, SceneError> {
        let target = self.item_mut(scene, item, |current| {
            check::opacity(opacity)?;
            if opacity >= 1.0 || matches!(current.content, ItemContent::Source(_)) {
                Ok(())
            } else {
                Err(SceneError::InvalidEffect(EffectProblem::NotASource))
            }
        })?;
        Ok(std::mem::replace(&mut target.opacity, opacity))
    }

    /// Set the timeline of the item, or take it away; returns the previous
    /// one (ADR-0463).
    pub fn set_item_timeline(
        &mut self,
        scene: SceneId,
        item: SceneItemId,
        line: Option<Timeline>,
    ) -> Result<Option<Timeline>, SceneError> {
        let target = self.item_mut(scene, item, |current| match &line {
            Some(line) => {
                timeline::check(line, &current.content).map_err(SceneError::InvalidTimeline)
            }
            None => Ok(()),
        })?;
        Ok(std::mem::replace(&mut target.timeline, line))
    }

    /// Replace the filter chain of the item, every filter switched on;
    /// returns the previous chain. A group or a nested scene takes only an
    /// empty chain (ADR-0127).
    pub fn set_item_filters(
        &mut self,
        scene: SceneId,
        item: SceneItemId,
        filters: Vec<SourceFilter>,
    ) -> Result<Vec<SourceFilter>, SceneError> {
        self.set_item_filter_chain(scene, item, filters, DisabledFilters::NONE)
            .map(|(filters, _)| filters)
    }

    /// Replace the filter chain of the item and which of its filters are
    /// switched off; returns the previous chain and switches, for undo. A
    /// group or a nested scene takes only an empty chain, and only filters
    /// of the chain can be switched off (ADR-0127, ADR-0144).
    pub fn set_item_filter_chain(
        &mut self,
        scene: SceneId,
        item: SceneItemId,
        filters: Vec<SourceFilter>,
        disabled: DisabledFilters,
    ) -> Result<(Vec<SourceFilter>, DisabledFilters), SceneError> {
        let target = self.item_mut(scene, item, |current| {
            if !disabled.fits(filters.len()) {
                Err(SceneError::InvalidEffect(EffectProblem::SwitchPastChain))
            } else if filters.is_empty() {
                Ok(())
            } else if matches!(current.content, ItemContent::Source(_)) {
                check::filters(&filters)
            } else {
                Err(SceneError::InvalidEffect(EffectProblem::NotASource))
            }
        })?;
        Ok((
            std::mem::replace(&mut target.filters, filters),
            std::mem::replace(&mut target.disabled_filters, disabled),
        ))
    }
}

fn find_mut(items: &mut [SceneItem], id: SceneItemId) -> Option<&mut SceneItem> {
    for item in items {
        if item.id == id {
            return Some(item);
        }
        if let ItemContent::Group(members) = &mut item.content {
            if let Some(member) = members.iter_mut().find(|member| member.id == id) {
                return Some(member);
            }
        }
    }
    None
}

#[cfg(test)]
mod region_tests;
#[cfg(test)]
mod tests;
