//! On/off switch: a sunken track and a pearl knob. When on, the track
//! fills with lit violet glass; the knob slides across on a spring.

use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, AnimationExt, BoxShadow, Div, ElementId,
    SpringAnimation, SpringConfig, Stateful,
};

use super::slider::pearl;
use crate::theme::Palette;
use crate::tokens::px;

/// Track width, in logical pixels.
const WIDTH: f32 = 40.0;
/// Track height.
const HEIGHT: f32 = 22.0;
/// Knob diameter. With the 1 px border and a 2 px gap, the knob sits 3 px
/// from every edge of the track.
const KNOB: f32 = 16.0;
/// Gap between the knob and the inside of the border.
const GAP: f32 = 2.0;
/// The slide of the knob: critically damped, about 0.2 s.
const SLIDE: SpringConfig = SpringConfig::new(900.0, 60.0, 1.0);

/// A switch. The caller attaches `.on_click(...)` to flip it.
pub fn toggle(id: impl Into<ElementId>, on: bool, palette: &Palette) -> Stateful<Div> {
    let shared = palette.shared;
    // From the inside of the left border: off at the gap, on as far right
    // as the gap allows. The spring keeps its state under the track's id.
    let travel = WIDTH - 2.0 * (1.0 + GAP) - KNOB;
    let knob = div()
        .absolute()
        .top(px(GAP))
        .size(px(KNOB))
        .rounded_full()
        .bg(if on {
            pearl(shared.knob_top, shared.knob_bottom)
        } else {
            pearl(palette.knob_off, palette.knob_off)
        })
        .shadow(vec![
            BoxShadow::new(px(0.0), px(1.0), shared.drop).blur_radius(px(2.0))
        ])
        .with_spring(
            "knob",
            SpringAnimation::new(SLIDE).to(if on { 1.0_f32 } else { 0.0 }),
            move |knob, at: f32| knob.left(px(GAP + at.clamp(0.0, 1.0) * travel)),
        );
    let track = div()
        .id(id)
        .flex_none()
        .relative()
        .w(px(WIDTH))
        .h(px(HEIGHT))
        .rounded_full()
        .cursor_pointer()
        .border_1();
    if on {
        track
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
            .bg(palette.well)
            .border_color(palette.border)
            .shadow(vec![BoxShadow::new(px(0.0), px(1.0), palette.well_shade)
                .blur_radius(px(2.0))
                .inset()])
            .hover(move |style| style.border_color(hover))
            .child(knob)
    }
}
