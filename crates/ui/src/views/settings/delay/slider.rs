//! A slider over the whole delay range, 0 to 1200 s: by the second on the
//! Instant Delay page, or on a scale that gives most of its room to the
//! short delays, in the panel of the transport bar ([`DelayScale`]).
//!
//! The rail, fill and thumb follow the percentage slider's look (a 3:1
//! outline, a lit fill and a pearl thumb), without its springs: a delay
//! moves where it is set. Pressing on the band takes the second under
//! the pointer and dragging follows it. On the even scale the arrow keys
//! move one second, Page Up and Page Down one minute, Home and End go to
//! off and to the maximum. A screen reader meets a slider from 0 to 1200 by 1, its value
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
/// Thumb diameter: the rail is inset by half of it at each end.
pub(in crate::views) const THUMB: f32 = 18.0;
/// Seconds the Page keys move.
const PAGE: i64 = 60;

/// The delay a key moves the slider to, or `None` for keys it leaves to
/// others.
fn even_step(value: StreamDelay, key: &str) -> Option<StreamDelay> {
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

/// The delays [`DelayScale::Stops`] spreads evenly over the rail.
pub(in crate::views) const STOPS: [u32; 6] = [0, 15, 30, 60, 300, 1200];

/// The place of the last of the [`STOPS`].
const LAST_STOP: u32 = 5;

/// How the delays are spread over the rail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::views) enum DelayScale {
    /// Every second takes the same room.
    Even,
    /// The [`STOPS`] are evenly spaced, so that short delays are easy to
    /// set: by the second up to 1 minute, by 5 s up to 5 minutes, then by
    /// 30 s.
    Stops,
}

/// The step of [`DelayScale::Stops`] on the side of `seconds` where the
/// delays are longer.
const fn grain_above(seconds: u32) -> u32 {
    match seconds {
        0..60 => 1,
        60..300 => 5,
        _ => 30,
    }
}

/// `seconds` as a coordinate.
fn coordinate(seconds: u32) -> f32 {
    f32::from(u16::try_from(seconds).unwrap_or(u16::MAX))
}

/// The multiple of `grain` nearest to `seconds`, within the limit.
fn nearest(seconds: f32, grain: u32) -> StreamDelay {
    #[allow(clippy::cast_possible_truncation)] // 0 to 1200, rounded
    let steps = (seconds / coordinate(grain)).round() as i64;
    StreamDelay::OFF.stepped(steps * i64::from(grain))
}

impl DelayScale {
    /// How far along the rail `value` is, from 0 to 1.
    pub(in crate::views) fn place(self, value: StreamDelay) -> f32 {
        let seconds = value.seconds();
        if self == Self::Even {
            return coordinate(seconds) / coordinate(StreamDelay::MAX_SECONDS);
        }
        let mut before = 0.0;
        for pair in STOPS.windows(2) {
            if seconds <= pair[1] {
                let within = coordinate(seconds.saturating_sub(pair[0]));
                return (before + within / coordinate(pair[1] - pair[0])) / coordinate(LAST_STOP);
            }
            before += 1.0;
        }
        1.0
    }

    /// The delay `fraction` of the way along the rail.
    pub(in crate::views) fn value(self, fraction: f32) -> StreamDelay {
        let fraction = fraction.clamp(0.0, 1.0);
        if self == Self::Even {
            return nearest(fraction * coordinate(StreamDelay::MAX_SECONDS), 1);
        }
        let at = fraction * coordinate(LAST_STOP);
        let mut before = 0.0;
        for pair in STOPS.windows(2) {
            if at <= before + 1.0 {
                let from = coordinate(pair[0]);
                let seconds = from + (at - before) * (coordinate(pair[1]) - from);
                let grain = match seconds {
                    long if long > 300.0 => 30,
                    middling if middling > 60.0 => 5,
                    _ => 1,
                };
                return nearest(seconds, grain);
            }
            before += 1.0;
        }
        StreamDelay::MAX
    }

    /// The delay a key moves the slider to from `value`, or `None` for
    /// keys it leaves to others. On [`Self::Stops`] the arrows go to the
    /// next delay the pointer can pick, the Page keys to the next stop.
    pub(in crate::views) fn step_for_key(
        self,
        value: StreamDelay,
        key: &str,
    ) -> Option<StreamDelay> {
        if self == Self::Even {
            return even_step(value, key);
        }
        let now = value.seconds();
        let next = match key {
            "left" | "down" => {
                let below = now.saturating_sub(1);
                below / grain_above(below) * grain_above(below)
            }
            "right" | "up" => (now / grain_above(now) + 1) * grain_above(now),
            "pageup" => STOPS.into_iter().find(|stop| *stop > now)?,
            "pagedown" => STOPS.into_iter().rev().find(|stop| *stop < now)?,
            "home" => 0,
            "end" => StreamDelay::MAX_SECONDS,
            _ => return None,
        };
        Some(StreamDelay::OFF.stepped(i64::from(next)))
    }
}

/// The delay nearest to the pointer at `x` on a rail that starts at
/// `start` and is `width` long; beyond its ends it holds at them.
fn value_at(scale: DelayScale, x: f32, start: f32, width: f32) -> StreamDelay {
    if width > 0.0 {
        scale.value((x - start) / width)
    } else {
        StreamDelay::OFF
    }
}

