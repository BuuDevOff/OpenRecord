//! From the domain's render list to the compositor's layers (ADR-0028).
//!
//! A render layer maps its cropped content to canvas pixels through an
//! affine map; a compositor layer is a rectangle that may lean, a rotation
//! about its center and a crop in the source frame's pixels, drawn mirrored
//! left to right when asked. Every map that does not flatten the content is
//! one: its first column gives the rotation and the width, what is left of
//! the second the height and the lean. A mirror of one axis is drawn as a
//! mirrored layer, a mirror of both as a half turn. The edges of the nested
//! scenes that cut a layer become the lines it is cut along (ADR-0284).

use openrecord_domain::canvas::Size;
use openrecord_domain::ids::SourceId;
use openrecord_domain::scene::{Affine2, PointF, RectF, RenderLayer, RenderList, ScaleFilter};

use crate::ports::compositor::{ClipEdge, Crop, Layer, LayerClip, Rect, Scene};

/// What a layer's source frame is, as the preview holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FrameInfo {
    /// Index of the frame in the slice given to the renderer.
    pub index: usize,
    /// Size of the frame in pixels.
    pub size: Size,
    /// Whether every pixel has the same colour, so a crop changes nothing.
    pub uniform: bool,
}

/// Why a layer of the list was not drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Skipped {
    /// The source has no frame yet.
    NoFrame,
    /// The map squashes the content flat.
    Unsupported,
    /// The layer is cut by more edges than the compositor takes.
    Clipped,
    /// An effect that hides its source cannot run (ADR-0467).
    Hidden,
}

impl Skipped {
    /// Why, in one sentence for the user.
    pub(crate) fn reason(self) -> &'static str {
        match self {
            Self::NoFrame => "Waiting for the first frame.",
            Self::Unsupported => "This item is flattened to nothing.",
            Self::Clipped => "Too many nested scenes cut this item.",
            Self::Hidden => "The source is hidden: its effect cannot run.",
        }
    }
}

/// Relative tolerance of the checks on a map: well below a pixel on any
/// canvas the domain allows.
const TOLERANCE: f64 = 1e-6;

/// How far past an edge, in canvas pixels, content still counts as inside:
/// rounding of the maps, far below what a pixel shows.
const CLIP_SLACK: f64 = 1e-4;

/// The layers of `list` drawn on a preview `scale` times the size of the
/// canvas the list was made for, over `background`. `frame_of` finds a
/// source's frame; layers without one, and layers the compositor cannot
/// draw, are returned with the reason. A layer wholly outside a nested
/// scene it is in shows nothing and is left out.
pub(crate) fn preview_scene(
    list: &RenderList,
    scale: f64,
    background: [u8; 3],
    frame_of: &dyn Fn(SourceId) -> Option<FrameInfo>,
) -> (Scene, Vec<(SourceId, Skipped)>) {
    let mut scene = Scene {
        background,
        layers: Vec::with_capacity(list.layers.len()),
    };
    let mut skipped = Vec::new();
    for layer in &list.layers {
        let Some(frame) = frame_of(layer.source) else {
            skipped.push((layer.source, Skipped::NoFrame));
            continue;
        };
        let backdrop = layer.background.then(|| backdrop(layer, list.canvas));
        match compositor_layer(backdrop.as_ref().unwrap_or(layer), scale, frame) {
            Ok(drawn) => scene.layers.extend(drawn),
            Err(why) => skipped.push((layer.source, why)),
        }
    }
    (scene, skipped)
}

