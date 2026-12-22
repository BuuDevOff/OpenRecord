//! Native tab bar.
//!
//! The bar is one Tab stop, a tab list. With the focus on it, Left and
//! Right move a cursor to the tab before or after (round the ends), Home
//! and End to the first and the last; the focus ring shows the cursor.
//! Enter or Space opens the tab under the cursor, as a click does; Tab and
//! Shift+Tab leave the bar. The
//! cursor lives in element state, so the bar needs nothing from its view
//! but a focus handle.
//!
//! A screen reader meets a tab list holding the focus; each tab carries
//! its label as its name, its place in the list and whether it is
//! selected, and the tab under the cursor is reported as the focused one
//! while the bar has the focus, so moving the cursor reads the tab out.
//! The caller names the list itself (`.aria_label(...)`).

use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, relative, AnimationExt, App, BoxShadow,
    Div, ElementId, FocusHandle, FontWeight, Hsla, KeyDownEvent, Role, SharedString, Stateful,
    Window,
};

use super::focus_ring::focus_ring;
use super::{motion, OnChange};
use crate::theme::Palette;
use crate::tokens::{font_size, line_height, px, radius, spacing};

/// Height of the bar.
const HEIGHT: f32 = 40.0;
/// Thickness of the streak under the active tab.
const STREAK: f32 = 2.0;
/// Gap between a tab's label and its streak.
const STREAK_GAP: f32 = 6.0;

/// Where a key moves the cursor from tab `cursor` of `count`, or `None`
/// for keys the bar leaves to others. Left and Right go round the ends.
pub fn tab_for_key(cursor: usize, count: usize, key: &str) -> Option<usize> {
    let last = count.checked_sub(1)?;
    let cursor = cursor.min(last);
    match key {
        "left" => Some(if cursor == 0 { last } else { cursor - 1 }),
        "right" => Some(if cursor == last { 0 } else { cursor + 1 }),
        "home" => Some(0),
        "end" => Some(last),
        _ => None,
    }
}

/// A row of tabs. Under the active one runs a streak of violet light,
/// brightest at its centre, which grows out from the centre when the tab
/// is picked. Picking a tab, with the pointer or Enter, calls `on_select`
/// with its index. `focus` makes the bar a Tab stop.
pub fn tab_bar(
    labels: &[SharedString],
    active: usize,
    focus: &FocusHandle,
    palette: &Palette,
    on_select: &OnChange<usize>,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let count = labels.len();
    // The tab the arrow keys moved to; none while it is the active tab.
    let cursor = window.use_keyed_state("tab-bar-cursor", cx, |_, _| None::<usize>);
    let focused = focus.is_focused(window);
    let at = if focused {
        cursor.read(cx).unwrap_or(active)
    } else {
        // The cursor starts from the active tab each time the bar gets
        // the focus.
        if cursor.read(cx).is_some() {
            cursor.update(cx, |cursor, _| *cursor = None);
        }
        active
    };
    let ringed = focused && window.last_input_was_keyboard();
    let on_key = on_select.clone();
    let mut row = div()
        .id("tab-bar")
        .track_focus(focus)
        .role(Role::TabList)
        .flex()
        .items_end()
        .gap(px(spacing::XS))
        .h(px(HEIGHT))
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            let keystroke = &event.keystroke;
            let modifiers = keystroke.modifiers;
            // The bar sits in the title bar, outside the views that move
            // the focus with Tab: it moves it on itself, so Tab and
            // Shift+Tab always leave it.
            if keystroke.key == "tab" && !(modifiers.control || modifiers.alt || modifiers.platform)
            {
                cx.stop_propagation();
                if modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
                return;
            }
            if modifiers.modified() {
                return;
            }
            let key = keystroke.key.as_str();
            if let Some(next) = tab_for_key(at, count, key) {
                cx.stop_propagation();
                cursor.update(cx, |cursor, cx| {
                    *cursor = (next != active).then_some(next);
                    cx.notify();
                });
            } else if matches!(key, "enter" | "space") {
                cx.stop_propagation();
                cursor.update(cx, |cursor, _| *cursor = None);
                if at != active {
                    on_key(at, window, cx);
                }
            }
        });
    for (index, label) in labels.iter().enumerate() {
        let mut tab = tab(index, label, index == active, palette, on_select)
            .aria_position_in_set(index + 1)
            .aria_size_of_set(count);
        if focused && index == at {
            tab = tab.aria_active_descendant();
        }
        row = row.child(if ringed && index == at {
            tab.child(focus_ring(radius::SM, 0.0, palette))
        } else {
            tab
        });
    }
    row
}

