//! Tooltip: a short text in a small glass bubble under a control, or
//! above it when the window has no room below (a control in the transport
//! bar).
//!
//! It shows when the pointer rests on the control for
//! [`motion::TOOLTIP_DELAY`](crate::tokens::motion::TOOLTIP_DELAY), and at
//! once when the keyboard moves the focus to it. Escape hides it until the
//! pointer leaves or the focus moves on (WCAG 2.2 success criterion
//! 1.4.13): with the focus on the control the control takes the key; a
//! tooltip shown by the pointer alone watches keystrokes while it shows.
//! The tooltip's state lives in element state; nothing runs while no
//! tooltip shows.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    anchored, canvas, deferred, div, point, prelude::*, Anchor, App, Bounds, Div, FocusHandle,
    KeyDownEvent, Pixels, Role, SharedString, Stateful, Subscription, Task, Window,
};

use super::panel::lift;
use crate::theme::Palette;
use crate::tokens::{control, elevation, font_size, line_height, motion, px, radius, spacing};

/// Gap between the control and the bubble.
const GAP: f32 = 6.0;

/// What a tooltip remembers between frames.
#[derive(Default)]
struct TooltipState {
    /// The pointer rested long enough on the control.
    hovered: bool,
    /// Escape hid it; it stays hidden until the pointer leaves or the
    /// focus comes or goes.
    dismissed: bool,
    /// The focus was on the control at the last frame.
    focused: bool,
    /// The pending show after the pointer came in.
    delay: Option<Task<()>>,
    /// Escape for a tooltip the pointer shows: held while it shows.
    escape: Option<Subscription>,
    /// Where the control was last laid out, in window coordinates: the
    /// bubble goes to the side of it that has room.
    control: Rc<Cell<Option<Bounds<Pixels>>>>,
}

/// `element` with a tooltip saying `text`. `key` names the tooltip's
/// state, once per view; `focus` is the control's focus handle. A static
/// text, or one the caller keeps, costs no allocation: the bubble is
/// built only while it shows.
pub fn tooltip(
    element: Stateful<Div>,
    key: &'static str,
    text: impl Into<SharedString>,
    focus: &FocusHandle,
    palette: &Palette,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let state = window.use_keyed_state(key, cx, |_, _| TooltipState::default());
    let focused = focus.is_focused(window);
    let by_keyboard = focused && window.last_input_was_keyboard();
    if state.read(cx).focused != focused {
        // The focus came or went: a new visit shows the tooltip again.
        state.update(cx, |state, _| {
            state.focused = focused;
            state.dismissed = false;
        });
    }
    let current = state.read(cx);
    let visible = (current.hovered || by_keyboard) && !current.dismissed;
    let control = Rc::clone(&current.control);
    let laid_out = control.get();
    let on_hover = state.clone();
    let on_escape = state.clone();
    let element = element
        .relative()
        // Remembers where the control is, for the bubble of a later frame.
        .child(
            canvas(move |bounds, _, _| control.set(Some(bounds)), |_, (), _, _| {})
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
        )
        .on_hover(move |inside: &bool, _, cx| hover(&on_hover, *inside, cx))
        .on_key_down(move |event: &KeyDownEvent, _, cx| {
            if event.keystroke.key == "escape" && visible {
                cx.stop_propagation();
                dismiss(&on_escape, cx);
            }
        });
    if visible {
        element.child(bubble(text.into(), laid_out, palette))
    } else {
        element
    }
}

/// The pointer came in (start the delay) or left (hide, forget Escape).
fn hover(state: &gpui::Entity<TooltipState>, inside: bool, cx: &mut App) {
    state.update(cx, |current, cx| {
        if inside {
            current.delay = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(motion::TOOLTIP_DELAY).await;
                let _ = this.update(cx, |current, cx| {
                    current.hovered = true;
                    current.delay = None;
                    cx.notify();
                });
            }));
            // Escape while the pointer alone shows it, wherever the focus is.
            let watched = cx.entity().downgrade();
            current.escape = Some(cx.intercept_keystrokes(move |event, _, cx| {
                if event.keystroke.key == "escape" {
                    if let Some(state) = watched.upgrade() {
                        dismiss(&state, cx);
                    }
                }
            }));
        } else {
            *current = TooltipState {
                focused: current.focused,
                ..TooltipState::default()
            };
            cx.notify();
        }
    });
}

