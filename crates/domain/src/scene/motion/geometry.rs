//! Where a layer is between two places.
//!
//! A map is never mixed with another: halfway between a picture and the
//! same one upside down, it would be flat. A map is read as what shows on
//! the canvas (its center, its size, its angle, its lean and whether it is
//! mirrored), those are mixed, and a map is made of them again. As the
//! center is that of what shows, the anchor of an item, its bounds and its
//! crop change nothing to the way it goes.
//!
//! A mirror on one side only turns the picture over like a card: one of its
//! sizes goes through nothing. Of the two ways to write a mirror, left to
//! right or top to bottom with a half turn, the one that turns less is used.
//!
//! The crop of a layer is in whole pixels of its source. On the way it is
//! mixed as it is, then rounded, and the map is that of the crop before
//! rounding: the edges are within half a pixel of the source, and the picture
//! in them does not shake.

use crate::canvas::Size;
use crate::scene::render::{Clip, RenderLayer};
use crate::scene::transform::{Affine2, Crop, PointF, RectF};
use crate::studio::Turn;

use super::mix;

/// The least size of a picture on its way, in canvas pixels: a flat one
/// cannot be drawn.
const LEAST: f64 = 1e-3;

/// A rectangle on the canvas.
#[derive(Debug, Clone, Copy)]
struct Placed {
    center: PointF,
    /// Negative across when mirrored left to right, and down when mirrored
    /// top to bottom.
    width: f64,
    height: f64,
    /// Degrees, clockwise.
    angle: f64,
    /// How far the sides lean, for one pixel down.
    lean: f64,
}

impl Placed {
    /// Where `map` puts `rect`. A map that flattens it is read as one of
    /// no size.
    fn of(map: Affine2, rect: RectF) -> Self {
        let side = if map.determinant() < 0.0 { -1.0 } else { 1.0 };
        let (first_x, first_y) = (map.a * side, map.b * side);
        let across = first_x.hypot(first_y);
        let (cos, sin) = if across > 0.0 {
            (first_x / across, first_y / across)
        } else {
            (1.0, 0.0)
        };
        let down = map.d * cos - map.c * sin;
        let slanted = map.c * cos + map.d * sin;
        Self {
            center: map.apply(PointF::new(
                rect.x + rect.width / 2.0,
                rect.y + rect.height / 2.0,
            )),
            width: side * rect.width * across,
            height: rect.height * down,
            angle: sin.atan2(cos).to_degrees(),
            lean: if down > 0.0 { slanted / down } else { 0.0 },
        }
    }

    /// The map that puts `rect` there.
    fn map(self, rect: RectF) -> Affine2 {
        let across = self.width / rect.width;
        let down = self.height / rect.height;
        Affine2::translation(self.center.x, self.center.y)
            .compose(Affine2::rotation_deg(self.angle))
            .compose(Affine2 {
                a: across,
                b: 0.0,
                c: self.lean * down,
                d: down,
                tx: 0.0,
                ty: 0.0,
            })
            .compose(Affine2::translation(
                -(rect.x + rect.width / 2.0),
                -(rect.y + rect.height / 2.0),
            ))
    }

    /// The same place written with a half turn more, mirrored both ways.
    fn half_turned(self) -> Self {
        Self {
            width: -self.width,
            height: -self.height,
            angle: self.angle + 180.0,
            ..self
        }
    }

    fn between(self, to: Self, turn: Turn, at: f64) -> Self {
        let mirrored = (self.width < 0.0) != (to.width < 0.0);
        let turned = |place: Self| Turn::Shortest.degrees(self.angle, place.angle).abs();
        let to = if mirrored && turned(to.half_turned()) < turned(to) {
            to.half_turned()
        } else {
            to
        };
        Self {
            center: PointF::new(
                mix(self.center.x, to.center.x, at),
                mix(self.center.y, to.center.y, at),
            ),
            width: size_between(self.width, to.width, at),
            height: size_between(self.height, to.height, at),
            angle: self.angle + turn.degrees(self.angle, to.angle) * at,
            lean: mix(self.lean, to.lean, at),
        }
    }
}

/// A size on its way, never flat: it passes nothing only to change sides.
fn size_between(from: f64, to: f64, at: f64) -> f64 {
    let size = mix(from, to, at);
    let turned_over = (from < 0.0) != (to < 0.0);
    let positive = if turned_over { size >= 0.0 } else { to >= 0.0 };
    if positive {
        size.max(LEAST)
    } else {
        size.min(-LEAST)
    }
}

/// `layer` of a source on its way to the place of `to`, a layer of the
/// same source: `to` for all that is not a place.
pub(super) fn between(
    (from, to): (&RenderLayer, &RenderLayer),
    canvas: Size,
    turn: Turn,
    at: f64,
) -> RenderLayer {
    let size = to.source_size;
    let start = shown_of(from, size);
    let end = shown_of(to, size);
    let shown = RectF::new(
        mix(start.x, end.x, at),
        mix(start.y, end.y, at),
        mix(start.width, end.width, at),
        mix(start.height, end.height, at),
    );
    let placed = placed(from).between(placed(to), turn, at);
    let shown = within(shown, size);
    let crop = rounded(shown, size);
    // `size` less a crop that leaves a pixel at least.
    let content_size = crop.apply(size).unwrap_or(to.content_size);
    let transform = placed.map(shown).compose(Affine2::translation(
        f64::from(crop.left),
        f64::from(crop.top),
    ));
    RenderLayer {
        crop,
        content_size,
        transform,
        clips: clips_between((from, to), canvas, turn, at),
        ..to.clone()
    }
}