/// One tab: its label over the streak, or over room for it.
fn tab(
    index: usize,
    label: &SharedString,
    is_active: bool,
    palette: &Palette,
    on_select: &OnChange<usize>,
) -> Stateful<Div> {
    let on_select = on_select.clone();
    let underline = if is_active {
        streak(palette)
            .with_animation(
                ("tab-streak", index),
                motion::entrance(motion::ENTER),
                |streak, at| streak.w(relative(at)),
            )
            .into_any_element()
    } else {
        div().h(px(STREAK)).w_full().into_any_element()
    };
    let tab = div()
        .id(ElementId::from(("tab", index)))
        // Above the title bar's drag area: a press on a tab is the tab's,
        // never the start of a window move.
        .occlude()
        .role(Role::Tab)
        .aria_label(label.clone())
        .aria_selected(is_active)
        .relative()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(STREAK_GAP))
        .px(px(spacing::M))
        .rounded(px(radius::SM))
        .cursor_pointer()
        .text_size(px(font_size::BODY))
        .line_height(px(line_height::BODY))
        // One weight for every state, so switching tabs never shifts them.
        .font_weight(FontWeight::MEDIUM)
        .on_click(move |_, window, cx| on_select(index, window, cx))
        .child(div().child(label.clone()))
        .child(underline);
    #[cfg(test)]
    let tab = if is_active {
        tab.debug_selector(|| "tab-active".to_owned())
    } else {
        tab
    };
    if is_active {
        tab.text_color(palette.text)
    } else {
        let hover = palette.text;
        tab.text_color(palette.text_muted)
            .hover(move |style| style.text_color(hover))
    }
}

