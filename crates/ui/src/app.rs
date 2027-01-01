//! Application entry point: opens the main window.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    point, prelude::*, px, size, App, Bounds, DisplayId, Task, TitlebarOptions, WindowBounds,
    WindowOptions,
};
use gpui_platform::application;
use openrecord_application::services::startup_trace;
use openrecord_application::services::window_shown;

use crate::assets::Assets;
use crate::exposure::INACTIVE_FRAME_INTERVAL;
use crate::native::{background, opened_size};
use crate::services::UiServices;
use crate::theme::ThemeSettings;
use crate::views::as_the_system_asks;
use crate::views::Shell;

/// The application id of the windows on Linux: the name of the desktop entry
/// (`tools/release/fr.buudevoff.openrecord.desktop`).
pub(crate) const APP_ID: &str = "fr.buudevoff.openrecord";
/// The smallest window the layout is drawn for, in logical pixels.
const MIN_WIDTH: f32 = 960.0;
/// The smallest window height.
const MIN_HEIGHT: f32 = 600.0;

/// Run the Open Record GPUI event loop until the main window closes.
///
/// Called from the desktop composition root. Returns only when the user
/// closes the last window or the OS terminates the process, or when the
/// main window could not open. `services` are the ports the views call,
/// wired by the composition root. Whether the main window opened.
#[must_use]
pub fn run(services: UiServices) -> bool {
    let opened = Rc::new(Cell::new(false));
    let main_window = Rc::clone(&opened);
    startup_trace::mark("interface asked");
    let application = application().with_assets(Assets);
    startup_trace::mark("interface platform made");
    application.run(move |cx: &mut App| {
        startup_trace::mark("interface loop runs");
        // The saved appearance, read before the window opens: its
        // background material is fixed at creation.
        let saved = services.preferences.appearance();
        cx.set_global(services);
        let (settings, load_error) = match saved {
            Ok(Some(saved)) => (ThemeSettings::from_preferences(saved), None),
            Ok(None) => (ThemeSettings::default(), None),
            Err(error) => (ThemeSettings::default(), Some(error.to_string())),
        };
        // An opaque window from the start when the system's transparency
        // effects are off (ADR-0157).
        let settings = as_the_system_asks(settings, cx);
        let (bounds, display_id) = opening_place(cx);
        // Hidden when the system started Open Record to clip (ADR-0391).
        background::begin(cx);
        let hidden = background::is_hidden(cx);
        if hidden {
            // No picture is drawn: nothing waits for one.
            window_shown::WINDOW.open();
        }
        let options = WindowOptions {
            window_bounds: Some(bounds),
            display_id,
            // The app draws its own title bar (`views/title_bar.rs`); the
            // title still names the window in the taskbar and switchers.
            titlebar: Some(TitlebarOptions {
                title: Some("Open Record".into()),
                appears_transparent: true,
                // Centres the macOS traffic lights in the bar.
                traffic_light_position: Some(point(px(14.0), px(15.0))),
            }),
            window_min_size: Some(size(px(MIN_WIDTH), px(MIN_HEIGHT))),
            window_background: settings.background_appearance(),
            show: !hidden,
            focus: !hidden,
            app_id: Some(APP_ID.into()),
            inactive_frame_interval: Some(INACTIVE_FRAME_INTERVAL),
            ..Default::default()
        };

        startup_trace::mark("window asked");
        let opening = cx.open_window(options, move |window, cx| {
            startup_trace::mark("window made");
            opened_size::keep(bounds, window);
            after_first_picture(window);
            cx.new(move |cx| {
                let mut shell = Shell::new(settings, window, cx);
                startup_trace::mark("shell made");
                if let Some(error) = load_error {
                    shell.report_preferences_error(format!(
                        "Could not read the saved appearance, so defaults are used: {error}."
                    ));
                }
                shell
            })
        });
        await_window(opening, main_window, App::quit, cx);

        if !hidden {
            cx.activate(true);
        }
    });
    opened.get()
}

/// Once the window has drawn its first picture, let what waited for it
/// go on (ADR-0480); and say the times of this start after two more, when
/// they were kept: the second shows that the loop answers after the first.
fn after_first_picture(window: &mut gpui::Window) {
    window.on_next_frame(|window, _| {
        startup_trace::mark("first frame begins");
        window.on_next_frame(|window, _| {
            startup_trace::mark("second frame begins");
            window_shown::WINDOW.open();
            window.on_next_frame(|_, _| {
                startup_trace::mark("third frame begins");
                if let Some(table) = startup_trace::report() {
                    eprintln!("{table}");
                }
            });
        });
    });
}

/// Note in `opened` that the window `opening` gives is there, or call
/// `quit` when it could not open: GPUI ends its loop when the last window
/// closes, so one that never opened would leave the process running with
/// nothing on screen, answering the later starts in its place (ADR-0314).
pub(crate) fn await_window<W: 'static>(
    opening: Task<gpui::Result<W>>,
    opened: Rc<Cell<bool>>,
    quit: impl FnOnce(&App) + 'static,
    cx: &App,
) {
    cx.spawn(async move |cx| match opening.await {
        Ok(_) => opened.set(true),
        Err(error) => {
            tracing::error!(%error, "the main window could not open; ending");
            cx.update(|cx| quit(cx));
        }
    })
    .detach();
}

/// Where the main window opens: where the last run left it, moved onto a
/// display that is connected (ADR-0206), or 1440 by 900 in the middle of
/// the primary one.
fn opening_place(cx: &App) -> (WindowBounds, Option<DisplayId>) {
    Shell::restored_window(MIN_WIDTH, MIN_HEIGHT, cx).map_or_else(
        || {
            let bounds = Bounds::centered(None, size(px(1440.0), px(900.0)), cx);
            (WindowBounds::Windowed(bounds), None)
        },
        |(bounds, display)| (bounds, Some(display)),
    )
}

#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;
