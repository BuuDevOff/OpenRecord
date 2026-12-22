//! An item's own shortcuts (ADR-0168): show or hide it, lock or unlock
//! it, fit it to the canvas, reset its transform. The rail runs them on
//! the item the keyboard is on in the Sources list; the preview stage
//! runs them on the one selected item after a click on the canvas. They
//! do what the item menu's entries of the same name do, which list them.

use gpui::{Context, Window};
use openrecord_domain::ids::SceneItemId;
use openrecord_domain::scene::ItemContent;

use super::keys::{FitToCanvas, ResetTransform, ToggleLocked, ToggleVisible};
use super::menus::Arrangement;
use super::{Pane, ScenesRail};

/// What an item's shortcut does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemShortcut {
    /// Show the item if it is hidden, else hide it.
    ToggleVisible,
    /// Unlock the item if it is locked, else lock it.
    ToggleLocked,
    /// Make it as large as fits on the canvas, centred; not a group.
    Fit,
    /// Put it at the origin, unscaled, unrotated and uncropped.
    ResetTransform,
}

impl ScenesRail {
    /// Run `shortcut` on `item` of the active scene. A locked item keeps
    /// its transform and the Sources list says why; Fit leaves a group
    /// alone, as its menu does not offer it.
    pub fn run_item_shortcut(
        &mut self,
        item: SceneItemId,
        shortcut: ItemShortcut,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(found) = self.active_scene().and_then(|scene| scene.item(item)) else {
            return;
        };
        let (visible, locked) = (found.visible, found.locked);
        let group = matches!(found.content, ItemContent::Group(_));
        self.pane = Pane::Sources;
        match shortcut {
            ItemShortcut::ToggleVisible => self.set_visible(item, !visible, cx),
            ItemShortcut::ToggleLocked => self.set_locked(item, !locked, cx),
            ItemShortcut::Fit if group => {}
            ItemShortcut::Fit => self.arrange_item(item, Arrangement::Fit, cx),
            ItemShortcut::ResetTransform => self.arrange_item(item, Arrangement::Reset, cx),
        }
        cx.notify();
    }

    /// A shortcut pressed in the rail: on the item the keyboard is on in
    /// the Sources list; elsewhere in the rail the key goes on.
    fn on_item_shortcut(
        &mut self,
        shortcut: ItemShortcut,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match (self.focused_pane(window, cx), self.current_item()) {
            (Pane::Sources, Some(item)) => self.run_item_shortcut(item, shortcut, cx),
            _ => cx.propagate(),
        }
    }

    /// `rail` with the item shortcuts bound.
    pub(super) fn with_item_shortcuts(
        rail: gpui::Stateful<gpui::Div>,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        use gpui::InteractiveElement as _;
        rail.on_action(cx.listener(|rail, _: &ToggleVisible, window, cx| {
            rail.on_item_shortcut(ItemShortcut::ToggleVisible, window, cx);
        }))
        .on_action(cx.listener(|rail, _: &ToggleLocked, window, cx| {
            rail.on_item_shortcut(ItemShortcut::ToggleLocked, window, cx);
        }))
        .on_action(cx.listener(|rail, _: &FitToCanvas, window, cx| {
            rail.on_item_shortcut(ItemShortcut::Fit, window, cx);
        }))
        .on_action(cx.listener(|rail, _: &ResetTransform, window, cx| {
            rail.on_item_shortcut(ItemShortcut::ResetTransform, window, cx);
        }))
    }
}
