//! Fit, Fill, Stretch, Center and Reset: an item placed as a whole on its
//! canvas, from its menu or its shortcuts (ADR-0029, ADR-0419).

use gpui::Context;
use openrecord_domain::scene::{Affine2, BoundsFit, Transform};

use super::menus::Arrangement;
use super::{Pane, ScenesRail};
use crate::locale::{say, Key};
use crate::views::production::arrange;
use crate::views::production::measures::Measures;
use crate::views::production::selection::ItemOn;

impl ScenesRail {
    /// Place `item` on its canvas as `how` says.
    pub(super) fn arrange_item(
        &mut self,
        item: ItemOn,
        how: Arrangement,
        cx: &mut Context<'_, Self>,
    ) {
        let (Some(scene), Some(found)) = (self.scene_on(item.canvas), self.item_on(item)) else {
            return;
        };
        let scene_id = scene.id;
        let canvas = item.canvas.stage();
        let sizes = Measures::read(item.canvas, cx);
        let layout = arrange::layout(&self.snapshot, scene_id, canvas, &|source| {
            sizes.get(source)
        });
        let placed = layout.item(item.id);
        let fill = |fit| {
            let parent = arrange::parent_of(scene, item.id).unwrap_or(Affine2::IDENTITY);
            // As the canvas shows it: a chat can have a place of its own on a
            // Mobile canvas that follows the PC one, without its crop there.
            let now = placed.map_or(found.transform, |placed| placed.transform);
            arrange::filled(now, parent, canvas, fit)
        };
        let arranged = match how {
            Arrangement::Fit => Some(fill(BoundsFit::Contain)),
            Arrangement::Fill => Some(fill(BoundsFit::Cover)),
            Arrangement::Stretch => Some(fill(BoundsFit::Stretch)),
            Arrangement::Reset => Some(Transform::IDENTITY),
            Arrangement::Center => placed.map(|placed| arrange::centered(placed, canvas)),
        };
        self.pane = Pane::Sources;
        let Some(arranged) = arranged else {
            self.notice = Some((Pane::Sources, say(Key::RailSizeUnknown).into()));
            cx.notify();
            return;
        };
        let changes = [(item.id, arranged)];
        let result = self
            .service()
            .set_item_transforms_on(scene_id, item.canvas, &changes, None);
        self.apply(result, cx);
    }
}
