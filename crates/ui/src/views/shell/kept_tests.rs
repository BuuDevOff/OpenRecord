//! What a preview frame leaves alone: the title bar, the channels, the
//! mixer's header and the transport bar are drawn from their cache while
//! the stage and the meters change, and drawn again when what they show
//! does. The shell over in-memory services, nothing on screen.

use std::time::Duration;

use gpui::{px, size, App, Entity, TestAppContext, VisualTestContext, Window};
use openrecord_application::ports::preferences::HotkeyOverrides;

use super::Shell;
use crate::locale::{choose, Language, LanguageChoice};
use crate::services::UiServices;
use crate::theme::ThemeSettings;
use crate::views::production::hotkeys::set_shortcuts;

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

fn open() -> (VisualTestContext, Entity<Shell>) {
    let mut app = TestAppContext::single();
    app.set_global(UiServices::in_memory());
    let window = app.open_window(size(px(1440.0), px(900.0)), |window, cx| {
        Shell::new(ThemeSettings::default(), window, cx)
    });
    let shell = window.root(&mut app).expect("the root is the shell");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    frame(&mut cx);
    // The first tab fades in and the shell is drawn again meanwhile.
    cx.executor().advance_clock(Duration::from_secs(1));
    for _ in 0..10 {
        frame(&mut cx);
    }
    (cx, shell)
}

/// How often the title bar and the kept parts of Production were drawn.
fn draws(cx: &VisualTestContext, shell: &Entity<Shell>) -> [usize; 4] {
    shell.read_with(cx, |shell, cx| {
        let [right, mixer, transport] = shell.production.read(cx).kept_draws(cx);
        [shell.title_bar.read(cx).draws, right, mixer, transport]
    })
}

/// The parts drawn again by `act`.
fn redrawn(
    cx: &mut VisualTestContext,
    shell: &Entity<Shell>,
    act: impl FnOnce(&mut App),
) -> [bool; 4] {
    let before = draws(cx, shell);
    cx.update(|_, cx| act(cx));
    frame(cx);
    let after = draws(cx, shell);
    std::array::from_fn(|part| after[part] > before[part])
}

#[test]
fn a_preview_picture_and_the_meters_redraw_none_of_the_kept_parts() {
    let (mut cx, shell) = open();
    let before = draws(&cx, &shell);
    assert!(before.iter().all(|draws| *draws > 0), "{before:?}");
    let production = shell.read_with(&cx, |shell, _| shell.production.clone());
    for _ in 0..10 {
        production.update(&mut cx, |production, cx| production.redraw_moving(cx));
        frame(&mut cx);
    }
    assert_eq!(draws(&cx, &shell), before);
}

#[test]
fn the_title_bar_is_as_wide_as_the_window() {
    let (mut cx, _shell) = open();
    let bar = cx.debug_bounds("title-bar").expect("the bar is drawn");
    // The window's border is on each side.
    assert_eq!(f32::from(bar.size.width), 1438.0);
    assert_eq!(f32::from(bar.size.height), 44.0);
}

/// The system asks these areas what a press does, and GPUI forgets those
/// of a view drawn from its cache.
#[cfg(target_os = "windows")]
#[test]
fn the_window_buttons_answer_the_system_while_the_bar_is_kept() {
    let (mut cx, shell) = open();
    let kept = draws(&cx, &shell)[0];
    let production = shell.read_with(&cx, |shell, _| shell.production.clone());
    production.update(&mut cx, |production, cx| production.redraw_moving(cx));
    frame(&mut cx);
    assert_eq!(draws(&cx, &shell)[0], kept, "the bar is kept");
    for (area, button) in [
        ("system-minimize", "minimize"),
        ("system-maximize", "maximize"),
        ("system-close", "close"),
    ] {
        let area = cx.debug_bounds(area).expect("marked in this frame");
        assert_eq!(Some(area), cx.debug_bounds(button), "{button}");
    }
}

#[test]
fn the_kept_parts_follow_their_owner_the_language_and_the_shortcuts() {
    let (mut cx, shell) = open();
    let production = shell.read_with(&cx, |shell, _| shell.production.clone());
    let owner = redrawn(&mut cx, &shell, |cx| {
        production.update(cx, |_, cx| cx.notify());
    });
    assert_eq!(owner[1..], [true; 3], "Production changed");
    let shell_changed = redrawn(&mut cx, &shell, |cx| shell.update(cx, |_, cx| cx.notify()));
    assert!(shell_changed[0], "the shell changed");
    let language = redrawn(&mut cx, &shell, |cx| {
        choose(LanguageChoice::Fixed(Language::French), cx);
    });
    assert_eq!(language, [true; 4], "the language changed");
    let shortcuts = redrawn(&mut cx, &shell, |cx| {
        set_shortcuts(cx, &HotkeyOverrides::new());
    });
    assert_eq!(shortcuts[1..], [true; 3], "the shortcuts changed");
}
