//! Fit, Fill, Stretch, Center and Reset: an item placed as a whole on its
//! canvas, from its menu or its shortcuts (ADR-0029, ADR-0419).

use std::sync::Arc;

use gpui::Context;
use openrecord_domain::scene::{Affine2, BoundsFit, Transform};
use openrecord_domain::studio::StudioCanvas;

use super::menus::Arrangement;
use super::{Pane, ScenesRail};
use crate::locale::{say, Key};
use crate::services::UiServices;
use crate::views::production::arrange;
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
        let fill = |fit| {
            let parent = arrange::parent_of(scene, item.id).unwrap_or(Affine2::IDENTITY);
            arrange::filled(found.transform, parent, canvas, fit)
        };
        let arranged = match how {
            Arrangement::Fit => Some(fill(BoundsFit::Contain)),
            Arrangement::Fill => Some(fill(BoundsFit::Cover)),
            Arrangement::Stretch => Some(fill(BoundsFit::Stretch)),
            Arrangement::Reset => Some(Transform::IDENTITY),
            Arrangement::Center => {
                let services = cx.global::<UiServices>();
                let sizes = services.preview.source_sizes();
                // What only the Mobile canvas shows, its own preview drew.
                let mobile = (item.canvas == StudioCanvas::Mobile)
                    .then_some(services.studio.mobile_preview.as_ref())
                    .flatten()
                    .map_or_else(Arc::default, |preview| preview.source_sizes());
                let size_of = |source| mobile.get(&source).or_else(|| sizes.get(&source)).copied();
                arrange::layout(&self.snapshot, scene_id, canvas, &size_of)
                    .item(item.id)
                    .map(|placed| arrange::centered(placed, canvas))
            }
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
