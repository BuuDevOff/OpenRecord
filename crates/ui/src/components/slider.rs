//! Percentage slider.
//!
//! The visible parts are one continuous rail with a 3:1 outline, a lit
//! violet fill and a pearl thumb that catches a specular highlight. The
//! fill keeps an outline in `lit_edge` (3:1 against every panel, where
//! the violet alone can fall near 1:1), so the rail stays outlined from
//! end to end; the thumb, with the control outline, and the readout show
//! the value too (WCAG 2.2, 1.4.11).
//! Pressing anywhere on the slider takes the value under the pointer;
//! dragging follows the pointer, beyond the rail too, until the button is
//! released, and a bubble over the thumb shows the value meanwhile.
//! Values are whole percents. The thumb and the fill glide to a new value
//! on a critically damped spring, so a jump reads as a short slide and a
//! drag stays smooth; with reduced motion they move at once. The arrow,
//! Page, Home and End keys move the value when the slider has focus, and
//! the shared focus ring shows it.
//!
//! A screen reader meets a slider from 0 to 100 by 1, with its value as
//! a number and as the readout's text ("72 %"); its increment and
//! decrement actions move the value by one, as the arrow keys do. The
//! caller names it (`.aria_label(...)` on the returned slider).
//!
//! Drawing a slider formats nothing: the readout and the bubble take
//! their text from a table built at compile time, and the springs have
//! fixed names under the slider's own id.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    canvas, div, linear_color_stop, linear_gradient, prelude::*, relative, AccessibleAction,
    AnimationExt, App, Bounds, Div, ElementId, FocusHandle, Global, Hsla, KeyDownEvent,
    MouseButton, Pixels, Render, Role, SharedString, SpringAnimation, Stateful, Window,
};

use super::focus_ring::focus_ring;
use super::panel::{halo, lift, specular};
use super::OnChange;
use crate::theme::{Palette, Percent};
use crate::tokens::{
    control, elevation, font_size, glow, line_height, motion, px, radius, spacing,
};

/// Height of the band the pointer takes: the slider's hit target.
const BAND: f32 = control::SM;
/// Rail thickness.
const RAIL: f32 = 6.0;
/// Thumb diameter.
const THUMB: f32 = 18.0;
/// Diameter of the violet core of the thumb.
const CORE: f32 = 6.0;
/// Width of the value readout.
const READOUT: f32 = 56.0;
/// Width of the value bubble shown while the thumb is dragged.
const BUBBLE: f32 = 48.0;
/// Gap between the bubble and the thumb under it.
const BUBBLE_GAP: f32 = 6.0;
/// Percents the Page keys move.
const PAGE: i8 = 10;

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
    // The thumb as drawn, at the interface scale, like the measured band.
    let thumb = f32::from(px(THUMB));
    value_at(
        f32::from(x),
        f32::from(bounds.origin.x) + thumb / 2.0,
        f32::from(bounds.size.width) - thumb,
    )
}

/// "0 %" to "100 %", each as its bytes and their length.
static READOUTS: [([u8; 5], u8); 101] = readouts();

/// Build [`READOUTS`].
const fn readouts() -> [([u8; 5], u8); 101] {
    let mut table = [([0_u8; 5], 0_u8); 101];
    let mut value: u8 = 0;
    while value <= 100 {
        let mut bytes = [0_u8; 5];
        let mut len: u8 = 0;
        if value >= 100 {
            bytes[len as usize] = b'1';
            len += 1;
        }
        if value >= 10 {
            bytes[len as usize] = b'0' + (value / 10) % 10;
            len += 1;
        }
        bytes[len as usize] = b'0' + value % 10;
        bytes[len as usize + 1] = b' ';
        bytes[len as usize + 2] = b'%';
        table[value as usize] = (bytes, len + 3);
        value += 1;
    }
    table
}

