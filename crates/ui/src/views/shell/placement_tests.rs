//! The window's place across restarts (ADR-0206): where [`restore`] puts
//! a saved window among the displays of the next start, what
//! [`placement_of`] keeps, and the shell saving where its window went
//! through the preferences port, in GPUI's test window. Nothing on
//! screen, and no real display: the platform's own placement is not
//! checked here.

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    point, px, size, AppContext as _, Bounds, Entity, TestAppContext, VisualTestContext, Window,
    WindowBounds, WindowOptions,
};
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::preferences::{PreferencesStore, WindowPlacement};

use super::placement::{placement_of, restore, Rect, Restore, Screen, SAVE_DELAY};
use super::Shell;
use crate::services::UiServices;
use crate::theme::ThemeSettings;

const MIN_W: f32 = 960.0;
const MIN_H: f32 = 600.0;

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

/// A 2560 x 1440 primary display with a 40 px taskbar, a 1920 x 1080
/// display on its left and a portrait one on its right.
fn desk() -> Vec<Screen> {
    vec![
        Screen {
            id: Some("main".to_owned()),
            visible: rect(0.0, 0.0, 2560.0, 1400.0),
            primary: true,
        },
        Screen {
            id: Some("left".to_owned()),
            visible: rect(-1920.0, 0.0, 1920.0, 1040.0),
            primary: false,
        },
        Screen {
            id: Some("right".to_owned()),
            visible: rect(2560.0, -400.0, 1080.0, 1880.0),
            primary: false,
        },
    ]
}

fn saved(x: i32, y: i32, width: i32, height: i32, display: Option<&str>) -> WindowPlacement {
    WindowPlacement {
        x,
        y,
        width,
        height,
        maximized: false,
        display: display.map(str::to_owned),
    }
}

/// `placement`'s bounds as a rectangle; its numbers are small, so exact.
#[allow(clippy::cast_precision_loss)]
fn as_rect(placement: &WindowPlacement) -> Rect {
    rect(
        placement.x as f32,
        placement.y as f32,
        placement.width as f32,
        placement.height as f32,
    )
}

fn opens(saved: &WindowPlacement, screens: &[Screen]) -> Option<Restore> {
    restore(saved, screens, MIN_W, MIN_H)
}

#[test]
fn a_window_that_still_fits_its_display_opens_where_it_was() {
    let screens = desk();
    for (placement, screen) in [
        (saved(100, 80, 1440, 900, Some("main")), 0),
        (saved(-1800, 20, 1200, 800, Some("left")), 1),
        (saved(2600, -300, 1000, 1500, Some("right")), 2),
    ] {
        let restored = opens(&placement, &screens).expect("a display");
        assert_eq!(restored.screen, screen, "{placement:?}");
        assert_eq!(restored.bounds, as_rect(&placement), "{placement:?}");
        assert!(!restored.maximized);
    }
}

#[test]
fn a_maximized_window_comes_back_maximized_on_its_display() {
    let placement = WindowPlacement {
        maximized: true,
        ..saved(-1700, 100, 1280, 800, Some("left"))
    };
    let restored = opens(&placement, &desk()).unwrap();
    assert_eq!(restored.screen, 1);
    assert!(restored.maximized);
    assert_eq!(restored.bounds, rect(-1700.0, 100.0, 1280.0, 800.0));
}

#[test]
fn a_window_whose_display_is_gone_is_centred_on_the_primary_display() {
    // Saved on the left display, which is unplugged.
    let screens: Vec<Screen> = desk()
        .into_iter()
        .filter(|s| s.id.as_deref() != Some("left"))
        .collect();
    let restored = opens(&saved(-1800, 20, 1200, 800, Some("left")), &screens).unwrap();
    assert_eq!(restored.screen, 0, "the primary display");
    assert_eq!(restored.bounds, rect(680.0, 300.0, 1200.0, 800.0));

    // The primary display is not the first listed.
    let mut reordered = screens.clone();
    reordered.reverse();
    let restored = opens(&saved(-1800, 20, 1200, 800, Some("left")), &reordered).unwrap();
    assert_eq!(reordered[restored.screen].id.as_deref(), Some("main"));

    // No display says it is primary: the first one.
    let mut none_primary = screens;
    for screen in &mut none_primary {
        screen.primary = false;
    }
    let restored = opens(&saved(-1800, 20, 1200, 800, Some("left")), &none_primary).unwrap();
    assert_eq!(restored.screen, 0);
}

