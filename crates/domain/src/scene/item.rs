//! Scenes and the items they place (ADR-0026).

use crate::ids::{SceneId, SceneItemId, SourceId};

use super::effects::{BlendMode, DisabledFilters, SourceFilter};
use super::scale_filter::ScaleFilter;
use super::transform::Transform;

/// What an item shows.
#[derive(Debug, Clone, PartialEq)]
pub enum ItemContent {
    /// A source of the collection.
    Source(SourceId),
    /// Another scene of the collection, drawn as a canvas-sized layer.
    Scene(SceneId),
    /// A group of items, back to front. A group belongs to its scene and
    /// cannot contain a group; reuse across scenes goes through nested
    /// scenes.
    Group(Vec<SceneItem>),
}

/// One placement of a source, a nested scene or a group in a scene.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneItem {
    /// Identifier, unique among the sources, scenes and items of a
    /// collection.
    pub id: SceneItemId,
    /// Name given by the user; `None` shows the name of the source or
    /// scene. Same rules as other names when set.
    pub name: Option<String>,
    /// What the item shows.
    pub content: ItemContent,
    /// Where and how it is drawn in its parent.
    pub transform: Transform,
    /// Whether it is drawn. A hidden group hides its members.
    pub visible: bool,
    /// Whether the user locked its transform.
    pub locked: bool,
    /// How it is mixed with the items under it; Normal for groups and
    /// nested scenes (ADR-0127).
    pub blend: BlendMode,
    /// Filters applied to its source before it is drawn, in order; empty
    /// for groups and nested scenes (ADR-0127).
    pub filters: Vec<SourceFilter>,
    /// Which of `filters` are switched off; only filters of the chain can
    /// be (ADR-0144).
    pub disabled_filters: DisabledFilters,
    /// How its source is sampled when it is drawn at another size;
    /// Automatic for groups and nested scenes (ADR-0293).
    pub scale_filter: ScaleFilter,
}

impl SceneItem {
    /// A visible, unlocked, unnamed item with the identity transform,
    /// blended Normal, unfiltered and scaled by the automatic filter.
    #[must_use]
    pub fn new(id: SceneItemId, content: ItemContent) -> Self {
        Self {
            id,
            name: None,
            content,
            transform: Transform::IDENTITY,
            visible: true,
            locked: false,
            blend: BlendMode::Normal,
            filters: Vec::new(),
            disabled_filters: DisabledFilters::NONE,
            scale_filter: ScaleFilter::Automatic,
        }
    }

    /// The filters of the chain that are switched on, in order.
    pub fn enabled_filters(&self) -> impl Iterator<Item = &SourceFilter> {
        self.filters
            .iter()
            .enumerate()
            .filter(|(index, _)| !self.disabled_filters.contains(*index))
            .map(|(_, filter)| filter)
    }

    /// Whether the item is a group.
    #[must_use]
    pub const fn is_group(&self) -> bool {
        matches!(self.content, ItemContent::Group(_))
    }

    /// The members of a group; empty for other items.
    #[must_use]
    pub fn members(&self) -> &[SceneItem] {
        match &self.content {
            ItemContent::Group(members) => members,
            ItemContent::Source(_) | ItemContent::Scene(_) => &[],
        }
    }
}

/// Where an item sits in its scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ItemLocation {
    /// The group holding the item, or `None` at the root of the scene.
    pub group: Option<SceneItemId>,
    /// Index in that list, back to front.
    pub index: usize,
}

/// An ordered set of items composed onto a canvas.
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    /// Identifier, unique among the sources, scenes and items of a
    /// collection.
    pub id: SceneId,
    /// Name shown to the user: trimmed, 1 to 100 characters, no control
    /// characters.
    pub name: String,
    /// Items in draw order: the first is at the back.
    pub items: Vec<SceneItem>,
}