/// The text of `value`, "72 %", from [`READOUTS`]: no allocation.
fn readout_text(value: Percent) -> SharedString {
    let (bytes, len) = &READOUTS[usize::from(value.get().min(100))];
    SharedString::new_static(std::str::from_utf8(&bytes[..usize::from(*len)]).unwrap_or(""))
}

/// What a slider drag carries: the id of the slider it started on, so
/// that only that slider follows it.
#[derive(Debug, Clone)]
struct SliderDrag(SharedString);

/// The slider the last pointer drag started on. It counts only while a
/// drag runs (`App::has_active_drag`): every drag ends with a mouse up,
/// which redraws the window.
#[derive(Debug, Default)]
struct DraggedSlider(Option<SharedString>);

impl Global for DraggedSlider {}

/// Whether the thumb of slider `id` is being dragged.
fn dragging(id: &SharedString, cx: &App) -> bool {
    cx.has_active_drag()
        && cx
            .try_global::<DraggedSlider>()
            .is_some_and(|dragged| dragged.0.as_ref() == Some(id))
}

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

/// A slider showing `value`; every change goes to `on_change`. `ringed`
/// draws the focus ring: the keyboard moved the focus to `focus`.
pub fn slider(
    id: impl Into<SharedString>,
    value: Percent,
    focus: &FocusHandle,
    ringed: bool,
    palette: &Palette,
    on_change: &OnChange<Percent>,
    cx: &App,
) -> Stateful<Div> {
    let id: SharedString = id.into();
    let on_key = on_change.clone();
    let on_increment = on_change.clone();
    let on_decrement = on_change.clone();
    let dragged = dragging(&id, cx);
    let slider = div()
        .id(ElementId::from((id.clone(), usize::MAX)))
        .track_focus(focus)
        .role(Role::Slider)
        .aria_numeric_value(f64::from(value.get()))
        .aria_min_numeric_value(0.0)
        .aria_max_numeric_value(100.0)
        .aria_numeric_value_step(1.0)
        .aria_value(readout_text(value))
        .on_a11y_action(AccessibleAction::Increment, move |_, window, cx| {
            let next = value.stepped(1);
            if next != value {
                on_increment(next, window, cx);
            }
        })
        .on_a11y_action(AccessibleAction::Decrement, move |_, window, cx| {
            let next = value.stepped(-1);
            if next != value {
                on_decrement(next, window, cx);
            }
        })
        .group(id.clone())
        .relative()
        .flex()
        .items_center()
        .gap(px(spacing::M))
        .w_full()
        .px(px(spacing::XS))
        .py(px(2.0))
        .rounded(px(radius::MD))
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            if let Some(next) = slider_step_for_key(value, event.keystroke.key.as_str()) {
                if next != value {
                    on_key(next, window, cx);
                }
                cx.stop_propagation();
            }
        })
        .child(band(&id, value, dragged, palette, on_change))
        .child(readout(value, palette));
    #[cfg(test)]
    let slider = slider.debug_selector(|| "slider".to_owned());
    if ringed {
        // The ring is laid over the slider, which has no border: the
        // slider keeps its size and nothing around it moves.
        let ring = focus_ring(radius::MD, 0.0, palette);
        #[cfg(test)]
        let ring = ring.debug_selector(|| "slider-ring".to_owned());
        slider.child(ring)
    } else {
        slider
    }
}