/// A 2 px streak of light that fades out towards both ends.
fn streak(palette: &Palette) -> Div {
    let core = palette.shared.accent_hover;
    let faded = Hsla { a: 0.0, ..core };
    let half = |from: Hsla, to: Hsla| {
        div().flex_1().h_full().bg(linear_gradient(
            90.0,
            linear_color_stop(from, 0.0),
            linear_color_stop(to, 1.0),
        ))
    };
    div()
        .flex()
        .h(px(STREAK))
        .w_full()
        .shadow(vec![BoxShadow::new(px(0.0), px(0.0), palette.shared.glow)
            .blur_radius(palette.shared.glow_radius)])
        .child(half(faded, core))
        .child(half(core, faded))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::{Entity, VisualTestContext};

    use super::super::headless::{self, bounds, press};
    use super::*;
    use crate::tokens::control;
    use crate::views::a11y_audit;

    #[test]
    fn arrows_go_round_the_ends_and_home_and_end_jump() {
        assert_eq!(tab_for_key(0, 3, "right"), Some(1));
        assert_eq!(tab_for_key(2, 3, "right"), Some(0));
        assert_eq!(tab_for_key(0, 3, "left"), Some(2));
        assert_eq!(tab_for_key(2, 3, "left"), Some(1));
        assert_eq!(tab_for_key(1, 3, "home"), Some(0));
        assert_eq!(tab_for_key(1, 3, "end"), Some(2));
        assert_eq!(tab_for_key(0, 3, "up"), None);
        assert_eq!(tab_for_key(0, 0, "right"), None);
    }

    /// The active tab, every pick reported, the bar's focus and the
    /// focus of a control after the bar.
    struct State {
        active: usize,
        picks: Rc<RefCell<Vec<usize>>>,
        focus: Option<FocusHandle>,
        next: Option<FocusHandle>,
    }

    /// A focused tab bar over three tabs, the first active.
    fn open() -> (VisualTestContext, Entity<headless::Host<State>>) {
        let palette = headless::palette();
        let labels: [SharedString; 3] = [
            SharedString::new_static("Production"),
            SharedString::new_static("Settings"),
            SharedString::new_static("Marketplace"),
        ];
        let (mut cx, host) = headless::open(
            State {
                active: 0,
                picks: Rc::default(),
                focus: None,
                next: None,
            },
            move |state, window, cx| {
                let (Some(focus), Some(next)) = (state.focus.clone(), state.next.clone()) else {
                    return div().into_any_element();
                };
                let picks = Rc::clone(&state.picks);
                let entity = cx.entity();
                let on_select: OnChange<usize> = Rc::new(move |index, _, cx| {
                    picks.borrow_mut().push(index);
                    entity.update(cx, |host, cx| {
                        host.state.active = index;
                        cx.notify();
                    });
                });
                div()
                    .flex()
                    .child(tab_bar(
                        &labels,
                        state.active,
                        &focus,
                        &palette,
                        &on_select,
                        window,
                        cx,
                    ))
                    .child(div().id("next").track_focus(&next).size(px(24.0)))
                    .into_any_element()
            },
        );
        let focus = host.update(&mut cx, |host, cx| {
            let focus = cx.focus_handle().tab_stop(true);
            host.state.focus = Some(focus.clone());
            host.state.next = Some(cx.focus_handle().tab_stop(true));
            cx.notify();
            focus
        });
        cx.update(|window, cx| window.focus(&focus, cx));
        cx.run_until_parked();
        (cx, host)
    }

    fn picks(cx: &VisualTestContext, host: &Entity<headless::Host<State>>) -> Vec<usize> {
        host.read_with(cx, |host, _| host.state.picks.borrow().clone())
    }

    #[test]
    fn arrow_right_then_enter_opens_the_next_tab() {
        let (mut cx, host) = open();
        cx.simulate_keystrokes("right");
        assert!(picks(&cx, &host).is_empty(), "arrows only move the cursor");
        press(&mut cx, "enter");
        assert_eq!(picks(&cx, &host), [1]);
        assert_eq!(host.read_with(&cx, |host, _| host.state.active), 1);
        // Enter on the active tab opens nothing.
        press(&mut cx, "enter");
        assert_eq!(picks(&cx, &host), [1]);
        // Home, then Left from the first goes round to the last; Space
        // opens it.
        cx.simulate_keystrokes("home left");
        press(&mut cx, "space");
        assert_eq!(picks(&cx, &host), [1, 2]);
    }

    #[test]
    fn tab_and_shift_tab_leave_the_bar() {
        for key in ["tab", "shift-tab"] {
            let (mut cx, host) = open();
            let (bar, next) = host.read_with(&cx, |host, _| {
                (host.state.focus.clone(), host.state.next.clone())
            });
            let (bar, next) = (bar.expect("bar focus"), next.expect("next focus"));
            assert!(cx.update(|window, _| bar.is_focused(window)));
            cx.simulate_keystrokes(key);
            assert!(
                cx.update(|window, _| next.is_focused(window)),
                "{key} moves the focus to the next stop"
            );
        }
    }

    #[test]
    fn a_screen_reader_reads_each_tab_and_the_one_under_the_cursor() {
        let (mut cx, _) = open();
        cx.simulate_accessibility_activation();
        headless::frames(&mut cx, 2);
        let tree = a11y_audit::tree(&mut cx);
        let tabs: Vec<_> = tree
            .nodes
            .iter()
            .filter(|node| node.role == "Tab")
            .filter_map(|node| node.name())
            .collect();
        assert_eq!(tabs, ["Production", "Settings", "Marketplace"]);
        assert_eq!(tree.focused().map(|bar| bar.role.as_str()), Some("TabList"));
        let read = |cx: &mut VisualTestContext| {
            a11y_audit::tree(cx)
                .active_descendant()
                .and_then(|tab| tab.name().map(str::to_owned))
        };
        assert_eq!(read(&mut cx).as_deref(), Some("Production"));
        cx.simulate_keystrokes("right");
        headless::frames(&mut cx, 1);
        assert_eq!(read(&mut cx).as_deref(), Some("Settings"));
    }

    #[test]
    fn a_tab_is_a_big_enough_target() {
        let (mut cx, _) = open();
        let tab = bounds(&mut cx, "tab-active");
        assert!(f32::from(tab.size.height) >= control::MIN_TARGET);
        assert!(f32::from(tab.size.width) >= control::MIN_TARGET);
    }
}
