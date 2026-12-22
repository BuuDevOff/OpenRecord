//! The main window's size, place and maximized state across restarts
//! (`TASK.md` 3.3, ADR-0206).
//!
//! The shell notes the window's restored bounds, whether it is maximized
//! and its display each time the window moves or changes size, and saves
//! them through the preferences port once they rest for [`SAVE_DELAY`],
//! and when the window closes with a change not saved yet. At the next
//! start, [`restored_window`] reads them back and [`restore`] decides
//! where the window opens on the displays there are then: where it was
//! when it still fits its display, moved onto that display when it does
//! not, and centred on the primary display when its display is gone.
//!
//! [`restore`] and [`placement_of`] are pure, so the multi-monitor rules
//! are tested without a window. Positions are logical pixels in the
//! desktop's coordinates, as GPUI gives them; with displays of different
//! scales, a corner can land a few pixels away from where it was.

use std::sync::Arc;
use std::time::Duration;

use gpui::{point, px, size, App, Bounds, Context, DisplayId, Pixels, Task, Window, WindowBounds};
use openrecord_application::ports::preferences::{
    PreferencesStore, WindowPlacement, MAX_WINDOW_EXTENT,
};

use crate::services::UiServices;

/// How long the window must rest before where it is gets saved, so that
/// dragging it writes the file once, not at every step.
pub(crate) const SAVE_DELAY: Duration = Duration::from_millis(1_000);

/// A rectangle in logical pixels, in the desktop's coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    fn right(self) -> f32 {
        self.x + self.width
    }

    fn bottom(self) -> f32 {
        self.y + self.height
    }

    /// The area `self` and `other` share, 0 when they do not meet.
    fn overlap(self, other: Self) -> f32 {
        let width = self.right().min(other.right()) - self.x.max(other.x);
        let height = self.bottom().min(other.bottom()) - self.y.max(other.y);
        if width > 0.0 && height > 0.0 {
            width * height
        } else {
            0.0
        }
    }

    /// Whether `inner` lies wholly within `self`.
    fn holds(self, inner: Self) -> bool {
        inner.x >= self.x
            && inner.y >= self.y
            && inner.right() <= self.right()
            && inner.bottom() <= self.bottom()
    }
}

/// A display as the window can be placed on it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Screen {
    /// The identifier the system keeps for it across restarts, if any.
    pub id: Option<String>,
    /// The part of the display a window can use: without the taskbar or
    /// the dock.
    pub visible: Rect,
    /// Whether it is the system's primary display.
    pub primary: bool,
}

/// Where the window opens: on `screens[screen]`, with `bounds` as its
/// restored bounds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Restore {
    /// The index of the display in the list [`restore`] was given.
    pub screen: usize,
    /// The window's restored bounds, wholly on that display unless the
    /// window was left where it was.
    pub bounds: Rect,
    /// Whether the window opens maximized.
    pub maximized: bool,
}

/// Where a window saved as `saved` opens among `screens`, at least
/// `min_width` by `min_height` where the display has the room. `None`
/// when there is no display to put it on: the caller opens it where it
/// opens without a saved place.
///
/// - Its display is the one named in `saved`, or else the one it covers
///   the most.
/// - On its display, wholly within the usable part and at least the
///   minimum size, it opens where it was.
/// - On its display but partly off it (the display shrank or moved), it
///   is moved and, if need be, made smaller to lie wholly on it.
/// - When its display is gone and it covers none of the others, it is
///   centred on the primary display (the first one if none says it is),
///   no larger than that display.
///
/// A maximized window keeps its restored bounds by the same rules, so
/// that it comes back maximized on its display.
pub(crate) fn restore(
    saved: &WindowPlacement,
    screens: &[Screen],
    min_width: f32,
    min_height: f32,
) -> Option<Restore> {
    if !saved.is_valid() || screens.is_empty() {
        return None;
    }
    let was = rect_of(saved);
    let named = saved.display.as_deref().and_then(|wanted| {
        screens
            .iter()
            .position(|screen| screen.id.as_deref() == Some(wanted))
    });
    let covered = || {
        screens
            .iter()
            .enumerate()
            .map(|(index, screen)| (index, screen.visible.overlap(was)))
            .filter(|(_, area)| *area > 0.0)
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(index, _)| index)
    };
    let (screen, kept) = match named.or_else(covered) {
        Some(index) => (index, true),
        None => (
            screens
                .iter()
                .position(|screen| screen.primary)
                .unwrap_or_default(),
            false,
        ),
    };
    let area = screens[screen].visible;
    let big_enough =
        was.width >= min_width.min(area.width) && was.height >= min_height.min(area.height);
    let bounds = if kept && big_enough && area.holds(was) {
        was
    } else {
        let width = fit(was.width, min_width, area.width);
        let height = fit(was.height, min_height, area.height);
        let (x, y) = if kept {
            (
                within(was.x, area.x, area.right() - width),
                within(was.y, area.y, area.bottom() - height),
            )
        } else {
            (
                area.x + (area.width - width) / 2.0,
                area.y + (area.height - height) / 2.0,
            )
        };
        Rect {
            x,
            y,
            width,
            height,
        }
    };
    Some(Restore {
        screen,
        bounds,
        maximized: saved.maximized,
    })
}

