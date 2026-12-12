//! On/off switch: a sunken track and a pearl knob. When on, the track
//! fills with lit violet glass.

use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, BoxShadow, Div, ElementId, Stateful,
};

use super::slider::pearl;
use crate::theme::Palette;
use crate::tokens::px;

/// Track width, in logical pixels.
const WIDTH: f32 = 40.0;
/// Track height.
const HEIGHT: f32 = 22.0;
/// Knob diameter. With the 1 px border and 2 px of padding, the knob sits
/// 3 px from every edge of the track.
const KNOB: f32 = 16.0;

/// A switch. The caller attaches `.on_click(...)` to flip it.
pub fn toggle(id: impl Into<ElementId>, on: bool, palette: &Palette) -> Stateful<Div> {
    let shared = palette.shared;
    let knob = div()
        .size(px(KNOB))
        .rounded_full()
        .bg(if on {
            pearl(shared.knob_top, shared.knob_bottom)
        } else {
            pearl(palette.knob_off, palette.knob_off)
        })
        .shadow(vec![
            BoxShadow::new(px(0.0), px(1.0), shared.drop).blur_radius(px(2.0))
        ]);
    let track = div()
        .id(id)
        .flex_none()
        .flex()
        .items_center()
        .w(px(WIDTH))
        .h(px(HEIGHT))
        .px(px(2.0))
        .rounded_full()
        .cursor_pointer()
        .border_1();
    if on {
        track
            .justify_end()
            .bg(linear_gradient(
                90.0,
                linear_color_stop(shared.accent_bottom, 0.0),
                linear_color_stop(shared.accent_top, 1.0),
            ))
            .border_color(shared.accent_edge)
            .shadow(vec![
                BoxShadow::new(px(0.0), px(1.0), shared.accent_rim).inset(),
                BoxShadow::new(px(0.0), px(0.0), shared.glow).blur_radius(shared.glow_radius),
            ])
            .child(knob)
    } else {
        let hover = palette.text_faint;
        track
            .justify_start()
            .bg(palette.well)
            .border_color(palette.border)
            .shadow(vec![BoxShadow::new(px(0.0), px(1.0), palette.well_shade)
                .blur_radius(px(2.0))
                .inset()])
            .hover(move |style| style.border_color(hover))
            .child(knob)
    }
}
