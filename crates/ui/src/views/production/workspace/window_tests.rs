//! The workspace in a headless window (ADR-0040): the Production view at
//! 1440 x 900 over in-memory services, drawn into memory, nothing on
//! screen. Each test reads where the parts were laid out (GPUI debug
//! bounds) and what reached the workspace store.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    point, px, size, AppContext as _, Bounds, Entity, Modifiers, MouseButton, Pixels,
    TestAppContext, VisualTestContext, Window,
};
use openrecord_application::errors::ApplicationError;
use openrecord_application::in_memory::InMemoryWorkspaceStore;
use openrecord_application::ports::workspace::{
    MixerDock, Motion, WorkspaceLayout, WorkspaceState, WorkspaceStore, LAYOUT_PRESETS,
};

use super::super::ProductionView;
use super::{Handle, SAVE_DELAY};
use crate::native::notifications::Notifications;
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};

const WIDTH: f32 = 1440.0;
const HEIGHT: f32 = 900.0;
/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);

/// The keys of preview only on the test platform's system.
const PREVIEW_ONLY: &str = if cfg!(target_os = "macos") {
    "cmd-shift-f"
} else {
    "ctrl-shift-f"
};

struct Opened {
    cx: VisualTestContext,
    view: Entity<ProductionView>,
    store: Arc<InMemoryWorkspaceStore>,
}

/// The Production view alone in a 1440 x 900 window, its workspace kept
/// by an in-memory store the test reads.
fn open() -> Opened {
    open_at(WIDTH, HEIGHT)
}

fn open_at(width: f32, height: f32) -> Opened {
    let store = Arc::new(InMemoryWorkspaceStore::default());
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        workspace: Arc::clone(&store) as Arc<dyn WorkspaceStore>,
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(width), px(height)), |_, cx| ProductionView::new(cx));
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    frames(&mut cx, 30);
    Opened { cx, view, store }
}

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
}

fn bounds(cx: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("nothing tagged {selector} was drawn"))
}

fn layout(view: &Entity<ProductionView>, cx: &mut VisualTestContext) -> WorkspaceLayout {
    view.read_with(cx, |view, _| view.workspace.layout())
}

fn focus(view: &Entity<ProductionView>, handle: Handle, cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.workspace.focus.splitter(handle).focus(window, cx);
        });
    });
    cx.run_until_parked();
}

fn near(a: Pixels, b: f32) -> bool {
    (f32::from(a) - b).abs() < 0.5
}

#[test]
fn reduced_motion_applies_at_once_and_survives_a_layout_save_and_a_restart() {
    let Opened {
        mut cx,
        view,
        store,
    } = open();
    assert!(!cx.update(|_, cx| cx.reduce_motion()));

    view.update(&mut cx, |view, cx| view.set_motion(Motion::Reduced, cx));
    assert!(cx.update(|_, cx| cx.reduce_motion()), "applied at once");
    // A layout change saved later keeps the motion setting.
    view.update(&mut cx, ProductionView::toggle_left_rail);
    cx.executor().advance_clock(SAVE_DELAY * 2);
    cx.run_until_parked();
    let saved = store.load().unwrap();
    assert_eq!(saved.display.motion, Motion::Reduced);
    assert!(saved.layout.collapsed.left_rail);

    // The next start reads it from the store and applies it.
    cx.update(|_, cx| cx.set_reduce_motion(false));
    let restarted = cx.update(|_, cx| cx.new(ProductionView::new));
    assert!(cx.update(|_, cx| cx.reduce_motion()), "applied at start");
    assert_eq!(
        restarted.read_with(&cx, |view, _| view.motion()),
        Motion::Reduced
    );

    // Full again: motion plays, and that is saved too.
    view.update(&mut cx, |view, cx| view.set_motion(Motion::Full, cx));
    assert!(!cx.update(|_, cx| cx.reduce_motion()));
    cx.executor().advance_clock(SAVE_DELAY * 2);
    cx.run_until_parked();
    assert_eq!(store.load().unwrap().display.motion, Motion::Full);
}

