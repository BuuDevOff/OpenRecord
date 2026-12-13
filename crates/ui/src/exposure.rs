//! Whether a part of the window can be seen, so that views draw only what
//! the user can see (ADR-0034).
//!
//! GPUI's `Window::is_visible` is false only for a window that is not shown
//! or is minimised. On Windows it cannot tell a window under other windows,
//! on another virtual desktop, on a display turned off or in a locked
//! session (GPUI 0.3.0, `WindowVisibility`). [`Exposed`] adds what the
//! [`ExposureTracker`] of [`UiServices`] reports about one element's
//! bounds: a [`probe`](Exposed::probe) laid out over the element registers
//! them, and every change of the answer notifies the entity.
//!
//! Until the probe is laid out, and wherever the platform cannot tell
//! (Linux, macOS, a window without a native handle), the answer is
//! [`Exposure::Unknown`] and [`Exposed::shows`] follows GPUI alone. When the
//! tracker is unsure it answers visible: a hidden preview the user is
//! looking at is worse than one drawn for nobody.
//!
//! # Use
//!
//! Gating a view's drawing on it takes three steps:
//!
//! ```ignore
//! // 1. In the view's constructor: an entity, and a redraw on every change
//! //    (a redraw is what restarts a loop that stopped).
//! let exposed = cx.new(Exposed::new);
//! subscriptions.push(cx.observe(&exposed, |view, _, cx| cx.notify()));
//!
//! // 2. In render: the probe as the last child of the element whose
//! //    bounds matter (it fills its parent and draws nothing).
//! well.child(Exposed::probe(&self.exposed))
//!
//! // 3. Wherever the view asked `window.is_visible()` before drawing:
//! let visible = self.exposed.read(cx).shows(window);
//! ```

use std::sync::Arc;

use gpui::{canvas, prelude::*, Bounds, Context, Entity, Pixels, Task, Window};
use openrecord_application::ports::exposure::{
    ClientRect, Exposure, ExposureTracker, ExposureWatch, NativeWindow,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::services::UiServices;

/// Whether one element of a window can be seen. See the module
/// documentation.
pub struct Exposed {
    /// The watch of the element's bounds, from the first layout on.
    watching: Option<Watching>,
    /// The newest answer.
    exposure: Exposure,
}

/// A watch and the task that applies its changes.
struct Watching {
    watch: ExposureWatch,
    /// Dropping it stops the changes.
    _changes: Task<()>,
}

impl std::fmt::Debug for Exposed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Exposed")
            .field("watching", &self.watching.is_some())
            .field("exposure", &self.exposure)
            .finish_non_exhaustive()
    }
}

impl Exposed {
    /// Nothing watched yet: [`Exposure::Unknown`] until the probe is laid
    /// out.
    pub fn new(_cx: &mut Context<'_, Self>) -> Self {
        Self {
            watching: None,
            exposure: Exposure::Unknown,
        }
    }

    /// The newest answer.
    pub fn exposure(&self) -> Exposure {
        self.exposure
    }

    /// Whether to draw the element in `window` now: GPUI says the window is
    /// shown, and the tracker says the element can be seen or cannot tell.
    pub fn shows(&self, window: &Window) -> bool {
        window.is_visible() && self.exposure().should_render()
    }