#[test]
fn a_window_too_large_for_the_display_left_is_made_smaller_onto_it() {
    let small = vec![Screen {
        id: Some("laptop".to_owned()),
        visible: rect(0.0, 0.0, 1366.0, 728.0),
        primary: true,
    }];
    let restored = opens(&saved(-1800, 20, 1920, 1040, Some("left")), &small).unwrap();
    assert_eq!(restored.bounds, rect(0.0, 0.0, 1366.0, 728.0));

    // A display smaller than the window's minimum: the display wins, so
    // the window is never larger than the room it has.
    let tiny = vec![Screen {
        id: None,
        visible: rect(0.0, 0.0, 800.0, 480.0),
        primary: true,
    }];
    let restored = opens(&saved(100, 100, 1440, 900, None), &tiny).unwrap();
    assert_eq!(restored.bounds, rect(0.0, 0.0, 800.0, 480.0));
}

#[test]
fn a_window_partly_off_its_display_is_moved_wholly_onto_it() {
    // The right display moved down since: the window's top is above it.
    let mut screens = desk();
    screens[2].visible = rect(2560.0, 200.0, 1080.0, 1880.0);
    let restored = opens(&saved(2600, -300, 1000, 1500, Some("right")), &screens).unwrap();
    assert_eq!(restored.screen, 2);
    assert_eq!(restored.bounds, rect(2600.0, 200.0, 1000.0, 1500.0));

    // Hanging off the right edge of the primary display.
    let restored = opens(&saved(2000, 900, 1440, 900, Some("main")), &desk()).unwrap();
    assert_eq!(restored.bounds, rect(1120.0, 500.0, 1440.0, 900.0));

    // Smaller than the minimum (an older build, a store edited by hand):
    // raised to it.
    let restored = opens(&saved(10, 10, 300, 200, Some("main")), &desk()).unwrap();
    assert_eq!(restored.bounds, rect(10.0, 10.0, MIN_W, MIN_H));
}

#[test]
fn without_a_known_display_the_window_goes_to_the_one_it_covers_most() {
    // No identifier saved (the system gave none): it covers mostly the
    // left display.
    let restored = opens(&saved(-1000, 100, 1440, 900, None), &desk()).unwrap();
    assert_eq!(restored.screen, 1);
    assert_eq!(restored.bounds, rect(-1440.0, 100.0, 1440.0, 900.0));

    // An identifier no display has any more, over the primary display.
    let restored = opens(&saved(200, 200, 1440, 900, Some("gone")), &desk()).unwrap();
    assert_eq!(restored.screen, 0);
    assert_eq!(restored.bounds, rect(200.0, 200.0, 1440.0, 900.0));

    // Far away from every display: centred on the primary one.
    let restored = opens(&saved(20_000, 20_000, 1440, 900, Some("gone")), &desk()).unwrap();
    assert_eq!(restored.screen, 0);
    assert_eq!(restored.bounds, rect(560.0, 250.0, 1440.0, 900.0));
}

#[test]
fn with_no_display_or_an_invalid_placement_nothing_is_decided() {
    assert_eq!(opens(&saved(0, 0, 1440, 900, None), &[]), None);
    assert_eq!(opens(&saved(0, 0, 0, 900, None), &desk()), None);
}

