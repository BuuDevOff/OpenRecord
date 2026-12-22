//! The layout from the keyboard alone, kept across a restart (TASK.md
//! 11.10): Tab reaches the splitters and the layout buttons, the layout
//! menu opens with Enter or Space, its keys run its entries and the focus
//! comes back to its button; what was changed is written through the
//! `WorkspaceStore` port, the last change too when the view goes away
//! before the save delay ends, and a second app reading that state opens
//! the same layout, drawn in the same place, without writing it again.
//! No pointer event is sent and no focus set by the test. The Production
//! view runs in GPUI's test window (ADR-0040), nothing on screen; the
//! store is in memory, so no file is read or written.

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    px, size, AnyWindowHandle, AppContext as _, Bounds, Entity, FocusHandle, KeyDownEvent,
    KeyUpEvent, Keystroke, Pixels, TestAppContext, VisualTestContext, Window,
};
use openrecord_application::in_memory::InMemoryWorkspaceStore;
use openrecord_application::ports::workspace::{
    MixerDock, WorkspaceLayout, WorkspaceState, WorkspaceStore,
};

use super::super::ProductionView;
use super::{Handle, SAVE_DELAY};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};

const WIDTH: f32 = 1440.0;
const HEIGHT: f32 = 900.0;
/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);
/// More Tab presses than the tab has stops.
const MOST_STOPS: usize = 80;
/// The parts whose place must survive a restart.
const PARTS: [&str; 5] = [
    "stage-host",
    "splitter-mixer",
    "splitter-right",
    "record",
    "layout-menu-button",
];

struct Opened {
    cx: VisualTestContext,
    view: Entity<ProductionView>,
    window: AnyWindowHandle,
}

/// The Production view alone in a 1440 x 900 window over `store`.
fn open(store: &Arc<InMemoryWorkspaceStore>) -> Opened {
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        workspace: Arc::clone(store) as Arc<dyn WorkspaceStore>,
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(WIDTH), px(HEIGHT)), |_, cx| ProductionView::new(cx));
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let window: AnyWindowHandle = window.into();
    let mut cx = VisualTestContext::from_window(window, &app);
    cx.run_until_parked();
    frames(&mut cx, 30);
    Opened { cx, view, window }
}

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
}

/// Press and release `key`, as a keyboard does, then draw.
fn press(cx: &mut VisualTestContext, key: &'static str) {
    let keystroke = Keystroke::parse(key).expect("a key name");
    cx.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(KeyUpEvent { keystroke });
    frames(cx, 2);
}

fn focused(cx: &mut VisualTestContext) -> Option<FocusHandle> {
    cx.update(|window, cx| window.focused(cx))
}

/// Press Tab until the control `pick` gives has the focus; fails if it
/// never does.
fn tab_to(
    view: &Entity<ProductionView>,
    cx: &mut VisualTestContext,
    pick: fn(&ProductionView) -> FocusHandle,
    what: &str,
) {
    let target = view.read_with(cx, |view, _| pick(view));
    for _ in 0..MOST_STOPS {
        if focused(cx).as_ref() == Some(&target) {
            return;
        }
        press(cx, "tab");
    }
    panic!("Tab never reached {what} in {MOST_STOPS} presses");
}

fn layout(view: &Entity<ProductionView>, cx: &VisualTestContext) -> WorkspaceLayout {
    view.read_with(cx, |view, _| view.workspace.layout())
}

fn menu_open(view: &Entity<ProductionView>, cx: &VisualTestContext) -> bool {
    view.read_with(cx, |view, _| view.workspace.menu.is_some())
}

fn has_focus(
    view: &Entity<ProductionView>,
    cx: &mut VisualTestContext,
    pick: fn(&ProductionView) -> FocusHandle,
) -> bool {
    let handle = view.read_with(cx, |view, _| pick(view));
    focused(cx).as_ref() == Some(&handle)
}

fn layout_button(view: &ProductionView) -> FocusHandle {
    view.workspace.focus.layout_button.clone()
}

fn menu(view: &ProductionView) -> FocusHandle {
    view.workspace.focus.menu.clone()
}

/// Where the parts of [`PARTS`] are drawn now.
fn places(cx: &mut VisualTestContext) -> Vec<Option<Bounds<Pixels>>> {
    PARTS
        .iter()
        .map(|selector| cx.debug_bounds(selector))
        .collect()
}

/// Close the window and let the view go, as the app does on quit.
fn close(opened: Opened) {
    let Opened {
        mut cx,
        view,
        window,
    } = opened;
    drop(view);
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    // The window is gone: nothing of it can be read any more.
    assert!(cx.update_window(window, |_, _, _| ()).is_err());
}

