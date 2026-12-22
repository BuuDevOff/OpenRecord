//! Where the main window opens (ADR-0206), on GPUI's test platform: the
//! place [`opening_place`] gives the window options of [`super::run`],
//! which itself is not run, as it opens a real window.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{px, size, DisplayId, Task, TestAppContext, WindowBounds};
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::preferences::{PreferencesStore, WindowPlacement};

use super::{await_window, opening_place};
use crate::services::UiServices;

/// The start of the app over `store`, up to where its window opens.
fn start(store: &Arc<InMemoryPreferencesStore>) -> TestAppContext {
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        preferences: Arc::clone(store) as Arc<dyn PreferencesStore>,
        ..UiServices::in_memory()
    });
    app
}

/// The place, in whole pixels: x, y, width, height, and the display.
fn place(app: &TestAppContext) -> ((f32, f32, f32, f32), WindowBounds, Option<DisplayId>) {
    let (at, display) = app.update(|cx| opening_place(cx));
    let bounds = at.get_bounds();
    let numbers = (
        f32::from(bounds.origin.x),
        f32::from(bounds.origin.y),
        f32::from(bounds.size.width),
        f32::from(bounds.size.height),
    );
    (numbers, at, display)
}

/// The identifier the system keeps for the display `id`.
fn kept_id(app: &TestAppContext, id: DisplayId) -> String {
    app.update(|cx| {
        cx.displays()
            .iter()
            .find(|display| display.id() == id)
            .and_then(|display| display.uuid().ok())
            .expect("the display")
            .to_string()
    })
}

#[test]
fn the_app_ends_when_its_window_could_not_open() {
    let app = TestAppContext::single();
    let watch = |opening: Task<gpui::Result<()>>| {
        let (opened, quit) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(false)));
        let (seen, asked) = (Rc::clone(&opened), Rc::clone(&quit));
        app.update(|cx| await_window(opening, seen, move |_| asked.set(true), cx));
        app.run_until_parked();
        (opened.get(), quit.get())
    };
    let refused = std::io::Error::other("the GPU device was removed");
    assert_eq!(watch(Task::ready(Err(refused.into()))), (false, true));
    assert_eq!(watch(Task::ready(Ok(()))), (true, false));
}

#[test]
fn the_window_opens_centred_before_it_was_ever_moved() {
    let app = start(&Arc::default());
    let (_, at, display) = place(&app);
    assert_eq!(display, None);
    assert!(matches!(at, WindowBounds::Windowed(_)), "{at:?}");
    assert_eq!(at.get_bounds().size, size(px(1440.0), px(900.0)));
}

#[test]
fn the_window_comes_back_on_its_display_and_never_off_the_displays_left() {
    let store = Arc::new(InMemoryPreferencesStore::default());
    let app = start(&store);
    let second = DisplayId::new(7);
    app.simulate_display_added(second, None);
    let saved = WindowPlacement {
        x: 300,
        y: 120,
        width: 1100,
        height: 700,
        maximized: false,
        display: Some(kept_id(&app, second)),
    };
    store.save_window_placement(&saved).expect("saved");
    let (at, _, display) = place(&app);
    assert_eq!(at, (300.0, 120.0, 1100.0, 700.0));
    assert_eq!(display, Some(second), "the display it was on");

    // Left maximized: it comes back so, over the same restored bounds.
    let maximized = WindowPlacement {
        maximized: true,
        ..saved.clone()
    };
    store.save_window_placement(&maximized).expect("saved");
    let (at, bounds, display) = place(&app);
    assert_eq!(at, (300.0, 120.0, 1100.0, 700.0));
    assert!(matches!(bounds, WindowBounds::Maximized(_)), "{bounds:?}");
    assert_eq!(display, Some(second));

    // Its display is unplugged, and it was beyond the one left: in the
    // middle of that one, no larger than it.
    let far = WindowPlacement {
        x: 4000,
        width: 2600,
        height: 1500,
        ..saved
    };
    store.save_window_placement(&far).expect("saved");
    app.simulate_display_removed(second);
    let ((x, y, width, height), _, display) = place(&app);
    assert_eq!((x, y, width, height), (0.0, 0.0, 1920.0, 1080.0));
    assert_eq!(display, Some(DisplayId::new(1)));
}
