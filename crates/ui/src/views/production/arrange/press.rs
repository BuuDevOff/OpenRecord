//! What a press on the canvas does, and the transforms a drag makes
//! (ADR-0029, decisions 2 to 7).

use openrecord_domain::canvas::Size;
use openrecord_domain::ids::SceneItemId;
use openrecord_domain::scene::{PointF, RectF, Transform};

use super::edit::{cropped, handle_at, moved, shown_handles, Handle};
use super::rotate::{rotated, ROTATE_STEP};
use super::safe::safe_lines;
use super::snap::{upright, Guide, Targets};
use super::{pick, Layout, Placed};

/// What a drag does to its item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Move it.
    Move,
    /// Resize it by this handle.
    Resize(Handle),
    /// Crop it by this edge.
    Crop(Handle),
    /// Turn it about its centre, by its knob.
    Rotate,
}

/// What a press on the canvas does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    /// Select the item, keeping the selection if it is already in it, and
    /// drag it as `drag` says; no drag when it is locked.
    Select {
        /// The item pressed.
        item: SceneItemId,
        /// What dragging it does.
        drag: Option<Action>,
    },
    /// Add the item to the selection, or take it out.
    Toggle(SceneItemId),
    /// Nothing is under the pointer: clear the selection.
    Clear,
    /// Nothing to do.
    Nothing,
}

/// What a press at `point` does with `selected` selected. A handle of a
/// selected box within `reach` canvas pixels comes first; then the item
/// under the pointer. `toggle` is the add-to-selection modifier (Ctrl, or
/// Cmd on macOS); `crop` is Alt, which turns an edge handle into a crop.
#[must_use]
pub fn press(
    layout: &Layout,
    selected: &[SceneItemId],
    point: PointF,
    reach: f64,
    toggle: bool,
    crop: bool,
) -> Press {
    if !toggle {
        let handles = layout
            .items()
            .iter()
            .rev()
            .filter(|placed| selected.contains(&placed.id))
            .find_map(|placed| handle_at(placed, point, reach).map(|handle| (placed, handle)));
        if let Some((placed, handle)) = handles {
            return grabbed(placed, handle, crop);
        }
    }
    let Some(item) = layout.hit(point).and_then(|path| pick(path, selected)) else {
        return if toggle { Press::Nothing } else { Press::Clear };
    };
    if toggle {
        return Press::Toggle(item);
    }
    let locked = layout.item(item).is_none_or(|placed| placed.locked);
    Press::Select {
        item,
        drag: (!locked).then_some(Action::Move),
    }
}

/// A press on `handle` of `placed`; `crop` as for [`press`].
fn grabbed(placed: &Placed, handle: Handle, crop: bool) -> Press {
    let action = if crop && !handle.is_corner() {
        Action::Crop(handle)
    } else {
        Action::Resize(handle)
    };
    Press::Select {
        item: placed.id,
        drag: (!placed.locked).then_some(action),
    }
}

/// What a press at `point` does when it is within `reach` canvas pixels of
/// a handle of a selected, unlocked box where [`shown_handles`] shows it
/// on a canvas of `canvas` pixels, `inset` inside its edge; `None` when it
/// is not, and [`press`] says what it does.
#[must_use]
pub fn press_shown(
    layout: &Layout,
    selected: &[SceneItemId],
    point: PointF,
    (reach, inset): (f64, f64),
    canvas: Size,
    crop: bool,
) -> Option<Press> {
    let away = |at: PointF| (at.x - point.x).hypot(at.y - point.y);
    layout
        .items()
        .iter()
        .rev()
        .filter(|placed| selected.contains(&placed.id) && !placed.locked)
        .find_map(|placed| {
            shown_handles(placed, canvas, inset, 2.0 * reach)
                .into_iter()
                .filter(|(_, at)| away(*at) <= reach)
                .min_by(|a, b| away(a.1).total_cmp(&away(b.1)))
                .map(|(handle, _)| grabbed(placed, handle, crop))
        })
}

/// A drag in progress.
#[derive(Debug, Clone, PartialEq)]
pub struct Drag {
    /// The item as it was laid out when the press came.
    pub start: Placed,
    /// What the drag does.
    pub action: Action,
    /// Where the press came, on the canvas.
    from: PointF,
    /// From the pointer to the handle it grabbed, so the handle does not
    /// jump to the pointer.
    grab: PointF,
    targets: Targets,
}

impl Drag {
    /// A drag of `start` as `action` from the press at `from`, snapping to
    /// the canvas of `canvas` pixels and the other boxes of `layout`.
    #[must_use]
    pub fn new(start: Placed, action: Action, from: PointF, canvas: Size, layout: &Layout) -> Self {
        let grab = match action {
            Action::Move | Action::Rotate => PointF::default(),
            Action::Resize(handle) | Action::Crop(handle) => {
                let at = start.point(handle.fractions());
                PointF::new(at.x - from.x, at.y - from.y)
            }
        };
        let targets = Targets::new(canvas, layout, &start.path);
        Self {
            start,
            action,
            from,
            grab,
            targets,
        }
    }

    /// This drag, snapping also to the edges of the safe areas of a
    /// canvas of `canvas` pixels, for while they are shown.
    #[must_use]
    pub fn with_safe_areas(mut self, canvas: Size) -> Self {
        let (xs, ys) = safe_lines(canvas);
        self.targets = self.targets.with_lines(&xs, &ys);
        self
    }

    /// The item's transform with the pointer at `to`, and the lines it
    /// snapped to. `shift` lets a corner change the aspect ratio, and
    /// turns a rotation in steps of [`ROTATE_STEP`] degrees; `reach` is
    /// how near a line must be to snap, in canvas pixels. `None` when the
    /// drag cannot change the item.
    #[must_use]
    pub fn to(&self, to: PointF, shift: bool, reach: f64) -> Option<(Transform, Vec<Guide>)> {
        let free_aspect = shift;
        let handle_at = PointF::new(to.x + self.grab.x, to.y + self.grab.y);
        match self.action {
            Action::Move => {
                let mut delta = PointF::new(to.x - self.from.x, to.y - self.from.y);
                let mut guides = Vec::new();
                if let Some(rect) = upright(&self.start) {
                    let moved =
                        RectF::new(rect.x + delta.x, rect.y + delta.y, rect.width, rect.height);
                    let (shift, snapped) = self.targets.snap_rect(moved, reach);
                    delta.x += shift.x;
                    delta.y += shift.y;
                    guides = snapped;
                }
                Some((moved(&self.start, delta), guides))
            }
            Action::Resize(handle) => {
                self.targets
                    .snap_resize(&self.start, handle, handle_at, !free_aspect, reach)
            }
            Action::Crop(handle) => {
                cropped(&self.start, handle, handle_at).map(|transform| (transform, Vec::new()))
            }
            Action::Rotate => rotated(&self.start, self.from, to, shift.then_some(ROTATE_STEP))
                .map(|transform| (transform, Vec::new())),
        }
    }
}
