//! Where the items of a scene lie on the canvas, and the transforms that
//! move, resize and crop them there (ADR-0029).
//!
//! Pure: it reads the scene model and the sizes the preview drew the
//! sources at, and returns transforms for the scene service. Coordinates
//! are canvas pixels, x to the right and y down, as in the scene model.
//!
//! Every visible item has a *box*. For a source or a nested scene it is
//! the rectangle its content is drawn into: the content scaled, or fitted
//! into its bounds, which may leave part of the bounds empty or let the
//! content overflow them. For a group it is the smallest rectangle, in the
//! group's own axes, around the boxes of its members. A box's *frame*
//! maps `[0, width] × [0, height]` to the canvas, so a rotated box stays a
//! rectangle in its frame.

mod edit;
mod many;
mod numeric;
mod press;
mod rotate;
mod safe;
mod snap;

#[cfg(test)]
use self::edit::moved;
pub use self::edit::{centered, filled, shown_handles};
pub use self::many::{align_target, aligned, chosen, extent_of, rescaled, shifted, Align, Herd};
pub use self::numeric::{bounded, bounds_sized, drawn_size, realigned, sized_to};
pub use self::press::{press, press_shown, Action, Drag, Press};
pub use self::rotate::{knob_at, knob_under, KNOB_OFFSET};
pub use self::safe::SafeArea;
pub use self::snap::{Guide, SNAP_REACH};

use openrecord_domain::canvas::Size;
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::scene::{
    Affine2, ItemContent, PointF, RectF, Scene, SceneCollection, SceneItem, Transform, Vec2,
};
use openrecord_domain::source::{SourceKind, WidgetRect};
use openrecord_domain::studio::StudioCanvas;

/// What an item is, for arranging.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// A source or a nested scene: it can be resized and cropped.
    Box,
    /// A group: it can only be moved.
    Group,
}

/// What the crop of a box applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Content {
    /// The source's pixels, or the canvas for a nested scene.
    pub uncropped: Size,
    /// What is left after the crop.
    pub cropped: Size,
}

/// One visible item, laid out on the canvas.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// The item.
    pub id: SceneItemId,
    /// Items from the scene's root down to this one, this one included.
    pub path: Vec<SceneItemId>,
    /// Box or group.
    pub shape: Shape,
    /// The item's transform.
    pub transform: Transform,
    /// Whether the item is locked.
    pub locked: bool,
    /// Map from the item's parent, the scene or a group, to the canvas.
    pub parent: Affine2,
    /// Map from the box, `[0, width] × [0, height]`, to the canvas.
    pub frame: Affine2,
    /// Width and height of the box, in its own units.
    pub size: (f64, f64),
    /// Where the item's position lies in the box, in the box's units: the
    /// point its alignment pins and its rotation turns about. For a group,
    /// the origin of the group's axes.
    pub anchor: (f64, f64),
    /// For a group: the corner of its box in the group's own axes. For a
    /// box: `(0, 0)`.
    pub offset: (f64, f64),
    /// For a box: what its crop applies to. `None` for a group.
    pub content: Option<Content>,
}

impl Placed {
    /// The canvas point at `fractions` of the box's width and height.
    #[must_use]
    pub fn point(&self, fractions: (f64, f64)) -> PointF {
        self.frame.apply(PointF::new(
            fractions.0 * self.size.0,
            fractions.1 * self.size.1,
        ))
    }

    /// The box's corners on the canvas, clockwise from its top-left.
    #[must_use]
    pub fn corners(&self) -> [PointF; 4] {
        [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].map(|fractions| self.point(fractions))
    }

    /// Whether `point` lies in the box, edges included.
    #[must_use]
    pub fn contains(&self, point: PointF) -> bool {
        self.frame.inverse().is_some_and(|to_box| {
            let local = to_box.apply(point);
            (0.0..=self.size.0).contains(&local.x) && (0.0..=self.size.1).contains(&local.y)
        })
    }

    /// This item with `transform` instead of its own, laid out again; its
    /// members, for a group, keep their places in the group. `None` when
    /// `transform` flattens it or crops all of it.
    #[must_use]
    pub fn with_transform(&self, transform: Transform) -> Option<Self> {
        let (frame, size, anchor, content) =
            if let (Shape::Box, Some(content)) = (self.shape, self.content) {
                let cropped = transform.crop.apply(content.uncropped)?;
                let (size, anchor) = drawn(&transform, extent(cropped));
                let frame = self.parent.compose(box_matrix(&transform, anchor));
                (frame, size, anchor, Some(Content { cropped, ..content }))
            } else {
                let frame = self
                    .parent
                    .compose(transform.group_matrix())
                    .compose(Affine2::translation(self.offset.0, self.offset.1));
                (frame, self.size, self.anchor, self.content)
            };
        (usable(frame) && size.0 > 0.0 && size.1 > 0.0).then(|| Self {
            transform,
            frame,
            size,
            anchor,
            content,
            ..self.clone()
        })
    }
}