#[test]
fn a_preset_shows_its_layout_exactly_and_is_saved() {
    let Opened {
        mut cx,
        view,
        store,
    } = open();
    for preset in LAYOUT_PRESETS.iter().rev() {
        view.update(&mut cx, |view, cx| view.apply_layout(preset.layout, cx));
        assert_eq!(layout(&view, &mut cx), preset.layout, "{}", preset.name);
        frames(&mut cx, 2);
        cx.executor().advance_clock(SAVE_DELAY * 2);
        cx.run_until_parked();
        assert_eq!(
            store.load().unwrap().layout,
            preset.layout,
            "{}",
            preset.name
        );
    }
    // The last one applied is Default: a reset.
    assert_eq!(layout(&view, &mut cx), WorkspaceLayout::DEFAULT);
}

/// The window the app opens on a display of `physical` pixels at
/// `scale`: the display's size in logical pixels, but never below the
/// app's 960 x 600 minimum.
fn window_on(physical: (f32, f32), scale: f32) -> (f32, f32) {
    (
        (physical.0 / scale).max(960.0),
        (physical.1 / scale).max(600.0),
    )
}

fn inside(inner: Bounds<Pixels>, outer: Bounds<Pixels>) -> bool {
    let (a, b) = (inner, outer);
    f32::from(a.origin.x) >= f32::from(b.origin.x) - 0.5
        && f32::from(a.origin.y) >= f32::from(b.origin.y) - 0.5
        && f32::from(a.origin.x + a.size.width) <= f32::from(b.origin.x + b.size.width) + 0.5
        && f32::from(a.origin.y + a.size.height) <= f32::from(b.origin.y + b.size.height) + 0.5
}

fn apart(a: Bounds<Pixels>, b: Bounds<Pixels>) -> bool {
    let overlap = |a0: Pixels, a1: Pixels, b0: Pixels, b1: Pixels| {
        f32::from(a1.min(b1)) - f32::from(a0.max(b0)) > 0.5
    };
    !(overlap(
        a.origin.x,
        a.origin.x + a.size.width,
        b.origin.x,
        b.origin.x + b.size.width,
    ) && overlap(
        a.origin.y,
        a.origin.y + a.size.height,
        b.origin.y,
        b.origin.y + b.size.height,
    ))
}

#[test]
fn the_layout_holds_on_four_displays_at_four_scales() {
    const DISPLAYS: [(f32, f32); 4] = [
        (1280.0, 720.0),
        (1920.0, 1080.0),
        (2560.0, 1440.0),
        (3840.0, 2160.0),
    ];
    const SCALES: [f32; 4] = [1.0, 1.25, 1.5, 2.0];
    for display in DISPLAYS {
        for scale in SCALES {
            let (width, height) = window_on(display, scale);
            let case = format!("{}x{} at {scale}", display.0, display.1);
            let Opened { mut cx, .. } = open_at(width, height);
            cx.simulate_scale_factor_change(scale);
            frames(&mut cx, 2);
            let window = Bounds::new(point(px(0.0), px(0.0)), size(px(width), px(height)));
            let stage = bounds(&mut cx, "stage-host");
            let record = bounds(&mut cx, "record");
            let mixer = bounds(&mut cx, "splitter-mixer");
            for (name, part) in [("stage", stage), ("record", record), ("mixer bar", mixer)] {
                assert!(
                    inside(part, window),
                    "{case}: {name} {part:?} outside {window:?}"
                );
            }
            assert!(apart(stage, record), "{case}: the stage covers Record");
            assert!(
                apart(stage, mixer),
                "{case}: the stage covers the mixer bar"
            );
            assert!(
                f32::from(mixer.origin.y) >= f32::from(stage.origin.y + stage.size.height) - 0.5,
                "{case}: the mixer bar is not under the stage"
            );
            // The rails show beside the stage when there is room for them
            // (`a_narrow_window_leaves_the_rails_to_the_layout_menu`).
            for (side, selector) in [("left", "splitter-left"), ("right", "splitter-right")] {
                if let Some(bar) = cx.debug_bounds(selector) {
                    assert!(inside(bar, window), "{case}: {side} bar outside");
                    assert!(apart(stage, bar), "{case}: the stage covers the {side} bar");
                }
            }
            let share =
                f32::from(stage.size.width) * f32::from(stage.size.height) / (width * height);
            assert!(
                f32::from(stage.size.width) >= 320.0 && f32::from(stage.size.height) >= 180.0,
                "{case}: stage {stage:?}"
            );
            println!(
                "{case}: window {width}x{height}, stage {:.0}x{:.0} ({:.0} % of the window)",
                f32::from(stage.size.width),
                f32::from(stage.size.height),
                share * 100.0
            );
        }
    }
}

