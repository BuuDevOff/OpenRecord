//! Scenes and the items they place (ADR-0026).
//!
//! A scene has the items of the PC canvas and, once something was arranged
//! on the Mobile canvas, a list of its own for that one (ADR-0419). An
//! identifier is in one of the two lists only, so [`Scene::item`],
//! [`Scene::locate`] and [`Scene::walk`] cover both; [`Scene::items_on`]
//! gives what one canvas shows.

use crate::ids::{SceneId, SceneItemId, SourceId};
use crate::studio::StudioCanvas;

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
    /// Whether what the item leaves empty of its canvas is filled with its
    /// own picture, continued past its edges and blurred; never for groups
    /// and nested scenes (ADR-0446).
    pub blurred_background: bool,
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
            blurred_background: false,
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
    /// Items of the PC canvas in draw order: the first is at the back.
    pub items: Vec<SceneItem>,
    /// Items of the Mobile canvas's own list, in draw order. `None` while
    /// that canvas follows the PC one and shows `items`; an empty list
    /// shows nothing there (ADR-0419).
    pub mobile_items: Option<Vec<SceneItem>>,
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
            mobile_items: None,
        }
    }

    /// The items `canvas` shows, in draw order: on the Mobile canvas its
    /// own, or the PC canvas's while it follows them.
    #[must_use]
    pub fn items_on(&self, canvas: StudioCanvas) -> &[SceneItem] {
        match (canvas, &self.mobile_items) {
            (StudioCanvas::Mobile, Some(own)) => own,
            (StudioCanvas::Mobile, None) | (StudioCanvas::Pc, _) => &self.items,
        }
    }

    /// Whether the Mobile canvas has items of its own, even none, instead
    /// of following the PC canvas.
    #[must_use]
    pub const fn has_own_mobile_items(&self) -> bool {
        self.mobile_items.is_some()
    }

    /// The items of `canvas` that show what `item`, of either list, shows:
    /// the same source or scene, or for a group what its members show. A
    /// group all of whose members are among them stands for them.
    #[must_use]
    pub fn counterparts(&self, canvas: StudioCanvas, item: &SceneItem) -> Vec<SceneItemId> {
        let shows = |other: &SceneItem| {
            !other.is_group()
                && walk(std::slice::from_ref(item)).any(|shown| shown.content == other.content)
        };
        let mut found = Vec::new();
        for other in self.items_on(canvas) {
            let members = other.members();
            let whole = !members.is_empty() && members.iter().all(shows);
            if other.id == item.id || whole || shows(other) {
                found.push(other.id);
            } else {
                found.extend(members.iter().filter(|m| shows(m)).map(|m| m.id));
            }
        }
        found
    }

    /// Whether `canvas` shows all that `item`, of either list, shows
    /// ([`Scene::counterparts`]), whatever the place and the order. An empty
    /// group is shown on its own canvas only.
    #[must_use]
    pub fn is_shown_on(&self, canvas: StudioCanvas, item: &SceneItem) -> bool {
        let there = self.items_on(canvas);
        let mut shown = walk(std::slice::from_ref(item))
            .filter(|shown| !shown.is_group())
            .peekable();
        find(there, item.id).is_some()
            || (shown.peek().is_some()
                && shown.all(|shown| walk(there).any(|other| other.content == shown.content)))
    }

    /// The canvas whose list holds the item `id`. While the Mobile canvas
    /// follows, every item is of the PC canvas.
    #[must_use]
    pub fn canvas_of(&self, id: SceneItemId) -> Option<StudioCanvas> {
        if find(&self.items, id).is_some() {
            Some(StudioCanvas::Pc)
        } else {
            find(self.own_mobile_items(), id).map(|_| StudioCanvas::Mobile)
        }
    }

    /// The Mobile canvas's own items, none while it follows.
    fn own_mobile_items(&self) -> &[SceneItem] {
        self.mobile_items.as_deref().unwrap_or_default()
    }

    /// The item `id` of either canvas, at the root or inside a group.
    #[must_use]
    pub fn item(&self, id: SceneItemId) -> Option<&SceneItem> {
        self.walk().find(|item| item.id == id)
    }

    /// Where the item `id` sits in the list that holds it. Two places can
    /// be compared only when [`Scene::canvas_of`] is the same for both.
    #[must_use]
    pub fn locate(&self, id: SceneItemId) -> Option<ItemLocation> {
        locate(&self.items, id).or_else(|| locate(self.own_mobile_items(), id))
    }

    /// Every item of both canvases, the PC canvas's first, members of
    /// groups included, each group before its members. An item the Mobile
    /// canvas shows because it follows is listed once.
    pub fn walk(&self) -> impl Iterator<Item = &SceneItem> + '_ {
        walk(&self.items).chain(walk(self.own_mobile_items()))
    }

    /// Number of items of both canvases, members of groups included.
    #[must_use]
    pub fn item_count(&self) -> usize {
        self.walk().count()
    }

    /// The scenes this scene places directly on either canvas, in draw
    /// order, with repetitions.
    pub fn nested_scenes(&self) -> impl Iterator<Item = SceneId> + '_ {
        self.walk().filter_map(|item| match item.content {
            ItemContent::Scene(id) => Some(id),
            ItemContent::Source(_) | ItemContent::Group(_) => None,
        })
    }

    /// The sources this scene places directly on either canvas, in draw
    /// order, with repetitions.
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

    #[test]
    fn a_scene_tells_what_each_canvas_shows() {
        let id = SceneItemId::from_raw;
        let ids =
            |items: &[SceneItem]| -> Vec<u64> { walk(items).map(|item| item.id.get()).collect() };
        let mut scene = Scene::new(SceneId::from_raw(1), "Main");
        scene.items = vec![source_item(10, 100)];
        // Following: the same items, listed once.
        assert!(!scene.has_own_mobile_items());
        assert_eq!(ids(scene.items_on(StudioCanvas::Pc)), [10]);
        assert_eq!(ids(scene.items_on(StudioCanvas::Mobile)), [10]);
        assert_eq!(scene.canvas_of(id(10)), Some(StudioCanvas::Pc));
        assert_eq!(scene.item_count(), 1);

        scene.mobile_items = Some(vec![SceneItem::new(
            id(20),
            ItemContent::Group(vec![source_item(21, 101)]),
        )]);
        assert!(scene.has_own_mobile_items());
        assert_eq!(ids(scene.items_on(StudioCanvas::Pc)), [10]);
        assert_eq!(ids(scene.items_on(StudioCanvas::Mobile)), [20, 21]);
        assert_eq!(scene.canvas_of(id(21)), Some(StudioCanvas::Mobile));
        assert_eq!(scene.canvas_of(id(99)), None);
        assert!(scene.item(id(21)).is_some());
        assert_eq!(
            scene.locate(id(21)),
            Some(ItemLocation {
                group: Some(id(20)),
                index: 0
            })
        );
        assert_eq!(scene.item_count(), 3);
        assert_eq!(
            scene
                .placed_sources()
                .map(SourceId::get)
                .collect::<Vec<_>>(),
            [100, 101]
        );

        // An empty list of its own is not the same as following.
        scene.mobile_items = Some(Vec::new());
        assert!(scene.has_own_mobile_items());
        assert_eq!(ids(scene.items_on(StudioCanvas::Mobile)), [0_u64; 0]);
    }

    #[test]
    fn a_scene_finds_what_the_other_canvas_shows_too() {
        let id = SceneItemId::from_raw;
        let (pc, mobile) = (StudioCanvas::Pc, StudioCanvas::Mobile);
        let group = |group, members| SceneItem::new(id(group), ItemContent::Group(members));
        let mut scene = Scene::new(SceneId::from_raw(1), "Main");
        scene.items = vec![
            source_item(10, 100),
            group(11, vec![source_item(12, 101), source_item(13, 102)]),
            group(14, Vec::new()),
        ];
        // Following, every item is on both, the empty group too.
        for item in &scene.items {
            assert!(scene.is_shown_on(mobile, item));
            assert_eq!(scene.counterparts(mobile, item), [item.id]);
        }

        scene.mobile_items = Some(vec![
            group(20, vec![source_item(21, 101)]),
            source_item(22, 102),
            group(23, vec![source_item(24, 100), source_item(25, 103)]),
        ]);
        let on = |raw| scene.item(id(raw)).expect("an item");
        assert!(scene.is_shown_on(mobile, on(10)));
        assert_eq!(scene.counterparts(mobile, on(10)), [id(24)]);
        assert!(scene.is_shown_on(mobile, on(11)), "both members are there");
        assert_eq!(scene.counterparts(mobile, on(11)), [id(20), id(22)]);
        assert!(!scene.is_shown_on(mobile, on(14)), "an empty group");
        assert!(!scene.is_shown_on(pc, on(25)));
        assert_eq!(scene.counterparts(pc, on(25)), []);
        assert!(!scene.is_shown_on(pc, on(23)), "one of its members only");
        assert_eq!(scene.counterparts(pc, on(23)), [id(10)]);
    }
}