/// Hide the tooltip until the pointer leaves or the focus moves on.
fn dismiss(state: &gpui::Entity<TooltipState>, cx: &mut App) {
    state.update(cx, |current, cx| {
        if !current.dismissed {
            current.dismissed = true;
            current.delay = None;
            cx.notify();
        }
    });
}

/// The bubble, under the control or above it when there is no room
/// below, kept inside the window. `control` is where the control was laid
/// out; until it is known the bubble goes under it.
fn bubble(text: SharedString, control: Option<Bounds<Pixels>>, palette: &Palette) -> Div {
    let bubble = div()
        .id("tooltip")
        .role(Role::Tooltip)
        .h(px(control::SM))
        .px(px(spacing::S))
        .flex()
        .items_center()
        .rounded(px(radius::SM))
        .bg(palette.panel_strong)
        .border_1()
        .border_color(palette.control_border)
        .shadow(vec![lift(elevation::OVERLAY)])
        .text_size(px(font_size::LABEL))
        .line_height(px(line_height::LABEL))
        .text_color(palette.text)
        .whitespace_nowrap()
        .child(text);
    #[cfg(test)]
    let bubble = bubble.debug_selector(|| "tooltip".to_owned());
    let placed = anchored()
        .anchor(Anchor::TopLeft)
        .offset(point(px(0.0), px(GAP)))
        .snap_to_window_with_margin(px(spacing::S));
    // Attached to the control, GPUI moves it above when it does not fit
    // below, and the offset with it.
    let placed = match control {
        Some(control) => placed.attach(control, Anchor::BottomLeft),
        None => placed,
    };
    div()
        .absolute()
        .top(gpui::relative(1.0))
        .left_0()
        .child(deferred(placed.child(bubble)).with_priority(2))
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, Modifiers, VisualTestContext};

    use super::super::headless::{self, centre, frames, press};
    use super::*;

    /// A button with a tooltip and the button's focus.
    fn open() -> (
        VisualTestContext,
        Entity<headless::Host<Option<FocusHandle>>>,
    ) {
        let palette = headless::palette();
        let (mut cx, host) = headless::open(None::<FocusHandle>, move |focus, window, cx| {
            let Some(focus) = focus.clone() else {
                return div().into_any_element();
            };
            let control = div()
                .id("control")
                .debug_selector(|| "control".to_owned())
                .track_focus(&focus)
                .size(px(control::MD));
            div()
                .flex()
                .child(tooltip(
                    control,
                    "control-tooltip",
                    "More scene actions",
                    &focus,
                    &palette,
                    window,
                    cx,
                ))
                .into_any_element()
        });
        host.update(&mut cx, |host, cx| {
            host.state = Some(cx.focus_handle());
            cx.notify();
        });
        cx.run_until_parked();
        (cx, host)
    }

    fn shown(cx: &mut VisualTestContext) -> bool {
        frames(cx, 1);
        cx.debug_bounds("tooltip").is_some()
    }

    #[test]
    fn keyboard_focus_shows_it_and_escape_hides_it() {
        let (mut cx, host) = open();
        assert!(!shown(&mut cx));
        let focus = host
            .read_with(&cx, |host, _| host.state.clone())
            .expect("focus");
        // The keyboard moves the focus: a key, then the focus change.
        press(&mut cx, "tab");
        cx.update(|window, cx| window.focus(&focus, cx));
        assert!(shown(&mut cx), "shown on keyboard focus");
        // Room below the control: the bubble opens there.
        let control = cx.debug_bounds("control").expect("the control is drawn");
        let bubble = cx.debug_bounds("tooltip").expect("the bubble is drawn");
        assert!(
            bubble.top() >= control.bottom(),
            "{bubble:?} under {control:?}"
        );
        press(&mut cx, "escape");
        assert!(!shown(&mut cx), "hidden after Escape");
    }

    #[test]
    fn the_pointer_shows_it_after_the_delay_and_escape_hides_it() {
        let (mut cx, _) = open();
        let at = centre(&mut cx, "control");
        cx.simulate_mouse_move(at, None, Modifiers::none());
        assert!(!shown(&mut cx), "not at once");
        cx.executor().advance_clock(motion::TOOLTIP_DELAY);
        cx.run_until_parked();
        assert!(shown(&mut cx), "shown after the delay");
        // The focus is elsewhere; Escape still hides it.
        press(&mut cx, "escape");
        assert!(!shown(&mut cx), "hidden after Escape");
    }
}
