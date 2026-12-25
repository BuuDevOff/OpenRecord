use std::cell::RefCell;

use gpui::{Entity, Modifiers, VisualTestContext};

use super::super::headless::{self, bounds, centre, frames};
use super::*;

fn labels(options: &[&str]) -> Vec<SharedString> {
    options
        .iter()
        .map(|label| SharedString::from((*label).to_owned()))
        .collect()
}

#[test]
fn few_short_options_stand_side_by_side_and_the_others_drop_down() {
    assert!(fits_segments(&labels(&["AAC", "Opus", "FLAC"])));
    assert!(fits_segments(&labels(&["128", "160", "192", "256", "320"])));
    assert!(
        !fits_segments(&labels(&["1", "2", "3", "4", "5", "6"])),
        "too many to read at a glance"
    );
    assert!(
        !fits_segments(&labels(&[
            "Speakers (High Definition Audio Device)",
            "Headset Earphone (Wireless Gaming Headset)",
        ])),
        "device names are long"
    );
}

struct State {
    selected: usize,
    changes: Rc<RefCell<Vec<usize>>>,
    focus: Option<FocusHandle>,
}

/// A focused drop-down over `count` options, the first chosen.
fn open(count: usize) -> (VisualTestContext, Entity<headless::Host<State>>) {
    let palette = headless::palette();
    let options: Vec<SharedString> = (0..count)
        .map(|n| format!("A playback device with a long name, number {n}").into())
        .collect();
    let state = State {
        selected: 0,
        changes: Rc::default(),
        focus: None,
    };
    let (mut cx, host) = headless::open(state, move |state, _, cx| {
        let Some(focus) = state.focus.clone() else {
            return div().into_any_element();
        };
        let changes = Rc::clone(&state.changes);
        let entity = cx.entity();
        let on_select: OnChange<usize> = Rc::new(move |index, _, cx| {
            changes.borrow_mut().push(index);
            entity.update(cx, |host, cx| {
                host.state.selected = index;
                cx.notify();
            });
        });
        choice(
            "test",
            &options,
            state.selected,
            &focus,
            false,
            &palette,
            &on_select,
        )
        .into_any_element()
    });
    let focus = host.update(&mut cx, |host, cx| {
        let focus = cx.focus_handle();
        host.state.focus = Some(focus.clone());
        cx.notify();
        focus
    });
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.run_until_parked();
    (cx, host)
}

fn changes(cx: &VisualTestContext, host: &Entity<headless::Host<State>>) -> Vec<usize> {
    host.read_with(cx, |host, _| host.state.changes.borrow().clone())
}

#[test]
fn the_arrow_keys_change_a_closed_drop_down() {
    let (mut cx, host) = open(3);
    cx.simulate_keystrokes("right down home");
    assert_eq!(changes(&cx, &host), [1, 2, 0]);
    assert!(cx.debug_bounds("select-list").is_none());
}

#[test]
fn a_press_opens_the_list_and_another_chooses_and_closes_it() {
    let (mut cx, host) = open(3);
    let control = centre(&mut cx, "select-control");
    cx.simulate_click(control, Modifiers::none());
    frames(&mut cx, 1);
    let option = centre(&mut cx, "select-option-2");
    cx.simulate_click(option, Modifiers::none());
    frames(&mut cx, 1);
    assert_eq!(changes(&cx, &host), [2]);
    assert!(cx.debug_bounds("select-list").is_none(), "still open");
}

#[test]
fn a_second_press_or_escape_or_a_press_elsewhere_closes_it_unchanged() {
    let (mut cx, host) = open(3);
    let control = centre(&mut cx, "select-control");
    let shown = |cx: &mut VisualTestContext| {
        frames(cx, 1);
        cx.debug_bounds("select-list").is_some()
    };
    cx.simulate_click(control, Modifiers::none());
    assert!(shown(&mut cx));
    cx.simulate_click(control, Modifiers::none());
    assert!(!shown(&mut cx), "a second press");
    cx.simulate_click(control, Modifiers::none());
    assert!(shown(&mut cx));
    cx.simulate_keystrokes("down escape");
    assert!(!shown(&mut cx), "Escape");
    cx.simulate_click(control, Modifiers::none());
    assert!(shown(&mut cx));
    cx.simulate_click(gpui::point(px(4.0), px(4.0)), Modifiers::none());
    assert!(!shown(&mut cx), "a press elsewhere");
    assert_eq!(changes(&cx, &host), [0_usize; 0]);
}

#[test]
fn a_long_name_and_a_long_list_stay_inside_the_window() {
    let (mut cx, _) = open(40);
    let control = bounds(&mut cx, "select-control");
    assert!(control.size.width <= px(MAX_WIDTH), "{control:?}");
    let at = centre(&mut cx, "select-control");
    cx.simulate_click(at, Modifiers::none());
    frames(&mut cx, 2);
    let list = bounds(&mut cx, "select-list");
    assert!(list.left() >= px(0.0) && list.right() <= px(480.0));
    assert!(list.top() >= px(0.0) && list.bottom() <= px(320.0));
    let option = bounds(&mut cx, "select-option-0");
    assert!(option.right() <= list.right(), "{option:?} in {list:?}");
}