/// The blurred background of the item `layer` is the background of, as a
/// layer (ADR-0446): its picture in the proportions the item gives it,
/// turned by the nearest quarter turn and mirrored as the item is, centred
/// on what the item can show in and just large enough to cover it: `canvas`,
/// or the part of it the nested scenes leave.
fn backdrop(layer: &RenderLayer, canvas: Size) -> RenderLayer {
    let map = layer.transform;
    let content = (
        f64::from(layer.content_size.width),
        f64::from(layer.content_size.height),
    );
    let side = if map.determinant() < 0.0 { -1.0 } else { 1.0 };
    let (first_x, first_y) = (map.a * side, map.b * side);
    let quarter = (first_y.atan2(first_x).to_degrees() / 90.0).round();
    let width = content.0 * first_x.hypot(first_y);
    let height = content.1 * map.c.hypot(map.d);
    let (left, top, right, bottom) = shown(layer, canvas);
    let (across, down) = (right - left, bottom - top);
    let enlarged = if quarter.rem_euclid(2.0) == 0.0 {
        (across / width).max(down / height)
    } else {
        (down / width).max(across / height)
    };
    let transform = Affine2::translation(left + across / 2.0, top + down / 2.0)
        .compose(Affine2::rotation_deg(quarter * 90.0))
        .compose(Affine2::scaling(
            side * width * enlarged / content.0,
            height * enlarged / content.1,
        ))
        .compose(Affine2::translation(-content.0 / 2.0, -content.1 / 2.0));
    RenderLayer {
        transform,
        // The picture is smooth: the cheapest sampling draws it as well.
        scale_filter: ScaleFilter::Bilinear,
        ..layer.clone()
    }
}

/// The left, top, right and bottom of what `layer` can show in: `canvas`,
/// less what the nested scenes it is in cut.
fn shown(layer: &RenderLayer, canvas: Size) -> (f64, f64, f64, f64) {
    let whole: (f64, f64, f64, f64) = (0.0, 0.0, f64::from(canvas.width), f64::from(canvas.height));
    let part = layer.clips.iter().fold(whole, |area, clip| {
        let RectF {
            x,
            y,
            width,
            height,
        } = clip.rect;
        let corners = [
            (x, y),
            (x + width, y),
            (x, y + height),
            (x + width, y + height),
        ]
        .map(|(x, y)| clip.to_canvas.apply(PointF::new(x, y)));
        let least = |of: fn(PointF) -> f64| corners.map(of).into_iter().fold(f64::MAX, f64::min);
        let most = |of: fn(PointF) -> f64| corners.map(of).into_iter().fold(f64::MIN, f64::max);
        (
            area.0.max(least(|corner| corner.x)),
            area.1.max(least(|corner| corner.y)),
            area.2.min(most(|corner| corner.x)),
            area.3.min(most(|corner| corner.y)),
        )
    });
    if part.2 > part.0 && part.3 > part.1 {
        part
    } else {
        // Nothing of it shows; the clips leave the layer out.
        whole
    }
}

/// The compositor layer for `layer` at `scale`, reading `frame`, or `None`
/// when the nested scenes it is in leave nothing of it.
fn compositor_layer(
    layer: &RenderLayer,
    scale: f64,
    frame: FrameInfo,
) -> Result<Option<Layer>, Skipped> {
    let map = layer.transform;
    let determinant = map.determinant();
    // A map that turns orientation over mirrors one axis: it is the same
    // map with its first column negated, drawn mirrored left to right.
    let mirrored = determinant < 0.0;
    let (first_x, first_y) = if mirrored {
        (-map.a, -map.b)
    } else {
        (map.a, map.b)
    };
    let scale_x = first_x.hypot(first_y);
    if !(scale_x.is_finite() && determinant.is_finite()) || scale_x <= 0.0 {
        return Err(Skipped::Unsupported);
    }
    // The second column seen along the first: across it the height, along
    // it the lean.
    let (cos, sin) = (first_x / scale_x, first_y / scale_x);
    let scale_y = map.d * cos - map.c * sin;
    let lean = map.c * cos + map.d * sin;
    let skew = if lean.abs() > TOLERANCE * scale_y {
        lean / scale_y
    } else {
        0.0
    };
    let rotation = first_y.atan2(first_x).to_degrees();
    let content = (
        f64::from(layer.content_size.width),
        f64::from(layer.content_size.height),
    );
    let center = map.apply(PointF::new(content.0 / 2.0, content.1 / 2.0));
    let width = content.0 * scale_x * scale;
    let height = content.1 * scale_y * scale;
    let rect = Rect::new(
        narrow(center.x * scale - width / 2.0),
        narrow(center.y * scale - height / 2.0),
        narrow(width),
        narrow(height),
    );
    if !(rect.width > 0.0 && rect.height > 0.0 && narrow(skew).is_finite()) {
        return Err(Skipped::Unsupported);
    }
    let Some(clip) = layer_clip(layer, scale)? else {
        return Ok(None);
    };
    Ok(Some(Layer {
        crop: frame_crop(layer, frame),
        rotation_degrees: narrow(rotation),
        mirrored,
        skew: narrow(skew),
        clip,
        scale_filter: layer.scale_filter,
        ..Layer::new(frame.index, rect)
    }))
}

