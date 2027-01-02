//! Open Record without its window (`TASK.md` 18.5, ADR-0391): the icon in
//! the notification area with its menu, and the windows hidden instead of
//! closed while clips are kept ready.
//!
//! Closing the main window ends Open Record, unless the user chose to keep
//! clipping, clips are on, nothing records or streams, and the icon is there
//! to bring the window back. A start made with the system opens hidden in the
//! same case.
//!
//! Closing it, or quitting from the icon, asks first while something records or
//! streams: nothing ends until the user says so.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, Entity, Global, PromptButton, PromptLevel, Window};
use openrecord_application::ports::notification_area::{
    AreaCommand, AreaMenu, NativeWindow, NotificationArea,
};
use openrecord_application::ports::system_start::SystemStarts;

use super::second_start;
use crate::backdrop::native_window;
use crate::locale::{language, text, Key, Locale};
use crate::services::UiServices;
use crate::ProductionView;

#[cfg(test)]
#[path = "background_fakes.rs"]
pub(crate) mod fakes;

/// How long a hidden start waits for the icon: at the start of a session the
/// taskbar comes late. Past it the window shows.
const ICON_WAIT: Duration = Duration::from_secs(60);

/// What Open Record needs to stay without its window.
#[derive(Clone)]
pub struct BackgroundServices {
    /// The icon and the hidden windows.
    pub area: Arc<dyn NotificationArea>,
    /// Whether something records or streams.
    pub on_air: Arc<dyn Fn() -> bool + Send + Sync>,
    /// The programs the system starts; `None` where it starts none.
    pub starts: Option<Arc<dyn SystemStarts>>,
    /// The system made this start.
    pub started_by_system: bool,
}

impl std::fmt::Debug for BackgroundServices {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BackgroundServices")
            .field("started_by_system", &self.started_by_system)
            .finish_non_exhaustive()
    }
}

/// Whether the windows are hidden.
struct Hidden(bool);

impl Global for Hidden {}

/// Whether the windows are hidden: one that opens meanwhile stays hidden
/// too.
pub(crate) fn is_hidden(cx: &App) -> bool {
    cx.try_global::<Hidden>().is_some_and(|hidden| hidden.0)
}

/// The question [`ask_to_end`] asks is on the screen.
struct Asking;

impl Global for Asking {}

fn services(cx: &App) -> Option<&BackgroundServices> {
    cx.try_global::<UiServices>()?.startup.background.as_ref()
}

/// Whether the user keeps clipping without the window, and clips are on.
fn keeps_clipping(cx: &App) -> bool {
    let Some(services) = cx.try_global::<UiServices>() else {
        return false;
    };
    let clips = services.preferences.clip_preferences().unwrap_or_default();
    let on = clips.with_games || services.preferences.clipping().unwrap_or(false);
    services.media.clips.is_some() && clips.in_background && on
}

/// Decide, before the main window opens, whether it opens hidden.
pub(crate) fn begin(cx: &mut App) {
    let startup = &cx.global::<UiServices>().startup;
    let by_system = startup
        .background
        .as_ref()
        .is_some_and(|background| background.started_by_system);
    // A question or a safe start is for the user to see.
    let quiet = !startup.ask_telemetry && !startup.mode.is_safe();
    let hidden = by_system && quiet && keeps_clipping(cx);
    cx.set_global(Hidden(hidden));
}

/// Show the icon as long as the main `window` is open, run what its menu
/// asks of `production`, and hide the windows instead of closing them where
/// the user chose that. Without a notification area only another start
/// (ADR-0314) is heard.
pub(crate) fn watch(production: &Entity<ProductionView>, window: &mut Window, cx: &mut App) {
    second_start::watch(window, cx);
    super::pulse::start(cx);
    let Some(area) = services(cx).map(|services| Arc::clone(&services.area)) else {
        return;
    };
    let shown = Rc::new(RefCell::new(None));
    let say = {
        let (area, production) = (Arc::clone(&area), production.downgrade());
        move |cx: &mut App| {
            let Some(production) = production.upgrade() else {
                return;
            };
            let menu = menu(production.read(cx).clips_kept(cx), cx);
            // The view says that it changed often; the menu seldom does.
            if shown.borrow().as_ref() != Some(&menu) {
                area.show(menu.clone());
                *shown.borrow_mut() = Some(menu);
            }
        }
    };
    say(cx);
    cx.observe(production, {
        let say = say.clone();
        move |_, cx| say(cx)
    })
    .detach();
    cx.observe_global::<Locale>(move |cx| say(cx)).detach();
    window.on_window_should_close(cx, |window, cx| {
        if on_air(cx) {
            ask_to_end(window, cx);
            return false;
        }
        !hide_instead(window, cx)
    });
    if is_hidden(cx) {
        show_without_icon(Arc::clone(&area), window, cx);
    }
    let Some(mut commands) = area.commands() else {
        return;
    };
    let production = production.downgrade();
    window
        .spawn(cx, async move |cx| {
            while let Some(command) = commands.next().await {
                let ran = cx.update(|window, cx| match command {
                    AreaCommand::Open => come_forward(window, cx),
                    AreaCommand::Quit if on_air(cx) => {
                        come_forward(window, cx);
                        ask_to_end(window, cx);
                    }
                    AreaCommand::Quit => cx.quit(),
                    AreaCommand::SaveClip => {
                        let _ = production.update(cx, ProductionView::save_clip_from_area);
                    }
                    AreaCommand::KeepClips(on) => {
                        let _ = production.update(cx, |view, cx| view.keep_clips_from_area(on, cx));
                    }
                });
                if ran.is_err() {
                    // The window is closed.
                    break;
                }
            }
        })
        .detach();
}

