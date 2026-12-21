//! The view transform between the canvas and the screen.
//!
//! The canvas is infinite; the camera shows the part around
//! [`Viewport::center`] at [`Viewport::zoom`] screen pixels per canvas
//! unit, in a view of [`Size`] screen pixels. Screen coordinates are
//! relative to the view's top-left corner.

use super::geometry::{add, is_finite, point, scale, sub, Rect};
use crate::audio_routing::model::{EditorLayout, Point, Viewport};

/// One step of the zoom keys and of one wheel notch: a factor of
/// 2^(1/4), so four steps double the zoom.
pub const ZOOM_STEP: f32 = 1.189_207_1;

/// A size in screen pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size {
    /// Width.
    pub width: f32,
    /// Height.
    pub height: f32,
}

impl Size {
    /// A size.
    #[must_use]
    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

/// The view transform.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    /// Centre and zoom, as saved in the document.
    pub viewport: Viewport,
    /// Size of the view on screen.
    pub view: Size,
}

impl Camera {
    /// A camera on `viewport`, which is made usable first: a zoom out of
    /// range is clamped and a non-finite value replaced, as a document
    /// read from disk may hold anything.
    #[must_use]
    pub fn new(viewport: Viewport, view: Size) -> Self {
        Self {
            viewport: sanitize(viewport),
            view: Size::new(view.width.max(1.0), view.height.max(1.0)),
        }
    }

    fn half(&self) -> Point {
        point(self.view.width * 0.5, self.view.height * 0.5)
    }

    /// The screen position of canvas point `p`.
    #[must_use]
    pub fn to_screen(&self, p: Point) -> Point {
        add(
            scale(sub(p, self.viewport.center), self.viewport.zoom),
            self.half(),
        )
    }

    /// The canvas point at screen position `s`.
    #[must_use]
    pub fn to_canvas(&self, s: Point) -> Point {
        add(
            scale(sub(s, self.half()), 1.0 / self.viewport.zoom),
            self.viewport.center,
        )
    }

    /// A screen length in canvas units, for tolerances given in pixels.
    #[must_use]
    pub fn canvas_length(&self, pixels: f32) -> f32 {
        pixels / self.viewport.zoom
    }

    /// The part of the canvas in view.
    #[must_use]
    pub fn visible(&self) -> Rect {
        Rect::from_corners(
            self.to_canvas(point(0.0, 0.0)),
            self.to_canvas(point(self.view.width, self.view.height)),
        )
    }

    /// Multiply the zoom by `factor`, clamped to the editor's range,
    /// keeping the canvas point under screen position `anchor` where it
    /// is (the pointer, for the wheel).
    pub fn zoom_at(&mut self, anchor: Point, factor: f32) {
        if !factor.is_finite() || factor <= 0.0 || !is_finite(anchor) {
            return;
        }
        let fixed = self.to_canvas(anchor);
        let zoom = clamp_zoom(self.viewport.zoom * factor);
        self.viewport.zoom = zoom;
        self.viewport.center = sub(fixed, scale(sub(anchor, self.half()), 1.0 / zoom));
    }

    /// Move the view by a screen delta, as a drag of the background does:
    /// the canvas follows the pointer.
    pub fn pan_by(&mut self, screen_delta: Point) {
        if is_finite(screen_delta) {
            self.viewport.center = sub(
                self.viewport.center,
                scale(screen_delta, 1.0 / self.viewport.zoom),
            );
        }
    }

    /// Show all of `bounds` with `margin` screen pixels around it, as
    /// large as the zoom range allows. `None` (an empty graph) goes back
    /// to the origin at zoom 1.
    pub fn fit(&mut self, bounds: Option<Rect>, margin: f32) {
        let Some(bounds) = bounds else {
            self.viewport = Viewport::default();
            return;
        };
        let room = |view: f32| (view - 2.0 * margin).max(1.0);
        let zoom = (room(self.view.width) / bounds.width().max(1.0))
            .min(room(self.view.height) / bounds.height().max(1.0));
        self.viewport = Viewport {
            center: bounds.center(),
            zoom: clamp_zoom(zoom),
        };
    }

    /// Centre the view on `rect` (a selected node), keeping the zoom.
    pub fn focus(&mut self, rect: Rect) {
        self.viewport.center = rect.center();
    }
}

fn clamp_zoom(zoom: f32) -> f32 {
    if zoom.is_finite() {
        zoom.clamp(EditorLayout::MIN_ZOOM, EditorLayout::MAX_ZOOM)
    } else {
        1.0
    }
}