/// The band the rail, the fill and the thumb sit in, and that takes the
/// pointer: a press sets the value, a drag follows it.
fn band(
    id: &SharedString,
    value: Percent,
    dragged: bool,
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
    let followed = id.clone();
    let rail = div()
        .absolute()
        .left(px(half_thumb))
        .right(px(half_thumb))
        .top(px(rail_top))
        .h(px(RAIL))
        .rounded_full()
        .bg(palette.well)
        .border_1()
        .border_color(palette.control_border);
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
                .child(glide(true, fraction, fill(rail_top, palette)))
                .child(glide(
                    false,
                    fraction,
                    thumb(id, value, dragged, palette),
                )),
        )
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            if let Some(laid_out) = bounds.get() {
                let next = value_in(event.position.x, laid_out);
                if next != value {
                    on_press(next, window, cx);
                }
            }
        })
        .on_drag(SliderDrag(id.clone()), |drag: &SliderDrag, _, _, cx| {
            cx.set_global(DraggedSlider(Some(drag.0.clone())));
            cx.new(|_| NoPreview)
        })
        .on_drag_move(move |event: &gpui::DragMoveEvent<SliderDrag>, window, cx| {
            if event.drag(cx).0 != followed {
                return;
            }
            let next = value_in(event.event.position.x, event.bounds);
            if next != value {
                on_drag(next, window, cx);
            }
        })
}