/// The value under the pointer at `x` on the band `bounds`: the rail is
/// inset by half a thumb at each end, where the thumb overhangs it.
fn value_in(scale: DelayScale, x: Pixels, bounds: Bounds<Pixels>) -> StreamDelay {
    let thumb = f32::from(px(THUMB));
    value_at(
        scale,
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
pub(in crate::views) fn delay_slider(
    id: &'static str,
    scale: DelayScale,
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
            if let Some(next) = scale.step_for_key(value, event.keystroke.key.as_str()) {
                cx.stop_propagation();
                if next != value {
                    on_key(next, window, cx);
                }
            }
        })
        .child(band(id, scale, value, palette, on_change));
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
    scale: DelayScale,
    value: StreamDelay,
    palette: &Palette,
    on_change: &OnChange<StreamDelay>,
) -> Stateful<Div> {
    let fraction = scale.place(value);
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
                let next = value_in(scale, event.position.x, laid_out);
                if next != value {
                    on_press(next, window, cx);
                }
            }
        })
        .on_drag(DelayDrag, |_, _, _, cx| cx.new(|_| NoPreview))
        .on_drag_move(move |event: &DragMoveEvent<DelayDrag>, window, cx| {
            let next = value_in(scale, event.event.position.x, event.bounds);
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
        assert_eq!(even_step(at, "right"), Some(delay(91)));
        assert_eq!(even_step(at, "up"), Some(delay(91)));
        assert_eq!(even_step(at, "left"), Some(delay(89)));
        assert_eq!(even_step(at, "down"), Some(delay(89)));
        assert_eq!(even_step(at, "pageup"), Some(delay(150)));
        assert_eq!(even_step(at, "pagedown"), Some(delay(30)));
        assert_eq!(even_step(at, "home"), Some(StreamDelay::OFF));
        assert_eq!(even_step(at, "end"), Some(StreamDelay::MAX));
        assert_eq!(even_step(at, "tab"), None);
        // Held at the ends.
        assert_eq!(even_step(StreamDelay::OFF, "left"), Some(StreamDelay::OFF));
        assert_eq!(even_step(delay(30), "pagedown"), Some(StreamDelay::OFF));
        assert_eq!(even_step(StreamDelay::MAX, "right"), Some(StreamDelay::MAX));
        assert_eq!(even_step(delay(1170), "pageup"), Some(StreamDelay::MAX));
    }

    #[test]
    fn the_pointer_picks_the_nearest_second_and_holds_at_the_ends() {
        assert_eq!(
            value_at(DelayScale::Even, 0.0, 0.0, 1200.0),
            StreamDelay::OFF
        );
        assert_eq!(value_at(DelayScale::Even, 90.4, 0.0, 1200.0), delay(90));
        assert_eq!(value_at(DelayScale::Even, 90.6, 0.0, 1200.0), delay(91));
        assert_eq!(
            value_at(DelayScale::Even, 1200.0, 0.0, 1200.0),
            StreamDelay::MAX
        );
        assert_eq!(
            value_at(DelayScale::Even, -50.0, 0.0, 1200.0),
            StreamDelay::OFF
        );
        assert_eq!(
            value_at(DelayScale::Even, 5000.0, 0.0, 1200.0),
            StreamDelay::MAX
        );
        assert_eq!(value_at(DelayScale::Even, 160.0, 10.0, 300.0), delay(600));
        assert_eq!(value_at(DelayScale::Even, 10.0, 0.0, 0.0), StreamDelay::OFF);
    }

    #[test]
    fn the_stops_are_evenly_spaced_and_short_delays_have_the_room() {
        let scale = DelayScale::Stops;
        for (place, seconds) in (0_u8..).zip(STOPS) {
            let at = f32::from(place) / 5.0;
            assert!((scale.place(delay(seconds)) - at).abs() < 1e-5, "{seconds}");
            assert_eq!(scale.value(at), delay(seconds));
        }
        assert_eq!(LAST_STOP as usize, STOPS.len() - 1);
        assert!(scale.place(delay(60)) > 0.59);
        // Rounded to what each part of the rail can be set to.
        assert_eq!(scale.value(0.1), delay(8));
        assert_eq!(scale.value(0.7), delay(180));
        assert_eq!(scale.value(0.704), delay(185));
        assert_eq!(scale.value(0.9), delay(750));
        assert_eq!(scale.value(-1.0), StreamDelay::OFF);
        assert_eq!(scale.value(2.0), StreamDelay::MAX);
        // What the pointer can pick comes back from where it is drawn.
        for seconds in (0..60)
            .chain((60..300).step_by(5))
            .chain((300..=1200).step_by(30))
        {
            assert_eq!(scale.value(scale.place(delay(seconds))), delay(seconds));
        }
    }

    #[test]
    fn keys_on_the_stops_go_to_the_next_delay_the_pointer_can_pick() {
        let step = |from, key| DelayScale::Stops.step_for_key(delay(from), key);
        for (low, high) in [
            (0, 1),
            (59, 60),
            (60, 65),
            (295, 300),
            (300, 330),
            (1170, 1200),
        ] {
            assert_eq!(step(low, "right"), Some(delay(high)), "{low}");
            assert_eq!(step(high, "left"), Some(delay(low)), "{high}");
        }
        // A delay typed between two of them.
        assert_eq!(step(62, "up"), Some(delay(65)));
        assert_eq!(step(62, "down"), Some(delay(60)));
        assert_eq!(step(310, "left"), Some(delay(300)));
        assert_eq!(step(0, "left"), Some(StreamDelay::OFF));
        assert_eq!(step(1200, "right"), Some(StreamDelay::MAX));
        assert_eq!(step(20, "pageup"), Some(delay(30)));
        assert_eq!(step(20, "pagedown"), Some(delay(15)));
        assert_eq!(step(20, "home"), Some(StreamDelay::OFF));
        assert_eq!(step(20, "end"), Some(StreamDelay::MAX));
        assert_eq!(step(20, "enter"), None);
    }
}
