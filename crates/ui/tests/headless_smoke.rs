//! The shell in a headless GPUI test window (ADR-0040).
//!
//! `TestAppContext` runs the app on GPUI's test platform: windows are
//! drawn into memory, text is laid out by a no-op text system, and nothing
//! appears on screen. The render counters of the `render-probe` feature
//! (`openrecord_ui::probe`) say which views each frame rendered.

use gpui::{px, size, TestAppContext};
use openrecord_ui::probe::{Snapshot, View};
use openrecord_ui::{Shell, ThemeSettings, UiServices};

/// The renders counted since `start`, one line.
fn counts(since: &Snapshot) -> String {
    View::ALL
        .iter()
        .map(|view| format!("{} {}", view.name(), since.renders(*view)))
        .collect::<Vec<_>>()
        .join(", ")
}

#[test]
fn the_shell_draws_headless_over_in_memory_services_once_per_frame() {
    let mut cx = TestAppContext::single();
    cx.set_global(UiServices::in_memory());

    let start = Snapshot::now();
    let window = cx.open_window(size(px(1440.0), px(900.0)), |_, cx| {
        Shell::new(ThemeSettings::default(), cx)
    });
    let opened = Snapshot::now().since(&start);
    println!("opening: {}", counts(&opened));
    // Opening draws the window twice today: the first frame of the
    // Production tab queues a second one (see docs/benchmarks.md, "UI
    // rendering"). Fewer is better; more is a regression.
    let shell_renders = opened.renders(View::Shell);
    assert!(
        (1..=2).contains(&shell_renders),
        "opening rendered the shell {shell_renders} times"
    );
    // Production is the tab shown at start: its views draw with the shell,
    // Settings does not.
    assert_eq!(opened.renders(View::ProductionView), shell_renders);
    assert_eq!(opened.renders(View::SettingsView), 0);

    // The answers of the in-memory ports arrive; then nothing moves.
    cx.run_until_parked();
    let settled = Snapshot::now();
    println!("until settled: {}", counts(&settled.since(&start)));
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2));
    cx.run_until_parked();
    let idle = Snapshot::now().since(&settled);
    println!("2 s idle: {}", counts(&idle));
    assert_eq!(idle.renders(View::Shell), 0, "an idle window redrew");

    // One change of the shell is one frame. The views it embeds directly
    // render once; the scenes rail is drawn from its cache (ADR-0041), and
    // the stage renders because Production passes the change on to it (its
    // gate expects the frame that follows). The first change after the
    // window settled may still render the rail once: it asked for a
    // redraw while it was drawn.
    let shell = window
        .root(&mut cx)
        .expect("the window's root is the shell");
    for change in 0..2 {
        let before = Snapshot::now();
        shell.update(&mut cx, |_, cx| cx.notify());
        let frame = Snapshot::now().since(&before);
        println!("one frame: {}", counts(&frame));
        for view in [
            View::Shell,
            View::ProductionView,
            View::PreviewStage,
            View::RecoveryView,
        ] {
            assert_eq!(frame.renders(view), 1, "{}", view.name());
        }
        let rail = frame.renders(View::ScenesRail);
        if change == 0 {
            assert!(rail <= 1, "the scenes rail rendered {rail} times");
        } else {
            assert_eq!(rail, 0, "the scenes rail was not drawn from its cache");
        }
        assert_eq!(frame.renders(View::SettingsView), 0);
    }

    // The shell kept what it was given.
    shell.read_with(&cx, |shell, _| {
        assert_eq!(*shell.settings(), ThemeSettings::default());
    });
    cx.quit();
}
