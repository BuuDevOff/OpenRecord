//! How a view shows a preview frame: as an image made of its rows, or,
//! when the preview presents its frames on a surface of the platform
//! (ADR-0474), as that surface under the window's content.
//!
//! A frame on a surface is on screen before the view hears of it: the view
//! has nothing to redraw until the surface, its size or what the frame was
//! drawn from changes. The window is then not drawn again for each picture.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{div, img, prelude::*, AnyElement, App, ImageSource, Pixels, RenderImage, Window};
use openrecord_application::ports::program::{PreviewFrame, ShownSurface};

/// Set once a window could not show a surface: no view asks for one again.
static REFUSED: AtomicBool = AtomicBool::new(false);

/// Whether the views ask the previews to present on a surface: where a
/// window can show one, until one could not.
#[must_use]
pub fn surfaces_wanted() -> bool {
    cfg!(target_os = "windows") && !REFUSED.load(Ordering::Relaxed)
}

/// How often a view whose picture is on a surface asks its window for a
/// redraw that nothing needs. A view learns that it left the screen from a
/// redraw request no render answers; the frames of a surface ask for none,
/// so this one stands for them.
pub const STILL_SHOWN_EVERY: Duration = Duration::from_millis(500);

/// Spaces the redraw requests of a view whose picture is on a surface
/// ([`STILL_SHOWN_EVERY`]).
#[derive(Debug, Default, Clone, Copy)]
pub struct StillShown(Option<Instant>);

impl StillShown {
    /// Whether a frame that came at `now`, and needs no redraw, asks for
    /// one all the same: the first does, then one every
    /// [`STILL_SHOWN_EVERY`].
    pub fn due(&mut self, now: Instant) -> bool {
        let due = self
            .0
            .is_none_or(|asked| now.saturating_duration_since(asked) >= STILL_SHOWN_EVERY);
        if due {
            self.0 = Some(now);
        }
        due
    }
}

/// What a frame is shown with, read off the UI thread.
#[derive(Debug)]
pub enum Polled {
    /// Its rows, as an image.
    Image(Arc<RenderImage>),
    /// The surface it was presented on, and its size in pixels.
    Surface(ShownSurface, (u32, u32)),
}

impl Polled {
    /// What `frame` is shown with; `None` for rows that are not a picture.
    #[must_use]
    pub fn of(frame: &PreviewFrame) -> Option<Self> {
        if surfaces_wanted() {
            if let Some(surface) = frame.bgra.surface() {
                return Some(Self::Surface(surface, (frame.width, frame.height)));
            }
        }
        crate::preview_rows::image(frame).map(Self::Image)
    }
}

/// A frame on screen.
#[derive(Debug)]
pub enum Picture {
    /// An image the window draws.
    Image(Arc<RenderImage>),
    /// A surface under the window's content.
    Surface(OnSurface),
}

/// A surface of the platform in a window.
pub struct OnSurface {
    id: u64,
    size: (u32, u32),
    #[cfg(target_os = "windows")]
    view: gpui::NativeView,
    /// Keeps the surface alive while the window shows it.
    _surface: ShownSurface,
}

impl std::fmt::Debug for OnSurface {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}x{}", self.id, self.size.0, self.size.1)
    }
}

impl Picture {
    /// Whether `polled` is on screen already: the same surface at the same
    /// size, whose newer frames need no redraw.
    #[must_use]
    pub fn shows(&self, polled: &Polled) -> bool {
        matches!(
            (self, polled),
            (Self::Surface(on), Polled::Surface(surface, size))
                if on.id == surface.id && on.size == *size
        )
    }

    /// Whether the preview shows the picture by itself, on a surface.
    #[must_use]
    pub const fn is_on_surface(&self) -> bool {
        matches!(self, Self::Surface(_))
    }

