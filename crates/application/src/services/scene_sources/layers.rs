//! From the domain's render list to the compositor's layers (ADR-0028).
//!
//! A render layer maps its cropped content to canvas pixels through an
//! affine map; a compositor layer is a rectangle, a rotation about its
//! center and a crop in the source frame's pixels, drawn mirrored left to
//! right when asked. The two agree when the map is a rotation times a
//! scale on each axis, either axis mirrored: a mirror of one axis is drawn
//! as a mirrored layer, a mirror of both as a half turn. A skew, and any
//! nested-scene clip that would cut the layer, are skipped and reported,
//! never drawn wrong.

use openrecord_domain::canvas::Size;
use openrecord_domain::ids::SourceId;
use openrecord_domain::scene::{PointF, RenderLayer, RenderList};

use crate::ports::compositor::{BlendMode, Crop, Layer, Rect, Scene};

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
    /// The map skews the content, or squashes it flat.
    Unsupported,
    /// A nested scene would cut the layer.
    Clipped,
}

impl Skipped {
    /// Why, in one sentence for the user.
    pub(crate) fn reason(self) -> &'static str {
        match self {
            Self::NoFrame => "Waiting for the first frame.",
            Self::Unsupported => "Skewed items are not drawn yet.",
            Self::Clipped => "Items cut by a nested scene's edges are not drawn yet.",
        }
    }
}

/// Relative tolerance of the checks on a map: well below a pixel on any
/// canvas the domain allows.
const TOLERANCE: f64 = 1e-6;

/// The layers of `list` drawn on a preview `scale` times the size of the
/// canvas the list was made for, over `background`. `frame_of` finds a
/// source's frame; layers without one, and layers the compositor cannot
/// draw, are returned with the reason.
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
        match compositor_layer(layer, scale, frame) {
            Ok(drawn) => scene.layers.push(drawn),
            Err(why) => skipped.push((layer.source, why)),
        }
    }
    (scene, skipped)
}

/// The compositor layer for `layer` at `scale`, reading `frame`.
fn compositor_layer(layer: &RenderLayer, scale: f64, frame: FrameInfo) -> Result<Layer, Skipped> {
    if !clips_leave_whole(layer) {
        return Err(Skipped::Clipped);
    }
    let map = layer.transform;
    let scale_x = map.a.hypot(map.b);
    let scale_y = map.c.hypot(map.d);
    if !(scale_x.is_finite() && scale_y.is_finite()) || scale_x <= 0.0 || scale_y <= 0.0 {
        return Err(Skipped::Unsupported);
    }
    // Columns of the linear part must be perpendicular (no skew).
    let skew = (map.a * map.c + map.b * map.d).abs();
    let determinant = map.determinant();
    if skew > TOLERANCE * scale_x * scale_y || determinant == 0.0 || !determinant.is_finite() {
        return Err(Skipped::Unsupported);
    }
    // A map that turns orientation over mirrors one axis: it is the same
    // map with its first column negated, drawn mirrored left to right.
    let mirrored = determinant < 0.0;
    let (first_x, first_y) = if mirrored {
        (-map.a, -map.b)
    } else {
        (map.a, map.b)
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
    if !(rect.width > 0.0 && rect.height > 0.0) {
        return Err(Skipped::Unsupported);
    }
    Ok(Layer {
        source: frame.index,
        crop: frame_crop(layer, frame),
        rect,
        rotation_degrees: narrow(rotation),
        mirrored,
        opacity: 1.0,
        blend: BlendMode::Normal,
    })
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

/// Whether every clip of `layer` contains its whole content rectangle, so
/// drawing it unclipped is exact.
fn clips_leave_whole(layer: &RenderLayer) -> bool {
    let (w, h) = (
        f64::from(layer.content_size.width),
        f64::from(layer.content_size.height),
    );
    let corners = [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)]
        .map(|(x, y)| layer.transform.apply(PointF::new(x, y)));
    layer.clips.iter().all(|clip| {
        let Some(to_clip) = clip.to_canvas.inverse() else {
            return false;
        };
        let rect = clip.rect;
        let slack = TOLERANCE * (rect.width.abs() + rect.height.abs()).max(1.0);
        corners.iter().all(|corner| {
            let inside = to_clip.apply(*corner);
            inside.x >= rect.x - slack
                && inside.y >= rect.y - slack
                && inside.x <= rect.x + rect.width + slack
                && inside.y <= rect.y + rect.height + slack
        })
    })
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
    use openrecord_domain::scene::{Affine2, Clip, Crop as EdgeCrop, RectF};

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
    fn a_skew_is_skipped_and_a_mirror_drawn() {
        let skewed = Affine2 {
            c: 0.5,
            ..Affine2::IDENTITY
        };
        let flat = Affine2::scaling(1.0, 0.0);
        let both_mirrored =
            Affine2::translation(100.0, 100.0).compose(Affine2::scaling(-1.0, -1.0));
        let (scene, skipped) = preview_scene(
            &list(vec![
                layer(1, (10, 10), skewed),
                layer(2, (10, 10), flat),
                layer(3, (10, 10), both_mirrored),
            ]),
            1.0,
            [0, 0, 0],
            &|source| Some(frame(usize::try_from(source.get()).unwrap(), (10, 10))),
        );
        assert_eq!(
            skipped,
            [
                (SourceId::from_raw(1), Skipped::Unsupported),
                (SourceId::from_raw(2), Skipped::Unsupported),
            ]
        );
        // Mirrored on both axes is a half turn, not a mirror.
        assert_eq!(scene.layers.len(), 1);
        assert!(close(scene.layers[0].rotation_degrees.abs(), 180.0));
        assert!(!scene.layers[0].mirrored);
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
    /// then turned about the rectangle's center.
    fn drawn_corner(layer: &Layer, u: f64, v: f64) -> (f64, f64) {
        let rect = layer.rect;
        let (w, h) = (f64::from(rect.width), f64::from(rect.height));
        let u = if layer.mirrored { 1.0 - u } else { u };
        let (lx, ly) = ((u - 0.5) * w, (v - 0.5) * h);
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

    #[test]
    fn a_clip_that_cuts_the_layer_skips_it_and_one_that_does_not_is_ignored() {
        let clip = Clip {
            to_canvas: Affine2::IDENTITY,
            rect: RectF::new(0.0, 0.0, 1920.0, 1080.0),
        };
        let mut inside = layer(1, (100, 100), Affine2::translation(10.0, 10.0));
        inside.clips = vec![clip];
        let mut across = layer(2, (100, 100), Affine2::translation(1900.0, 10.0));
        across.clips = vec![clip];
        let (scene, skipped) =
            preview_scene(&list(vec![inside, across]), 1.0, [0, 0, 0], &|source| {
                Some(frame(usize::try_from(source.get()).unwrap(), (100, 100)))
            });
        assert_eq!(scene.layers.len(), 1);
        assert_eq!(scene.layers[0].source, 1);
        assert_eq!(skipped, [(SourceId::from_raw(2), Skipped::Clipped)]);
    }
}
