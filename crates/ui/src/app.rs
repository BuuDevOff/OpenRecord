//! Application entry point: opens the main window.

use gpui::{prelude::*, px, size, App, Bounds, TitlebarOptions, WindowBounds, WindowOptions};
use gpui_platform::application;

use crate::assets::Assets;
use crate::services::UiServices;
use crate::theme::ThemeSettings;
use crate::views::Shell;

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
        let bounds = Bounds::centered(None, size(px(1440.0), px(900.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("Open Record".into()),
                appears_transparent: false,
                ..Default::default()
            }),
            window_background: settings.background_appearance(),
            ..Default::default()
        };

        cx.open_window(options, move |_, cx| {
            cx.new(move |cx| {
                let mut shell = Shell::new(settings, cx);
                if let Some(error) = load_error {
                    shell.report_preferences_error(format!(
                        "Open Record could not read your saved display settings, so it \
                         uses the defaults: {error}."
                    ));
                }
                shell
            })
        })
        .detach_and_log_err(cx);

        cx.activate(true);
    });
}
