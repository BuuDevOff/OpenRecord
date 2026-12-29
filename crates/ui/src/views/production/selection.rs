//! The items selected for arranging, shared by the Sources lists, the
//! preview stage and the editors: one selection at a time, and the canvas
//! it is on (ADR-0419).
//!
//! An item is named by its canvas and its identifier, an [`ItemOn`]. The
//! identifier alone is not enough: while the Mobile canvas follows the PC
//! one, both show the same items under the same identifiers.
//!
//! [`ScenesRail`](super::scenes::ScenesRail) owns the selection. A view of
//! one canvas reads what is selected there with
//! [`selected_on`](super::scenes::ScenesRail::selected_on), empty while the
//! selection is on the other canvas, and the scene it edits with
//! [`scene_id_on`](super::scenes::ScenesRail::scene_id_on); it selects with
//! `select_from_canvas`, `toggle_from_canvas` and `clear_from_canvas`.
//!
//! The first edit of a Mobile canvas that follows gives its items other
//! identifiers. The rail moves the selection, the folded groups, the open
//! menu, field and question to them as soon as it reads the scenes again
//! ([`ScenesRail::sync`](super::scenes::ScenesRail::sync), which a view can
//! call right after its own edit); a drag goes on with the identifiers the
//! intent returned. When the edit is undone they get the PC identifiers back,
//! and what the Mobile list alone had is dropped.

use std::collections::HashMap;

use openrecord_domain::ids::SceneItemId;
use openrecord_domain::scene::{find, SceneItem};
use openrecord_domain::studio::StudioCanvas;

/// An item, on the canvas that shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ItemOn {
    /// The canvas.
    pub canvas: StudioCanvas,
    /// The item, as that canvas shows it now.
    pub id: SceneItemId,
}

impl ItemOn {
    /// `id` on `canvas`.
    pub const fn new(canvas: StudioCanvas, id: SceneItemId) -> Self {
        Self { canvas, id }
    }

    /// `id` on the PC canvas.
    #[cfg(test)]
    pub const fn pc(id: SceneItemId) -> Self {
        Self::new(StudioCanvas::Pc, id)
    }
}

/// The items selected on one canvas, and the row the keyboard is on. UI
/// state only: never saved, never in the history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    canvas: StudioCanvas,
    items: Vec<SceneItemId>,
    /// The row the keyboard is on.
    cursor: Option<SceneItemId>,
    /// Where Shift extends the selection from.
    anchor: Option<SceneItemId>,
}

impl Default for Selection {
    fn default() -> Self {
        Self {
            canvas: StudioCanvas::Pc,
            items: Vec::new(),
            cursor: None,
            anchor: None,
        }
    }
}

impl Selection {
    /// The canvas the selection is on, or was on last.
    pub fn canvas(&self) -> StudioCanvas {
        self.canvas
    }

    /// The selected items, in the order they were selected.
    pub fn items(&self) -> &[SceneItemId] {
        &self.items
    }

    /// The items selected on `canvas`: none while the selection is on the
    /// other one.
    pub fn items_on(&self, canvas: StudioCanvas) -> &[SceneItemId] {
        if self.canvas == canvas {
            &self.items
        } else {
            &[]
        }
    }

    /// The row of the list of `canvas` the keyboard is on.
    pub fn cursor_on(&self, canvas: StudioCanvas) -> Option<SceneItemId> {
        self.cursor.filter(|_| self.canvas == canvas)
    }

    /// The item the keyboard is on: the cursor if selected, else the first
    /// selected item.
    pub fn current(&self) -> Option<ItemOn> {
        self.cursor
            .filter(|cursor| self.items.contains(cursor))
            .or_else(|| self.items.first().copied())
            .map(|id| ItemOn::new(self.canvas, id))
    }

    /// Whether `item` is selected.
    pub fn contains(&self, item: ItemOn) -> bool {
        self.items_on(item.canvas).contains(&item.id)
    }

    /// Start on `canvas`: what is selected on the other one is let go.
    fn start_on(&mut self, canvas: StudioCanvas) {
        if self.canvas != canvas {
            self.clear();
            self.canvas = canvas;
        }
    }

    /// Select `item` alone.
    pub fn select_only(&mut self, item: ItemOn) {
        self.canvas = item.canvas;
        self.items = vec![item.id];
        self.cursor = Some(item.id);
        self.anchor = Some(item.id);
    }

    /// Add `item` to the selection, or take it out (Ctrl or Cmd click). An
    /// item of the other canvas starts a new selection there.
    pub fn toggle(&mut self, item: ItemOn) {
        self.start_on(item.canvas);
        if let Some(index) = self.items.iter().position(|id| *id == item.id) {
            self.items.remove(index);
        } else {
            self.items.push(item.id);
        }
        self.cursor = Some(item.id);
        self.anchor = Some(item.id);
    }

    /// Select every row from the anchor (the last row picked without
    /// Shift) to `item` in `order`, the rows of its list as shown, and move
    /// the cursor to it (Shift click, Shift+Up and Shift+Down). Without an
    /// anchor in that list, selects `item` alone.
    pub fn extend_to(&mut self, item: ItemOn, order: &[SceneItemId]) {
        self.start_on(item.canvas);
        let from = self
            .anchor
            .and_then(|anchor| order.iter().position(|row| *row == anchor));
        let to = order.iter().position(|row| *row == item.id);
        let (Some(from), Some(to)) = (from, to) else {
            self.select_only(item);
            return;
        };
        let (low, high) = if from <= to { (from, to) } else { (to, from) };
        self.items = order[low..=high].to_vec();
        self.cursor = Some(item.id);
    }

