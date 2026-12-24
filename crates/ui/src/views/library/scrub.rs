//! The position of a video, on a rail as long as the video: a press goes
//! there, a drag follows the pointer. The arrows move by five seconds,
//! Page Up and Page Down by thirty, Home and End to the ends.
//!
//! The percentage slider moves by whole percents, half a minute of an hour
//! long recording: too coarse for this.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    canvas, div, linear_color_stop, linear_gradient, prelude::*, relative, Bounds, Div,
    DragMoveEvent, FocusHandle, KeyDownEvent, MouseButton, Pixels, Render, Role, SharedString,
    Stateful, Window,
};

use crate::components::{focus_ring, OnChange};
use crate::theme::Palette;
use crate::tokens::{control, px, radius};

/// Height of the band the pointer takes.
const BAND: f32 = control::SM;
/// Rail thickness.
const RAIL: f32 = 6.0;
/// Thumb diameter.
const THUMB: f32 = 14.0;
/// What an arrow moves by.
pub(super) const STEP: Duration = Duration::from_secs(5);
/// What a Page key moves by.
const PAGE: Duration = Duration::from_secs(30);

/// Where `key` goes from `at`, in a video `length` long.
pub(super) fn position_for_key(at: Duration, length: Duration, key: &str) -> Option<Duration> {
    let to = match key {
        "left" | "down" => at.saturating_sub(STEP),
        "right" | "up" => at + STEP,
        "pagedown" => at.saturating_sub(PAGE),
        "pageup" => at + PAGE,
        "home" => Duration::ZERO,
        "end" => length,
        _ => return None,
    };
    Some(to.min(length))
}

/// `at` as a clock reads it: `1:05`, `1:02:09`.
pub(super) fn clock(at: Duration) -> String {
    let seconds = at.as_secs();
    let (hours, minutes, seconds) = (seconds / 3_600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// How far `at` is in `length`, from 0 to 1.
fn share(at: Duration, length: Duration) -> f32 {
    if length.is_zero() {
        0.0
    } else {
        at.div_duration_f32(length).clamp(0.0, 1.0)
    }
}

/// The time under the pointer at `x` on a rail laid out at `bounds`.
fn time_at(x: Pixels, bounds: Bounds<Pixels>, length: Duration) -> Duration {
    let width = f32::from(bounds.size.width);
    if width <= 0.0 {
        return Duration::ZERO;
    }
    let share = (f32::from(x - bounds.origin.x) / width).clamp(0.0, 1.0);
    length.mul_f32(share).min(length)
}

/// What a drag carries: that it started on the rail.
#[derive(Debug, Clone)]
struct Scrubbing;

/// What a drag shows under the pointer: nothing, the thumb moves instead.
struct NoPreview;

impl Render for NoPreview {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<'_, Self>) -> impl IntoElement {
        gpui::Empty
    }
}

/// The rail of a video at `at` of `length`, called `name`; every position
/// asked for goes to `on_seek`.
pub(super) fn scrub(
    at: Duration,
    length: Duration,
    name: &'static str,
    focus: &FocusHandle,
    ringed: bool,
    palette: &Palette,
    on_seek: &OnChange<Duration>,
) -> Stateful<Div> {
    let shared = palette.shared;
    let bounds: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::default();
    let measured = Rc::clone(&bounds);
    let measure = canvas(
        move |laid_out, _, _| measured.set(Some(laid_out)),
        |_, (), _, _| {},
    )
    .absolute()
    .size_full();
    let (on_key, on_press, on_drag) = (on_seek.clone(), on_seek.clone(), on_seek.clone());
    let there = share(at, length);
    let value: SharedString = format!("{} / {}", clock(at), clock(length)).into();
    let top = (BAND - RAIL) / 2.0;
    div()
        .id("library-scrub")
        .track_focus(focus)
        .role(Role::Slider)
        .aria_label(name)
        .aria_value(value)
        .aria_numeric_value(at.as_secs_f64())
        .aria_min_numeric_value(0.0)
        .aria_max_numeric_value(length.as_secs_f64())
        .aria_numeric_value_step(STEP.as_secs_f64())
        .relative()
        .flex_1()
        .min_w(px(0.0))
        .h(px(BAND))
        .cursor_pointer()
        .debug_selector(|| "library-scrub".to_owned())
        .child(measure)
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(top))
                .h(px(RAIL))
                .rounded_full()
                .bg(palette.well)
                .border_1()
                .border_color(palette.control_border),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .top(px(top))
                .h(px(RAIL))
                .w(relative(there))
                .rounded_full()
                .bg(linear_gradient(
                    90.0,
                    linear_color_stop(shared.accent_bottom, 0.0),
                    linear_color_stop(shared.accent_hover, 1.0),
                )),
        )
        .child(
            div()
                .absolute()
                .top(px((BAND - THUMB) / 2.0))
                .left(relative(there))
                .ml(px(-THUMB / 2.0))
                .size(px(THUMB))
                .rounded_full()
                .bg(shared.knob_top)
                .border_1()
                .border_color(palette.control_border),
        )
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            if event.keystroke.modifiers.modified() {
                return;
            }
            if let Some(to) = position_for_key(at, length, event.keystroke.key.as_str()) {
                on_key(to, window, cx);
                cx.stop_propagation();
            }
        })
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            if let Some(laid_out) = bounds.get() {
                on_press(time_at(event.position.x, laid_out, length), window, cx);
            }
        })
        .on_drag(Scrubbing, |_: &Scrubbing, _, _, cx| cx.new(|_| NoPreview))
        .on_drag_move(move |event: &DragMoveEvent<Scrubbing>, window, cx| {
            let to = time_at(event.event.position.x, event.bounds, length);
            on_drag(to, window, cx);
        })
        .when(ringed, |rail| {
            rail.child(focus_ring(radius::MD, 0.0, palette))
        })
}

#[cfg(test)]
mod tests {
    use gpui::{point, size};

    use super::*;

    #[test]
    fn a_clock_shows_hours_only_when_there_are_some() {
        let said = |seconds| clock(Duration::from_secs(seconds));
        assert_eq!(said(0), "0:00");
        assert_eq!(said(65), "1:05");
        assert_eq!(said(3_729), "1:02:09");
    }

    #[test]
    fn keys_stay_within_the_video() {
        let at = |at, key| {
            position_for_key(Duration::from_secs(at), Duration::from_secs(60), key)
                .map(|to| to.as_secs())
        };
        assert_eq!(at(10, "right"), Some(15));
        assert_eq!(at(3, "left"), Some(0));
        assert_eq!(at(50, "pageup"), Some(60));
        assert_eq!(at(50, "home"), Some(0));
        assert_eq!(at(50, "end"), Some(60));
        assert_eq!(at(50, "a"), None);
    }

    #[test]
    fn a_press_takes_the_time_under_the_pointer() {
        let raw = gpui::px;
        let rail = Bounds::new(point(raw(100.0), raw(0.0)), size(raw(200.0), raw(24.0)));
        let time = |x| time_at(raw(x), rail, Duration::from_secs(100)).as_secs_f32();
        assert!((time(150.0) - 25.0).abs() < 0.01);
        assert!(time(0.0) < 0.01 && time(900.0) > 99.9);
        let flat = Bounds::new(point(raw(0.0), raw(0.0)), size(raw(0.0), raw(24.0)));
        assert_eq!(
            time_at(raw(5.0), flat, Duration::from_secs(9)),
            Duration::ZERO
        );
    }
}
