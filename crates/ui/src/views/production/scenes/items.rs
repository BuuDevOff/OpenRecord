//! What the rail does to items: select, add, order, group, put on a
//! canvas or take off it. Each acts on the list of the item's canvas alone
//! (ADR-0419); while the Mobile canvas follows the PC one, what is done to
//! the PC items shows on both.

use gpui::{ClickEvent, Context};
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::scene::find;
use openrecord_domain::source::SourceKindTag;
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};

use super::menus::Command;
use super::model::{self, item_drop, item_step};
use super::{GoesOnInRail, Pane, ScenesRail};
use crate::views::production::selection::ItemOn;

impl ScenesRail {
    pub(super) fn click_item(
        &mut self,
        item: ItemOn,
        event: &ClickEvent,
        cx: &mut Context<'_, Self>,
    ) {
        self.pane = Pane::Sources;
        let modifiers = event.modifiers();
        if modifiers.secondary(cx) {
            self.selection.toggle(item);
        } else if modifiers.shift {
            let order = self.item_order(item.canvas);
            self.selection.extend_to(item, &order);
        } else {
            self.selection.select_only(item);
        }
        cx.notify();
    }

    // ----- From the canvases of the stage (ADR-0029) -----

    /// A press on a canvas picked `item`: select it alone, unless it is
    /// selected already, and show it in the list of that canvas.
    pub fn select_from_canvas(&mut self, item: ItemOn, cx: &mut Context<'_, Self>) {
        self.pane = Pane::Sources;
        if !self.selection.contains(item) {
            self.selection.select_only(item);
        }
        self.reveal(item);
        cx.notify();
    }

    /// A press on a canvas with the add-to-selection modifier picked
    /// `item`: add it to the selection, or take it out.
    pub fn toggle_from_canvas(&mut self, item: ItemOn, cx: &mut Context<'_, Self>) {
        self.pane = Pane::Sources;
        self.selection.toggle(item);
        self.reveal(item);
        cx.notify();
    }

    /// A press on an empty part of `canvas`: nothing is selected, and the
    /// keys act there.
    pub fn clear_from_canvas(&mut self, canvas: StudioCanvas, cx: &mut Context<'_, Self>) {
        if !self.selection.items().is_empty() || self.selection.canvas() != canvas {
            self.selection.clear_on(canvas);
            cx.notify();
        }
    }

    /// The Remove key on a canvas: ask before the selected items leave it,
    /// where the question is drawn.
    pub fn remove_from_canvas(&mut self, cx: &mut Context<'_, Self>) {
        if !self.selection.items().is_empty() {
            cx.emit(GoesOnInRail(Command::RemoveItems));
        }
    }

    /// Open the group holding `item`, so its row shows.
    fn reveal(&mut self, item: ItemOn) {
        let group = self
            .scene_on(item.canvas)
            .and_then(|scene| scene.locate(item.id))
            .and_then(|location| location.group);
        if let Some(group) = group {
            self.collapsed.remove(&ItemOn::new(item.canvas, group));
        }
    }

    /// The items as the list of `canvas` shows them.
    fn item_order(&self, canvas: StudioCanvas) -> Vec<SceneItemId> {
        self.rows_on(canvas)
            .unwrap_or_default()
            .into_iter()
            .map(|row| row.item)
            .collect()
    }

    /// The rows of the list of `canvas`; `None` without a scene.
    pub(super) fn rows_on(&self, canvas: StudioCanvas) -> Option<Vec<model::SourceRow>> {
        let scene = self.scene_on(canvas)?;
        Some(model::source_rows(
            &self.snapshot,
            scene,
            canvas,
            &self.collapsed,
            &self.selection,
        ))
    }

    /// The scene something added to `target` goes in, and the canvas it is
    /// selected on. Everywhere means both lists of the active scene.
    pub(super) fn host_of(&self, target: CanvasTarget) -> Option<(SceneId, StudioCanvas)> {
        let canvas = match target {
            CanvasTarget::Both => StudioCanvas::Pc,
            CanvasTarget::One(canvas) => canvas,
        };
        Some((self.scene_id_on(canvas)?, canvas))
    }

