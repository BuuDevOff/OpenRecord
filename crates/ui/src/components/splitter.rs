//! Splitter: the bar in the gap between two panes that resizes one of
//! them (the WAI-ARIA window splitter pattern).
//!
//! The pointer drags it; the keyboard moves it once it has focus: the
//! arrows of its axis by [`STEP`] px, with Shift by [`BIG_STEP`] px, and
//! Home puts the pane back to its default size. Assistive technology reads
//! it as a separator whose value is the pane's size in pixels, between its
//! minimum and maximum. A short grip line marks it; it brightens under the
//! pointer, while dragged and with the keyboard focus, which also draws
//! the shared focus ring.
//!
//! The splitter owns no state: the caller keeps the size and whether a
//! drag runs, and gets every input through one callback. A drag listens
//! to the whole window, so it keeps following the pointer outside the
//! gap, until the button is released; nothing listens while no drag
//! runs. Drawing a splitter formats nothing.

use gpui::{
    canvas, div, prelude::*, AnyElement, CursorStyle, DispatchPhase, FocusHandle, KeyDownEvent,
    MouseButton, MouseMoveEvent, MouseUpEvent, Orientation, Pixels, Point, Role,
};

use super::focus_ring::focus_ring;
use super::OnChange;
use crate::theme::Palette;
use crate::tokens::{px, radius};

/// Pixels an arrow key moves the splitter.
pub const STEP: f32 = 8.0;
/// Pixels an arrow key moves it with Shift held.
pub const BIG_STEP: f32 = 32.0;
/// Length of the grip line.
const GRIP_LENGTH: f32 = 32.0;
/// Thickness of the grip line.
const GRIP_THICKNESS: f32 = 2.0;

/// Which way the bar runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitterAxis {
    /// A vertical bar between two columns; it moves left and right.
    Vertical,
    /// A horizontal bar between two rows; it moves up and down.
    Horizontal,
}

/// Which way the bar moves to make the pane it sizes larger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grows {
    /// Right, or down: the pane is before the bar.
    Forward,
    /// Left, or up: the pane is after the bar.
    Backward,
}

/// The size of the pane a splitter sizes, and its limits, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SplitterValue {
    /// The size now.
    pub value: f32,
    /// The smallest size.
    pub min: f32,
    /// The largest size.
    pub max: f32,
    /// The size Home puts back.
    pub default: f32,
}

impl SplitterValue {
    /// `size` within the limits.
    pub fn clamp(self, size: f32) -> f32 {
        size.clamp(self.min, self.max.max(self.min))
    }
}

/// What the user did to a splitter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SplitterInput {
    /// The pointer pressed the bar at this coordinate along its axis
    /// (`x` for a vertical bar, `y` for a horizontal one).
    Press(f32),
    /// The pointer, held down, moved to this coordinate along the axis.
    Drag(f32),
    /// The pointer let go.
    Release,
    /// The keyboard asked for this size.
    Set(f32),
}

/// The size a key asks for, or `None` for keys the splitter ignores.
/// `shift` takes the larger step.
pub fn splitter_step_for_key(
    value: SplitterValue,
    axis: SplitterAxis,
    grows: Grows,
    key: &str,
    shift: bool,
) -> Option<f32> {
    let forward = match (axis, key) {
        (SplitterAxis::Vertical, "right") | (SplitterAxis::Horizontal, "down") => true,
        (SplitterAxis::Vertical, "left") | (SplitterAxis::Horizontal, "up") => false,
        (_, "home") => return Some(value.clamp(value.default)),
        _ => return None,
    };
    let step = if shift { BIG_STEP } else { STEP };
    let larger = forward == (grows == Grows::Forward);
    let size = if larger {
        value.value + step
    } else {
        value.value - step
    };
    Some(value.clamp(size))
}

/// The size after the pointer moved from `from` to `to` along the axis
/// during a drag that started at `start`.
pub fn splitter_drag_value(start: SplitterValue, from: f32, to: f32, grows: Grows) -> f32 {
    let moved = to - from;
    let size = match grows {
        Grows::Forward => start.value + moved,
        Grows::Backward => start.value - moved,
    };
    start.clamp(size)
}

/// The coordinate of `point` along a bar's axis of movement, in design
/// pixels: the sizes a splitter edits are drawn through
/// [`crate::tokens::px`], so a drag moves the edge with the pointer at
/// every interface scale.
fn along(axis: SplitterAxis, point: Point<Pixels>) -> f32 {
    crate::tokens::design(match axis {
        SplitterAxis::Vertical => point.x,
        SplitterAxis::Horizontal => point.y,
    })
}

