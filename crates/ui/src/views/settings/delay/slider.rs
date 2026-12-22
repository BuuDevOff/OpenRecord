//! A slider over the whole delay range, 0 to 1200 s, by the second.
//!
//! The rail, fill and thumb follow the percentage slider's look (a 3:1
//! outline, a lit fill and a pearl thumb), without its springs: a delay
//! moves where it is set. Pressing on the band takes the second under
//! the pointer and dragging follows it. The arrow keys move one second,
//! Page Up and Page Down one minute, Home and End go to off and to the
//! maximum. A screen reader meets a slider from 0 to 1200 by 1, its value
//! as a number and as the text the page shows ("90 s" or "01:30"); its
//! increment and decrement actions move one second.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    canvas, div, prelude::*, relative, AccessibleAction, Bounds, Div, DragMoveEvent, ElementId,
    FocusHandle, KeyDownEvent, MouseButton, Pixels, Render, Role, SharedString, Stateful, Window,
};
use openrecord_domain::stream::delay::StreamDelay;

use crate::components::{focus_ring, OnChange};
use crate::theme::Palette;
use crate::tokens::{control, px, radius, spacing};

/// Height of the band the pointer takes.
const BAND: f32 = control::SM;
/// Rail thickness.
const RAIL: f32 = 6.0;
/// Thumb diameter.
const THUMB: f32 = 18.0;
/// Seconds the Page keys move.
const PAGE: i64 = 60;

/// The delay a key moves the slider to, or `None` for keys it leaves to
/// others.
pub(super) fn step_for_key(value: StreamDelay, key: &str) -> Option<StreamDelay> {
    match key {
        "left" | "down" => Some(value.stepped(-1)),
        "right" | "up" => Some(value.stepped(1)),
        "pageup" => Some(value.stepped(PAGE)),
        "pagedown" => Some(value.stepped(-PAGE)),
        "home" => Some(StreamDelay::OFF),
        "end" => Some(StreamDelay::MAX),
        _ => None,
    }
}

/// The whole second nearest to the pointer at `x` on a rail that starts
/// at `start` and is `width` long; beyond its ends it holds at them.
pub(super) fn value_at(x: f32, start: f32, width: f32) -> StreamDelay {
    let fraction = if width > 0.0 {
        ((x - start) / width).clamp(0.0, 1.0)
    } else {
        0.0
    };
    #[allow(clippy::cast_possible_truncation)] // 0 to 1200, rounded
    let seconds = (f64::from(fraction) * f64::from(StreamDelay::MAX_SECONDS)).round() as i64;
    StreamDelay::OFF.stepped(seconds)
}

/// The value under the pointer at `x` on the band `bounds`: the rail is
/// inset by half a thumb at each end, where the thumb overhangs it.
fn value_in(x: Pixels, bounds: Bounds<Pixels>) -> StreamDelay {
    let thumb = f32::from(px(THUMB));
    value_at(
        f32::from(x),
        f32::from(bounds.origin.x) + thumb / 2.0,
        f32::from(bounds.size.width) - thumb,
    )
}

/// What a drag of the thumb carries.
#[derive(Debug, Clone, Copy)]
struct DelayDrag;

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

/// A slider named `name` showing `value`, read as `readout`; every change
/// goes to `on_change`. `ringed` draws the focus ring.
#[allow(clippy::too_many_arguments)] // one slider, each part named
pub(super) fn delay_slider(
    id: &'static str,
    value: StreamDelay,
    readout: SharedString,
    name: SharedString,
    focus: &FocusHandle,
    ringed: bool,
    palette: &Palette,
    on_change: &OnChange<StreamDelay>,
) -> Stateful<Div> {
    let (on_key, on_up, on_down) = (on_change.clone(), on_change.clone(), on_change.clone());
    let slider = div()
        .id(id)
        .track_focus(focus)
        .role(Role::Slider)
        .aria_label(name)
        .aria_numeric_value(f64::from(value.seconds()))
        .aria_min_numeric_value(0.0)
        .aria_max_numeric_value(f64::from(StreamDelay::MAX_SECONDS))
        .aria_numeric_value_step(1.0)
        .aria_value(readout)
        .on_a11y_action(AccessibleAction::Increment, move |_, window, cx| {
            if value != StreamDelay::MAX {
                on_up(value.stepped(1), window, cx);
            }
        })
        .on_a11y_action(AccessibleAction::Decrement, move |_, window, cx| {
            if !value.is_off() {
                on_down(value.stepped(-1), window, cx);
            }
        })
        .relative()
        .flex()
        .items_center()
        .w_full()
        .px(px(spacing::XS))
        .py(px(2.0))
        .rounded(px(radius::MD))
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            if event.keystroke.modifiers.modified() {
                return;
            }
            if let Some(next) = step_for_key(value, event.keystroke.key.as_str()) {
                cx.stop_propagation();
                if next != value {
                    on_key(next, window, cx);
                }
            }
        })
        .child(band(id, value, palette, on_change));
    if ringed {
        slider.child(focus_ring(radius::MD, 0.0, palette))
    } else {
        slider
    }
}