    pub(super) fn add_source(
        &mut self,
        target: CanvasTarget,
        tag: SourceKindTag,
        cx: &mut Context<'_, Self>,
    ) -> Option<ItemOn> {
        let (host, canvas) = self.host_of(target)?;
        self.pane = Pane::Sources;
        let kind = tag.default_kind();
        // Without a Mobile canvas, a scene is not given a list for one.
        let result = if self.has_two_lists() {
            self.service()
                .add_source_to(host, target, kind, None)
                .map(|(_, placed)| placed.pc.or(placed.mobile))
        } else {
            self.service()
                .add_source(host, kind, None)
                .map(|(_, item)| Some(item))
        };
        let item = ItemOn::new(canvas, self.apply(result, cx)??);
        self.selection.select_only(item);
        Some(item)
    }

    /// Place `source`, which the collection has already, once more in
    /// `target`, and select the new item. It is set up already, so nothing
    /// is asked.
    pub(super) fn place_source(
        &mut self,
        target: CanvasTarget,
        source: SourceId,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((host, canvas)) = self.host_of(target) else {
            return;
        };
        self.pane = Pane::Sources;
        let result = if self.has_two_lists() {
            self.service()
                .place_source_to(host, target, source)
                .map(|placed| placed.pc.or(placed.mobile))
        } else {
            self.service().place_source(host, source).map(Some)
        };
        if let Some(item) = self.apply(result, cx).flatten() {
            self.selection.select_only(ItemOn::new(canvas, item));
        }
        self.pending_focus = Some(self.pane_focus());
    }

    pub(super) fn nest_scene(
        &mut self,
        target: CanvasTarget,
        nested: SceneId,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((host, canvas)) = self.host_of(target) else {
            return;
        };
        self.pane = Pane::Sources;
        let result = if self.has_two_lists() {
            self.service()
                .add_nested_scene_to(host, target, nested)
                .map(|placed| placed.pc.or(placed.mobile))
        } else {
            self.service().add_nested_scene(host, nested).map(Some)
        };
        if let Some(item) = self.apply(result, cx).flatten() {
            self.selection.select_only(ItemOn::new(canvas, item));
        }
        self.pending_focus = Some(self.pane_focus());
    }

    pub(super) fn duplicate_item(&mut self, item: ItemOn, cx: &mut Context<'_, Self>) {
        let Some(scene) = self.scene_id_on(item.canvas) else {
            return;
        };
        self.pane = Pane::Sources;
        let result = self
            .service()
            .duplicate_item_on(scene, item.canvas, item.id);
        if let Some(copy) = self.apply(result, cx) {
            self.selection.select_only(ItemOn::new(item.canvas, copy));
        }
    }

    pub(super) fn set_visible(&mut self, item: ItemOn, visible: bool, cx: &mut Context<'_, Self>) {
        if let Some(scene) = self.scene_id_on(item.canvas) {
            let result = self
                .service()
                .set_item_visible_on(scene, item.canvas, item.id, visible);
            self.apply(result, cx);
        }
    }

    pub(super) fn set_locked(&mut self, item: ItemOn, locked: bool, cx: &mut Context<'_, Self>) {
        if let Some(scene) = self.scene_id_on(item.canvas) {
            let result = self
                .service()
                .set_item_locked_on(scene, item.canvas, item.id, locked);
            self.apply(result, cx);
        }
    }

    pub(super) fn group(&mut self, cx: &mut Context<'_, Self>) {
        let canvas = self.selection.canvas();
        let Some(scene) = self.scene_id_on(canvas) else {
            return;
        };
        self.pane = Pane::Sources;
        let items = self.selection.items().to_vec();
        let result = self.service().group_items_on(scene, canvas, &items);
        if let Some(group) = self.apply(result, cx) {
            self.selection.select_only(ItemOn::new(canvas, group));
        }
    }

    pub(super) fn ungroup(&mut self, group: ItemOn, cx: &mut Context<'_, Self>) {
        let Some(scene) = self.scene_id_on(group.canvas) else {
            return;
        };
        self.pane = Pane::Sources;
        let result = self.service().ungroup_on(scene, group.canvas, group.id);
        self.apply(result, cx);
    }

