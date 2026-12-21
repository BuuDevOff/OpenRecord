//! The minimap: the whole graph and the visible area, scaled into a
//! small panel; a click in it moves the view there.

use super::camera::Size;
use super::geometry::{add, point, scale, sub, Rect};
use crate::audio_routing::model::Point;

/// Space kept around the graph in the minimap, as a fraction of its
/// size.
const MARGIN: f32 = 0.05;

/// The transform between the canvas and a minimap panel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Minimap {
    world: Rect,
    scale: f32,
    offset: Point,
}

impl Minimap {
    /// The minimap of a graph with `bounds` (none for an empty graph)
    /// while `visible` is in view, drawn in a panel of `size`: both fit,
    /// centred, with a small margin.
    #[must_use]
    pub fn new(bounds: Option<Rect>, visible: Rect, size: Size) -> Self {
        let world = bounds.map_or(visible, |b| b.union(&visible));
        let world = world.inflate(world.width().max(world.height()) * MARGIN);
        let scale =
            (size.width / world.width().max(1.0)).min(size.height / world.height().max(1.0));
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        let used = point(world.width() * scale, world.height() * scale);
        let offset = point((size.width - used.x) * 0.5, (size.height - used.y) * 0.5);
        Self {
            world,
            scale,
            offset,
        }
    }

    /// Minimap pixels per canvas unit.
    #[must_use]
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// The panel position of canvas point `p`.
    #[must_use]
    pub fn to_panel(&self, p: Point) -> Point {
        add(scale(sub(p, self.world.min), self.scale), self.offset)
    }

    /// The canvas point at panel position `m`: where a click centres the
    /// view.
    #[must_use]
    pub fn to_canvas(&self, m: Point) -> Point {
        add(scale(sub(m, self.offset), 1.0 / self.scale), self.world.min)
    }

    /// A canvas rectangle in panel coordinates.
    #[must_use]
    pub fn rect(&self, r: Rect) -> Rect {
        Rect::from_corners(self.to_panel(r.min), self.to_panel(r.max))
    }
}

#[cfg(test)]
// Positions on the grid and simple fractions are exact.
#[allow(clippy::float_cmp)]
mod tests {
    use super::*;

    #[test]
    fn everything_fits_in_the_panel() {
        let bounds = Rect::new(point(-500.0, 0.0), 2000.0, 400.0);
        let visible = Rect::new(point(0.0, 0.0), 800.0, 600.0);
        let size = Size::new(200.0, 120.0);
        let map = Minimap::new(Some(bounds), visible, size);
        let panel = Rect::new(point(0.0, 0.0), size.width, size.height);
        assert!(panel.contains_rect(&map.rect(bounds)));
        assert!(panel.contains_rect(&map.rect(visible)));
        let p = point(123.0, 45.0);
        let back = map.to_canvas(map.to_panel(p));
        assert!((back.x - p.x).abs() < 1e-3 && (back.y - p.y).abs() < 1e-3);
        // Centred along the axis with room to spare.
        let used = map.rect(bounds.union(&visible));
        assert!((used.min.y - (size.height - used.max.y)).abs() < 1e-3);
    }

    #[test]
    fn an_empty_graph_shows_the_view() {
        let visible = Rect::new(point(10.0, 10.0), 100.0, 100.0);
        let map = Minimap::new(None, visible, Size::new(50.0, 50.0));
        assert!(map.scale() > 0.0);
        let centre = map.to_canvas(point(25.0, 25.0));
        assert!((centre.x - 60.0).abs() < 1e-3 && (centre.y - 60.0).abs() < 1e-3);
    }
}