/// The visible items of a scene, in drawing order, back to front: each
/// group just before its members.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Layout {
    items: Vec<Placed>,
}

impl Layout {
    /// The items, back to front.
    #[must_use]
    pub fn items(&self) -> &[Placed] {
        &self.items
    }

    /// The item `id`, if it is laid out.
    #[must_use]
    pub fn item(&self, id: SceneItemId) -> Option<&Placed> {
        self.items.iter().find(|placed| placed.id == id)
    }

    /// The path of the front-most source or nested scene under `point`.
    #[must_use]
    pub fn hit(&self, point: PointF) -> Option<&[SceneItemId]> {
        self.items
            .iter()
            .rev()
            .filter(|placed| placed.shape == Shape::Box)
            .find(|placed| placed.contains(point))
            .map(|placed| placed.path.as_slice())
    }
}

/// The item a press on `path` picks: the deepest one already selected, so
/// that a selected member of a group can be dragged on its own; otherwise
/// the item at the scene's root.
#[must_use]
pub fn pick(path: &[SceneItemId], selected: &[SceneItemId]) -> Option<SceneItemId> {
    path.iter()
        .rev()
        .find(|id| selected.contains(id))
        .or_else(|| path.first())
        .copied()
}

/// The map from the parent of `item`, the scene or the group holding it,
/// to the canvas; `None` when `item` is not in either list of `scene`.
#[must_use]
pub fn parent_of(scene: &Scene, item: SceneItemId) -> Option<Affine2> {
    fn find(items: &[SceneItem], item: SceneItemId, parent: Affine2) -> Option<Affine2> {
        items.iter().find_map(|candidate| {
            if candidate.id == item {
                return Some(parent);
            }
            match &candidate.content {
                ItemContent::Group(members) => find(
                    members,
                    item,
                    parent.compose(candidate.transform.group_matrix()),
                ),
                _ => None,
            }
        })
    }
    let canvas = scene.canvas_of(item)?;
    find(scene.items_on(canvas), item, Affine2::IDENTITY)
}

/// What `scene` of `collection` shows on a canvas of `canvas` pixels, laid
/// out on it: the shape chooses the list, as when it is drawn (ADR-0419).
/// A chat widget with a place of its own on a tall canvas has the size it
/// gives there, and stands there while the canvas follows the PC one.
/// `size_of` gives the size a source was drawn at; a source it
/// does not know is sized from its settings if it has a size of its own,
/// and left out otherwise. Hidden items, and items a transform flattens,
/// are left out too. Nested scenes count as one item: their own items are
/// not laid out.
#[must_use]
pub fn layout(
    collection: &SceneCollection,
    scene: SceneId,
    canvas: Size,
    size_of: &dyn Fn(SourceId) -> Option<Size>,
) -> Layout {
    let Some(scene) = collection.scene(scene) else {
        return Layout::default();
    };
    let shown = StudioCanvas::of_shape(canvas);
    let mut walker = Walker {
        collection,
        canvas,
        placed_by_widgets: shown == StudioCanvas::Mobile && !scene.has_own_mobile_items(),
        size_of,
        items: Vec::new(),
    };
    walker.items(scene.items_on(shown), Affine2::IDENTITY, &mut Vec::new());
    Layout {
        items: walker.items,
    }
}

/// The transform that puts a chat widget at `place`, as the Mobile canvas's
/// own list gets it.
#[allow(clippy::cast_precision_loss)] // within the canvas
fn settled(place: WidgetRect) -> Transform {
    Transform {
        position: Vec2::new(place.x as f32, place.y as f32),
        ..Transform::IDENTITY
    }
}

struct Walker<'a> {
    collection: &'a SceneCollection,
    canvas: Size,
    /// Whether a chat widget's own place wins over its item's transform.
    placed_by_widgets: bool,
    size_of: &'a dyn Fn(SourceId) -> Option<Size>,
    items: Vec<Placed>,
}

