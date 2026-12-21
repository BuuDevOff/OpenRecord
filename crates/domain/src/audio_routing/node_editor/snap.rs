//! Grid snapping, node drags, alignment and distribution.

use super::geometry::{add, point, sub};
use super::scene::{Item, Scene};
use crate::audio_routing::model::{NodeRef, Point};

/// The grid step, in canvas units.
pub const GRID: f32 = 16.0;

/// `p` on the nearest grid point.
#[must_use]
pub fn snap_point(p: Point) -> Point {
    point((p.x / GRID).round() * GRID, (p.y / GRID).round() * GRID)
}

/// A drag of selected boxes. The boxes move by the pointer's travel; with
/// snapping, the box under the pointer lands on the grid and the others
/// keep their distance to it.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeDrag {
    start: Point,
    lead: Point,
    origins: Vec<(NodeRef, Point)>,
}

impl NodeDrag {
    /// A drag of `items` (their members, for collapsed groups) begun at
    /// canvas point `start` on the box `grabbed`. Items the scene does not
    /// have are left out.
    #[must_use]
    pub fn new(scene: &Scene, items: &[Item], grabbed: Item, start: Point) -> Self {
        let mut origins: Vec<(NodeRef, Point)> = Vec::new();
        for item in items.iter().chain(std::iter::once(&grabbed)) {
            let Some(node) = scene.node(*item) else {
                continue;
            };
            for member in &node.members {
                if let Some(at) = scene.position(*member) {
                    if !origins.iter().any(|(n, _)| n == member) {
                        origins.push((*member, at));
                    }
                }
            }
        }
        let lead = scene.node(grabbed).map_or(start, |n| n.rect.min);
        Self {
            start,
            lead,
            origins,
        }
    }

    /// The nodes it moves and where they were.
    #[must_use]
    pub fn origins(&self) -> &[(NodeRef, Point)] {
        &self.origins
    }

    /// Where the nodes are with the pointer at canvas point `at`.
    #[must_use]
    pub fn positions(&self, at: Point, snap: bool) -> Vec<(NodeRef, Point)> {
        let mut delta = sub(at, self.start);
        if snap {
            delta = sub(snap_point(add(self.lead, delta)), self.lead);
        }
        self.origins
            .iter()
            .map(|(node, origin)| (*node, add(*origin, delta)))
            .collect()
    }
}

/// How [`align`] lines boxes up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Alignment {
    /// Left edges on the leftmost.
    Left,
    /// Right edges on the rightmost.
    Right,
    /// Top edges on the highest.
    Top,
    /// Bottom edges on the lowest.
    Bottom,
    /// Centres on one vertical line, the mean of theirs.
    CenterX,
    /// Centres on one horizontal line, the mean of theirs.
    CenterY,
}

/// The positions of equally sized boxes at `positions` once aligned.
#[must_use]
pub fn align(positions: &[(NodeRef, Point)], alignment: Alignment) -> Vec<(NodeRef, Point)> {
    if positions.is_empty() {
        return Vec::new();
    }
    let xs = positions.iter().map(|(_, p)| p.x);
    let ys = positions.iter().map(|(_, p)| p.y);
    #[allow(clippy::cast_precision_loss)] // At most MAX_NODES.
    let count = positions.len() as f32;
    let (x, y) = match alignment {
        Alignment::Left => (Some(xs.fold(f32::INFINITY, f32::min)), None),
        Alignment::Right => (Some(xs.fold(f32::NEG_INFINITY, f32::max)), None),
        Alignment::Top => (None, Some(ys.fold(f32::INFINITY, f32::min))),
        Alignment::Bottom => (None, Some(ys.fold(f32::NEG_INFINITY, f32::max))),
        Alignment::CenterX => (Some(xs.sum::<f32>() / count), None),
        Alignment::CenterY => (None, Some(ys.sum::<f32>() / count)),
    };
    positions
        .iter()
        .map(|(node, p)| (*node, point(x.unwrap_or(p.x), y.unwrap_or(p.y))))
        .collect()
}

/// An axis of the canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Axis {
    /// Left to right.
    Horizontal,
    /// Top to bottom.
    Vertical,
}

