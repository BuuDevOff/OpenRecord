//! The GPUI adapter of the projector window port (ADR-0166): the screens
//! are GPUI's displays, and a projector window is a GPUI window opened
//! fullscreen on its display, with no title bar, whose root is a
//! [`ProjectorView`].
//!
//! A screen's key is the display's persistent identifier from the window
//! system (its UUID), or its GPUI display number when the system gives
//! none. The key is compared only, never shown or logged.
//!
//! GPUI opens a window asynchronously: [`ProjectorWindows::open`] asks for
//! it and returns, the slot stays [`Slot::Opening`] until the window
//! exists, and [`super::window_opened`] then keeps it, or closes it at
//! once when the projector was closed meanwhile.

use std::collections::HashMap;

use gpui::{
    App, AppContext as _, Bounds, Pixels, PlatformDisplay, WindowBackgroundAppearance,
    WindowBounds, WindowHandle, WindowKind, WindowOptions,
};
use openrecord_application::ports::projector::{ProjectorWindow, ProjectorWindows};
use openrecord_domain::projector::{ProjectorId, Screen, ScreenBounds, ScreenKey};

use super::{FeedFactory, OnClose, ProjectorView};
use crate::locale::{self, text, Key};

/// A projector's window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    /// Asked for; GPUI has not opened it yet.
    Opening,
    /// Open.
    Open(WindowHandle<ProjectorView>),
}

/// The key of `display`.
fn key(display: &dyn PlatformDisplay) -> ScreenKey {
    match display.uuid() {
        Ok(uuid) => ScreenKey::new(uuid.to_string()),
        Err(_) => ScreenKey::new(format!("display-{}", u64::from(display.id()))),
    }
}

/// `bounds` in whole logical pixels.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn screen_bounds(bounds: Bounds<Pixels>) -> ScreenBounds {
    let whole = |pixels: Pixels| f32::from(pixels).round();
    ScreenBounds {
        x: whole(bounds.origin.x) as i32,
        y: whole(bounds.origin.y) as i32,
        width: whole(bounds.size.width).max(0.0) as u32,
        height: whole(bounds.size.height).max(0.0) as u32,
    }
}

/// The connected displays as screens, in GPUI's order.
pub(crate) fn screens(cx: &App) -> Vec<Screen> {
    let primary = cx.primary_display().map(|display| display.id());
    cx.displays()
        .iter()
        .map(|display| Screen {
            key: key(display.as_ref()),
            bounds: screen_bounds(display.bounds()),
            primary: Some(display.id()) == primary,
        })
        .collect()
}

/// Opens projector windows with GPUI, for the length of one service call.
pub struct GpuiProjectorWindows<'a> {
    cx: &'a mut App,
    open: &'a mut HashMap<ProjectorId, Slot>,
    focus: bool,
    feed: FeedFactory,
    on_close: OnClose,
}

impl<'a> GpuiProjectorWindows<'a> {
    /// The adapter over `cx`, keeping the open windows in `open`; a window
    /// it opens takes the keyboard when `focus` says so, `feed`
    /// makes each window's frame feed and `on_close` is what a window
    /// calls when it closes from inside.
    pub fn new(
        cx: &'a mut App,
        open: &'a mut HashMap<ProjectorId, Slot>,
        focus: bool,
        feed: FeedFactory,
        on_close: OnClose,
    ) -> Self {
        Self {
            cx,
            open,
            focus,
            feed,
            on_close,
        }
    }
}

impl std::fmt::Debug for GpuiProjectorWindows<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GpuiProjectorWindows")
            .field("open", &self.open.len())
            .finish_non_exhaustive()
    }
}

impl ProjectorWindows for GpuiProjectorWindows<'_> {
    fn screens(&self) -> Vec<Screen> {
        screens(self.cx)
    }

    fn open(&mut self, window: &ProjectorWindow) -> Result<(), String> {
        let Some(display) = self
            .cx
            .displays()
            .into_iter()
            .find(|display| key(display.as_ref()) == window.screen.key)
        else {
            return Err(text(Key::ProjectorNoDisplay, locale::language(self.cx)).to_owned());
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Fullscreen(display.bounds())),
            display_id: Some(display.id()),
            titlebar: None,
            focus: self.focus,
            show: true,
            kind: WindowKind::Normal,
            window_background: WindowBackgroundAppearance::Opaque,
            app_id: Some(crate::app::APP_ID.into()),
            ..WindowOptions::default()
        };
        let id = window.id;
        let feed = (self.feed)(window);
        let canvas = window.canvas;
        let on_close = self.on_close.clone();
        let opening = self.cx.open_window(options, move |window, cx| {
            // No title bar shows it; the taskbar and the switchers do.
            window.set_window_title(text(Key::ProjectorWindowTitle, locale::language(cx)));
            cx.new(|cx| ProjectorView::new(id, feed, canvas, on_close, window, cx))
        });
        if let Some(Slot::Open(former)) = self.open.insert(id, Slot::Opening) {
            let _ = former.update(self.cx, |_, window, _| window.remove_window());
        }
        self.cx
            .spawn(async move |cx| {
                let opened = opening.await;
                cx.update(|cx| super::window_opened(id, &opened, cx));
            })
            .detach();
        Ok(())
    }

    fn close(&mut self, id: ProjectorId) {
        // A window still opening is closed by `window_opened` when it
        // arrives and finds no slot.
        if let Some(Slot::Open(handle)) = self.open.remove(&id) {
            let _ = handle.update(self.cx, |_, window, _| window.remove_window());
        }
    }
}