#[test]
fn a_splitter_drag_resizes_its_rail_and_is_saved_once_after_it() {
    let Opened {
        mut cx,
        view,
        store,
    } = open();
    let bar = bounds(&mut cx, "splitter-left");
    let stage = bounds(&mut cx, "stage-host");
    let from = bar.center();
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    // Two seconds of drag, one move a frame, 20 px to the right in all:
    // both rails still fit beside 60 % of the room.
    for step in 1..=120_u16 {
        let x = from.x + px(f32::from(step) / 6.0);
        cx.simulate_mouse_move(point(x, from.y), MouseButton::Left, Modifiers::none());
        frames(&mut cx, 1);
    }
    cx.simulate_mouse_up(
        point(from.x + px(20.0), from.y),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.run_until_parked();

    assert_eq!(layout(&view, &mut cx).left_rail, 252);
    let moved = bounds(&mut cx, "splitter-left");
    assert!(near(moved.origin.x - bar.origin.x, 20.0), "{moved:?}");
    let narrower = bounds(&mut cx, "stage-host");
    assert!(
        near(stage.size.width - narrower.size.width, 20.0),
        "{narrower:?}"
    );
    // Nothing was written while the pointer moved; once, after it.
    assert_eq!(store.saves(), 0);
    cx.executor().advance_clock(SAVE_DELAY);
    cx.run_until_parked();
    assert_eq!(store.saves(), 1);
    assert_eq!(store.load().unwrap().layout.left_rail, 252);
    frames(&mut cx, 60);
    assert_eq!(store.saves(), 1);

    // Past its limit, the rail asks for 360 px and no more; the room
    // gives it less (see `model`), and the same again when it is wider.
    let from = bounds(&mut cx, "splitter-left").center();
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        point(from.x + px(400.0), from.y),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.simulate_mouse_up(
        point(from.x + px(400.0), from.y),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.run_until_parked();
    assert_eq!(layout(&view, &mut cx).left_rail, 360);
}

#[test]
fn the_splitters_resize_by_keyboard() {
    let Opened { mut cx, view, .. } = open();
    let rail = |cx: &mut VisualTestContext| layout(&view, cx).left_rail;
    focus(&view, Handle::Left, &mut cx);
    let bar = bounds(&mut cx, "splitter-left");
    cx.simulate_keystrokes("right");
    assert_eq!(rail(&mut cx), 240);
    assert!(near(
        bounds(&mut cx, "splitter-left").origin.x - bar.origin.x,
        8.0
    ));
    cx.simulate_keystrokes("shift-left");
    assert_eq!(rail(&mut cx), 208);
    // The minimum holds.
    cx.simulate_keystrokes("left left");
    assert_eq!(rail(&mut cx), 200);
    cx.simulate_keystrokes("home");
    assert_eq!(rail(&mut cx), 232);

    // The right rail grows to the left, the mixer upwards.
    focus(&view, Handle::Right, &mut cx);
    cx.simulate_keystrokes("left shift-right");
    assert_eq!(layout(&view, &mut cx).right_rail, 296 + 8 - 32);
    let bar = bounds(&mut cx, "splitter-mixer");
    focus(&view, Handle::Mixer, &mut cx);
    cx.simulate_keystrokes("up");
    assert_eq!(layout(&view, &mut cx).mixer, 168);
    assert!(near(
        bar.origin.y - bounds(&mut cx, "splitter-mixer").origin.y,
        8.0
    ));
    // Half the column at most, however many steps.
    for _ in 0..40 {
        cx.simulate_keystrokes("shift-up");
    }
    let room = view.read_with(&cx, |view, _| view.workspace.arranged.get().unwrap());
    assert!(f32::from(layout(&view, &mut cx).mixer) <= room.mixer_max + 0.5);
    assert!(room.mixer_max <= room.room.1 * 0.5 + 0.5);
}

#[test]
fn preview_only_gives_the_stage_the_tab_and_escape_brings_the_layout_back() {
    let Opened { mut cx, view, .. } = open();
    let before = bounds(&mut cx, "stage-host");
    cx.simulate_keystrokes(PREVIEW_ONLY);
    assert!(layout(&view, &mut cx).preview_only);
    let alone = bounds(&mut cx, "stage-host");
    let share = f32::from(alone.size.width) * f32::from(alone.size.height) / (WIDTH * HEIGHT);
    assert!(share >= 0.9, "the stage has {share} of the tab");
    assert_eq!(cx.debug_bounds("splitter-left"), None);
    assert_eq!(cx.debug_bounds("splitter-mixer"), None);
    // The transport bar stays, with the way out.
    assert!(cx.debug_bounds("layout-preview-only").is_some());

    cx.simulate_keystrokes("escape");
    assert!(!layout(&view, &mut cx).preview_only);
    assert_eq!(bounds(&mut cx, "stage-host"), before);
    assert!(cx.debug_bounds("splitter-left").is_some());

    // The button does the same.
    let button = bounds(&mut cx, "layout-preview-only").center();
    cx.simulate_click(button, Modifiers::none());
    assert!(layout(&view, &mut cx).preview_only);
    cx.simulate_click(button, Modifiers::none());
    assert_eq!(bounds(&mut cx, "stage-host"), before);
}

#[test]
fn docking_the_mixer_right_moves_it_under_the_channels() {
    let Opened {
        mut cx,
        view,
        store,
    } = open();
    let stage = bounds(&mut cx, "stage-host");
    let under = bounds(&mut cx, "splitter-mixer");
    assert!(under.origin.y >= stage.bottom(), "under the preview");
    assert!(under.origin.x >= stage.origin.x && under.right() <= stage.right());

    cx.update(|_, cx| view.update(cx, ProductionView::toggle_mixer_dock));
    cx.run_until_parked();
    let taller = bounds(&mut cx, "stage-host");
    let right = bounds(&mut cx, "splitter-mixer");
    assert!(right.origin.x >= taller.right(), "on the right: {right:?}");
    assert!(taller.size.height > stage.size.height);
    assert_eq!(taller.size.width, stage.size.width);

    cx.executor().advance_clock(SAVE_DELAY);
    cx.run_until_parked();
    assert_eq!(store.load().unwrap().layout.mixer_dock, MixerDock::Right);

    // Without the right rail, the mixer docked there is not shown.
    let button = bounds(&mut cx, "layout-right-rail").center();
    cx.simulate_click(button, Modifiers::none());
    assert_eq!(cx.debug_bounds("splitter-mixer"), None);
    assert!(layout(&view, &mut cx).collapsed.right_rail);
}

#[test]
fn the_layout_menu_saves_and_resets_by_keyboard() {
    let Opened {
        mut cx,
        view,
        store,
    } = open();
    let button = bounds(&mut cx, "layout-menu-button").center();
    cx.simulate_click(button, Modifiers::none());
    assert!(view.read_with(&cx, |view, _| view.workspace.menu.is_some()));
    // Reset, then Save.
    cx.simulate_keystrokes("down down enter");
    assert!(view.read_with(&cx, |view, _| view.workspace.menu.is_none()));
    let saved = view.read_with(&cx, |view, _| view.workspace.state.saved.clone());
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].name, "Layout 1");

    focus(&view, Handle::Left, &mut cx);
    cx.simulate_keystrokes("shift-left");
    assert_eq!(layout(&view, &mut cx).left_rail, 200);
    cx.simulate_click(button, Modifiers::none());
    // Reset.
    cx.simulate_keystrokes("down enter");
    assert_eq!(layout(&view, &mut cx), WorkspaceLayout::DEFAULT);
    // Escape closes the menu and nothing else.
    cx.simulate_click(button, Modifiers::none());
    cx.simulate_keystrokes("escape");
    assert!(view.read_with(&cx, |view, _| view.workspace.menu.is_none()));

    cx.executor().advance_clock(SAVE_DELAY);
    cx.run_until_parked();
    let kept = store.load().unwrap();
    assert_eq!(kept.layout, WorkspaceLayout::DEFAULT);
    assert_eq!(kept.saved.len(), 1);
}