fn menu(clipping: Option<bool>, cx: &App) -> AreaMenu {
    let language = language(cx);
    let say = |key| text(key, language).to_owned();
    AreaMenu {
        title: "Open Record".to_owned(),
        open: say(Key::AreaOpen),
        save_clip: say(Key::AreaSaveClip),
        keep_clips: say(Key::AreaKeepClips),
        quit: say(Key::AreaQuit),
        clipping,
    }
}

/// Whether something records or streams.
fn on_air(cx: &App) -> bool {
    services(cx).is_some_and(|services| (services.on_air)())
}

/// Ask whether to end what records or streams, and Open Record with it. One
/// question at a time: a second press while it is open asks nothing more.
fn ask_to_end(window: &mut Window, cx: &mut App) {
    if cx.has_global::<Asking>() {
        return;
    }
    cx.set_global(Asking);
    let language = language(cx);
    let say = |key| text(key, language);
    let answer = window.prompt(
        PromptLevel::Warning,
        say(Key::QuitAskTitle),
        Some(say(Key::QuitAskBody)),
        &[
            PromptButton::cancel(say(Key::QuitAskKeep)),
            PromptButton::new(say(Key::QuitAskEnd)),
        ],
        cx,
    );
    window
        .spawn(cx, async move |cx| {
            // A question that went away without an answer ends nothing.
            let end = answer.await == Ok(1);
            let _ = cx.update(|window, cx| {
                cx.remove_global::<Asking>();
                if end {
                    // As the window's own button does off air.
                    window.remove_window();
                }
            });
        })
        .detach();
}

/// Hide the windows instead of closing the main `window`, where the user
/// chose that. Whether it did.
fn hide_instead(window: &Window, cx: &mut App) -> bool {
    let Some(services) = services(cx).cloned() else {
        return false;
    };
    if !keeps_clipping(cx) || (services.on_air)() || !services.area.is_shown() {
        return false;
    }
    cx.set_global(Hidden(true));
    let mut windows: Vec<NativeWindow> = native_window(window).into_iter().collect();
    // The main window is being updated, so it is not among these.
    for other in cx.windows() {
        let native = other.update(cx, |_, window, _| native_window(window));
        windows.extend(native.ok().flatten());
    }
    services.area.set_hidden(&windows, true);
    true
}

/// Bring the main `window` in front, with the others where they were hidden.
pub(crate) fn come_forward(window: &mut Window, cx: &mut App) {
    if is_hidden(cx) {
        cx.set_global(Hidden(false));
        let mut windows: Vec<NativeWindow> = native_window(window).into_iter().collect();
        for other in cx.windows() {
            // Activated too: one that opened hidden has yet to take its
            // place on the screen.
            let native = other.update(cx, |_, window, _| {
                window.activate_window();
                native_window(window)
            });
            windows.extend(native.ok().flatten());
        }
        if let Some(services) = services(cx) {
            services.area.set_hidden(&windows, false);
        }
    }
    window.activate_window();
}

/// A window that opened hidden comes forward when no icon stands for it.
fn show_without_icon(area: Arc<dyn NotificationArea>, window: &mut Window, cx: &mut App) {
    window
        .spawn(cx, async move |cx| {
            cx.background_executor().timer(ICON_WAIT).await;
            if !area.is_shown() {
                let _ = cx.update(|window, cx| {
                    if is_hidden(cx) {
                        come_forward(window, cx);
                    }
                });
            }
        })
        .detach();
}
