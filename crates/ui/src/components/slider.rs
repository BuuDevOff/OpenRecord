//! Percentage slider.
//!
//! The visible parts are one continuous rail, a fill and a pearl thumb,
//! all placed at the same fraction of the rail, so nothing is assembled
//! from per-step pieces. GPUI has no slider, so input comes from a
//! transparent overlay of one hit area per step: pressing or dragging over
//! a step selects it. The arrow, Page, Home and End keys move the value
//! when the slider has focus.

use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, relative, AnyElement, BoxShadow, Div,
    ElementId, FocusHandle, Hsla, KeyDownEvent, MouseButton, SharedString,
};

use super::OnChange;
use crate::theme::{Palette, Percent};
use crate::tokens::{px, radius, spacing};

const STEPS: u8 = 100 / Percent::STEP;
/// Height of the interactive band, in logical pixels.
const BAND: f32 = 24.0;
/// Rail thickness.
const RAIL: f32 = 6.0;
/// Thumb diameter.
const THUMB: f32 = 18.0;
/// Diameter of the violet core of the thumb.
const CORE: f32 = 6.0;
/// Width of the value readout.
const READOUT: f32 = 56.0;
/// Ids of the hit areas over the margins the thumb overhangs at each end,
/// after those of the steps.
const LEFT_MARGIN: usize = STEPS as usize + 1;
const RIGHT_MARGIN: usize = STEPS as usize + 2;

/// Value a key moves the slider to, or `None` for keys it ignores.
pub fn slider_step_for_key(value: Percent, key: &str) -> Option<Percent> {
    match key {
        "left" | "down" => Some(value.stepped(-1)),
        "right" | "up" => Some(value.stepped(1)),
        "pageup" => Some(value.stepped(4)),
        "pagedown" => Some(value.stepped(-4)),
        "home" => Some(Percent::new(0)),
        "end" => Some(Percent::new(100)),
        _ => None,
    }
}

/// Width of the hit area of `step`, as a fraction of the rail. Each step
/// owns the half-steps on either side of its position, so the first and
/// last own half as much: the areas tile the rail exactly.
fn hit_fraction(step: u8) -> f32 {
    let full = 1.0 / f32::from(STEPS);
    if step == 0 || step == STEPS {
        full / 2.0
    } else {
        full
    }
}

/// A slider showing `value`; every change goes to `on_change`.
pub fn slider(
    id: impl Into<SharedString>,
    value: Percent,
    focus: &FocusHandle,
    palette: &Palette,
    on_change: &OnChange<Percent>,
) -> AnyElement {
    let id: SharedString = id.into();
    let fraction = value.fraction();
    let rail_top = (BAND - RAIL) / 2.0;
    let half_thumb = THUMB / 2.0;
    let accent = palette.shared;

    let rail = div()
        .absolute()
        .left_0()
        .right_0()
        .top(px(rail_top))
        .h(px(RAIL))
        .rounded_full()
        .bg(palette.well)
        .shadow(vec![BoxShadow::new(px(0.0), px(1.0), palette.well_shade)
            .blur_radius(px(2.0))
            .inset()]);
    let fill = fill(fraction, rail_top, palette);
    let thumb = thumb(&id, fraction, palette);

    let mut steps = div().flex().flex_1().h_full();
    for step in 0..=STEPS {
        let area = hit_area(&id, usize::from(step), step, on_change);
        steps = steps.child(area.w(relative(hit_fraction(step))));
    }
    // The thumb overhangs the rail ends by half its width; those margins
    // select the end values.
    let overlay = div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(-half_thumb))
        .right(px(-half_thumb))
        .flex()
        .child(hit_area(&id, LEFT_MARGIN, 0, on_change).w(px(half_thumb)))
        .child(steps)
        .child(hit_area(&id, RIGHT_MARGIN, STEPS, on_change).w(px(half_thumb)));

    let on_key = on_change.clone();
    let transparent = Hsla {
        a: 0.0,
        ..accent.accent
    };
    let ring = accent.accent_edge;
    div()
        .id(ElementId::from((id.clone(), usize::MAX)))
        .track_focus(focus)
        .group(id)
        .flex()
        .items_center()
        .gap(px(spacing::M))
        .w_full()
        .px(px(spacing::XS))
        .py(px(2.0))
        .rounded(px(radius::MD))
        .border_1()
        .border_color(transparent)
        .focus(move |style| style.border_color(ring))
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            if let Some(next) = slider_step_for_key(value, event.keystroke.key.as_str()) {
                on_key(next, window, cx);
                cx.stop_propagation();
            }
        })
        .child(
            div()
                .relative()
                .flex_1()
                .h(px(BAND))
                .mx(px(half_thumb))
                .child(rail)
                .child(fill)
                .child(thumb)
                .child(overlay),
        )
        .child(readout(value, palette))
        .into_any_element()
}

