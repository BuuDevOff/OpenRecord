//! Production tab: the live workspace (TASK.md 11.4 to 11.6).
//!
//! [`ProductionView`] is its own GPUI entity so that it can hold its own
//! state (open drawers, sampled metrics) without touching the shell. It
//! reads the appearance and the services from GPUI globals.

mod actions;
mod controls;
#[cfg(debug_assertions)]
mod demo;
mod layout;
mod readout;
mod sampling;
mod surfaces;

use gpui::{prelude::*, Context, Render, Window};

use crate::theme::Appearance;

/// The Production tab.
#[derive(Debug)]
pub struct ProductionView;

impl ProductionView {
    /// A Production view that redraws when the appearance changes.
    pub fn new(cx: &mut Context<'_, Self>) -> Self {
        cx.observe_global::<Appearance>(|_, cx| cx.notify())
            .detach();
        Self
    }
}

impl Render for ProductionView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = cx.global::<Appearance>().settings.palette();
        layout::render(&palette)
    }
}