#[test]
fn the_smallest_window_fits_the_layout_buttons_and_both_rails() {
    // The window's smallest size (`app.rs`), less the shell's border and
    // padding around the tab: about 926 x 540.
    let Opened { mut cx, .. } = open_at(926.0, 540.0);
    let menu = bounds(&mut cx, "layout-menu-button");
    assert!(f32::from(menu.right()) <= 926.0, "{menu:?}");
    let stage = bounds(&mut cx, "stage-host");
    assert!(f32::from(stage.size.width) >= 480.0 - 0.5, "{stage:?}");
    assert!(cx.debug_bounds("splitter-left").is_some());
    assert!(cx.debug_bounds("splitter-right").is_some());
}

#[test]
fn the_rail_buttons_and_the_menu_hide_and_show_the_rails() {
    let Opened { mut cx, view, .. } = open();
    let stage = bounds(&mut cx, "stage-host");
    let left = bounds(&mut cx, "layout-left-rail").center();
    cx.simulate_click(left, Modifiers::none());
    assert!(layout(&view, &mut cx).collapsed.left_rail);
    assert_eq!(cx.debug_bounds("splitter-left"), None);
    assert!(bounds(&mut cx, "stage-host").size.width > stage.size.width);
    cx.simulate_click(left, Modifiers::none());
    assert!(!layout(&view, &mut cx).collapsed.left_rail);
    assert_eq!(bounds(&mut cx, "stage-host"), stage);

    // The Layout menu has the same entries, after Reset and Save.
    let menu = bounds(&mut cx, "layout-menu-button").center();
    cx.simulate_click(menu, Modifiers::none());
    cx.simulate_keystrokes("down down down enter");
    assert!(layout(&view, &mut cx).collapsed.left_rail);
    cx.simulate_click(menu, Modifiers::none());
    cx.simulate_keystrokes("down down down down enter");
    assert!(layout(&view, &mut cx).collapsed.right_rail);
    assert_eq!(cx.debug_bounds("splitter-left"), None);
    assert_eq!(cx.debug_bounds("splitter-right"), None);
}