    /// What shows `polled` in `window`, in place of `old`, whose image the
    /// window lets go. `None` when `polled` is a surface the window cannot
    /// show: no view asks for one from then on, and the next frames come
    /// with their rows.
    pub fn adopt(
        polled: Polled,
        old: Option<Self>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Self> {
        match polled {
            Polled::Image(image) => {
                if let Some(old) = old {
                    old.forget(window);
                }
                Some(Self::Image(image))
            }
            Polled::Surface(surface, size) => {
                let kept = match old {
                    Some(Self::Surface(on)) if on.id == surface.id => Some(on),
                    Some(old) => {
                        old.forget(window);
                        None
                    }
                    None => None,
                };
                let on = match kept {
                    Some(on) => Some(OnSurface { size, ..on }),
                    None => OnSurface::new(surface, size, window, cx),
                };
                if on.is_none() {
                    REFUSED.store(true, Ordering::Relaxed);
                }
                on.map(Self::Surface)
            }
        }
    }

    /// The window lets go of what it kept to draw the picture.
    pub fn forget(self, window: &mut Window) {
        if let Self::Image(image) = self {
            let _ = window.drop_image(image);
        }
    }

    /// What draws the picture, for the elements of a frame of the window.
    #[must_use]
    pub fn drawing(&self) -> Drawing {
        match self {
            Self::Image(image) => Drawing::Image(Arc::clone(image)),
            #[cfg(target_os = "windows")]
            Self::Surface(on) => Drawing::Surface(on.view.clone()),
            #[cfg(not(target_os = "windows"))]
            Self::Surface(_) => Drawing::Nothing,
        }
    }
}

/// What draws a [`Picture`] in one frame of the window.
#[derive(Clone)]
pub enum Drawing {
    /// An image.
    Image(Arc<RenderImage>),
    /// A surface under the window's content.
    #[cfg(target_os = "windows")]
    Surface(gpui::NativeView),
    /// A surface no window of this platform shows.
    #[cfg(not(target_os = "windows"))]
    Nothing,
}

impl std::fmt::Debug for Drawing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Image(_) => "image",
            #[cfg(target_os = "windows")]
            Self::Surface(_) => "surface",
            #[cfg(not(target_os = "windows"))]
            Self::Nothing => "nothing",
        })
    }
}

impl Drawing {
    /// The picture as large as its parent, its corners rounded by `radius`
    /// when it is an image.
    #[must_use]
    pub fn element(&self, radius: Pixels) -> AnyElement {
        match self {
            Self::Image(image) => img(ImageSource::Render(Arc::clone(image)))
                .size_full()
                .rounded(radius)
                .into_any_element(),
            #[cfg(target_os = "windows")]
            Self::Surface(view) => div()
                .size_full()
                .child(view.shown(radius))
                .into_any_element(),
            #[cfg(not(target_os = "windows"))]
            Self::Nothing => div().into_any_element(),
        }
    }

    /// [`element`](Self::element) over the whole of a parent that is
    /// positioned.
    #[must_use]
    pub fn over(&self, radius: Pixels) -> AnyElement {
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(self.element(radius))
            .into_any_element()
    }
}

impl OnSurface {
    #[cfg(target_os = "windows")]
    fn new(
        surface: ShownSurface,
        size: (u32, u32),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Self> {
        let content = (surface.content)().downcast::<gpui::NativeContent>().ok()?;
        let view = gpui::NativeView::from_com(&content, window, cx)
            .inspect_err(|error| {
                tracing::info!(%error, "the window shows no surface: previews are read back");
            })
            .ok()?;
        tracing::info!(
            surface = surface.id,
            "a preview is shown from the graphics card"
        );
        Some(Self {
            id: surface.id,
            size,
            view,
            _surface: surface,
        })
    }

    #[cfg(not(target_os = "windows"))]
    fn new(_: ShownSurface, _: (u32, u32), _: &mut Window, _: &mut App) -> Option<Self> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_view_on_a_surface_asks_for_a_redraw_twice_a_second() {
        let start = Instant::now();
        let mut still = StillShown::default();
        // Sixty frames a second for two seconds and a half.
        let asked: Vec<u64> = (0..150)
            .filter(|frame| still.due(start + Duration::from_micros(frame * 16_667)))
            .collect();
        assert_eq!(asked, [0, 30, 60, 90, 120]);
    }
}
