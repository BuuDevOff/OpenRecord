//! Percentage slider.
//!
//! The visible parts are one continuous rail, a fill and a pearl thumb.
//! Pressing anywhere on the slider takes the value under the pointer;
//! dragging follows the pointer, beyond the rail too, until the button is
//! released. Values are whole percents. The thumb and the fill glide to a
//! new value on a critically damped spring, so a jump reads as a short
//! slide and a drag stays smooth. The arrow, Page, Home and End keys move
//! the value when the slider has focus.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    canvas, div, linear_color_stop, linear_gradient, prelude::*, relative, AnimationExt,
    AnyElement, Bounds, BoxShadow, Div, ElementId, FocusHandle, Hsla, KeyDownEvent, MouseButton,
    Pixels, Render, SharedString, SpringAnimation, SpringConfig, Window,
};

use super::OnChange;
use crate::theme::{Palette, Percent};
use crate::tokens::{px, radius, spacing};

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
/// Percents the Page keys move.
const PAGE: i8 = 10;
/// The glide of the thumb and the fill: critically damped (no overshoot
/// past the target), settling in about 0.2 s.
const GLIDE: SpringConfig = SpringConfig::new(900.0, 60.0, 1.0);

/// Value a key moves the slider to, or `None` for keys it ignores.
pub fn slider_step_for_key(value: Percent, key: &str) -> Option<Percent> {
    match key {
        "left" | "down" => Some(value.stepped(-1)),
        "right" | "up" => Some(value.stepped(1)),
        "pageup" => Some(value.stepped(PAGE)),
        "pagedown" => Some(value.stepped(-PAGE)),
        "home" => Some(Percent::new(0)),
        "end" => Some(Percent::new(100)),
        _ => None,
    }
}

/// The whole percent nearest to the pointer at `x` on a rail that starts
/// at `start` and is `width` long; the ends beyond the rail clamp.
fn value_at(x: f32, start: f32, width: f32) -> Percent {
    let fraction = if width > 0.0 {
        ((x - start) / width).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let target = fraction * 100.0;
    let nearest = (0..=100_u8)
        .min_by(|a, b| {
            let distance = |value: &u8| (f32::from(*value) - target).abs();
            distance(a).total_cmp(&distance(b))
        })
        .unwrap_or_default();
    Percent::new(nearest)
}

/// The value under the pointer at `x` on the slider band `bounds`: the
/// rail is inset from the band by half a thumb at each end, where the
/// thumb overhangs it.
fn value_in(x: Pixels, bounds: Bounds<Pixels>) -> Percent {
    let half_thumb = THUMB / 2.0;
    value_at(
        f32::from(x),
        f32::from(bounds.origin.x) + half_thumb,
        f32::from(bounds.size.width) - THUMB,
    )
}

/// What a slider drag carries: the id of the slider it started on, so
/// that only that slider follows it.
#[derive(Debug, Clone)]
struct SliderDrag(SharedString);

/// What a drag shows under the pointer: nothing, the thumb moves instead.
struct NoPreview;

impl Render for NoPreview {
    fn render(
        &mut self,
        _window: &mut Window,
        _cx: &mut gpui::Context<'_, Self>,
    ) -> impl IntoElement {
        gpui::Empty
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
    let accent = palette.shared;
    let on_key = on_change.clone();
    let transparent = Hsla {
        a: 0.0,
        ..accent.accent
    };
    let ring = accent.accent_edge;
    div()
        .id(ElementId::from((id.clone(), usize::MAX)))
        .track_focus(focus)
        .group(id.clone())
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
                if next != value {
                    on_key(next, window, cx);
                }
                cx.stop_propagation();
            }
        })
        .child(band(&id, value, palette, on_change))
        .child(readout(value, palette))
        .into_any_element()
}