#[test]
fn a_narrow_window_leaves_the_rails_to_the_layout_menu() {
    let Opened { mut cx, view, .. } = open_at(926.0, 540.0);
    assert_eq!(cx.debug_bounds("layout-left-rail"), None);
    assert_eq!(cx.debug_bounds("layout-right-rail"), None);
    assert!(cx.debug_bounds("layout-preview-only").is_some());
    let menu = bounds(&mut cx, "layout-menu-button").center();
    cx.simulate_click(menu, Modifiers::none());
    cx.simulate_keystrokes("down down down down enter");
    assert!(layout(&view, &mut cx).collapsed.right_rail);
    assert_eq!(cx.debug_bounds("splitter-right"), None);
    cx.simulate_click(menu, Modifiers::none());
    cx.simulate_keystrokes("down down down down enter");
    assert!(!layout(&view, &mut cx).collapsed.right_rail);
    assert!(cx.debug_bounds("splitter-right").is_some());
}

/// The names of the saved layouts, in the view.
fn saved_names(view: &Entity<ProductionView>, cx: &mut VisualTestContext) -> Vec<String> {
    view.read_with(cx, |view, _| {
        view.workspace
            .state
            .saved
            .iter()
            .map(|saved| saved.name.clone())
            .collect()
    })
}

/// Save the current layout `count` times, then fold the left rail, so
/// that showing a saved layout would change the layout.
fn save_layouts(view: &Entity<ProductionView>, count: usize, cx: &mut VisualTestContext) {
    view.update(cx, |view, cx| {
        for _ in 0..count {
            view.workspace.save_current();
        }
        view.workspace_changed(cx);
        view.toggle_left_rail(cx);
    });
    cx.run_until_parked();
}

fn menu_open(view: &Entity<ProductionView>, cx: &mut VisualTestContext) -> bool {
    view.read_with(cx, |view, _| view.workspace.menu.is_some())
}

fn renaming(
    view: &Entity<ProductionView>,
    cx: &mut VisualTestContext,
) -> Option<(usize, Option<gpui::SharedString>)> {
    view.read_with(cx, |view, _| view.workspace.renaming())
}

fn asking_to_delete(view: &Entity<ProductionView>, cx: &mut VisualTestContext) -> Option<usize> {
    view.read_with(cx, |view, _| {
        view.workspace.menu.and_then(|menu| menu.confirm_delete)
    })
}

