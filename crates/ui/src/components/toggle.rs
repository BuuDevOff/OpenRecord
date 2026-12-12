//! On/off switch.

use gpui::{div, prelude::*, BoxShadow, Div, ElementId, Stateful};

use crate::theme::Palette;
use crate::tokens::px;

/// A switch. The caller attaches `.on_click(...)` to flip it.
pub fn toggle(id: impl Into<ElementId>, on: bool, palette: &Palette) -> Stateful<Div> {
    let knob = div().size(px(14.0)).rounded_full().bg(if on {
        palette.shared.on_accent
    } else {
        palette.text_muted
    });
    let track = div()
        .id(id)
        .flex()
        .items_center()
        .w(px(36.0))
        .h(px(20.0))
        .px(px(3.0))
        .rounded_full()
        .cursor_pointer()
        .border_1()
        .border_color(palette.border);
    if on {
        track
            .justify_end()
            .bg(palette.shared.accent)
            .shadow(vec![BoxShadow::new(px(0.0), px(0.0), palette.shared.glow)
                .blur_radius(palette.shared.glow_radius)])
            .child(knob)
    } else {
        track.justify_start().bg(palette.track).child(knob)
    }
}