    /// Select nothing.
    pub fn clear(&mut self) {
        self.items.clear();
        self.cursor = None;
        self.anchor = None;
    }

    /// Select nothing, on `canvas`: the keys that need no item act there.
    pub fn clear_on(&mut self, canvas: StudioCanvas) {
        self.clear();
        self.canvas = canvas;
    }

    /// Go on with the identifiers `copied` gives the items of the Mobile
    /// canvas, which just got a list of its own or follows again.
    pub fn adopt(&mut self, copied: &HashMap<SceneItemId, SceneItemId>) {
        if self.canvas != StudioCanvas::Mobile {
            return;
        }
        let new = |id: &mut SceneItemId| {
            if let Some(copy) = copied.get(id) {
                *id = *copy;
            }
        };
        self.items.iter_mut().for_each(new);
        self.cursor.iter_mut().for_each(new);
        self.anchor.iter_mut().for_each(new);
    }

    /// Forget items that `shown`, what the canvas of the selection shows
    /// now, no longer holds (after an undo, say). Returns whether anything
    /// changed.
    pub fn prune(&mut self, shown: Option<&[SceneItem]>) -> bool {
        let before = self.clone();
        match shown {
            Some(shown) => {
                let gone = |id: SceneItemId| find(shown, id).is_none();
                self.items.retain(|id| !gone(*id));
                if self.cursor.is_some_and(gone) {
                    self.cursor = self.items.last().copied();
                }
                if self.anchor.is_some_and(gone) {
                    self.anchor = self.cursor;
                }
            }
            None => self.clear(),
        }
        *self != before
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::ids::SourceId;
    use openrecord_domain::scene::ItemContent;

    use super::*;

    const PC: StudioCanvas = StudioCanvas::Pc;
    const MOBILE: StudioCanvas = StudioCanvas::Mobile;

    fn id(raw: u64) -> SceneItemId {
        SceneItemId::from_raw(raw)
    }

    fn mobile(raw: u64) -> ItemOn {
        ItemOn::new(MOBILE, id(raw))
    }

    #[test]
    fn selection_picks_toggles_and_extends_in_one_list() {
        let order = [id(5), id(4), id(3), id(2)];
        let pc = |raw| ItemOn::pc(id(raw));
        let mut selection = Selection::default();
        selection.select_only(pc(4));
        selection.toggle(pc(2));
        assert_eq!(selection.items(), [id(4), id(2)]);
        selection.toggle(pc(4));
        assert_eq!(selection.items(), [id(2)]);
        assert_eq!(selection.cursor_on(PC), Some(id(4)));
        assert_eq!(selection.current(), Some(pc(2)), "the cursor is not in it");

        selection.select_only(pc(4));
        selection.extend_to(pc(2), &order);
        assert_eq!(selection.items(), [id(4), id(3), id(2)]);
        assert_eq!(selection.cursor_on(PC), Some(id(2)));
        // The range is measured from the last row picked without Shift.
        selection.extend_to(pc(5), &order);
        assert_eq!(selection.items(), [id(5), id(4)]);
        assert_eq!(selection.cursor_on(PC), Some(id(5)));

        // Without a cursor, Shift click selects one row.
        let mut fresh = Selection::default();
        fresh.extend_to(pc(3), &order);
        assert_eq!(fresh.items(), [id(3)]);
    }

    #[test]
    fn the_selection_is_on_one_canvas_at_a_time() {
        let order = [id(3), id(2), id(1)];
        let mut selection = Selection::default();
        selection.select_only(ItemOn::pc(id(1)));
        assert_eq!(selection.items_on(PC), [id(1)]);
        assert_eq!(selection.items_on(MOBILE), []);

        // The same identifiers on the other canvas are other items.
        assert!(!selection.contains(mobile(1)));
        selection.toggle(mobile(1));
        assert_eq!(selection.canvas(), MOBILE);
        assert_eq!(selection.items_on(PC), []);
        assert_eq!(selection.cursor_on(PC), None);
        assert_eq!(selection.items_on(MOBILE), [id(1)]);

        // A range never starts in the other list.
        selection.extend_to(ItemOn::pc(id(3)), &order);
        assert_eq!(selection.items_on(PC), [id(3)]);
        assert_eq!(selection.items_on(MOBILE), []);
    }

    #[test]
    fn the_selection_follows_new_identifiers_and_forgets_what_is_gone() {
        let item = |raw| SceneItem::new(id(raw), ItemContent::Source(SourceId::from_raw(1)));
        let copied = HashMap::from([(id(1), id(11)), (id(2), id(12))]);
        let mut selection = Selection::default();
        selection.select_only(mobile(1));
        selection.toggle(mobile(2));
        selection.adopt(&copied);
        assert_eq!(selection.items_on(MOBILE), [id(11), id(12)]);
        assert_eq!(selection.current(), Some(mobile(12)));

        assert!(selection.prune(Some(&[item(11)])));
        assert_eq!(selection.items(), [id(11)]);
        assert_eq!(selection.cursor_on(MOBILE), Some(id(11)));
        assert!(!selection.prune(Some(&[item(11)])));
        assert!(selection.prune(None));
        assert_eq!(selection.items(), []);

        // On the PC canvas nothing gets another identifier.
        let mut pc = Selection::default();
        pc.select_only(ItemOn::pc(id(1)));
        pc.adopt(&copied);
        assert_eq!(pc.items_on(PC), [id(1)]);
    }
}