#[test]
fn a_saved_layout_is_renamed_by_keyboard_and_a_taken_name_is_refused() {
    let Opened {
        mut cx,
        view,
        store,
    } = open();
    save_layouts(&view, 2, &mut cx);
    let button = bounds(&mut cx, "layout-menu-button").center();
    cx.simulate_click(button, Modifiers::none());
    // Reset, Save, then the first saved layout; F2 renames it.
    cx.simulate_keystrokes("down down down f2");
    frames(&mut cx, 1);
    assert_eq!(renaming(&view, &mut cx), Some((0, None)));
    assert!(cx.debug_bounds("layout-rename-field").is_some());
    // The name is selected: typing replaces it. Space is typed, not run.
    cx.simulate_input("Just chatting");
    cx.simulate_keystrokes("enter");
    assert_eq!(saved_names(&view, &mut cx), ["Just chatting", "Layout 2"]);
    assert_eq!(renaming(&view, &mut cx), None);
    assert!(menu_open(&view, &mut cx), "the menu stays open");
    assert!(
        layout(&view, &mut cx).collapsed.left_rail,
        "renaming does not show the layout"
    );
    frames(&mut cx, 1);
    assert!(cx.update(|window, cx| { view.read(cx).workspace.focus.menu.is_focused(window) }));

    // The other layout cannot take the same name, whatever its case.
    cx.simulate_keystrokes("down f2");
    frames(&mut cx, 1);
    cx.simulate_input("JUST CHATTING");
    cx.simulate_keystrokes("enter");
    let (index, error) = renaming(&view, &mut cx).expect("the field stays open");
    assert_eq!(index, 1);
    assert_eq!(
        error.as_deref(),
        Some("Another saved layout has this name.")
    );
    // Escape keeps the old name, and the menu open; a second one closes it.
    cx.simulate_keystrokes("escape");
    assert_eq!(renaming(&view, &mut cx), None);
    assert!(menu_open(&view, &mut cx));
    assert_eq!(saved_names(&view, &mut cx), ["Just chatting", "Layout 2"]);
    cx.simulate_keystrokes("escape");
    assert!(!menu_open(&view, &mut cx));

    cx.executor().advance_clock(SAVE_DELAY);
    cx.run_until_parked();
    let kept = store.load().unwrap();
    let names: Vec<_> = kept.saved.iter().map(|saved| saved.name.as_str()).collect();
    assert_eq!(names, ["Just chatting", "Layout 2"]);
    assert!(kept.is_valid());
}

#[test]
fn tab_out_of_the_name_field_keeps_an_accepted_name_and_closes_the_menu() {
    let Opened { mut cx, view, .. } = open();
    save_layouts(&view, 1, &mut cx);
    let button = bounds(&mut cx, "layout-menu-button").center();
    cx.simulate_click(button, Modifiers::none());
    cx.simulate_keystrokes("down down down f2");
    frames(&mut cx, 1);
    cx.simulate_input("Podcast");
    cx.simulate_keystrokes("tab");
    assert!(!menu_open(&view, &mut cx));
    assert_eq!(renaming(&view, &mut cx), None);
    assert_eq!(saved_names(&view, &mut cx), ["Podcast"]);

    // A blank name is not kept.
    cx.simulate_click(button, Modifiers::none());
    cx.simulate_keystrokes("down down down f2");
    frames(&mut cx, 1);
    cx.simulate_keystrokes("backspace tab");
    assert!(!menu_open(&view, &mut cx));
    assert_eq!(saved_names(&view, &mut cx), ["Podcast"]);
}

