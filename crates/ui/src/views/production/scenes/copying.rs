//! Copy and Paste in the menus of the scenes rail: a source, several of
//! them or a group placed in another scene, and the filters of a source
//! given to others.
//!
//! What was copied is remembered by its identifiers, for as long as the
//! collection it is in stays open, and read when it is pasted: a source
//! changed in between is pasted as it is then, and one removed says so
//! instead. The system clipboard is not used: a source is no text.

use gpui::Context;
use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::scene::ItemContent;
use openrecord_domain::studio::StudioCanvas;

use super::menus::{entry, entry_unless, Command, MenuLine};
use super::model::item_name;
use super::{Pane, ScenesRail};
use crate::locale::{say, say_with, Key};
use crate::views::production::selection::ItemOn;

/// Where something was copied: a scene, and the collection it is in
/// ([`openrecord_application::services::scene::SceneService::opened`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Place {
    opened: u64,
    scene: SceneId,
}

/// What the rail copied last.
#[derive(Debug, Clone, Default)]
pub(super) struct Copied {
    items: Option<(Place, Vec<SceneItemId>)>,
    filters: Option<(Place, SceneItemId)>,
}

impl ScenesRail {
    /// The scene the list of `canvas` shows, in the collection open now.
    fn place(&self, canvas: StudioCanvas) -> Option<Place> {
        self.scene_id_on(canvas).map(|scene| Place {
            opened: self.service().opened(),
            scene,
        })
    }

    /// The items copied, while their collection is open.
    fn copied_items(&self) -> Option<(SceneId, &[SceneItemId])> {
        let (place, items) = self.copied.items.as_ref()?;
        (place.opened == self.service().opened()).then_some((place.scene, items.as_slice()))
    }

    /// The item whose filters were copied, while its collection is open.
    fn copied_filters(&self) -> Option<(SceneId, SceneItemId)> {
        let (place, item) = self.copied.filters?;
        (place.opened == self.service().opened()).then_some((place.scene, item))
    }

    /// The entry that pastes the copied items on `canvas` of `scene`, once
    /// some are.
    pub(super) fn paste_line(&self, scene: SceneId, canvas: StudioCanvas) -> Option<MenuLine> {
        let (from, items) = self.copied_items()?;
        let mut found = items
            .iter()
            .filter_map(|item| self.snapshot.item(from, *item))
            .peekable();
        let name = found
            .peek()
            .map_or_default(|item| item_name(&self.snapshot, item));
        let gone = found.count() != items.len();
        let label = if gone {
            say(Key::RailPasteNothing).to_owned()
        } else if items.len() == 1 {
            say_with(Key::RailPaste, &[("name", &name)])
        } else {
            say_with(Key::RailPasteItems, &[("count", &items.len().to_string())])
        };
        Some(entry_unless(
            label,
            &[],
            Command::PasteItems(scene, canvas),
            gone.then(|| say(Key::RailCopiedGone).to_owned()),
        ))
    }

    /// The copy entries of the menu of `item`: the selection it is in, and
    /// for a source its filters, and those copied before.
    pub(super) fn copy_lines(&self, item: ItemOn) -> Vec<MenuLine> {
        let Some(found) = self.item_on(item) else {
            return Vec::new();
        };
        let selected = self.selected_on(item.canvas);
        let copy = if selected.len() > 1 && selected.contains(&item.id) {
            say_with(
                Key::RailCopyItems,
                &[("count", &selected.len().to_string())],
            )
        } else {
            say(Key::RailCopy).to_owned()
        };
        let mut lines = vec![
            MenuLine::Separator,
            entry(copy, &[], Command::CopyItems(item)),
        ];
        if !matches!(found.content, ItemContent::Source(_)) {
            return lines;
        }
        lines.push(entry_unless(
            say(Key::RailCopyFilters),
            &[],
            Command::CopyFilters(item),
            found
                .filters
                .is_empty()
                .then(|| say(Key::RailNoFilters).to_owned()),
        ));
        if let Some((from, copied)) = self.copied_filters() {
            let source = self.snapshot.item(from, copied);
            let label = source.map_or_else(
                || say(Key::RailPasteFiltersGone).to_owned(),
                |source| {
                    let name = item_name(&self.snapshot, source);
                    say_with(Key::RailPasteFilters, &[("name", &name)])
                },
            );
            lines.push(entry_unless(
                label,
                &[],
                Command::PasteFilters(item),
                source
                    .is_none()
                    .then(|| say(Key::RailCopiedGone).to_owned()),
            ));
        }
        lines
    }

    /// `item` and, when it is one of several selected, the others.
    pub(super) fn with_selection(&self, item: ItemOn) -> Vec<SceneItemId> {
        let selected = self.selected_on(item.canvas);
        if selected.contains(&item.id) {
            selected.to_vec()
        } else {
            vec![item.id]
        }
    }

    /// Remember `item`, with the selection it is in, for a paste.
    pub(super) fn copy_items(&mut self, item: ItemOn, cx: &mut Context<'_, Self>) {
        let items = self.with_selection(item);
        self.copied.items = self.place(item.canvas).map(|place| (place, items));
        self.told = Some((Pane::Sources, say(Key::RailCopied).into()));
        cx.notify();
    }

    /// Remember the filters of `item` for a paste.
    pub(super) fn copy_filters(&mut self, item: ItemOn, cx: &mut Context<'_, Self>) {
        self.copied.filters = self.place(item.canvas).map(|place| (place, item.id));
        self.told = Some((Pane::Sources, say(Key::RailCopiedFilters).into()));
        cx.notify();
    }

    /// Place what was copied in front of everything on `canvas` of `scene`,
    /// and select it when that is the scene its list shows.
    pub(super) fn paste_items(
        &mut self,
        scene: SceneId,
        canvas: StudioCanvas,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((from, items)) = self.copied_items() else {
            return;
        };
        let items = items.to_vec();
        let shown = self.scene_id_on(canvas) == Some(scene);
        self.pane = if shown { Pane::Sources } else { Pane::Scenes };
        let result = self.service().paste_items_on(from, &items, scene, canvas);
        let Some(copies) = self.apply(result, cx) else {
            return;
        };
        if shown {
            self.selection.clear();
            for copy in copies {
                self.selection.toggle(ItemOn::new(canvas, copy));
            }
        } else if let Some(scene) = self.snapshot.scene(scene) {
            let said = say_with(Key::RailPasted, &[("scene", &scene.name)]);
            self.told = Some((Pane::Scenes, said.into()));
        }
    }

    /// Give `item`, with the sources of the selection it is in, the
    /// filters copied, in place of their own.
    pub(super) fn paste_filters(&mut self, item: ItemOn, cx: &mut Context<'_, Self>) {
        let (Some(from), Some(scene)) = (self.copied_filters(), self.scene_id_on(item.canvas))
        else {
            return;
        };
        let sources: Vec<SceneItemId> = self
            .with_selection(item)
            .into_iter()
            .filter(|item| {
                self.snapshot
                    .item(scene, *item)
                    .is_some_and(|item| matches!(item.content, ItemContent::Source(_)))
            })
            .collect();
        self.pane = Pane::Sources;
        let result = self.service().copy_filters(from, scene, &sources);
        self.apply(result, cx);
    }
}