/// Where the content of `layer` is.
fn placed(layer: &RenderLayer) -> Placed {
    Placed::of(layer.transform, content(layer.content_size))
}

fn content(size: Size) -> RectF {
    RectF::new(0.0, 0.0, f64::from(size.width), f64::from(size.height))
}

/// The part of the source that `layer` shows, in the pixels of a source of
/// `size`: that of the layer may have had another.
fn shown_of(layer: &RenderLayer, size: Size) -> RectF {
    let across = f64::from(size.width) / f64::from(layer.source_size.width.max(1));
    let down = f64::from(size.height) / f64::from(layer.source_size.height.max(1));
    RectF::new(
        f64::from(layer.crop.left) * across,
        f64::from(layer.crop.top) * down,
        f64::from(layer.content_size.width) * across,
        f64::from(layer.content_size.height) * down,
    )
}

/// `shown` kept in a source of `size`, a pixel wide and high at least: a
/// curve that goes too far asks for more.
fn within(shown: RectF, size: Size) -> RectF {
    let edges = |start: f64, length: f64, most: u32| {
        let most = f64::from(most).max(1.0);
        let first = start.clamp(0.0, most - 1.0);
        let last = (start + length).clamp(first + 1.0, most);
        (first, last - first)
    };
    let (x, width) = edges(shown.x, shown.width, size.width);
    let (y, height) = edges(shown.y, shown.height, size.height);
    RectF::new(x, y, width, height)
}

/// `shown`, [within](within) a source of `size`, in whole pixels.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // in 0..=size
fn rounded(shown: RectF, size: Size) -> Crop {
    let edges = |start: f64, length: f64, most: u32| {
        let first = (start.round() as u32).min(most.saturating_sub(1));
        let last = ((start + length).round() as u32).clamp(first + 1, most.max(first + 1));
        (first, most.saturating_sub(last))
    };
    let (left, right) = edges(shown.x, shown.width, size.width);
    let (top, bottom) = edges(shown.y, shown.height, size.height);
    Crop {
        left,
        top,
        right,
        bottom,
    }
}

/// The clips of a layer on its way. A nested scene one of the two is not in
/// stands for one that cuts nothing: the whole canvas.
fn clips_between(
    (from, to): (&RenderLayer, &RenderLayer),
    canvas: Size,
    turn: Turn,
    at: f64,
) -> Vec<Clip> {
    let count = from.clips.len().max(to.clips.len());
    (0..count)
        .filter_map(|inner| {
            // Counted from the innermost, which is most like the other's.
            let start = from.clips.iter().rev().nth(inner);
            let end = to.clips.iter().rev().nth(inner);
            match (start, end) {
                (Some(start), Some(end)) => Some(clip_between(*start, *end, turn, at)),
                (Some(start), None) => Some(opening(*start, at, canvas)),
                (None, Some(end)) => Some(opening(*end, 1.0 - at, canvas)),
                (None, None) => None,
            }
        })
        .rev()
        .collect()
}

fn clip_between(from: Clip, to: Clip, turn: Turn, at: f64) -> Clip {
    let placed =
        Placed::of(from.to_canvas, from.rect).between(Placed::of(to.to_canvas, to.rect), turn, at);
    Clip {
        to_canvas: placed.map(to.rect),
        rect: to.rect,
    }
}

/// `clip` once `open` of the way to one that cuts nothing of `canvas`.
fn opening(clip: Clip, open: f64, canvas: Size) -> Clip {
    let (width, height) = (f64::from(canvas.width), f64::from(canvas.height));
    // Turned or leaning, a rectangle this large covers the canvas.
    let enough = 2.0 * (width + height);
    let placed = Placed::of(clip.to_canvas, clip.rect);
    let opened = Placed {
        center: PointF::new(width / 2.0, height / 2.0),
        width: enough.copysign(placed.width),
        height: enough.copysign(placed.height),
        ..placed
    };
    let placed = placed.between(opened, Turn::Shortest, open.clamp(0.0, 1.0));
    Clip {
        to_canvas: placed.map(clip.rect),
        rect: clip.rect,
    }
}

/// `layer` with all of it, its clips included, moved by `map` on the canvas.
pub(super) fn carried(mut layer: RenderLayer, map: Affine2) -> RenderLayer {
    layer.transform = map.compose(layer.transform);
    for clip in &mut layer.clips {
        clip.to_canvas = map.compose(clip.to_canvas);
    }
    layer
}

/// The left, top, right and bottom of `layer` on the canvas, clips aside.
pub(super) fn extent(layer: &RenderLayer) -> [f64; 4] {
    let RectF { width, height, .. } = content(layer.content_size);
    let corners = [(0.0, 0.0), (width, 0.0), (0.0, height), (width, height)]
        .map(|(x, y)| layer.transform.apply(PointF::new(x, y)));
    [
        corners.iter().map(|at| at.x).fold(f64::MAX, f64::min),
        corners.iter().map(|at| at.y).fold(f64::MAX, f64::min),
        corners.iter().map(|at| at.x).fold(f64::MIN, f64::max),
        corners.iter().map(|at| at.y).fold(f64::MIN, f64::max),
    ]
}