impl Walker<'_> {
    fn items(&mut self, items: &[SceneItem], parent: Affine2, path: &mut Vec<SceneItemId>) {
        for item in items.iter().filter(|item| item.visible) {
            path.push(item.id);
            match &item.content {
                ItemContent::Source(source) => {
                    if let Some(place) = self.own_place(*source) {
                        let transform = if self.placed_by_widgets {
                            settled(place)
                        } else {
                            item.transform
                        };
                        let item = SceneItem {
                            transform,
                            ..item.clone()
                        };
                        self.boxed(&item, parent, path, place.size);
                        path.pop();
                        continue;
                    }
                    let size = (self.size_of)(*source).or_else(|| {
                        self.collection
                            .source(*source)
                            .and_then(|found| found.kind.intrinsic_size())
                    });
                    if let Some(size) = size {
                        self.boxed(item, parent, path, size);
                    }
                }
                ItemContent::Scene(_) => self.boxed(item, parent, path, self.canvas),
                ItemContent::Group(members) => self.group(item, members, parent, path),
            }
            path.pop();
        }
    }

    /// The place of its own a chat widget has on this canvas.
    fn own_place(&self, source: SourceId) -> Option<WidgetRect> {
        match &self.collection.source(source)?.kind {
            SourceKind::ChatWidget(widget) => widget.place_on(self.canvas),
            _ => None,
        }
    }

    fn boxed(&mut self, item: &SceneItem, parent: Affine2, path: &[SceneItemId], uncropped: Size) {
        let Some(cropped) = item.transform.crop.apply(uncropped) else {
            return;
        };
        let (size, anchor) = drawn(&item.transform, extent(cropped));
        let frame = parent.compose(box_matrix(&item.transform, anchor));
        if !usable(frame) || size.0 <= 0.0 || size.1 <= 0.0 {
            return;
        }
        self.items.push(Placed {
            id: item.id,
            path: path.to_vec(),
            shape: Shape::Box,
            transform: item.transform,
            locked: item.locked,
            parent,
            frame,
            size,
            anchor,
            offset: (0.0, 0.0),
            content: Some(Content { uncropped, cropped }),
        });
    }

    fn group(
        &mut self,
        item: &SceneItem,
        members: &[SceneItem],
        parent: Affine2,
        path: &mut Vec<SceneItemId>,
    ) {
        let matrix = parent.compose(item.transform.group_matrix());
        let Some(to_group) = matrix.inverse() else {
            return;
        };
        let first = self.items.len();
        self.items(members, matrix, path);
        let corners = self.items[first..]
            .iter()
            .filter(|placed| placed.shape == Shape::Box)
            .flat_map(Placed::corners)
            .map(|corner| to_group.apply(corner));
        let Some(rect) = bounding(corners) else {
            return;
        };
        if rect.width <= 0.0 || rect.height <= 0.0 {
            return;
        }
        self.items.insert(
            first,
            Placed {
                id: item.id,
                path: path.clone(),
                shape: Shape::Group,
                transform: item.transform,
                locked: item.locked,
                parent,
                frame: matrix.compose(Affine2::translation(rect.x, rect.y)),
                size: (rect.width, rect.height),
                anchor: (-rect.x, -rect.y),
                offset: (rect.x, rect.y),
                content: None,
            },
        );
    }
}

/// The box `transform` draws content `content` large into, as
/// `Transform::matrix` places it: its width and height, and where the
/// position lies in it. With bounds, the content is fitted into them and
/// placed by their alignment, and the position is the bounds' anchor.
fn drawn(transform: &Transform, content: (f64, f64)) -> ((f64, f64), (f64, f64)) {
    let (ax, ay) = transform.alignment.fractions();
    match transform.bounds {
        None => {
            let size = (
                content.0 * f64::from(transform.scale.x).abs(),
                content.1 * f64::from(transform.scale.y).abs(),
            );
            (size, (ax * size.0, ay * size.1))
        }
        Some(bounds) => {
            let outer = (f64::from(bounds.size.x), f64::from(bounds.size.y));
            let (kx, ky) = bounds.fit.factors(content, outer);
            let size = (content.0 * kx, content.1 * ky);
            let (fx, fy) = bounds.align.fractions();
            let offset = ((outer.0 - size.0) * fx, (outer.1 - size.1) * fy);
            (size, (ax * outer.0 - offset.0, ay * outer.1 - offset.1))
        }
    }
}

/// Map from the box of `transform` to the item's parent: the box's point
/// `anchor` at the position, turned about it.
fn box_matrix(transform: &Transform, anchor: (f64, f64)) -> Affine2 {
    Affine2::translation(
        f64::from(transform.position.x),
        f64::from(transform.position.y),
    )
    .compose(Affine2::rotation_deg(f64::from(transform.rotation_deg)))
    .compose(Affine2::translation(-anchor.0, -anchor.1))
}

fn extent(size: Size) -> (f64, f64) {
    (f64::from(size.width), f64::from(size.height))
}

fn usable(matrix: Affine2) -> bool {
    let det = matrix.determinant();
    det != 0.0 && det.is_finite()
}

/// The smallest axis-aligned rectangle around `points`, or `None` when
/// there are none.
fn bounding(points: impl IntoIterator<Item = PointF>) -> Option<RectF> {
    let mut points = points.into_iter();
    let first = points.next()?;
    let (mut left, mut top, mut right, mut bottom) = (first.x, first.y, first.x, first.y);
    for point in points {
        left = left.min(point.x);
        top = top.min(point.y);
        right = right.max(point.x);
        bottom = bottom.max(point.y);
    }
    Some(RectF::new(left, top, right - left, bottom - top))
}

#[cfg(test)]
mod many_tests;
#[cfg(test)]
mod tests;