#[test]
fn a_saved_layout_is_deleted_by_keyboard_after_the_row_asks() {
    let Opened {
        mut cx,
        view,
        store,
    } = open();
    save_layouts(&view, 3, &mut cx);
    let button = bounds(&mut cx, "layout-menu-button").center();
    cx.simulate_click(button, Modifiers::none());
    // The second saved layout. Delete asks; moving away keeps it.
    cx.simulate_keystrokes("down down down down delete");
    assert_eq!(asking_to_delete(&view, &mut cx), Some(1));
    assert_eq!(saved_names(&view, &mut cx).len(), 3);
    cx.simulate_keystrokes("down");
    assert_eq!(asking_to_delete(&view, &mut cx), None);
    // Escape keeps it too, and leaves the menu open.
    cx.simulate_keystrokes("up backspace escape");
    assert_eq!(asking_to_delete(&view, &mut cx), None);
    assert!(menu_open(&view, &mut cx));
    assert_eq!(saved_names(&view, &mut cx).len(), 3);
    // Enter deletes it.
    cx.simulate_keystrokes("delete enter");
    assert_eq!(saved_names(&view, &mut cx), ["Layout 1", "Layout 3"]);
    assert!(menu_open(&view, &mut cx));
    assert!(
        layout(&view, &mut cx).collapsed.left_rail,
        "deleting does not show the layout"
    );
    // The highlight takes the next saved layout.
    let highlighted = view.read_with(&cx, |view, _| view.workspace.menu.unwrap().highlighted);
    assert_eq!(highlighted, Some(3));

    cx.executor().advance_clock(SAVE_DELAY);
    cx.run_until_parked();
    let kept = store.load().unwrap();
    assert_eq!(kept.saved.len(), 2);
    // The freed name is the next one saved.
    view.update(&mut cx, |view, _| view.workspace.save_current());
    assert_eq!(
        saved_names(&view, &mut cx),
        ["Layout 1", "Layout 3", "Layout 2"]
    );
}

#[test]
fn the_rename_and_delete_buttons_of_a_saved_row_work_by_pointer() {
    let Opened { mut cx, view, .. } = open();
    save_layouts(&view, 2, &mut cx);
    let button = bounds(&mut cx, "layout-menu-button").center();
    cx.simulate_click(button, Modifiers::none());
    assert_eq!(
        cx.debug_bounds("layout-delete-0"),
        None,
        "shown on the highlight"
    );
    cx.simulate_keystrokes("down down down");

    // Delete asks in the row; Keep keeps it.
    let delete = bounds(&mut cx, "layout-delete-0").center();
    cx.simulate_click(delete, Modifiers::none());
    assert_eq!(asking_to_delete(&view, &mut cx), Some(0));
    let keep = bounds(&mut cx, "layout-delete-keep").center();
    cx.simulate_click(keep, Modifiers::none());
    assert_eq!(asking_to_delete(&view, &mut cx), None);
    assert_eq!(saved_names(&view, &mut cx).len(), 2);
    // The row's buttons do not show the layout.
    assert!(layout(&view, &mut cx).collapsed.left_rail);

    let delete = bounds(&mut cx, "layout-delete-0").center();
    cx.simulate_click(delete, Modifiers::none());
    let confirm = bounds(&mut cx, "layout-delete-confirm").center();
    cx.simulate_click(confirm, Modifiers::none());
    assert_eq!(saved_names(&view, &mut cx), ["Layout 2"]);
    assert!(menu_open(&view, &mut cx));
    assert!(layout(&view, &mut cx).collapsed.left_rail);

    // The rows moved under the pointer: put the highlight on the layout
    // left, and rename it.
    cx.simulate_keystrokes("home down down");
    let rename = bounds(&mut cx, "layout-rename-0").center();
    cx.simulate_click(rename, Modifiers::none());
    frames(&mut cx, 1);
    assert_eq!(renaming(&view, &mut cx), Some((0, None)));
    cx.simulate_input("Interview");
    cx.simulate_keystrokes("enter");
    assert_eq!(saved_names(&view, &mut cx), ["Interview"]);
    assert!(layout(&view, &mut cx).collapsed.left_rail);
}

