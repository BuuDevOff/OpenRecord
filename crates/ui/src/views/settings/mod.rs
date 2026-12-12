//! Settings tab: advanced configuration, away from the production view
//! (TASK.md 11.7).
//!
//! [`SettingsView`] is its own GPUI entity so that it can hold its own
//! state (selected category, forms) without touching the shell. It reads
//! the appearance and the services from GPUI globals.
//!
//! A rail of [`SettingsCategory`] entries runs down the left; the page of
//! the selected category fills the rest and scrolls on its own. Other
//! views open a category with [`SettingsView::select`].
//! [`SettingsView::leave`] closes an open form and wipes the key typed
//! into it; the shell is meant to call it when it hides the tab, but does
//! not yet, so until then a form stays open (its key kept in its field)
//! while another tab is shown. Tab and Shift+Tab move between the
//! controls of the tab once focus is inside it.

mod accounts;
mod category;
mod destinations;
mod info_pages;
mod page;
mod rail;
#[cfg(test)]
mod test_catalog;

use std::rc::Rc;

use gpui::{div, prelude::*, Context, FocusHandle, KeyDownEvent, Render, Window};
use openrecord_domain::platform::{PlatformInfo, PLATFORMS};

pub use category::SettingsCategory;

use self::destinations::DestinationsPage;
use self::page::FocusPool;
use crate::components::OnChange;
use crate::theme::Appearance;
use crate::tokens::{px, spacing};

/// The Settings tab.
#[derive(Debug)]
pub struct SettingsView {
    category: SettingsCategory,
    /// Focus of the category rail, a tab stop.
    rail_focus: FocusHandle,
    /// The platform catalog the pages offer.
    catalog: &'static [PlatformInfo],
    /// The Destinations page and its add and edit flow.
    destinations: DestinationsPage,
    /// Focus handles of the page controls.
    focus: FocusPool,
    /// Where to move keyboard focus once the frame is drawn: state changes
    /// that open a field often happen where no window is at hand.
    pending_focus: Option<FocusHandle>,
}

impl SettingsView {
    /// A Settings view on its first category that redraws when the
    /// appearance changes.
    pub fn new(cx: &mut Context<'_, Self>) -> Self {
        cx.observe_global::<Appearance>(|_, cx| cx.notify())
            .detach();
        Self {
            category: SettingsCategory::default(),
            rail_focus: cx.focus_handle().tab_stop(true),
            catalog: PLATFORMS,
            destinations: DestinationsPage::default(),
            focus: FocusPool::default(),
            pending_focus: None,
        }
    }

    /// The category shown.
    pub fn category(&self) -> SettingsCategory {
        self.category
    }

    /// Show the page of `category`. Leaving the Destinations page closes
    /// its form, wiping the key typed into it; selecting Destinations
    /// again keeps the form open.
    pub fn select(&mut self, category: SettingsCategory, cx: &mut Context<'_, Self>) {
        if self.category == category {
            return;
        }
        if category != SettingsCategory::Destinations {
            self.destinations.close(cx);
        }
        self.category = category;
        cx.notify();
    }

    /// The tab is being hidden: close any open form and wipe the key
    /// typed into it. The category stays selected.
    pub fn leave(&mut self, cx: &mut Context<'_, Self>) {
        self.destinations.close(cx);
        cx.notify();
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        if let Some(focus) = self.pending_focus.take() {
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
        let palette = cx.global::<Appearance>().settings.palette();
        let this = cx.entity().downgrade();
        let on_select: OnChange<SettingsCategory> = Rc::new(move |category, _window, cx| {
            // The view only goes away with its window; nothing to do then.
            let _ = this.update(cx, |view, cx| view.select(category, cx));
        });
        let page = match self.category {
            SettingsCategory::Destinations => self.render_destinations(&palette, cx),
            SettingsCategory::Accounts => self.render_accounts(&palette, cx),
            category => info_pages::render(category, &palette).into_any_element(),
        };
        div()
            .size_full()
            .flex()
            .gap(px(spacing::L))
            .on_key_down(|event: &KeyDownEvent, window, cx| {
                let keystroke = &event.keystroke;
                let modifiers = keystroke.modifiers;
                if keystroke.key != "tab"
                    || modifiers.control
                    || modifiers.alt
                    || modifiers.platform
                {
                    return;
                }
                cx.stop_propagation();
                if modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
            })
            .child(rail::rail(
                self.category,
                &self.rail_focus,
                &palette,
                &on_select,
            ))
            .child(
                div()
                    .id("settings-page")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_y_scroll()
                    .child(page),
            )
    }
}
