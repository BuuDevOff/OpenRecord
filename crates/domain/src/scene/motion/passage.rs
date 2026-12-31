//! How the layers that only one of two scenes shows come and go.
//!
//! The layers one item of the scene gives, a group or a nested scene with
//! all it holds, slide by the same distance and scale about the same point:
//! they stay together. A blurred background covers the canvas: it always
//! fades.

use std::collections::HashMap;

use crate::canvas::Size;
use crate::ids::SceneItemId;
use crate::scene::render::RenderList;
use crate::scene::transform::Affine2;
use crate::studio::{Passage, Side};

use super::{geometry, Piece, UNSEEN};

/// Where each item of a scene that comes or goes is on the canvas: left,
/// top, right, bottom.
pub(super) struct Groups {
    canvas: Size,
    extents: HashMap<SceneItemId, [f64; 4]>,
}

impl Groups {
    /// The items of `list`, by those of their layers that `pass`.
    pub(super) fn of(list: &RenderList, pass: impl Fn(usize) -> bool) -> Self {
        let mut extents: HashMap<SceneItemId, [f64; 4]> = HashMap::new();
        for (index, layer) in list.layers.iter().enumerate() {
            let Some(item) = layer.path.first() else {
                continue;
            };
            if layer.background || !pass(index) {
                continue;
            }
            let [left, top, right, bottom] = geometry::extent(layer);
            extents
                .entry(*item)
                .and_modify(|whole| {
                    *whole = [
                        whole[0].min(left),
                        whole[1].min(top),
                        whole[2].max(right),
                        whole[3].max(bottom),
                    ];
                })
                .or_insert([left, top, right, bottom]);
        }
        Self {
            canvas: list.canvas,
            extents,
        }
    }

    /// `piece` when it is `away` of the way out, 0 in its place and 1 gone;
    /// `None` once nothing of it shows.
    pub(super) fn passing(&self, mut piece: Piece, passage: Passage, away: f64) -> Option<Piece> {
        let item = piece.layer.path.first();
        let extent = item.and_then(|item| self.extents.get(item)).copied();
        let extent = extent.filter(|_| !piece.layer.background);
        let map = match (passage, extent) {
            (Passage::Slide(side), Some(extent)) => self.slid(extent, side, away),
            (Passage::Scale, Some(extent)) => scaled(extent, 1.0 - away)?,
            (Passage::Fade, _) | (_, None) => {
                let opacity = piece.opacity() * (1.0 - away).clamp(0.0, 1.0);
                return (opacity > UNSEEN).then(|| piece.at_opacity(opacity));
            }
        };
        piece.layer = geometry::carried(piece.layer, map);
        Some(piece)
    }

    /// The move that takes what is at `extent` past `side`.
    fn slid(&self, [left, top, right, bottom]: [f64; 4], side: Side, away: f64) -> Affine2 {
        let (width, height) = (f64::from(self.canvas.width), f64::from(self.canvas.height));
        let (x, y) = match side {
            Side::Left => (-right.max(0.0), 0.0),
            Side::Right => ((width - left).max(0.0), 0.0),
            Side::Top => (0.0, -bottom.max(0.0)),
            Side::Bottom => (0.0, (height - top).max(0.0)),
        };
        Affine2::translation(x * away, y * away)
    }
}

/// The map that makes what is at the extent `size` times as large about its
/// center; `None` when nothing is left of it.
fn scaled([left, top, right, bottom]: [f64; 4], size: f64) -> Option<Affine2> {
    /// Under a pixel on the largest canvas.
    const NOTHING: f64 = 1e-4;
    if size <= NOTHING {
        return None;
    }
    let (x, y) = (f64::midpoint(left, right), f64::midpoint(top, bottom));
    let map = Affine2::translation(x, y)
        .compose(Affine2::scaling(size, size))
        .compose(Affine2::translation(-x, -y));
    Some(map)
}
