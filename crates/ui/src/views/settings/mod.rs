//! Settings tab: advanced configuration, away from the production view
//! (TASK.md 11.7).
//!
//! [`SettingsView`] is its own GPUI entity so that it can hold its own
//! state (selected category, forms) without touching the shell. It reads
//! the appearance and the services from GPUI globals.

mod layout;

use gpui::{prelude::*, Context, Render, Window};

use crate::theme::Appearance;

/// The Settings tab.
#[derive(Debug)]
pub struct SettingsView;

impl SettingsView {
    /// A Settings view that redraws when the appearance changes.
    pub fn new(cx: &mut Context<'_, Self>) -> Self {
        cx.observe_global::<Appearance>(|_, cx| cx.notify())
            .detach();
        Self
    }
}

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = cx.global::<Appearance>().settings.palette();
        layout::render(&palette)
    }
}