/// What a splitter shows and how it reports.
pub struct Splitter<'a> {
    /// The element id, unique in its view; headless tests find the bar by
    /// it.
    pub id: &'static str,
    /// The accessible name: what it resizes.
    pub label: &'static str,
    /// Which way it runs.
    pub axis: SplitterAxis,
    /// Which way makes the pane larger.
    pub grows: Grows,
    /// The pane's size and limits.
    pub value: SplitterValue,
    /// A drag of this splitter runs.
    pub dragging: bool,
    /// Its focus handle, a tab stop.
    pub focus: &'a FocusHandle,
    /// The keyboard moved the focus to it: draw the ring.
    pub ringed: bool,
}

/// A splitter `thickness` px across, as long as its parent along the bar.
/// Every input goes to `on_input`.
pub fn splitter(
    splitter: &Splitter<'_>,
    thickness: f32,
    palette: &Palette,
    on_input: &OnChange<SplitterInput>,
) -> AnyElement {
    let Splitter {
        id,
        label,
        axis,
        grows,
        value,
        dragging,
        focus,
        ringed,
    } = *splitter;
    let lit = dragging || ringed;
    // The grip alone says the gap can be dragged: at least 3:1 on the
    // window at rest and lit (`tokens/contrast.rs`).
    let grip = div().rounded_full().bg(if lit {
        palette.lit_edge
    } else {
        palette.control_border
    });
    let grip = match axis {
        SplitterAxis::Vertical => grip.w(px(GRIP_THICKNESS)).h(px(GRIP_LENGTH)),
        SplitterAxis::Horizontal => grip.w(px(GRIP_LENGTH)).h(px(GRIP_THICKNESS)),
    };
    let on_key = on_input.clone();
    let on_press = on_input.clone();
    let bar = div()
        .id(id)
        .debug_selector(|| id.to_owned())
        .track_focus(focus)
        .role(Role::Splitter)
        .aria_label(label)
        .aria_orientation(match axis {
            SplitterAxis::Vertical => Orientation::Vertical,
            SplitterAxis::Horizontal => Orientation::Horizontal,
        })
        .aria_numeric_value(f64::from(value.value.round()))
        .aria_min_numeric_value(f64::from(value.min.round()))
        .aria_max_numeric_value(f64::from(value.max.round()))
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(radius::SM))
        .bg(palette.window_plate)
        .child(grip)
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            let keystroke = &event.keystroke;
            let modifiers = keystroke.modifiers;
            if modifiers.control || modifiers.alt || modifiers.platform {
                return;
            }
            if let Some(next) =
                splitter_step_for_key(value, axis, grows, keystroke.key.as_str(), modifiers.shift)
            {
                cx.stop_propagation();
                if (next - value.value).abs() >= 0.5 {
                    on_key(SplitterInput::Set(next), window, cx);
                }
            }
        })
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            // A drag leaves the focus where it is: moving it would redraw
            // every view of the window, and the bar takes the keyboard by
            // Tab.
            window.prevent_default();
            cx.stop_propagation();
            on_press(
                SplitterInput::Press(along(axis, event.position)),
                window,
                cx,
            );
        });
    let bar = match axis {
        SplitterAxis::Vertical => bar.w(px(thickness)).h_full().cursor_col_resize(),
        SplitterAxis::Horizontal => bar.h(px(thickness)).w_full().cursor_row_resize(),
    };
    let bar = if dragging {
        bar.child(follow(axis, on_input))
    } else {
        bar
    };
    if ringed {
        bar.child(focus_ring(radius::SM, 0.0, palette))
            .into_any_element()
    } else {
        bar.into_any_element()
    }
}