/// The lit part of the rail, from its start to the value.
fn fill(fraction: f32, rail_top: f32, palette: &Palette) -> Div {
    let accent = palette.shared;
    div()
        .absolute()
        .left_0()
        .top(px(rail_top))
        .h(px(RAIL))
        .w(relative(fraction))
        .rounded_full()
        .bg(linear_gradient(
            90.0,
            linear_color_stop(accent.accent_bottom, 0.0),
            linear_color_stop(accent.accent_hover, 1.0),
        ))
        .shadow(vec![
            BoxShadow::new(px(0.0), px(1.0), accent.accent_rim).inset(),
            BoxShadow::new(px(0.0), px(0.0), accent.glow).blur_radius(accent.glow_radius),
        ])
}

/// The pearl thumb with its violet core, centred on the value.
fn thumb(id: &SharedString, fraction: f32, palette: &Palette) -> Div {
    let accent = palette.shared;
    div()
        .absolute()
        .top(px((BAND - THUMB) / 2.0))
        .left(relative(fraction))
        .ml(px(-THUMB / 2.0))
        .size(px(THUMB))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(pearl(accent.knob_top, accent.knob_bottom))
        .shadow(vec![
            BoxShadow::new(px(0.0), px(1.0), accent.drop).blur_radius(px(3.0)),
            BoxShadow::new(px(0.0), px(0.0), accent.glow).blur_radius(accent.glow_radius),
        ])
        .child(
            div()
                .size(px(CORE))
                .rounded_full()
                .bg(accent.accent)
                .group_hover(id.clone(), move |style| style.bg(accent.accent_hover)),
        )
}

/// The pearl gradient of knobs: light from above.
pub(super) fn pearl(top: Hsla, bottom: Hsla) -> gpui::Background {
    linear_gradient(
        180.0,
        linear_color_stop(top, 0.0),
        linear_color_stop(bottom, 1.0),
    )
}

/// The hit area number `index` of slider `id`, which selects `step` when
/// pressed or dragged over.
fn hit_area(
    id: &SharedString,
    index: usize,
    step: u8,
    on_change: &OnChange<Percent>,
) -> gpui::Stateful<Div> {
    let step_value = Percent::new(step * Percent::STEP);
    let on_press = on_change.clone();
    let on_drag = on_change.clone();
    div()
        .id(ElementId::from((id.clone(), index)))
        .flex_none()
        .h_full()
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            on_press(step_value, window, cx);
        })
        .on_mouse_move(move |event, window, cx| {
            if event.pressed_button == Some(MouseButton::Left) {
                on_drag(step_value, window, cx);
            }
        })
}

/// The value, in a small sunken readout of fixed width so the layout does
/// not move as the value changes.
fn readout(value: Percent, palette: &Palette) -> Div {
    div()
        .flex_none()
        .w(px(READOUT))
        .h(px(BAND))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(radius::SM))
        .bg(palette.well)
        .border_1()
        .border_color(palette.border)
        .text_size(px(12.0))
        .text_color(palette.text)
        .child(format!("{} %", value.get()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_move_the_value_by_steps_and_clamp() {
        let value = Percent::new(50);
        assert_eq!(slider_step_for_key(value, "right"), Some(Percent::new(55)));
        assert_eq!(slider_step_for_key(value, "left"), Some(Percent::new(45)));
        assert_eq!(slider_step_for_key(value, "pageup"), Some(Percent::new(70)));
        assert_eq!(slider_step_for_key(value, "home"), Some(Percent::new(0)));
        assert_eq!(slider_step_for_key(value, "end"), Some(Percent::new(100)));
        assert_eq!(
            slider_step_for_key(Percent::new(100), "up"),
            Some(Percent::new(100))
        );
        assert_eq!(slider_step_for_key(value, "a"), None);
    }

    #[test]
    fn the_hit_areas_tile_the_rail_and_centre_on_their_steps() {
        assert_eq!(STEPS, 20);
        let total: f32 = (0..=STEPS).map(hit_fraction).sum();
        assert!((total - 1.0).abs() < 1e-6);
        // Each step's area is centred on the step's position on the rail,
        // which is where the thumb is drawn for that value.
        let mut start = 0.0;
        for step in 0..=STEPS {
            let width = hit_fraction(step);
            let centre = start + width / 2.0;
            let position = f32::from(step) / f32::from(STEPS);
            let expected = position.clamp(width / 2.0, 1.0 - width / 2.0);
            assert!((centre - expected).abs() < 1e-6, "step {step}");
            start += width;
        }
    }
}