/// `value` raised to `low`, then lowered to `high` unless `high` is
/// below `low`: unlike `f32::clamp`, it never panics.
fn within(value: f32, low: f32, high: f32) -> f32 {
    value.max(low).min(high.max(low))
}

/// `side`, raised to `min` and lowered to `room`; `room` wins over `min`
/// on a display too small for the window.
fn fit(side: f32, min: f32, room: f32) -> f32 {
    side.max(min).min(room).max(1.0)
}

fn rect_of(saved: &WindowPlacement) -> Rect {
    // Within ±32768: exact in f32.
    #[allow(clippy::cast_precision_loss)]
    Rect {
        x: saved.x as f32,
        y: saved.y as f32,
        width: saved.width as f32,
        height: saved.height as f32,
    }
}

/// What is kept for a window with restored `bounds` on `display`: the
/// bounds rounded to whole pixels. `None` for bounds no store keeps
/// (not finite, empty or farther than the limits), which are then not
/// saved.
pub(crate) fn placement_of(
    bounds: Rect,
    maximized: bool,
    display: Option<String>,
) -> Option<WindowPlacement> {
    let whole = |value: f32| {
        // Checked against the limits first, so the cast cannot wrap.
        #[allow(clippy::cast_precision_loss)]
        let limit = MAX_WINDOW_EXTENT as f32;
        #[allow(clippy::cast_possible_truncation)]
        (value.is_finite() && value.abs() <= limit).then(|| value.round() as i32)
    };
    let placement = WindowPlacement {
        x: whole(bounds.x)?,
        y: whole(bounds.y)?,
        width: whole(bounds.width)?,
        height: whole(bounds.height)?,
        maximized,
        display: display.filter(|id| {
            !id.is_empty()
                && id.len() <= openrecord_application::ports::preferences::MAX_DISPLAY_ID_LEN
        }),
    };
    placement.is_valid().then_some(placement)
}

fn rect(bounds: Bounds<Pixels>) -> Rect {
    Rect {
        x: f32::from(bounds.origin.x),
        y: f32::from(bounds.origin.y),
        width: f32::from(bounds.size.width),
        height: f32::from(bounds.size.height),
    }
}

/// The displays as GPUI lists them, with their identifiers.
fn screens(cx: &App) -> Vec<(DisplayId, Screen)> {
    let primary = cx.primary_display().map(|display| display.id());
    cx.displays()
        .iter()
        .map(|display| {
            (
                display.id(),
                Screen {
                    id: display.uuid().ok().map(|uuid| uuid.to_string()),
                    visible: rect(display.visible_bounds()),
                    primary: Some(display.id()) == primary,
                },
            )
        })
        .collect()
}

/// Where the main window opens, from the placement saved at the last run
/// and the displays there are now; `None` when nothing was saved, it
/// could not be read or there is no display, and the window opens where
/// it opens by default. Pass the display with the bounds, so that the
/// platform places them on it.
pub(crate) fn restored_window(
    min_width: f32,
    min_height: f32,
    cx: &App,
) -> Option<(WindowBounds, DisplayId)> {
    let saved = cx
        .try_global::<UiServices>()?
        .preferences
        .window_placement()
        .ok()
        .flatten()?;
    open_at(&saved, min_width, min_height, cx)
}

/// Where a window saved as `saved` opens on the displays there are now, by
/// the rules of [`restore`].
pub(crate) fn open_at(
    saved: &WindowPlacement,
    min_width: f32,
    min_height: f32,
    cx: &App,
) -> Option<(WindowBounds, DisplayId)> {
    let screens = screens(cx);
    let only: Vec<Screen> = screens.iter().map(|(_, screen)| screen.clone()).collect();
    let restored = restore(saved, &only, min_width, min_height)?;
    let bounds = Bounds {
        origin: point(px(restored.bounds.x), px(restored.bounds.y)),
        size: size(px(restored.bounds.width), px(restored.bounds.height)),
    };
    let window = if restored.maximized {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    };
    Some((window, screens[restored.screen].0))
}