/// The band the rail, the fill and the thumb sit in, which takes the
/// pointer.
fn band(
    id: &'static str,
    value: StreamDelay,
    palette: &Palette,
    on_change: &OnChange<StreamDelay>,
) -> Stateful<Div> {
    let fraction = f32::from(u16::try_from(value.seconds()).unwrap_or(u16::MAX))
        / f32::from(u16::try_from(StreamDelay::MAX_SECONDS).unwrap_or(u16::MAX));
    let half_thumb = THUMB / 2.0;
    let rail_top = (BAND - RAIL) / 2.0;
    // Where the band was laid out, for presses: a press event carries
    // the pointer, not the bounds of what was pressed.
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
    let (on_press, on_drag) = (on_change.clone(), on_change.clone());
    let track = div()
        .absolute()
        .left(px(half_thumb))
        .right(px(half_thumb))
        .top_0()
        .bottom_0()
        .child(
            div()
                .absolute()
                .left_0()
                .top(px(rail_top))
                .h(px(RAIL))
                .w(relative(fraction))
                .rounded_full()
                .bg(palette.shared.accent)
                .border_1()
                .border_color(palette.lit_edge),
        )
        .child(
            div()
                .absolute()
                .left(relative(fraction))
                .top(px((BAND - THUMB) / 2.0))
                .ml(px(-half_thumb))
                .size(px(THUMB))
                .rounded_full()
                .bg(palette.shared.knob_top)
                .border_1()
                .border_color(palette.control_border),
        );
    div()
        .id(ElementId::from((SharedString::new_static(id), 1_usize)))
        .debug_selector(move || id.to_owned())
        .relative()
        .flex_1()
        .h(px(BAND))
        .cursor_pointer()
        .child(measure)
        .child(
            div()
                .absolute()
                .left(px(half_thumb))
                .right(px(half_thumb))
                .top(px(rail_top))
                .h(px(RAIL))
                .rounded_full()
                .bg(palette.well)
                .border_1()
                .border_color(palette.control_border),
        )
        .child(track)
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            if let Some(laid_out) = bounds.get() {
                let next = value_in(event.position.x, laid_out);
                if next != value {
                    on_press(next, window, cx);
                }
            }
        })
        .on_drag(DelayDrag, |_, _, _, cx| cx.new(|_| NoPreview))
        .on_drag_move(move |event: &DragMoveEvent<DelayDrag>, window, cx| {
            let next = value_in(event.event.position.x, event.bounds);
            if next != value {
                on_drag(next, window, cx);
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn delay(seconds: u32) -> StreamDelay {
        StreamDelay::from_seconds(seconds).unwrap()
    }

    #[test]
    fn keys_move_by_the_second_and_by_the_minute_within_the_limit() {
        let at = delay(90);
        assert_eq!(step_for_key(at, "right"), Some(delay(91)));
        assert_eq!(step_for_key(at, "up"), Some(delay(91)));
        assert_eq!(step_for_key(at, "left"), Some(delay(89)));
        assert_eq!(step_for_key(at, "down"), Some(delay(89)));
        assert_eq!(step_for_key(at, "pageup"), Some(delay(150)));
        assert_eq!(step_for_key(at, "pagedown"), Some(delay(30)));
        assert_eq!(step_for_key(at, "home"), Some(StreamDelay::OFF));
        assert_eq!(step_for_key(at, "end"), Some(StreamDelay::MAX));
        assert_eq!(step_for_key(at, "tab"), None);
        // Held at the ends.
        assert_eq!(
            step_for_key(StreamDelay::OFF, "left"),
            Some(StreamDelay::OFF)
        );
        assert_eq!(step_for_key(delay(30), "pagedown"), Some(StreamDelay::OFF));
        assert_eq!(
            step_for_key(StreamDelay::MAX, "right"),
            Some(StreamDelay::MAX)
        );
        assert_eq!(step_for_key(delay(1170), "pageup"), Some(StreamDelay::MAX));
    }

    #[test]
    fn the_pointer_picks_the_nearest_second_and_holds_at_the_ends() {
        assert_eq!(value_at(0.0, 0.0, 1200.0), StreamDelay::OFF);
        assert_eq!(value_at(90.4, 0.0, 1200.0), delay(90));
        assert_eq!(value_at(90.6, 0.0, 1200.0), delay(91));
        assert_eq!(value_at(1200.0, 0.0, 1200.0), StreamDelay::MAX);
        assert_eq!(value_at(-50.0, 0.0, 1200.0), StreamDelay::OFF);
        assert_eq!(value_at(5000.0, 0.0, 1200.0), StreamDelay::MAX);
        assert_eq!(value_at(160.0, 10.0, 300.0), delay(600));
        assert_eq!(value_at(10.0, 0.0, 0.0), StreamDelay::OFF);
    }
}