impl Scene {
    /// An empty scene. The name is checked when the scene enters a
    /// collection.
    #[must_use]
    pub fn new(id: SceneId, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            items: Vec::new(),
        }
    }

    /// The item `id`, at the root or inside a group.
    #[must_use]
    pub fn item(&self, id: SceneItemId) -> Option<&SceneItem> {
        find(&self.items, id)
    }

    /// Where the item `id` sits.
    #[must_use]
    pub fn locate(&self, id: SceneItemId) -> Option<ItemLocation> {
        locate(&self.items, id)
    }

    /// Every item, members of groups included, each group before its
    /// members.
    pub fn walk(&self) -> impl Iterator<Item = &SceneItem> + '_ {
        walk(&self.items)
    }

    /// Number of items, members of groups included.
    #[must_use]
    pub fn item_count(&self) -> usize {
        self.walk().count()
    }

    /// The scenes this scene places directly, in draw order, with
    /// repetitions.
    pub fn nested_scenes(&self) -> impl Iterator<Item = SceneId> + '_ {
        self.walk().filter_map(|item| match item.content {
            ItemContent::Scene(id) => Some(id),
            ItemContent::Source(_) | ItemContent::Group(_) => None,
        })
    }

    /// The sources this scene places directly, in draw order, with
    /// repetitions.
    pub fn placed_sources(&self) -> impl Iterator<Item = SourceId> + '_ {
        self.walk().filter_map(|item| match item.content {
            ItemContent::Source(id) => Some(id),
            ItemContent::Scene(_) | ItemContent::Group(_) => None,
        })
    }
}

/// The item `id` in `items` or in their groups.
#[must_use]
pub fn find(items: &[SceneItem], id: SceneItemId) -> Option<&SceneItem> {
    walk(items).find(|item| item.id == id)
}

/// Where the item `id` sits in `items`.
#[must_use]
pub fn locate(items: &[SceneItem], id: SceneItemId) -> Option<ItemLocation> {
    for (index, item) in items.iter().enumerate() {
        if item.id == id {
            return Some(ItemLocation { group: None, index });
        }
        if let Some(index) = item.members().iter().position(|member| member.id == id) {
            return Some(ItemLocation {
                group: Some(item.id),
                index,
            });
        }
    }
    None
}

/// Every item of `items`, members of groups included, each group before
/// its members.
pub fn walk(items: &[SceneItem]) -> impl Iterator<Item = &SceneItem> + '_ {
    items
        .iter()
        .flat_map(|item| std::iter::once(item).chain(item.members().iter()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source_item(id: u64, source: u64) -> SceneItem {
        SceneItem::new(
            SceneItemId::from_raw(id),
            ItemContent::Source(SourceId::from_raw(source)),
        )
    }

    #[test]
    fn walk_find_and_locate_see_group_members() {
        let mut scene = Scene::new(SceneId::from_raw(1), "Main");
        scene.items = vec![
            source_item(10, 100),
            SceneItem::new(
                SceneItemId::from_raw(11),
                ItemContent::Group(vec![source_item(12, 100), source_item(13, 101)]),
            ),
            SceneItem::new(
                SceneItemId::from_raw(14),
                ItemContent::Scene(SceneId::from_raw(2)),
            ),
        ];
        let order: Vec<u64> = scene.walk().map(|item| item.id.get()).collect();
        assert_eq!(order, [10, 11, 12, 13, 14]);
        assert_eq!(scene.item_count(), 5);
        assert_eq!(
            scene.locate(SceneItemId::from_raw(13)),
            Some(ItemLocation {
                group: Some(SceneItemId::from_raw(11)),
                index: 1
            })
        );
        assert_eq!(
            scene.locate(SceneItemId::from_raw(14)),
            Some(ItemLocation {
                group: None,
                index: 2
            })
        );
        assert!(scene.item(SceneItemId::from_raw(12)).is_some());
        assert!(scene.item(SceneItemId::from_raw(99)).is_none());
        assert_eq!(
            scene.nested_scenes().collect::<Vec<_>>(),
            [SceneId::from_raw(2)]
        );
        assert_eq!(
            scene
                .placed_sources()
                .map(SourceId::get)
                .collect::<Vec<_>>(),
            [100, 100, 101]
        );
    }
}
