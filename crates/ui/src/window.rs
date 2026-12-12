//! Main application window.
//!
//! Minimal first window per ADR-0004: dark background, product name,
//! status line. No capture, audio, encoding or streaming is wired yet;
//! this is the acceptance proof that GPUI links and runs natively.

// Hex color literals read as CSS-style `#RRGGBB`; the clippy grouping of
// 4 nibbles would hurt rather than help readability.
#![allow(clippy::unreadable_literal)]

use gpui::{
    div, prelude::*, px, rgb, size, App, Bounds, Context, IntoElement, Render, Window,
    WindowBounds, WindowOptions,
};
use gpui_platform::application;

/// Run the Open Record GPUI event loop until the main window closes.
///
/// Called from the desktop composition root. Returns only when the user
/// closes the last window or the OS terminates the process.
pub fn run() {
    application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1280.0), px(800.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(gpui::TitlebarOptions {
                title: Some("Open Record".into()),
                appears_transparent: false,
                ..Default::default()
            }),
            ..Default::default()
        };

        cx.open_window(options, |_, cx| cx.new(|_| MainView))
            .detach_and_log_err(cx);

        cx.activate(true);
    });
}

/// Root view of the main window.
///
/// Intentionally minimal. Real production workspace lands with `TASK.md`
/// section 11.
struct MainView;

impl Render for MainView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<'_, Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .size_full()
            .items_center()
            .justify_center()
            .gap_2()
            .bg(rgb(0x101014))
            .text_color(rgb(0xf5f5f5))
            .child(div().text_3xl().child("Open Record"))
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(0x7a7a85))
                    .child("Pre-alpha scaffolding. No capture pipeline yet."),
            )
    }
}
