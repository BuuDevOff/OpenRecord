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

mod category;
// The page that uses it comes in the next commit.
#[allow(dead_code)]
mod destinations;
mod page;
mod rail;
#[cfg(test)]
mod test_catalog;

use std::rc::Rc;

use gpui::{div, prelude::*, Context, FocusHandle, Render, Window};

pub use category::SettingsCategory;

use crate::components::OnChange;
use crate::theme::Appearance;
use crate::tokens::{px, spacing};

/// The Settings tab.
#[derive(Debug)]
pub struct SettingsView {
    category: SettingsCategory,
    /// Focus of the category rail, a tab stop.
    rail_focus: FocusHandle,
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
        }
    }

    /// The category shown.
    pub fn category(&self) -> SettingsCategory {
        self.category
    }

    /// Show the page of `category`.
    pub fn select(&mut self, category: SettingsCategory, cx: &mut Context<'_, Self>) {
        if self.category != category {
            self.category = category;
            cx.notify();
        }
    }
}

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = cx.global::<Appearance>().settings.palette();
        let this = cx.entity().downgrade();
        let on_select: OnChange<SettingsCategory> = Rc::new(move |category, _window, cx| {
            // The view only goes away with its window; nothing to do then.
            let _ = this.update(cx, |view, cx| view.select(category, cx));
        });
        div()
            .size_full()
            .flex()
            .gap(px(spacing::L))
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
                    .child(page::render(self.category, &palette)),
            )
    }
}