/// The positions with equal gaps along `axis`: the first and last boxes
/// stay, the others are spread evenly between them in their order. Fewer
/// than three boxes do not move.
#[must_use]
pub fn distribute(positions: &[(NodeRef, Point)], axis: Axis) -> Vec<(NodeRef, Point)> {
    let along = |p: &Point| match axis {
        Axis::Horizontal => p.x,
        Axis::Vertical => p.y,
    };
    let mut sorted = positions.to_vec();
    if sorted.len() < 3 {
        return sorted;
    }
    sorted.sort_by(|a, b| along(&a.1).total_cmp(&along(&b.1)));
    let first = along(&sorted[0].1);
    let last = along(&sorted[sorted.len() - 1].1);
    #[allow(clippy::cast_precision_loss)] // At most MAX_NODES.
    let step = (last - first) / (sorted.len() - 1) as f32;
    for (i, (_, p)) in sorted.iter_mut().enumerate() {
        #[allow(clippy::cast_precision_loss)] // At most MAX_NODES.
        let at = first + step * i as f32;
        match axis {
            Axis::Horizontal => p.x = at,
            Axis::Vertical => p.y = at,
        }
    }
    sorted
}

#[cfg(test)]
// Positions on the grid and simple fractions are exact.
#[allow(clippy::float_cmp)]
mod tests {
    use super::*;
    use crate::audio_routing::defaults::default_document;
    use crate::audio_routing::ids::InputId;
    use crate::audio_routing::node_editor::layout::auto_layout;

    fn node(raw: u64) -> NodeRef {
        NodeRef::Input(InputId::from_raw(raw))
    }

    #[test]
    fn points_snap_to_the_nearest_grid_point() {
        assert_eq!(snap_point(point(7.9, 8.1)), point(0.0, 16.0));
        assert_eq!(snap_point(point(-8.1, 24.0)), point(-16.0, 32.0));
    }

    #[test]
    fn a_drag_moves_the_selection_together() {
        let mut document = default_document();
        document.editor.positions = auto_layout(&document);
        let scene = Scene::build(&document, &[]);
        let a = Item::Node(NodeRef::Input(document.inputs[0].id));
        let b = Item::Node(NodeRef::Bus(document.master().unwrap().id));
        let grab = scene.node(a).unwrap().rect.min;
        let drag = NodeDrag::new(&scene, &[a, b], a, add(grab, point(5.0, 5.0)));
        assert_eq!(drag.origins().len(), 2);
        let free = drag.positions(add(grab, point(12.0, 30.0)), false);
        for ((_, moved), (_, origin)) in free.iter().zip(drag.origins()) {
            assert_eq!(sub(*moved, *origin), point(7.0, 25.0));
        }
        // Snapped: the grabbed box lands on the grid; the other keeps its
        // distance.
        let snapped = drag.positions(add(grab, point(12.0, 30.0)), true);
        assert_eq!(snapped[0].1, snap_point(snapped[0].1));
        let gap = sub(drag.origins()[1].1, drag.origins()[0].1);
        assert_eq!(sub(snapped[1].1, snapped[0].1), gap);
        // The grabbed item alone, when it was not selected.
        assert_eq!(NodeDrag::new(&scene, &[], b, grab).origins().len(), 1);
    }

    #[test]
    fn alignment_lines_boxes_up() {
        let positions = [
            (node(1), point(10.0, 50.0)),
            (node(2), point(30.0, 10.0)),
            (node(3), point(20.0, 90.0)),
        ];
        let left = align(&positions, Alignment::Left);
        assert!(left.iter().all(|(_, p)| p.x == 10.0));
        assert_eq!(left[1].1.y, 10.0, "the other axis stays");
        assert!(align(&positions, Alignment::Right)
            .iter()
            .all(|(_, p)| p.x == 30.0));
        assert!(align(&positions, Alignment::Top)
            .iter()
            .all(|(_, p)| p.y == 10.0));
        assert!(align(&positions, Alignment::Bottom)
            .iter()
            .all(|(_, p)| p.y == 90.0));
        assert!(align(&positions, Alignment::CenterX)
            .iter()
            .all(|(_, p)| p.x == 20.0));
        assert!(align(&positions, Alignment::CenterY)
            .iter()
            .all(|(_, p)| p.y == 50.0));
        assert_eq!(align(&[], Alignment::Left).len(), 0);
    }

    #[test]
    fn distribution_evens_the_gaps() {
        let positions = [
            (node(1), point(0.0, 0.0)),
            (node(2), point(100.0, 7.0)),
            (node(3), point(10.0, 3.0)),
        ];
        let spread = distribute(&positions, Axis::Horizontal);
        let xs: Vec<f32> = spread.iter().map(|(_, p)| p.x).collect();
        assert_eq!(xs, vec![0.0, 50.0, 100.0]);
        assert_eq!(spread[1].0, node(3));
        assert_eq!(spread[1].1.y, 3.0);
        assert_eq!(
            distribute(&positions[..2], Axis::Vertical),
            positions[..2].to_vec()
        );
    }
}