/// `viewport` made usable: the zoom clamped to the editor's range (1 if
/// not finite), a non-finite centre moved to the origin.
#[must_use]
pub fn sanitize(viewport: Viewport) -> Viewport {
    Viewport {
        center: if is_finite(viewport.center) {
            viewport.center
        } else {
            point(0.0, 0.0)
        },
        zoom: clamp_zoom(viewport.zoom),
    }
}

#[cfg(test)]
// Positions on the grid and simple fractions are exact.
#[allow(clippy::float_cmp)]
mod tests {
    use super::*;

    fn camera() -> Camera {
        Camera::new(Viewport::default(), Size::new(800.0, 600.0))
    }

    fn close(a: Point, b: Point) -> bool {
        (a.x - b.x).abs() < 1e-3 && (a.y - b.y).abs() < 1e-3
    }

    #[test]
    fn screen_and_canvas_are_inverse() {
        let mut camera = camera();
        camera.viewport = Viewport {
            center: point(120.0, -40.0),
            zoom: 2.5,
        };
        for p in [point(0.0, 0.0), point(-300.0, 77.0), point(1e4, 3.5)] {
            assert!(close(camera.to_canvas(camera.to_screen(p)), p));
        }
        assert_eq!(camera.to_screen(point(120.0, -40.0)), point(400.0, 300.0));
        assert_eq!(camera.canvas_length(5.0), 2.0);
    }

    #[test]
    fn zoom_keeps_the_point_under_the_pointer() {
        let mut camera = camera();
        let anchor = point(650.0, 120.0);
        let under = camera.to_canvas(anchor);
        camera.zoom_at(anchor, ZOOM_STEP);
        assert!(close(camera.to_canvas(anchor), under));
        assert!((camera.viewport.zoom - ZOOM_STEP).abs() < 1e-6);
        // Clamped at both ends, still about the anchor.
        for _ in 0..100 {
            camera.zoom_at(anchor, ZOOM_STEP);
        }
        assert_eq!(camera.viewport.zoom, EditorLayout::MAX_ZOOM);
        assert!(close(camera.to_canvas(anchor), under));
        for _ in 0..200 {
            camera.zoom_at(anchor, 1.0 / ZOOM_STEP);
        }
        assert_eq!(camera.viewport.zoom, EditorLayout::MIN_ZOOM);
        assert!(close(camera.to_canvas(anchor), under));
        // Nonsense factors change nothing.
        let before = camera;
        camera.zoom_at(anchor, f32::NAN);
        camera.zoom_at(anchor, 0.0);
        assert_eq!(camera, before);
    }

    #[test]
    fn panning_follows_the_pointer() {
        let mut camera = camera();
        camera.viewport.zoom = 2.0;
        let grabbed = camera.to_canvas(point(100.0, 100.0));
        camera.pan_by(point(30.0, -20.0));
        assert!(close(camera.to_screen(grabbed), point(130.0, 80.0)));
    }

    #[test]
    fn fit_shows_everything_and_focus_centres() {
        let mut camera = camera();
        let bounds = Rect::new(point(1000.0, 1000.0), 1600.0, 300.0);
        camera.fit(Some(bounds), 20.0);
        let visible = camera.visible();
        assert!(visible.contains_rect(&bounds));
        assert!((camera.viewport.zoom - 760.0 / 1600.0).abs() < 1e-6);
        // A tiny graph stops at the highest zoom.
        camera.fit(Some(Rect::new(point(0.0, 0.0), 1.0, 1.0)), 20.0);
        assert_eq!(camera.viewport.zoom, EditorLayout::MAX_ZOOM);
        camera.fit(None, 20.0);
        assert_eq!(camera.viewport, Viewport::default());
        camera.viewport.zoom = 3.0;
        camera.focus(Rect::new(point(10.0, 10.0), 20.0, 40.0));
        assert_eq!(camera.viewport.center, point(20.0, 30.0));
        assert_eq!(camera.viewport.zoom, 3.0);
    }

    #[test]
    fn a_saved_viewport_is_made_usable() {
        let camera = Camera::new(
            Viewport {
                center: point(f32::NAN, 1.0),
                zoom: 50.0,
            },
            Size::new(0.0, -5.0),
        );
        assert_eq!(camera.viewport.center, point(0.0, 0.0));
        assert_eq!(camera.viewport.zoom, EditorLayout::MAX_ZOOM);
        assert_eq!(camera.view, Size::new(1.0, 1.0));
        assert_eq!(
            sanitize(Viewport {
                zoom: f32::INFINITY,
                ..Viewport::default()
            })
            .zoom,
            1.0
        );
    }
}