/// The band the rail, the fill and the thumb sit in, and that takes the
/// pointer: a press sets the value, a drag follows it.
fn band(
    id: &SharedString,
    value: Percent,
    palette: &Palette,
    on_change: &OnChange<Percent>,
) -> impl IntoElement {
    let fraction = value.fraction();
    let half_thumb = THUMB / 2.0;
    let rail_top = (BAND - RAIL) / 2.0;
    // Where the band was laid out this frame, for presses: a press event
    // carries the pointer, not the bounds of what was pressed.
    let bounds: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));
    let measure = {
        let bounds = Rc::clone(&bounds);
        canvas(
            move |laid_out, _, _| bounds.set(Some(laid_out)),
            |_, (), _, _| {},
        )
        .absolute()
        .size_full()
    };
    let on_press = on_change.clone();
    let on_drag = on_change.clone();
    let dragged = id.clone();
    let rail = div()
        .absolute()
        .left(px(half_thumb))
        .right(px(half_thumb))
        .top(px(rail_top))
        .h(px(RAIL))
        .rounded_full()
        .bg(palette.well)
        .shadow(vec![BoxShadow::new(px(0.0), px(1.0), palette.well_shade)
            .blur_radius(px(2.0))
            .inset()]);
    div()
        .id(ElementId::from((id.clone(), usize::MAX - 1)))
        // Headless tests find the band by the slider's id; GPUI records
        // the selector only in debug builds with its test support.
        .debug_selector(|| id.to_string())
        .relative()
        .flex_1()
        .h(px(BAND))
        .cursor_pointer()
        .child(measure)
        .child(rail)
        .child(
            div()
                .absolute()
                .left(px(half_thumb))
                .right(px(half_thumb))
                .top_0()
                .bottom_0()
                .child(glide(id, "fill", fraction, fill(rail_top, palette)))
                .child(glide(id, "thumb", fraction, thumb(id, palette))),
        )
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            if let Some(laid_out) = bounds.get() {
                let next = value_in(event.position.x, laid_out);
                if next != value {
                    on_press(next, window, cx);
                }
            }
        })
        .on_drag(SliderDrag(id.clone()), |_, _, _, cx| cx.new(|_| NoPreview))
        .on_drag_move(move |event: &gpui::DragMoveEvent<SliderDrag>, window, cx| {
            if event.drag(cx).0 != dragged {
                return;
            }
            let next = value_in(event.event.position.x, event.bounds);
            if next != value {
                on_drag(next, window, cx);
            }
        })
}

/// `part` of slider `id`, placed at `fraction` of the rail through a
/// spring: the fill takes it as its width, the thumb as its position.
fn glide(id: &SharedString, part: &'static str, fraction: f32, element: Div) -> impl IntoElement {
    let key = ElementId::from(SharedString::from(format!("{id}-{part}")));
    let is_fill = part == "fill";
    element.with_spring(
        key,
        SpringAnimation::new(GLIDE).to(fraction),
        move |element, at: f32| {
            let at = relative(at.clamp(0.0, 1.0));
            if is_fill {
                element.w(at)
            } else {
                element.left(at)
            }
        },
    )
}

/// The lit part of the rail, from its start to the value.
fn fill(rail_top: f32, palette: &Palette) -> Div {
    let accent = palette.shared;
    div()
        .absolute()
        .left_0()
        .top(px(rail_top))
        .h(px(RAIL))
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
fn thumb(id: &SharedString, palette: &Palette) -> Div {
    let accent = palette.shared;
    div()
        .absolute()
        .top(px((BAND - THUMB) / 2.0))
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
    use gpui::{point, size};

    use super::*;

    #[test]
    fn keys_move_the_value_by_one_and_clamp() {
        let value = Percent::new(50);
        assert_eq!(slider_step_for_key(value, "right"), Some(Percent::new(51)));
        assert_eq!(slider_step_for_key(value, "left"), Some(Percent::new(49)));
        assert_eq!(slider_step_for_key(value, "pageup"), Some(Percent::new(60)));
        assert_eq!(
            slider_step_for_key(value, "pagedown"),
            Some(Percent::new(40))
        );
        assert_eq!(slider_step_for_key(value, "home"), Some(Percent::new(0)));
        assert_eq!(slider_step_for_key(value, "end"), Some(Percent::new(100)));
        assert_eq!(
            slider_step_for_key(Percent::new(100), "up"),
            Some(Percent::new(100))
        );
        assert_eq!(
            slider_step_for_key(Percent::new(3), "pagedown"),
            Some(Percent::new(0))
        );
        assert_eq!(slider_step_for_key(value, "a"), None);
    }

    #[test]
    fn the_pointer_picks_the_nearest_whole_percent() {
        // A 200 px rail from x = 100.
        assert_eq!(value_at(100.0, 100.0, 200.0), Percent::new(0));
        assert_eq!(value_at(300.0, 100.0, 200.0), Percent::new(100));
        assert_eq!(value_at(200.0, 100.0, 200.0), Percent::new(50));
        assert_eq!(value_at(201.2, 100.0, 200.0), Percent::new(51));
        assert_eq!(value_at(200.9, 100.0, 200.0), Percent::new(50));
        // Beyond the ends, and a rail with no length.
        assert_eq!(value_at(-40.0, 100.0, 200.0), Percent::new(0));
        assert_eq!(value_at(900.0, 100.0, 200.0), Percent::new(100));
        assert_eq!(value_at(150.0, 100.0, 0.0), Percent::new(0));
    }

    #[test]
    fn the_rail_is_inset_from_the_band_by_half_a_thumb() {
        let band = Bounds {
            origin: point(gpui::px(10.0), gpui::px(0.0)),
            size: size(gpui::px(100.0 + THUMB), gpui::px(BAND)),
        };
        let start = 10.0 + THUMB / 2.0;
        assert_eq!(value_in(gpui::px(start), band), Percent::new(0));
        assert_eq!(value_in(gpui::px(start + 25.0), band), Percent::new(25));
        assert_eq!(value_in(gpui::px(start + 100.0), band), Percent::new(100));
        assert_eq!(value_in(gpui::px(10.0), band), Percent::new(0));
    }
}