/// The crop of `layer` in the pixels of `frame`, which may be smaller or
/// larger than the size the render list was made with.
fn frame_crop(layer: &RenderLayer, frame: FrameInfo) -> Option<Crop> {
    let full = frame.size == layer.source_size && layer.crop.is_none();
    if frame.uniform || full {
        return None;
    }
    let to_frame_x = f64::from(frame.size.width) / f64::from(layer.source_size.width.max(1));
    let to_frame_y = f64::from(frame.size.height) / f64::from(layer.source_size.height.max(1));
    let x = pixels(
        f64::from(layer.crop.left) * to_frame_x,
        frame.size.width - 1,
    );
    let y = pixels(
        f64::from(layer.crop.top) * to_frame_y,
        frame.size.height - 1,
    );
    let width = pixels(
        f64::from(layer.content_size.width) * to_frame_x,
        frame.size.width - x,
    )
    .max(1);
    let height = pixels(
        f64::from(layer.content_size.height) * to_frame_y,
        frame.size.height - y,
    )
    .max(1);
    Some(Crop {
        x,
        y,
        width,
        height,
    })
}

/// The edges of the nested scenes `layer` is in that cut it, in pixels at
/// `scale`; `None` when it lies wholly outside one of them. Edges that
/// leave the layer whole are left out, so most layers have none.
fn layer_clip(layer: &RenderLayer, scale: f64) -> Result<Option<LayerClip>, Skipped> {
    let corners = |map: Affine2, x: f64, y: f64, width: f64, height: f64| {
        [
            (x, y),
            (x + width, y),
            (x + width, y + height),
            (x, y + height),
        ]
        .map(|(x, y)| map.apply(PointF::new(x, y)))
    };
    let content = corners(
        layer.transform,
        0.0,
        0.0,
        f64::from(layer.content_size.width),
        f64::from(layer.content_size.height),
    );
    let mut clip = LayerClip::default();
    for nested in &layer.clips {
        let RectF {
            x,
            y,
            width,
            height,
        } = nested.rect;
        let area = corners(nested.to_canvas, x, y, width, height);
        if width <= 0.0 || height <= 0.0 || nested.to_canvas.determinant() == 0.0 {
            return Ok(None);
        }
        // The corners go round clockwise, or the other way in a mirrored
        // scene; the kept side is where the opposite corner is.
        for (index, from) in area.into_iter().enumerate() {
            let to = area[(index + 1) % 4];
            let opposite = area[(index + 2) % 4];
            let along = (to.x - from.x, to.y - from.y);
            let length = along.0.hypot(along.1);
            let mut normal = (-along.1 / length, along.0 / length);
            let kept = |normal: (f64, f64), point: PointF| {
                normal.0 * (point.x - from.x) + normal.1 * (point.y - from.y)
            };
            if kept(normal, opposite) < 0.0 {
                normal = (-normal.0, -normal.1);
            }
            let inside = content.map(|corner| kept(normal, corner));
            if inside.iter().all(|&distance| distance >= -CLIP_SLACK) {
                continue;
            }
            if inside.iter().all(|&distance| distance <= CLIP_SLACK) {
                return Ok(None);
            }
            let edge = ClipEdge {
                normal: [narrow(normal.0), narrow(normal.1)],
                offset: narrow((normal.0 * from.x + normal.1 * from.y) * scale),
            };
            if !clip.push(edge) {
                return Err(Skipped::Clipped);
            }
        }
    }
    Ok(Some(clip))
}