#[test]
fn the_layout_menu_opens_runs_and_closes_from_the_keyboard_alone() {
    let store = Arc::new(InMemoryWorkspaceStore::default());
    let Opened { mut cx, view, .. } = open(&store);

    // Tab to the layout button; Enter opens the menu, which takes the
    // focus with nothing highlighted.
    tab_to(&view, &mut cx, layout_button, "the layout button");
    press(&mut cx, "enter");
    assert!(menu_open(&view, &cx), "Enter opens the menu");
    assert!(has_focus(&view, &mut cx, menu), "the menu has the focus");
    // Reset, then Save: the layout is saved and the focus is back.
    press(&mut cx, "down");
    press(&mut cx, "down");
    press(&mut cx, "enter");
    assert!(!menu_open(&view, &cx));
    assert!(has_focus(&view, &mut cx, layout_button));
    let saved = view.read_with(&cx, |view, _| view.workspace.state.saved.clone());
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].name, "Layout 1");

    // Space opens it too; End is the dock: the mixer moves to the right.
    assert_eq!(layout(&view, &cx).mixer_dock, MixerDock::Bottom);
    press(&mut cx, "space");
    assert!(menu_open(&view, &cx), "Space opens the menu");
    press(&mut cx, "end");
    press(&mut cx, "enter");
    assert_eq!(layout(&view, &cx).mixer_dock, MixerDock::Right);
    assert!(has_focus(&view, &mut cx, layout_button));

    // Saved again, docked right: Layout 2.
    for key in ["enter", "down", "down", "enter"] {
        press(&mut cx, key);
    }
    let saved = view.read_with(&cx, |view, _| view.workspace.state.saved.clone());
    assert_eq!(saved.len(), 2);
    assert_eq!(saved[1].layout.mixer_dock, MixerDock::Right);
    // Home is Reset: the default layout, the saved ones kept.
    press(&mut cx, "enter");
    press(&mut cx, "end");
    press(&mut cx, "home");
    press(&mut cx, "enter");
    assert_eq!(layout(&view, &cx), WorkspaceLayout::DEFAULT);
    // Down past Reset, Save and Layout 1 to Layout 2: Enter shows it.
    press(&mut cx, "enter");
    for _ in 0..4 {
        press(&mut cx, "down");
    }
    press(&mut cx, "enter");
    assert_eq!(layout(&view, &cx), saved[1].layout);
    assert!(has_focus(&view, &mut cx, layout_button));

    // Escape and Tab close the menu without running anything, and give
    // the focus back to its button.
    for key in ["escape", "tab"] {
        let before = layout(&view, &cx);
        press(&mut cx, "enter");
        assert!(menu_open(&view, &cx), "{key}");
        press(&mut cx, "down");
        press(&mut cx, key);
        assert!(!menu_open(&view, &cx), "{key} closes the menu");
        assert!(
            has_focus(&view, &mut cx, layout_button),
            "{key}: the focus is back on the button"
        );
        assert_eq!(layout(&view, &cx), before, "{key} runs nothing");
    }

    cx.executor().advance_clock(SAVE_DELAY * 2);
    cx.run_until_parked();
    let kept = store.load().expect("the in-memory store");
    assert_eq!(
        kept.saved,
        view.read_with(&cx, |view, _| view.workspace.state.saved.clone())
    );
    assert_eq!(kept.layout, layout(&view, &cx));
}

#[test]
fn a_layout_made_by_keyboard_opens_the_same_after_a_restart() {
    let first = Arc::new(InMemoryWorkspaceStore::default());
    let mut opened = open(&first);
    let cx = &mut opened.cx;
    let view = opened.view.clone();

    // The scenes rail wider, by keyboard on its splitter.
    tab_to(
        &view,
        cx,
        |view| view.workspace.focus.splitter(Handle::Left).clone(),
        "the left splitter",
    );
    press(cx, "shift-right");
    press(cx, "right");
    // The mixer taller.
    tab_to(
        &view,
        cx,
        |view| view.workspace.focus.splitter(Handle::Mixer).clone(),
        "the mixer splitter",
    );
    press(cx, "shift-up");
    // The layout saved under a name, then the mixer docked right.
    tab_to(&view, cx, layout_button, "the layout button");
    for key in ["enter", "down", "down", "enter", "enter", "end", "enter"] {
        press(cx, key);
    }
    let asked = layout(&view, cx);
    let defaults = WorkspaceLayout::DEFAULT;
    assert!(asked.left_rail > defaults.left_rail, "{asked:?}");
    assert!(asked.mixer > defaults.mixer, "{asked:?}");
    assert_eq!(asked.mixer_dock, MixerDock::Right);
    // Saved once the layout stays unchanged.
    cx.executor().advance_clock(SAVE_DELAY * 2);
    cx.run_until_parked();
    assert_eq!(first.load().unwrap().layout, asked);

    // One last change, the channels rail folded by its button, and the
    // window closes before the save delay ends: the change is kept.
    tab_to(
        &view,
        cx,
        |view| view.workspace.focus.right_button.clone(),
        "the channels panel button",
    );
    let saves = first.saves();
    press(cx, "enter");
    let last = layout(&view, cx);
    assert!(last.collapsed.right_rail, "Enter folds the channels rail");
    assert_eq!(first.saves(), saves, "not saved yet: the delay runs");
    frames(cx, 2);
    let drawn = places(cx);
    let in_view = view.read_with(cx, |view, _| view.workspace.state.clone());
    drop(view);
    close(opened);
    let state: WorkspaceState = first.load().expect("the in-memory store");
    assert_eq!(
        state.layout, last,
        "the last change is saved as the view goes"
    );
    assert_eq!(state, in_view);

    // The next start: a new app over a store holding what was written.
    let second = Arc::new(InMemoryWorkspaceStore::with(state.clone()));
    let Opened { mut cx, view, .. } = open(&second);
    assert_eq!(layout(&view, &cx), last);
    assert_eq!(
        view.read_with(&cx, |view, _| view.workspace.state.clone()),
        state
    );
    assert_eq!(places(&mut cx), drawn, "drawn where it was");
    assert_eq!(cx.debug_bounds("splitter-right"), None, "still folded");
    frames(&mut cx, 30);
    cx.executor().advance_clock(SAVE_DELAY * 2);
    cx.run_until_parked();
    assert_eq!(second.saves(), 0, "opening writes nothing");

    // The saved layout comes back by keyboard after the restart.
    tab_to(&view, &mut cx, layout_button, "the layout button");
    for key in ["enter", "down", "down", "down", "enter"] {
        press(&mut cx, key);
    }
    assert_eq!(layout(&view, &cx), state.saved[0].layout);
}