/// Whether the display the system calls `id` is connected now.
pub(crate) fn is_connected(id: &str, cx: &App) -> bool {
    cx.displays()
        .iter()
        .any(|display| display.uuid().is_ok_and(|uuid| uuid.to_string() == id))
}

/// Where `window` is now, as it is kept; `None` for bounds no store keeps
/// and for a window on no display, such as a minimized one.
pub(crate) fn placement_now(window: &Window, cx: &App) -> Option<WindowPlacement> {
    if !on_a_display(window, cx) {
        return None;
    }
    let bounds = match window.window_bounds() {
        WindowBounds::Windowed(bounds)
        | WindowBounds::Maximized(bounds)
        | WindowBounds::Fullscreen(bounds) => bounds,
    };
    let display = window
        .display(cx)
        .and_then(|display| display.uuid().ok())
        .map(|uuid| uuid.to_string());
    placement_of(rect(bounds), window.is_maximized(), display)
}

/// Whether any of `window` lies on a display. A minimized window does not
/// on Windows, which moves it far off the desktop and no longer calls it
/// maximized: it must come back as it was before.
fn on_a_display(window: &Window, cx: &App) -> bool {
    let at = rect(window.bounds());
    cx.displays()
        .iter()
        .any(|display| rect(display.bounds()).overlap(at) > 0.0)
}

/// The window's placement as last noted, and its delayed save. Held by
/// the shell.
#[derive(Default)]
pub(crate) struct Keeper {
    /// The placement noted last.
    noted: Option<WindowPlacement>,
    /// The placement last saved or read from the store.
    saved: Option<WindowPlacement>,
    /// The delayed save of the latest change; a new change replaces it.
    task: Option<Task<()>>,
}

impl Keeper {
    /// A keeper that knows what the store holds, so that a window opened
    /// where it was saved writes nothing.
    pub(crate) fn new(cx: &App) -> Self {
        let saved = cx
            .try_global::<UiServices>()
            .and_then(|services| services.preferences.window_placement().ok().flatten());
        Self {
            noted: saved.clone(),
            saved,
            task: None,
        }
    }

    /// Note where `window` is now, and save it once it rests for
    /// [`SAVE_DELAY`]. `T` is the view holding the keeper, reached
    /// through `keeper`.
    pub(crate) fn note<T: 'static>(
        &mut self,
        window: &Window,
        keeper: fn(&mut T) -> &mut Self,
        cx: &mut Context<'_, T>,
    ) {
        let Some(placement) = placement_now(window, cx) else {
            return;
        };
        if self.noted.as_ref() == Some(&placement) {
            return;
        }
        self.noted = Some(placement);
        let Some(store) = store(cx) else {
            return;
        };
        self.task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            let Ok(Some(placement)) = this.update(cx, |view, _| keeper(view).unsaved()) else {
                return;
            };
            let kept = placement.clone();
            let result = cx
                .background_executor()
                .spawn(async move { store.save_window_placement(&kept) })
                .await;
            if result.is_ok() {
                let _ = this.update(cx, |view, _| keeper(view).saved = Some(placement));
            }
        }));
    }

    /// The placement noted and not saved yet.
    fn unsaved(&self) -> Option<WindowPlacement> {
        self.noted
            .clone()
            .filter(|noted| self.saved.as_ref() != Some(noted))
    }

    /// Save on this thread a placement whose delayed save has not run, as
    /// the window closes. A failure has nowhere left to be shown.
    pub(crate) fn save_now(&mut self, cx: &App) {
        let Some(placement) = self.unsaved() else {
            return;
        };
        self.task = None;
        if let Some(store) = store(cx) {
            if store.save_window_placement(&placement).is_ok() {
                self.saved = Some(placement);
            }
        }
    }

    /// The placement noted last.
    #[cfg(test)]
    pub(crate) fn noted(&self) -> Option<&WindowPlacement> {
        self.noted.as_ref()
    }
}

fn store(cx: &App) -> Option<Arc<dyn PreferencesStore>> {
    cx.try_global::<UiServices>()
        .map(|services| Arc::clone(&services.preferences))
}