#[test]
fn every_saved_window_lands_on_a_display_within_its_usable_part() {
    // A sweep of saved places and sizes over three arrangements: wherever
    // the window was, it opens with its middle on a display, and wholly
    // on it unless it was there already.
    let arrangements = [
        desk(),
        desk().into_iter().take(1).collect::<Vec<_>>(),
        desk().into_iter().skip(1).collect::<Vec<_>>(),
    ];
    for screens in &arrangements {
        for x in (-6000..6000).step_by(700) {
            for y in (-3000..3000).step_by(500) {
                for (width, height) in [(960, 600), (1440, 900), (4000, 2500)] {
                    for display in [None, Some("main"), Some("left"), Some("gone")] {
                        let placement = saved(x, y, width, height, display);
                        let restored = opens(&placement, screens).unwrap();
                        let area = screens[restored.screen].visible;
                        let b = restored.bounds;
                        let (cx, cy) = (b.x + b.width / 2.0, b.y + b.height / 2.0);
                        assert!(
                            cx >= area.x
                                && cx <= area.x + area.width
                                && cy >= area.y
                                && cy <= area.y + area.height,
                            "{placement:?} -> {restored:?}"
                        );
                        assert!(
                            b.width <= area.width.max(MIN_W) && b.height <= area.height.max(MIN_H),
                            "{placement:?} -> {restored:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn only_bounds_a_store_keeps_are_noted() {
    let kept = placement_of(
        rect(-1919.6, 40.4, 1440.2, 899.5),
        true,
        Some("6f1c2a4e-0b7d-4c1e-9a52-3d8e7f6a1b20".to_owned()),
    )
    .unwrap();
    assert_eq!(
        (kept.x, kept.y, kept.width, kept.height, kept.maximized),
        (-1920, 40, 1440, 900, true)
    );
    for bad in [
        rect(f32::NAN, 0.0, 960.0, 600.0),
        rect(0.0, f32::INFINITY, 960.0, 600.0),
        rect(0.0, 0.0, 0.0, 600.0),
        rect(0.0, 0.0, 960.0, 1e9),
        rect(-1e6, 0.0, 960.0, 600.0),
    ] {
        assert_eq!(placement_of(bad, false, None), None, "{bad:?}");
    }
    // A display identifier the store would refuse is left out, not the
    // whole placement.
    let unnamed = placement_of(rect(0.0, 0.0, 960.0, 600.0), false, Some(String::new())).unwrap();
    assert_eq!(unnamed.display, None);
    let odd = placement_of(rect(0.0, 0.0, 960.0, 600.0), false, Some("a/b".to_owned()));
    assert_eq!(odd, None, "characters the store refuses");
}

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

fn open(store: &Arc<InMemoryPreferencesStore>) -> (VisualTestContext, Entity<Shell>) {
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        preferences: Arc::clone(store) as Arc<dyn PreferencesStore>,
        ..UiServices::in_memory()
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), move |window, cx| {
        Shell::new(ThemeSettings::default(), window, cx)
    });
    let shell = window.root(&mut app).expect("the shell");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    frame(&mut cx);
    (cx, shell)
}

#[test]
fn the_shell_saves_where_its_window_went_once_it_rests() {
    let store = Arc::new(InMemoryPreferencesStore::default());
    let (mut cx, shell) = open(&store);
    assert_eq!(store.window_placement().unwrap(), None, "nothing moved yet");

    cx.simulate_resize(size(px(1280.0), px(760.0)));
    frame(&mut cx);
    cx.simulate_resize(size(px(1300.0), px(780.0)));
    frame(&mut cx);
    let noted = shell.read_with(&cx, |shell, _| shell.placement.noted().cloned());
    let noted = noted.expect("noted at once");
    assert_eq!((noted.width, noted.height), (1300, 780));
    assert!(!noted.maximized);
    assert!(noted.display.is_some(), "the test display's identifier");
    assert_eq!(
        store.window_placement().unwrap(),
        None,
        "not before it rests"
    );

    cx.executor()
        .advance_clock(SAVE_DELAY + Duration::from_millis(100));
    frame(&mut cx);
    assert_eq!(store.window_placement().unwrap(), Some(noted));
}

#[test]
fn a_move_not_saved_yet_is_saved_when_the_app_quits_or_the_window_closes() {
    let store = Arc::new(InMemoryPreferencesStore::default());
    let (mut cx, _shell) = open(&store);
    cx.simulate_resize(size(px(1100.0), px(700.0)));
    frame(&mut cx);
    assert_eq!(store.window_placement().unwrap(), None);
    cx.quit();
    let saved = store
        .window_placement()
        .unwrap()
        .expect("saved by the quit");
    assert_eq!((saved.width, saved.height), (1100, 700));

    // Closing the window drops the shell, which saves what is pending.
    let store = Arc::new(InMemoryPreferencesStore::default());
    let (mut cx, shell) = open(&store);
    cx.simulate_resize(size(px(1000.0), px(650.0)));
    frame(&mut cx);
    drop(shell);
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    let saved = store.window_placement().unwrap().expect("saved on close");
    assert_eq!((saved.width, saved.height), (1000, 650));
}

#[test]
fn a_maximized_window_closed_while_minimized_comes_back_maximized() {
    let kept = WindowPlacement {
        maximized: true,
        ..saved(100, 80, 1300, 800, None)
    };
    let store = Arc::new(InMemoryPreferencesStore::default());
    store.save_window_placement(&kept).unwrap();
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        preferences: Arc::clone(&store) as Arc<dyn PreferencesStore>,
        ..UiServices::in_memory()
    });
    // Where Windows moves a minimized window, which it no longer calls
    // maximized.
    let parked = Bounds::new(
        point(px(-32_000.0), px(-32_000.0)),
        size(px(1440.0), px(900.0)),
    );
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(parked)),
        ..WindowOptions::default()
    };
    app.update(|cx| {
        cx.open_window(options, |window, cx| {
            cx.new(|cx| Shell::new(ThemeSettings::default(), window, cx))
        })
        .detach();
    });
    app.run_until_parked();
    let window = app.update(|cx| cx.windows()[0]);
    let mut cx = VisualTestContext::from_window(window, &app);
    // The system tells the window it moved.
    cx.simulate_resize(size(px(1441.0), px(900.0)));
    frame(&mut cx);
    cx.executor()
        .advance_clock(SAVE_DELAY + Duration::from_millis(100));
    frame(&mut cx);
    cx.quit();
    assert_eq!(store.window_placement().unwrap(), Some(kept));
}