    /// An element that fills its parent, draws nothing and takes no input,
    /// and watches the bounds it is laid out at. Make it the last child of
    /// the element whose visibility matters; give that element a size.
    pub fn probe(this: &Entity<Self>) -> impl IntoElement {
        let this = this.clone();
        canvas(
            move |bounds, window, cx| {
                this.update(cx, |exposed, cx| exposed.place(bounds, window, cx));
            },
            |_, (), _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// The probe was laid out at `bounds`.
    fn place(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<'_, Self>) {
        let region = client_rect(
            bounds.origin.x.as_f32(),
            bounds.origin.y.as_f32(),
            bounds.size.width.as_f32(),
            bounds.size.height.as_f32(),
            window.scale_factor(),
        );
        match &self.watching {
            Some(watching) => watching.watch.set_region(region),
            None => self.start(region, window, cx),
        }
    }

    /// Watch `region` of `window`, when the window has a native handle the
    /// tracker can use.
    fn start(&mut self, region: ClientRect, window: &Window, cx: &mut Context<'_, Self>) {
        let Some(native) = native_window(window) else {
            return;
        };
        let tracker: Arc<dyn ExposureTracker> = Arc::clone(&cx.global::<UiServices>().exposure);
        let watch = tracker.watch(native, region);
        let mut changes = watch.changes();
        let initial = watch.exposure();
        let task = cx.spawn(async move |this, cx| {
            while let Some(exposure) = changes.changed().await {
                if this
                    .update(cx, |exposed, cx| exposed.set(exposure, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        self.watching = Some(Watching {
            watch,
            _changes: task,
        });
        // Laid out during a frame: notify only if drawing must change.
        if initial.should_render() == self.exposure.should_render() {
            self.exposure = initial;
        } else {
            self.set(initial, cx);
        }
    }

    fn set(&mut self, exposure: Exposure, cx: &mut Context<'_, Self>) {
        if self.exposure != exposure {
            self.exposure = exposure;
            cx.notify();
        }
    }
}

/// The native handle of `window`, for the trackers that use one: the
/// `HWND` on Windows. `None` elsewhere, where the tracker cannot tell
/// anyway.
fn native_window(window: &Window) -> Option<NativeWindow> {
    // `Window` has an inherent `window_handle` too: call the trait's.
    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(handle) => Some(NativeWindow::from_raw(handle.hwnd.get())),
        _ => None,
    }
}

/// An element's bounds in logical window pixels (`left`, `top`, `width`,
/// `height`) at `scale` physical pixels per logical one, as a rectangle of
/// the window's client area in physical pixels. GPUI lays out from the top
/// left of the client area on every platform (on Windows its title bar is
/// drawn inside the client area). Rounded outwards: a pixel the element
/// only partly covers counts as its own. Saturates far outside `i32`.
#[allow(clippy::cast_possible_truncation)]
fn client_rect(left: f32, top: f32, width: f32, height: f32, scale: f32) -> ClientRect {
    let physical = |value: f32| value * scale;
    // Float to int casts saturate, and NaN becomes 0.
    ClientRect::new(
        physical(left).floor() as i32,
        physical(top).floor() as i32,
        physical(left + width.max(0.0)).ceil() as i32,
        physical(top + height.max(0.0)).ceil() as i32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_pixels_at_scale_one_are_kept() {
        assert_eq!(
            client_rect(10.0, 20.0, 300.0, 200.0, 1.0),
            ClientRect::new(10, 20, 310, 220)
        );
    }

    #[test]
    fn logical_pixels_are_scaled_to_physical_ones() {
        assert_eq!(
            client_rect(10.0, 20.0, 300.0, 200.0, 2.0),
            ClientRect::new(20, 40, 620, 440)
        );
        assert_eq!(
            client_rect(100.0, 50.0, 800.0, 450.0, 1.5),
            ClientRect::new(150, 75, 1350, 750)
        );
    }

    #[test]
    fn partly_covered_pixels_are_rounded_outwards() {
        // 10.5 × 1.25 = 13.125 and (10.5 + 100.3) × 1.25 = 138.5.
        assert_eq!(
            client_rect(10.5, 10.5, 100.3, 100.3, 1.25),
            ClientRect::new(13, 13, 139, 139)
        );
    }

    #[test]
    fn negative_origins_are_rounded_outwards_too() {
        // An element scrolled partly out of the window.
        assert_eq!(
            client_rect(-10.4, -0.5, 20.0, 10.0, 1.0),
            ClientRect::new(-11, -1, 10, 10)
        );
    }

    #[test]
    fn negative_sizes_give_an_empty_rectangle() {
        let rect = client_rect(40.0, 40.0, -5.0, -5.0, 1.0);
        assert!(rect.is_empty());
        assert_eq!(rect, ClientRect::new(40, 40, 40, 40));
    }

    #[test]
    fn values_beyond_i32_saturate() {
        let rect = client_rect(0.0, 0.0, 1e12, f32::INFINITY, 1.0);
        assert_eq!(rect, ClientRect::new(0, 0, i32::MAX, i32::MAX));
        assert_eq!(client_rect(f32::NAN, 0.0, 1.0, 1.0, 1.0).left, 0);
    }
}