/// `value` as the compositor's `f32`. Canvas coordinates are bounded by
/// the domain's limits, far inside `f32`'s range.
#[allow(clippy::cast_possible_truncation)]
fn narrow(value: f64) -> f32 {
    value as f32
}

/// `value` rounded to whole pixels, clamped to `0..=max`.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn pixels(value: f64, max: u32) -> u32 {
    let rounded = value.round();
    if rounded.is_nan() || rounded <= 0.0 {
        0
    } else if rounded >= f64::from(max) {
        max
    } else {
        rounded as u32
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::ids::SceneItemId;
    use openrecord_domain::scene::{Clip, Crop as EdgeCrop};

    use super::*;

    /// The map of a layer placed at `(x, y)`, scaled by `(sx, sy)` and
    /// turned by `degrees` about its top-left corner.
    fn placed(x: f64, y: f64, sx: f64, sy: f64, degrees: f64) -> Affine2 {
        Affine2::translation(x, y)
            .compose(Affine2::rotation_deg(degrees))
            .compose(Affine2::scaling(sx, sy))
    }

    fn layer(source: u64, size: (u32, u32), transform: Affine2) -> RenderLayer {
        RenderLayer {
            path: vec![SceneItemId::from_raw(source + 100)],
            source: SourceId::from_raw(source),
            source_size: Size::new(size.0, size.1),
            crop: EdgeCrop::NONE,
            content_size: Size::new(size.0, size.1),
            transform,
            clips: Vec::new(),
            scale_filter: ScaleFilter::Automatic,
            background: false,
        }
    }

    fn list(layers: Vec<RenderLayer>) -> RenderList {
        RenderList {
            canvas: Size::new(1920, 1080),
            layers,
            unsized_sources: Vec::new(),
            undrawn_sources: Vec::new(),
            truncated: false,
        }
    }

    fn frame(index: usize, size: (u32, u32)) -> FrameInfo {
        FrameInfo {
            index,
            size: Size::new(size.0, size.1),
            uniform: false,
        }
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn a_full_canvas_layer_fills_the_preview() {
        let (scene, skipped) = preview_scene(
            &list(vec![layer(1, (1920, 1080), Affine2::IDENTITY)]),
            0.5,
            [0, 0, 0],
            &|_| Some(frame(0, (1920, 1080))),
        );
        assert_eq!(skipped, Vec::<(SourceId, Skipped)>::new());
        let drawn = scene.layers[0];
        assert_eq!(drawn.source, 0);
        assert_eq!(drawn.crop, None);
        assert!(close(drawn.rect.x, 0.0) && close(drawn.rect.y, 0.0));
        assert!(close(drawn.rect.width, 960.0) && close(drawn.rect.height, 540.0));
        assert!(close(drawn.rotation_degrees, 0.0));
    }

    #[test]
    fn a_rotated_scaled_layer_keeps_its_center_and_size() {
        // 200 × 100 content at (500, 300), scaled 2 × 3, turned 90°
        // clockwise about its top-left corner.
        let map = placed(500.0, 300.0, 2.0, 3.0, 90.0);
        let (scene, _) = preview_scene(
            &list(vec![layer(1, (200, 100), map)]),
            1.0,
            [0, 0, 0],
            &|_| Some(frame(3, (200, 100))),
        );
        let drawn = scene.layers[0];
        assert_eq!(drawn.source, 3);
        // The center of the content, (100, 50), lands at
        // (500 - 3·50, 300 + 2·100) = (350, 500).
        let center = (
            drawn.rect.x + drawn.rect.width / 2.0,
            drawn.rect.y + drawn.rect.height / 2.0,
        );
        assert!(
            close(center.0, 350.0) && close(center.1, 500.0),
            "{center:?}"
        );
        assert!(close(drawn.rect.width, 400.0) && close(drawn.rect.height, 300.0));
        assert!(close(drawn.rotation_degrees, 90.0));
    }

    #[test]
    fn a_flat_item_is_skipped_and_a_mirror_of_both_axes_is_a_half_turn() {
        let flat = Affine2::scaling(1.0, 0.0);
        let both_mirrored =
            Affine2::translation(100.0, 100.0).compose(Affine2::scaling(-1.0, -1.0));
        let (scene, skipped) = preview_scene(
            &list(vec![
                layer(1, (10, 10), flat),
                layer(2, (10, 10), both_mirrored),
            ]),
            1.0,
            [0, 0, 0],
            &|source| Some(frame(usize::try_from(source.get()).unwrap(), (10, 10))),
        );
        assert_eq!(skipped, [(SourceId::from_raw(1), Skipped::Unsupported)]);
        assert_eq!(scene.layers.len(), 1);
        assert!(close(scene.layers[0].rotation_degrees.abs(), 180.0));
        assert!(!scene.layers[0].mirrored);
        assert!(close(scene.layers[0].skew, 0.0));
    }

    #[test]
    fn a_leaning_item_is_drawn_leaning_in_place() {
        // An item turned inside a group stretched sideways, then the same
        // mirrored, and one leaning upwards.
        let stretched = Affine2::translation(300.0, 200.0)
            .compose(Affine2::scaling(3.0, 1.0))
            .compose(Affine2::rotation_deg(30.0));
        let mirrored = stretched.compose(Affine2::scaling(-1.0, 1.0));
        let up = Affine2 {
            b: -0.4,
            ..Affine2::translation(50.0, 90.0)
        };
        let maps = [stretched, mirrored, up];
        for scale in [1.0, 0.5] {
            let (scene, skipped) = preview_scene(
                &list(
                    maps.iter()
                        .zip(1..)
                        .map(|(&map, source)| layer(source, (200, 100), map))
                        .collect(),
                ),
                scale,
                [0, 0, 0],
                &|_| Some(frame(0, (200, 100))),
            );
            assert_eq!(skipped, Vec::<(SourceId, Skipped)>::new());
            assert!(scene.layers[0].skew.abs() > 0.1);
            assert!(scene.layers[1].mirrored);
            for (drawn, map) in scene.layers.iter().zip(maps) {
                for (cx, cy) in [(0.0, 0.0), (200.0, 0.0), (0.0, 100.0), (200.0, 100.0)] {
                    let want = map.apply(PointF::new(cx, cy));
                    let got = drawn_corner(drawn, cx / 200.0, cy / 100.0);
                    assert!(
                        (want.x * scale - got.0).abs() < 1e-3
                            && (want.y * scale - got.1).abs() < 1e-3,
                        "corner ({cx}, {cy}): map {want:?}, drawn {got:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_mirror_of_one_axis_is_drawn_mirrored_in_place() {
        // 200 × 100 content flipped left to right inside its own box at
        // (300, 50): the map sends x to 300 + 200 - x.
        let flipped_x = Affine2::translation(500.0, 50.0).compose(Affine2::scaling(-1.0, 1.0));
        // Flipped top to bottom inside the same box: a left-right mirror
        // turned half a turn.
        let flipped_y = Affine2::translation(300.0, 150.0).compose(Affine2::scaling(1.0, -1.0));
        // Flipped left to right, scaled 2 × 3, then turned 90° clockwise.
        let turned = placed(500.0, 300.0, 1.0, 1.0, 90.0)
            .compose(Affine2::translation(400.0, 0.0))
            .compose(Affine2::scaling(-2.0, 3.0));
        let (scene, skipped) = preview_scene(
            &list(vec![
                layer(1, (200, 100), flipped_x),
                layer(2, (200, 100), flipped_y),
                layer(3, (200, 100), turned),
            ]),
            1.0,
            [0, 0, 0],
            &|source| Some(frame(usize::try_from(source.get()).unwrap(), (200, 100))),
        );
        assert_eq!(skipped, Vec::<(SourceId, Skipped)>::new());
        let [x, y, t] = [scene.layers[0], scene.layers[1], scene.layers[2]];
        for drawn in [x, y] {
            assert!(drawn.mirrored);
            assert!(close(drawn.rect.x, 300.0) && close(drawn.rect.y, 50.0));
            assert!(close(drawn.rect.width, 200.0) && close(drawn.rect.height, 100.0));
        }
        assert!(close(x.rotation_degrees, 0.0), "{}", x.rotation_degrees);
        assert!(
            close(y.rotation_degrees.abs(), 180.0),
            "{}",
            y.rotation_degrees
        );
        assert!(t.mirrored);
        assert!(close(t.rotation_degrees, 90.0), "{}", t.rotation_degrees);
        assert!(close(t.rect.width, 400.0) && close(t.rect.height, 300.0));
        // Each map and its drawn layer agree on every corner of the content.
        for (drawn, map) in [(x, flipped_x), (y, flipped_y), (t, turned)] {
            for (cx, cy) in [(0.0, 0.0), (200.0, 0.0), (0.0, 100.0), (200.0, 100.0)] {
                let want = map.apply(PointF::new(cx, cy));
                let got = drawn_corner(&drawn, cx / 200.0, cy / 100.0);
                assert!(
                    (want.x - got.0).abs() < 1e-3 && (want.y - got.1).abs() < 1e-3,
                    "corner ({cx}, {cy}): map {want:?}, drawn {got:?}"
                );
            }
        }
    }

    /// Where the compositor puts the point at `(u, v)` of the content, in
    /// fractions of its size: mirrored inside the rectangle when asked,
    /// leaning, then turned about the rectangle's center.
    fn drawn_corner(layer: &Layer, u: f64, v: f64) -> (f64, f64) {
        let rect = layer.rect;
        let (w, h) = (f64::from(rect.width), f64::from(rect.height));
        let u = if layer.mirrored { 1.0 - u } else { u };
        let ly = (v - 0.5) * h;
        let lx = (u - 0.5) * w + f64::from(layer.skew) * ly;
        let turn = f64::from(layer.rotation_degrees).to_radians();
        let (sin, cos) = turn.sin_cos();
        (
            f64::from(rect.x) + w / 2.0 + lx * cos - ly * sin,
            f64::from(rect.y) + h / 2.0 + lx * sin + ly * cos,
        )
    }

    #[test]
    fn a_source_without_a_frame_is_reported() {
        let (scene, skipped) = preview_scene(
            &list(vec![layer(7, (10, 10), Affine2::IDENTITY)]),
            1.0,
            [0, 0, 0],
            &|_| None,
        );
        assert_eq!(scene.layers, Vec::new());
        assert_eq!(skipped, [(SourceId::from_raw(7), Skipped::NoFrame)]);
    }

    #[test]
    fn the_crop_follows_the_frame_size() {
        let mut cropped = layer(1, (1000, 500), Affine2::IDENTITY);
        cropped.crop = EdgeCrop {
            left: 100,
            top: 50,
            right: 300,
            bottom: 50,
        };
        cropped.content_size = Size::new(600, 400);
        // The frame arrived at half the size the list was made with.
        let (scene, _) = preview_scene(&list(vec![cropped.clone()]), 1.0, [0, 0, 0], &|_| {
            Some(frame(0, (500, 250)))
        });
        assert_eq!(
            scene.layers[0].crop,
            Some(Crop {
                x: 50,
                y: 25,
                width: 300,
                height: 200,
            })
        );
        // A uniform frame needs no crop.
        let (scene, _) = preview_scene(&list(vec![cropped]), 1.0, [0, 0, 0], &|_| {
            Some(FrameInfo {
                uniform: true,
                ..frame(0, (8, 8))
            })
        });
        assert_eq!(scene.layers[0].crop, None);
    }

    /// The clip of a nested scene of 1920 × 1080 placed by `to_canvas`.
    fn nested(to_canvas: Affine2) -> Clip {
        Clip {
            to_canvas,
            rect: RectF::new(0.0, 0.0, 1920.0, 1080.0),
        }
    }

    #[test]
    fn a_nested_scene_cuts_what_crosses_its_edges_only() {
        // Half size at (100, 50): its right edge is at 1060, its bottom
        // at 590.
        let clip = nested(placed(100.0, 50.0, 0.5, 0.5, 0.0));
        let at = |source, x, y| {
            let mut layer = layer(source, (100, 100), Affine2::translation(x, y));
            layer.clips = vec![clip];
            layer
        };
        let (scene, skipped) = preview_scene(
            &list(vec![
                at(1, 110.0, 60.0),
                at(2, 1000.0, 60.0),
                at(3, 60.0, 560.0),
                at(4, 1200.0, 60.0),
            ]),
            0.5,
            [0, 0, 0],
            &|source| Some(frame(usize::try_from(source.get()).unwrap(), (100, 100))),
        );
        assert_eq!(skipped, Vec::<(SourceId, Skipped)>::new());
        // The fourth lies outside and is not drawn at all.
        assert_eq!(
            scene.layers.iter().map(|l| l.source).collect::<Vec<_>>(),
            [1, 2, 3]
        );
        assert_eq!(scene.layers[0].clip, LayerClip::default(), "whole");
        let right = ClipEdge {
            normal: [-1.0, 0.0],
            offset: -530.0,
        };
        assert_eq!(scene.layers[1].clip.edges(), [right]);
        let [bottom, left] = scene.layers[2].clip.edges() else {
            panic!("the bottom and left edges");
        };
        assert!(close(bottom.normal[1], -1.0) && close(bottom.offset, -295.0));
        assert!(close(left.normal[0], 1.0) && close(left.offset, 50.0));
    }

    #[test]
    fn turned_and_mirrored_nested_scenes_keep_their_inside() {
        for to_canvas in [
            placed(900.0, 100.0, 0.4, 0.4, 30.0),
            placed(1200.0, 100.0, -0.4, 0.4, 0.0),
        ] {
            // Content twice as large as the nested scene, about its middle.
            let mut across = layer(
                1,
                (3840, 2160),
                to_canvas.compose(Affine2::translation(-960.0, -540.0)),
            );
            across.clips = vec![nested(to_canvas)];
            let (scene, _) = preview_scene(&list(vec![across]), 1.0, [0, 0, 0], &|_| {
                Some(frame(0, (3840, 2160)))
            });
            let edges = scene.layers[0].clip.edges();
            assert_eq!(edges.len(), 4);
            let kept = |x: f64, y: f64| {
                let point = to_canvas.apply(PointF::new(x, y));
                edges.iter().all(|edge| {
                    f64::from(edge.normal[0]) * point.x + f64::from(edge.normal[1]) * point.y
                        >= f64::from(edge.offset)
                })
            };
            assert!(kept(5.0, 5.0) && kept(1915.0, 1075.0) && kept(960.0, 540.0));
            assert!(!kept(-5.0, 500.0) && !kept(1925.0, 500.0));
            assert!(!kept(900.0, -5.0) && !kept(900.0, 1085.0));
        }
    }

    #[test]
    fn a_layer_cut_by_more_edges_than_a_layer_takes_is_reported() {
        let clip = nested(placed(900.0, 100.0, 0.4, 0.4, 30.0));
        let mut across = layer(1, (9000, 9000), Affine2::translation(-3000.0, -3000.0));
        across.clips = vec![clip; 3];
        let (scene, skipped) = preview_scene(&list(vec![across]), 1.0, [0, 0, 0], &|_| {
            Some(frame(0, (9000, 9000)))
        });
        assert_eq!(scene.layers, Vec::new());
        assert_eq!(skipped, [(SourceId::from_raw(1), Skipped::Clipped)]);
    }

    /// The background of `of`, on a canvas of `canvas`.
    fn background(of: RenderLayer, canvas: Size) -> Layer {
        let size = of.source_size;
        let list = RenderList {
            canvas,
            ..list(vec![RenderLayer {
                background: true,
                ..of
            }])
        };
        let (scene, skipped) = preview_scene(&list, 1.0, [0, 0, 0], &|_| {
            Some(frame(0, (size.width, size.height)))
        });
        assert_eq!(skipped, Vec::<(SourceId, Skipped)>::new());
        scene.layers[0]
    }

    #[track_caller]
    fn placed_at(layer: &Layer, [x, y, width, height]: [f32; 4]) {
        let rect = layer.rect;
        assert!(
            close(rect.x, x)
                && close(rect.y, y)
                && close(rect.width, width)
                && close(rect.height, height),
            "{rect:?}"
        );
    }

    #[test]
    fn a_blurred_background_just_covers_the_canvas_in_the_items_proportions() {
        let phone = Size::new(1080, 1920);
        // A wide game across a tall canvas: as high as the canvas, centred.
        let game = placed(0.0, 656.25, 0.5625, 0.5625, 0.0);
        let drawn = background(layer(1, (1920, 1080), game), phone);
        placed_at(&drawn, [-1166.6667, 0.0, 3413.3333, 1920.0]);
        assert_eq!(drawn.scale_filter, ScaleFilter::Bilinear);
        assert!(!drawn.mirrored && close(drawn.rotation_degrees, 0.0));
        // A tall picture on a wide canvas: as wide as the canvas.
        let tall = placed(600.0, 0.0, 0.5, 0.5, 0.0);
        let drawn = background(layer(1, (1080, 1920), tall), Size::new(1920, 1080));
        placed_at(&drawn, [0.0, -1166.6667, 1920.0, 3413.3333]);
        // Mirrored, it stays so, and a slight turn is not followed.
        let mirrored = placed(900.0, 300.0, -0.4, 0.4, 10.0);
        let drawn = background(layer(1, (1920, 1080), mirrored), phone);
        placed_at(&drawn, [-1166.6667, 0.0, 3413.3333, 1920.0]);
        assert!(drawn.mirrored && close(drawn.rotation_degrees, 0.0));
        // Turned upright, a wide picture covers with its other side.
        let upright = placed(800.0, 0.0, 0.25, 0.25, 90.0);
        let drawn = background(layer(1, (1600, 900), upright), phone);
        assert!(close(drawn.rotation_degrees, 90.0));
        placed_at(&drawn, [-420.0, 420.0, 1920.0, 1080.0]);
    }

    #[test]
    fn a_background_in_a_nested_scene_covers_that_scene_only() {
        let nested = Clip {
            to_canvas: placed(960.0, 0.0, 0.5, 0.5, 0.0),
            rect: RectF::new(0.0, 0.0, 1920.0, 1080.0),
        };
        let square = RenderLayer {
            clips: vec![nested],
            ..layer(1, (500, 500), placed(1000.0, 100.0, 0.5, 0.5, 0.0))
        };
        let drawn = background(square, Size::new(1920, 1080));
        placed_at(&drawn, [960.0, -210.0, 960.0, 960.0]);
    }
}
