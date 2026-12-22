//! Application entry point: opens the main window.

use gpui::{
    point, prelude::*, px, size, App, Bounds, DisplayId, TitlebarOptions, WindowBounds,
    WindowOptions,
};
use gpui_platform::application;

use crate::assets::Assets;
use crate::services::UiServices;
use crate::theme::ThemeSettings;
use crate::views::as_the_system_asks;
use crate::views::Shell;

/// The smallest window the layout is drawn for, in logical pixels.
const MIN_WIDTH: f32 = 960.0;
/// The smallest window height.
const MIN_HEIGHT: f32 = 600.0;

/// Run the Open Record GPUI event loop until the main window closes.
///
/// Called from the desktop composition root. Returns only when the user
/// closes the last window or the OS terminates the process. `services` are
/// the ports the views call, wired by the composition root.
pub fn run(services: UiServices) {
    application().with_assets(Assets).run(move |cx: &mut App| {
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
            ..Default::default()
        };

        cx.open_window(options, move |window, cx| {
            cx.new(move |cx| {
                let mut shell = Shell::new(settings, window, cx);
                if let Some(error) = load_error {
                    shell.report_preferences_error(format!(
                        "Could not read the saved appearance, so defaults are used: {error}."
                    ));
                }
                shell
            })
        })
        .detach_and_log_err(cx);

        cx.activate(true);
    });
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