#[test]
fn a_press_outside_or_elsewhere_in_the_menu_keeps_an_accepted_name() {
    let Opened { mut cx, view, .. } = open();
    // A field closes on a focus-out only in the window the user is in.
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert!(cx.update(|window, _| window.is_window_active()));
    save_layouts(&view, 2, &mut cx);
    let button = bounds(&mut cx, "layout-menu-button").center();
    cx.simulate_click(button, Modifiers::none());
    cx.simulate_keystrokes("down down down f2");
    frames(&mut cx, 1);
    cx.simulate_input("Gaming");
    // A press on the preview closes the menu and keeps the name.
    let stage = bounds(&mut cx, "stage-host").center();
    cx.simulate_click(stage, Modifiers::none());
    assert!(!menu_open(&view, &mut cx));
    assert_eq!(renaming(&view, &mut cx), None);
    assert_eq!(saved_names(&view, &mut cx), ["Gaming", "Layout 2"]);

    // The focus moving elsewhere in the menu closes the field: an accepted
    // name is kept, a refused one is not, and the menu's keys work again.
    cx.simulate_click(button, Modifiers::none());
    cx.simulate_keystrokes("down down down down f2");
    frames(&mut cx, 1);
    cx.simulate_input("Studio");
    let to_menu = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            let focus = view.read(cx).workspace.focus.menu.clone();
            window.focus(&focus, cx);
        });
        frames(cx, 1);
    };
    to_menu(&mut cx);
    assert_eq!(renaming(&view, &mut cx), None);
    assert_eq!(saved_names(&view, &mut cx), ["Gaming", "Studio"]);
    cx.simulate_keystrokes("f2");
    frames(&mut cx, 1);
    cx.simulate_input("gaming");
    to_menu(&mut cx);
    assert_eq!(renaming(&view, &mut cx), None);
    assert_eq!(saved_names(&view, &mut cx), ["Gaming", "Studio"]);
    cx.simulate_keystrokes("escape");
    assert!(!menu_open(&view, &mut cx));
}

/// A store whose saves fail while told to.
#[derive(Default)]
struct Refusing {
    kept: InMemoryWorkspaceStore,
    refuses: AtomicBool,
}

impl WorkspaceStore for Refusing {
    fn load(&self) -> Result<WorkspaceState, ApplicationError> {
        self.kept.load()
    }

    fn save(&self, state: &WorkspaceState) -> Result<(), ApplicationError> {
        if self.refuses.load(Ordering::SeqCst) {
            return Err(ApplicationError::Adapter("the disk is full".into()));
        }
        self.kept.save(state)
    }
}

#[test]
fn a_layout_that_cannot_be_saved_is_said_once_until_a_save_succeeds() {
    let Opened { mut cx, view, .. } = open();
    let store = Arc::new(Refusing::default());
    let centre = cx.update(|_, cx| {
        cx.global_mut::<UiServices>().workspace = Arc::clone(&store) as Arc<dyn WorkspaceStore>;
        cx.new(|cx| Notifications::new(None, cx))
    });
    // Saves the current layout under a new name, and what was said so far.
    let save_one = |cx: &mut VisualTestContext, refuses: bool| -> Vec<String> {
        store.refuses.store(refuses, Ordering::SeqCst);
        view.update(cx, |view, cx| {
            view.workspace.save_current();
            view.workspace_changed(cx);
        });
        cx.executor().advance_clock(SAVE_DELAY * 2);
        cx.run_until_parked();
        centre.read_with(cx, |centre, _| {
            centre
                .centre()
                .all()
                .map(|posted| posted.notification.title.to_string())
                .collect()
        })
    };
    assert_eq!(save_one(&mut cx, false), Vec::<String>::new());
    let said = save_one(&mut cx, true);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("the disk is full"), "{said:?}");
    // Every change fails: said already.
    assert_eq!(save_one(&mut cx, true).len(), 1);
    // Saved again, with all that was kept in the window; then a new failure.
    assert_eq!(save_one(&mut cx, false).len(), 1);
    assert_eq!(store.load().expect("the kept state").saved.len(), 4);
    assert_eq!(save_one(&mut cx, true).len(), 2);
}

#[test]
fn the_row_buttons_hide_while_a_name_field_is_open() {
    let Opened { mut cx, view, .. } = open();
    save_layouts(&view, 2, &mut cx);
    let button = bounds(&mut cx, "layout-menu-button").center();
    cx.simulate_click(button, Modifiers::none());
    cx.simulate_keystrokes("down down down");
    assert!(cx.debug_bounds("layout-rename-0").is_some());
    cx.simulate_keystrokes("f2");
    frames(&mut cx, 1);
    // The other saved layout under the highlight shows no buttons.
    view.update(&mut cx, |view, cx| {
        view.workspace.menu = Some(super::LayoutMenu {
            highlighted: Some(3),
            confirm_delete: None,
        });
        view.redraw_workspace(cx);
    });
    frames(&mut cx, 1);
    assert_eq!(cx.debug_bounds("layout-rename-1"), None);
    assert_eq!(cx.debug_bounds("layout-delete-1"), None);
    assert_eq!(renaming(&view, &mut cx), Some((0, None)));
}