/// While a drag runs: follow the pointer over the whole window until the
/// button is released, with the resize cursor wherever it goes.
fn follow(axis: SplitterAxis, on_input: &OnChange<SplitterInput>) -> impl IntoElement {
    let moved = on_input.clone();
    let released = on_input.clone();
    let cursor = match axis {
        SplitterAxis::Vertical => CursorStyle::ResizeColumn,
        SplitterAxis::Horizontal => CursorStyle::ResizeRow,
    };
    canvas(
        |_, _, _| {},
        move |_, (), window, _| {
            window.set_window_cursor_style(cursor);
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                if event.pressed_button == Some(MouseButton::Left) {
                    moved(SplitterInput::Drag(along(axis, event.position)), window, cx);
                } else {
                    // The release happened where no listener saw it.
                    moved(SplitterInput::Release, window, cx);
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                    released(SplitterInput::Release, window, cx);
                }
            });
        },
    )
    .absolute()
    .size_full()
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::{point, Modifiers};

    use super::super::headless::{self, bounds, centre, press};
    use super::*;

    fn value(value: f32) -> SplitterValue {
        SplitterValue {
            value,
            min: 200.0,
            max: 360.0,
            default: 232.0,
        }
    }

    #[test]
    fn arrows_of_the_axis_move_by_a_step_and_shift_by_a_big_one() {
        let v = SplitterAxis::Vertical;
        let h = SplitterAxis::Horizontal;
        let at = value(260.0);
        // A pane before the bar grows when the bar moves right or down.
        let forward = Grows::Forward;
        assert_eq!(
            splitter_step_for_key(at, v, forward, "right", false),
            Some(268.0)
        );
        assert_eq!(
            splitter_step_for_key(at, v, forward, "left", false),
            Some(252.0)
        );
        assert_eq!(
            splitter_step_for_key(at, v, forward, "right", true),
            Some(292.0)
        );
        assert_eq!(
            splitter_step_for_key(at, v, forward, "left", true),
            Some(228.0)
        );
        // A pane after the bar grows when it moves left or up.
        let backward = Grows::Backward;
        assert_eq!(
            splitter_step_for_key(at, v, backward, "left", false),
            Some(268.0)
        );
        assert_eq!(
            splitter_step_for_key(at, h, backward, "up", true),
            Some(292.0)
        );
        assert_eq!(
            splitter_step_for_key(at, h, backward, "down", false),
            Some(252.0)
        );
        // Keys of the other axis, and others, are not the splitter's.
        assert_eq!(splitter_step_for_key(at, v, forward, "up", false), None);
        assert_eq!(splitter_step_for_key(at, h, forward, "left", false), None);
        assert_eq!(splitter_step_for_key(at, v, forward, "a", false), None);
    }

    #[test]
    fn steps_clamp_and_home_resets() {
        let v = SplitterAxis::Vertical;
        let forward = Grows::Forward;
        assert_eq!(
            splitter_step_for_key(value(356.0), v, forward, "right", true),
            Some(360.0)
        );
        assert_eq!(
            splitter_step_for_key(value(204.0), v, forward, "left", false),
            Some(200.0)
        );
        assert_eq!(
            splitter_step_for_key(value(300.0), v, forward, "home", false),
            Some(232.0)
        );
        assert_eq!(
            splitter_step_for_key(
                value(300.0),
                SplitterAxis::Horizontal,
                forward,
                "home",
                true
            ),
            Some(232.0)
        );
    }

    #[test]
    fn a_drag_follows_the_pointer_from_where_it_started() {
        let start = value(232.0);
        assert!((splitter_drag_value(start, 100.0, 140.0, Grows::Forward) - 272.0).abs() < 0.01);
        assert!((splitter_drag_value(start, 100.0, 140.0, Grows::Backward) - 200.0).abs() < 0.01);
        assert!((splitter_drag_value(start, 100.0, 60.0, Grows::Backward) - 272.0).abs() < 0.01);
        assert!((splitter_drag_value(start, 100.0, 900.0, Grows::Forward) - 360.0).abs() < 0.01);
    }

    /// The host of the headless tests: the size, whether a drag runs and
    /// where it started, and every input.
    struct State {
        size: f32,
        drag: Option<(f32, f32)>,
        inputs: Rc<RefCell<Vec<SplitterInput>>>,
        focus: Option<FocusHandle>,
    }

    /// A vertical splitter 12 px wide in a 200 px high column.
    fn open() -> (gpui::VisualTestContext, gpui::Entity<headless::Host<State>>) {
        let palette = headless::palette();
        headless::open(
            State {
                size: 232.0,
                drag: None,
                inputs: Rc::default(),
                focus: None,
            },
            move |state, _, cx| {
                let Some(focus) = state.focus.clone() else {
                    return div().into_any_element();
                };
                let inputs = Rc::clone(&state.inputs);
                let entity = cx.entity();
                let on_input: OnChange<SplitterInput> = Rc::new(move |input, _, cx| {
                    inputs.borrow_mut().push(input);
                    entity.update(cx, |host, cx| {
                        let state = &mut host.state;
                        match input {
                            SplitterInput::Press(at) => state.drag = Some((at, state.size)),
                            SplitterInput::Drag(at) => {
                                if let Some((from, size)) = state.drag {
                                    state.size =
                                        splitter_drag_value(value(size), from, at, Grows::Forward);
                                }
                            }
                            SplitterInput::Release => state.drag = None,
                            SplitterInput::Set(size) => state.size = size,
                        }
                        cx.notify();
                    });
                });
                div()
                    .flex()
                    .h(gpui::px(200.0))
                    .child(splitter(
                        &Splitter {
                            id: "test-splitter",
                            label: "Resize the test pane",
                            axis: SplitterAxis::Vertical,
                            grows: Grows::Forward,
                            value: value(state.size),
                            dragging: state.drag.is_some(),
                            focus: &focus,
                            ringed: false,
                        },
                        12.0,
                        &palette,
                        &on_input,
                    ))
                    .into_any_element()
            },
        )
    }

    fn with_focus(
        cx: &mut gpui::VisualTestContext,
        host: &gpui::Entity<headless::Host<State>>,
    ) -> FocusHandle {
        host.update(cx, |host, cx| {
            let focus = cx.focus_handle().tab_stop(true);
            host.state.focus = Some(focus.clone());
            cx.notify();
            focus
        })
    }

    #[test]
    fn the_bar_fills_its_gap_and_the_column() {
        let (mut cx, host) = open();
        with_focus(&mut cx, &host);
        cx.run_until_parked();
        let bar = bounds(&mut cx, "test-splitter");
        assert!((f32::from(bar.size.width) - 12.0).abs() < 0.01);
        assert!((f32::from(bar.size.height) - 200.0).abs() < 0.01);
    }

    #[test]
    fn a_pointer_drag_follows_beyond_the_bar_until_release() {
        let (mut cx, host) = open();
        with_focus(&mut cx, &host);
        cx.run_until_parked();
        let start = centre(&mut cx, "test-splitter");
        let left = MouseButton::Left;
        cx.simulate_mouse_down(start, left, Modifiers::none());
        // Far outside the 12 px bar: the drag still follows.
        cx.simulate_mouse_move(
            point(start.x + gpui::px(40.0), start.y),
            left,
            Modifiers::none(),
        );
        cx.simulate_mouse_move(
            point(start.x + gpui::px(100.0), start.y + gpui::px(90.0)),
            left,
            Modifiers::none(),
        );
        assert!((host.read_with(&cx, |host, _| host.state.size) - 332.0).abs() < 0.01);
        cx.simulate_mouse_up(
            point(start.x + gpui::px(100.0), start.y),
            left,
            Modifiers::none(),
        );
        cx.run_until_parked();
        assert_eq!(host.read_with(&cx, |host, _| host.state.drag), None);
        // Released: moves no longer resize.
        cx.simulate_mouse_move(
            point(start.x - gpui::px(100.0), start.y),
            None,
            Modifiers::none(),
        );
        assert!((host.read_with(&cx, |host, _| host.state.size) - 332.0).abs() < 0.01);
        let inputs = host.read_with(&cx, |host, _| host.state.inputs.borrow().clone());
        assert!(matches!(inputs.first(), Some(SplitterInput::Press(_))));
        assert_eq!(inputs.last(), Some(&SplitterInput::Release));
    }

    #[test]
    fn at_an_interface_scale_a_drag_moves_the_size_by_the_pointer_in_design_pixels() {
        crate::tokens::set_ui_scale(150);
        let (mut cx, host) = open();
        with_focus(&mut cx, &host);
        cx.run_until_parked();
        let start = centre(&mut cx, "test-splitter");
        let left = MouseButton::Left;
        cx.simulate_mouse_down(start, left, Modifiers::none());
        // 150 logical pixels at 150 % are 100 design pixels: an edge drawn
        // through `tokens::px` moves with the pointer.
        cx.simulate_mouse_move(
            point(start.x + gpui::px(150.0), start.y),
            left,
            Modifiers::none(),
        );
        let size = host.read_with(&cx, |host, _| host.state.size);
        crate::tokens::set_ui_scale(100);
        assert!((size - 332.0).abs() < 0.01, "{size}");
    }

    #[test]
    fn the_focused_splitter_takes_its_arrows_and_home() {
        let (mut cx, host) = open();
        let focus = with_focus(&mut cx, &host);
        cx.run_until_parked();
        cx.update(|window, cx| window.focus(&focus, cx));
        cx.run_until_parked();
        press(&mut cx, "right");
        assert!((host.read_with(&cx, |host, _| host.state.size) - 240.0).abs() < 0.01);
        press(&mut cx, "shift-right");
        assert!((host.read_with(&cx, |host, _| host.state.size) - 272.0).abs() < 0.01);
        press(&mut cx, "home");
        assert!((host.read_with(&cx, |host, _| host.state.size) - 232.0).abs() < 0.01);
        // At the default already, Home reports nothing.
        let before = host.read_with(&cx, |host, _| host.state.inputs.borrow().len());
        press(&mut cx, "home");
        assert_eq!(
            host.read_with(&cx, |host, _| host.state.inputs.borrow().len()),
            before
        );
    }
}