    pub(super) fn move_item(
        &mut self,
        item: ItemOn,
        toward_front: bool,
        cx: &mut Context<'_, Self>,
    ) {
        self.pane = Pane::Sources;
        let Some(scene) = self.scene_on(item.canvas) else {
            return;
        };
        let scene_id = scene.id;
        if let Some(to) = item_step(scene, item.id, toward_front) {
            let result = self
                .service()
                .move_item_on(scene_id, item.canvas, item.id, to, None);
            self.apply(result, cx);
        }
    }

    /// Drop `item` on the row of `target`, in the same list.
    pub(super) fn drop_item(
        &mut self,
        item: ItemOn,
        target: SceneItemId,
        cx: &mut Context<'_, Self>,
    ) {
        self.pane = Pane::Sources;
        let Some(scene) = self.scene_on(item.canvas) else {
            return;
        };
        let scene_id = scene.id;
        if let Some(to) = item_drop(scene, item.id, target) {
            let result = self
                .service()
                .move_item_on(scene_id, item.canvas, item.id, to, None);
            if let Some(moved) = self.apply(result, cx) {
                self.selection.select_only(ItemOn::new(item.canvas, moved));
            }
        }
    }

    pub(super) fn toggle_group(&mut self, group: ItemOn, cx: &mut Context<'_, Self>) {
        if !self.collapsed.remove(&group) {
            self.collapsed.insert(group);
            // Members leave the tree: keep the selection on what is shown.
            let hides_selected = self.item_on(group).is_some_and(|found| {
                found.members().iter().any(|member| {
                    self.selection
                        .contains(ItemOn::new(group.canvas, member.id))
                })
            });
            if hides_selected {
                self.selection.select_only(group);
            }
        }
        cx.notify();
    }

    // ----- On one canvas or both -----

    /// Whether the other canvas shows all that `item`, with the selection
    /// it is in, shows.
    pub(super) fn is_on_both(&self, item: ItemOn) -> bool {
        self.scene_on(item.canvas).is_some_and(|scene| {
            let shown = scene.items_on(item.canvas);
            self.with_selection(item)
                .iter()
                .filter_map(|id| find(shown, *id))
                .all(|found| scene.is_shown_on(item.canvas.other(), found))
        })
    }

    /// Put `item`, with the selection it is in, on the other canvas too.
    pub(super) fn put_on_other(&mut self, item: ItemOn, cx: &mut Context<'_, Self>) {
        let Some(scene) = self.scene_id_on(item.canvas) else {
            return;
        };
        self.pane = Pane::Sources;
        let items = self.with_selection(item);
        let result = self
            .service()
            .put_items_on(scene, &items, item.canvas.other());
        self.apply(result, cx);
    }

    /// Put `item`, which only the other canvas shows, on `canvas` too, and
    /// select it there.
    pub(super) fn put_here(
        &mut self,
        canvas: StudioCanvas,
        item: SceneItemId,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(scene) = self.scene_id_on(canvas) else {
            return;
        };
        self.pane = Pane::Sources;
        let result = self.service().put_items_on(scene, &[item], canvas);
        if let Some(&[placed]) = self.apply(result, cx).as_deref() {
            self.selection.select_only(ItemOn::new(canvas, placed));
        }
        self.pending_focus = Some(self.pane_focus());
    }

    /// Take what `item`, with the selection it is in, shows off the other
    /// canvas.
    pub(super) fn keep_here_only(&mut self, item: ItemOn, cx: &mut Context<'_, Self>) {
        let other = item.canvas.other();
        let Some(scene) = self.scene_on(item.canvas) else {
            return;
        };
        let scene_id = scene.id;
        let shown = scene.items_on(item.canvas);
        let mut gone: Vec<SceneItemId> = Vec::new();
        for found in self
            .with_selection(item)
            .iter()
            .filter_map(|id| find(shown, *id))
        {
            for id in scene.counterparts(other, found) {
                if !gone.contains(&id) {
                    gone.push(id);
                }
            }
        }
        self.pane = Pane::Sources;
        if !gone.is_empty() {
            let result = self.service().remove_items_on(scene_id, other, &gone);
            self.apply(result, cx);
        }
    }
}