/// The fill (`is_fill`) or the thumb, placed at `fraction` of the rail
/// through a spring: the fill takes it as its width, the thumb as its
/// position. The springs are named once per slider: the band's id sets
/// them apart.
fn glide(is_fill: bool, fraction: f32, element: Div) -> impl IntoElement {
    let key = if is_fill {
        "slider-fill"
    } else {
        "slider-thumb"
    };
    element.with_spring(
        key,
        SpringAnimation::new(motion::GLIDE).to(fraction),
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

/// The lit part of the rail, from its start to the value, outlined like
/// the rest of the rail but in the lit outline.
fn fill(rail_top: f32, palette: &Palette) -> Div {
    let shared = palette.shared;
    let fill = div()
        .absolute()
        .left_0()
        .top(px(rail_top))
        .h(px(RAIL))
        .rounded_full()
        .border_1()
        .border_color(palette.lit_edge)
        .bg(linear_gradient(
            90.0,
            linear_color_stop(shared.accent_bottom, 0.0),
            linear_color_stop(shared.accent_hover, 1.0),
        ))
        .shadow(vec![
            gpui::BoxShadow::new(px(0.0), px(1.0), shared.accent_rim).inset(),
            halo(&shared, glow::REST),
        ]);
    #[cfg(test)]
    let fill = fill.debug_selector(|| "slider-fill".to_owned());
    fill
}

/// The pearl thumb with its highlight and violet core, centred on the
/// value; the value bubble rides on it while it is dragged.
fn thumb(id: &SharedString, value: Percent, dragged: bool, palette: &Palette) -> Div {
    let shared = palette.shared;
    let level = if dragged { glow::ACTIVE } else { glow::REST };
    let thumb = div()
        .absolute()
        .top(px((BAND - THUMB) / 2.0))
        .ml(px(-THUMB / 2.0))
        .size(px(THUMB))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(pearl(shared.knob_top, shared.knob_bottom))
        .border_1()
        .border_color(palette.control_border)
        .shadow(vec![lift(elevation::KNOB), halo(&shared, level)])
        .child(specular(THUMB))
        .child(
            div()
                .size(px(CORE))
                .rounded_full()
                .bg(shared.accent)
                .group_hover(id.clone(), move |style| style.bg(shared.accent_hover)),
        );
    #[cfg(test)]
    let thumb = thumb.debug_selector(|| "slider-thumb".to_owned());
    if dragged {
        thumb.child(bubble(value, palette))
    } else {
        thumb
    }
}

/// The value in a small floating bubble over the thumb.
fn bubble(value: Percent, palette: &Palette) -> Div {
    // Positions count from inside the thumb's 1 px border.
    let inner = THUMB - 2.0;
    let bubble = div()
        .absolute()
        .bottom(px(inner + BUBBLE_GAP))
        .left(px((inner - BUBBLE) / 2.0))
        .w(px(BUBBLE))
        .h(px(control::SM))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(radius::SM))
        .bg(palette.panel_strong)
        .border_1()
        .border_color(palette.control_border)
        .shadow(vec![lift(elevation::OVERLAY)])
        .text_size(px(font_size::LABEL))
        .line_height(px(line_height::LABEL))
        .text_color(palette.text)
        .child(readout_text(value));
    #[cfg(test)]
    let bubble = bubble.debug_selector(|| "slider-bubble".to_owned());
    bubble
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
        .text_size(px(font_size::LABEL))
        .line_height(px(line_height::LABEL))
        .text_color(palette.text)
        .child(readout_text(value))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::{point, size, Modifiers};

    use super::super::headless::{self, bounds, centre, frames};
    use super::*;
    use crate::views::a11y_audit;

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

    #[test]
    fn every_readout_reads_its_value() {
        for value in 0..=100_u8 {
            let expected = [value.to_string(), "%".to_owned()].join(" ");
            assert_eq!(readout_text(Percent::new(value)).as_ref(), expected);
        }
    }

    /// The host of the headless tests: the slider's value, how many
    /// changes it reported, and its focus once a test gives it one.
    struct State {
        value: Percent,
        changes: Rc<RefCell<Vec<Percent>>>,
        focus: Option<FocusHandle>,
    }

    /// A slider 300 px wide in a headless window, at `value`.
    fn open(value: Percent) -> (gpui::VisualTestContext, gpui::Entity<headless::Host<State>>) {
        let palette = headless::palette();
        headless::open(
            State {
                value,
                changes: Rc::default(),
                focus: None,
            },
            move |state, window, cx| {
                let focus = state.focus.clone().unwrap_or_else(|| cx.focus_handle());
                // Ringed as the views ring it: the keyboard moved the
                // focus there.
                let ringed = focus.is_focused(window) && window.last_input_was_keyboard();
                let changes = Rc::clone(&state.changes);
                let entity = cx.entity();
                let on_change: OnChange<Percent> = Rc::new(move |next, _, cx| {
                    changes.borrow_mut().push(next);
                    entity.update(cx, |host, cx| {
                        host.state.value = next;
                        cx.notify();
                    });
                });
                div()
                    .w(gpui::px(300.0))
                    .child(slider(
                        "test",
                        state.value,
                        &focus,
                        ringed,
                        &palette,
                        &on_change,
                        cx,
                    ))
                    .into_any_element()
            },
        )
    }

    #[test]
    fn a_screen_reader_reads_a_slider_with_its_value() {
        let (mut cx, _) = open(Percent::new(72));
        cx.simulate_accessibility_activation();
        frames(&mut cx, 2);
        let tree = a11y_audit::tree(&mut cx);
        let slider = tree
            .nodes
            .iter()
            .find(|node| node.role == "Slider")
            .expect("the slider is a node");
        assert!(slider.numeric, "it carries its value as a number");
        assert_eq!(slider.value.as_deref(), Some("72 %"));
        assert!(slider.actions.iter().any(|action| action == "Increment"));
        assert!(slider.actions.iter().any(|action| action == "Decrement"));
    }

    #[test]
    fn the_thumb_travels_the_band_less_one_thumb() {
        for (value, at_end) in [(0, false), (100, true)] {
            let (mut cx, _) = open(Percent::new(value));
            let band = bounds(&mut cx, "test");
            let thumb = bounds(&mut cx, "slider-thumb");
            let left = f32::from(thumb.origin.x - band.origin.x);
            let travel = f32::from(band.size.width) - THUMB;
            let expected = if at_end { travel } else { 0.0 };
            assert!(
                (left - expected).abs() < 0.01,
                "value {value}: thumb at {left}, expected {expected}"
            );
            assert!((f32::from(thumb.size.width) - THUMB).abs() < 0.01);
            // The band is the hit target: a control height, at least
            // 24 x 24 px (WCAG 2.5.8).
            assert!((f32::from(band.size.height) - control::SM).abs() < 0.01);
            assert!(f32::from(band.size.height) >= control::MIN_TARGET);
            assert!(f32::from(band.size.width) >= control::MIN_TARGET);
        }
    }

    #[test]
    fn the_outlined_fill_runs_from_the_rail_start_to_the_thumb() {
        // The fill carries the lit outline (`lit_edge`, 3:1 on every
        // panel), so the rail is outlined end to end: the control outline
        // past the thumb, the lit outline before it.
        for value in [25_u8, 75] {
            let (mut cx, _) = open(Percent::new(value));
            let band = bounds(&mut cx, "test");
            let fill = bounds(&mut cx, "slider-fill");
            let thumb = bounds(&mut cx, "slider-thumb");
            let start = f32::from(fill.origin.x - band.origin.x);
            assert!((start - THUMB / 2.0).abs() < 0.01, "fill starts at {start}");
            let end = f32::from(fill.right());
            let centre = f32::from(thumb.origin.x) + THUMB / 2.0;
            assert!(
                (end - centre).abs() < 0.51,
                "value {value}: fill ends at {end}, thumb centre {centre}"
            );
            assert!((f32::from(fill.size.height) - RAIL).abs() < 0.01);
        }
    }

    #[test]
    fn a_drag_shows_the_value_bubble_until_release() {
        let (mut cx, host) = open(Percent::new(50));
        assert!(cx.debug_bounds("slider-bubble").is_none());
        let band = bounds(&mut cx, "test");
        let rail = f32::from(band.size.width) - THUMB;
        let at = |percent: f32| {
            point(
                band.origin.x + gpui::px(THUMB / 2.0 + rail * percent / 100.0),
                band.origin.y + band.size.height / 2.0,
            )
        };
        let left = MouseButton::Left;
        cx.simulate_mouse_down(at(50.0), left, Modifiers::none());
        cx.simulate_mouse_move(at(60.0), left, Modifiers::none());
        cx.simulate_mouse_move(at(70.0), left, Modifiers::none());
        frames(&mut cx, 30);
        assert!(cx.debug_bounds("slider-bubble").is_some(), "bubble shown");
        let bubble = centre(&mut cx, "slider-bubble");
        let thumb = centre(&mut cx, "slider-thumb");
        assert!(
            (bubble.x - thumb.x).abs() < gpui::px(0.51),
            "bubble centred"
        );
        assert!(bubble.y < thumb.y, "bubble above the thumb");
        assert_eq!(
            host.read_with(&cx, |host, _| host.state.value),
            Percent::new(70)
        );
        cx.simulate_mouse_up(at(70.0), left, Modifiers::none());
        frames(&mut cx, 1);
        assert!(cx.debug_bounds("slider-bubble").is_none(), "bubble hidden");
    }

    #[test]
    fn springs_stop_asking_for_frames_and_reduce_motion_jumps() {
        let (mut cx, host) = open(Percent::new(10));
        let step = |cx: &mut gpui::VisualTestContext, value: u8| {
            host.update(cx, |host, cx| {
                host.state.value = Percent::new(value);
                cx.notify();
            });
        };
        step(&mut cx, 90);
        let gliding = frames(&mut cx, 60);
        assert!(gliding > 0, "the thumb glides");
        assert_eq!(frames(&mut cx, 60), 0, "a settled slider asks for nothing");
        cx.update(|_, cx| cx.set_reduce_motion(true));
        frames(&mut cx, 1);
        step(&mut cx, 20);
        assert_eq!(frames(&mut cx, 60), 0, "reduce motion: no animation");
        let band = bounds(&mut cx, "test");
        let thumb = bounds(&mut cx, "slider-thumb");
        let expected = 0.2 * (f32::from(band.size.width) - THUMB);
        let left = f32::from(thumb.origin.x - band.origin.x);
        // Layout rounds positions to whole pixels.
        assert!(
            (left - expected).abs() <= 0.5,
            "the thumb is at {left}, not at 20 % ({expected}), at once"
        );
    }

    #[test]
    fn at_an_interface_scale_a_click_picks_the_value_under_the_pointer() {
        crate::tokens::set_ui_scale(150);
        let (mut cx, host) = open(Percent::new(50));
        cx.run_until_parked();
        let band = bounds(&mut cx, "test");
        // The thumb as drawn: one and a half times its design size.
        let thumb = 1.5 * THUMB;
        let rail = f32::from(band.size.width) - thumb;
        let at = point(
            band.origin.x + gpui::px(thumb / 2.0 + rail * 0.2),
            band.origin.y + band.size.height / 2.0,
        );
        cx.simulate_click(at, Modifiers::none());
        let value = host.read_with(&cx, |host, _| host.state.value);
        crate::tokens::set_ui_scale(100);
        assert_eq!(value, Percent::new(20));
    }

    /// A slider whose focus stays the same from frame to frame, and that
    /// focus.
    fn open_focusable() -> (
        gpui::VisualTestContext,
        gpui::Entity<headless::Host<State>>,
        FocusHandle,
    ) {
        let (mut cx, host) = open(Percent::new(50));
        let focus = host.update(&mut cx, |host, cx| {
            let focus = cx.focus_handle();
            host.state.focus = Some(focus.clone());
            cx.notify();
            focus
        });
        frames(&mut cx, 1);
        (cx, host, focus)
    }

    /// `inner` grown by `by` px on every side.
    fn outset(inner: Bounds<Pixels>, by: f32) -> Bounds<Pixels> {
        let by = gpui::px(by);
        Bounds {
            origin: point(inner.origin.x - by, inner.origin.y - by),
            size: size(inner.size.width + by * 2.0, inner.size.height + by * 2.0),
        }
    }

    /// Whether `a` and `b` agree to within half a pixel on every edge.
    fn same(a: Bounds<Pixels>, b: Bounds<Pixels>) -> bool {
        let close = |x: Pixels, y: Pixels| (f32::from(x) - f32::from(y)).abs() <= 0.5;
        close(a.left(), b.left())
            && close(a.top(), b.top())
            && close(a.right(), b.right())
            && close(a.bottom(), b.bottom())
    }

    #[test]
    fn keyboard_focus_draws_the_shared_ring_around_the_slider() {
        let (mut cx, _, focus) = open_focusable();
        let before = bounds(&mut cx, "slider");
        let band_before = bounds(&mut cx, "test");
        assert!(cx.debug_bounds("slider-ring").is_none(), "no ring yet");
        // The keyboard moves the focus: a key, then the focus change.
        headless::press(&mut cx, "tab");
        cx.update(|window, cx| window.focus(&focus, cx));
        frames(&mut cx, 1);
        let ring = cx
            .debug_bounds("slider-ring")
            .expect("the ring is drawn on keyboard focus");
        let slider = bounds(&mut cx, "slider");
        assert!(
            same(slider, before),
            "the slider moved: {before:?} to {slider:?}"
        );
        assert!(same(bounds(&mut cx, "test"), band_before), "the band moved");
        // No border: the band starts 1 px outside the slider's edge.
        assert!(
            same(ring, outset(slider, crate::components::RING_ROOM)),
            "ring {ring:?} around slider {slider:?}"
        );
        cx.update(Window::blur);
        frames(&mut cx, 1);
        assert!(cx.debug_bounds("slider-ring").is_none(), "ring gone");
    }

    #[test]
    fn a_press_on_the_band_focuses_the_slider_without_a_ring() {
        let (mut cx, _, focus) = open_focusable();
        let at = centre(&mut cx, "test");
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        frames(&mut cx, 1);
        assert!(
            cx.update(|window, _| focus.is_focused(window)),
            "the press focuses the slider"
        );
        assert!(
            cx.debug_bounds("slider-ring").is_none(),
            "mouse focus draws no ring"
        );
        // An arrow key then moves the value and shows the ring.
        headless::press(&mut cx, "right");
        frames(&mut cx, 1);
        assert!(cx.debug_bounds("slider-ring").is_some(), "ring after a key");
    }
}
