//! Scene model of the layer compositor: sources drawn as layers, back to
//! front, over a solid background (ADR-0017). The value types live in the
//! compositor port (ADR-0028) and are re-exported here.
//!
//! Both compositors derive the same [`LayerGeometry`] from a layer, in
//! `f32`, so the GPU shader and the CPU reference start from identical
//! numbers.

use openrecord_application::ports::compositor::CompositorError;
use openrecord_domain::scene::ScaleFilter;

use crate::blend::LayerBlend;
pub use openrecord_application::ports::compositor::{
    BlendMode, ClipEdge, Crop, Layer, LayerClip, Rect, Scene,
};

/// How a layer samples its source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Filter {
    /// Area average over the pixel's footprint: axis-aligned layers drawn
    /// at their source size or smaller.
    Area,
    /// Bilinear interpolation: rotated layers and upscaling.
    Bilinear,
    /// The texel under the pixel's centre, when asked for (ADR-0293).
    Nearest,
    /// A Catmull-Rom curve through sixteen texels, when asked for
    /// (ADR-0293).
    Bicubic,
}

/// What a layer means in canvas pixels, as both compositors use it. The
/// GPU receives exactly these values (`openrecord_gpu::d3d11::LayerParams`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct LayerGeometry {
    /// Canvas position of the layer's center.
    pub center: [f32; 2],
    /// Cosine and sine of the clockwise rotation.
    pub rotation: [f32; 2],
    /// Half the layer size.
    pub half_size: [f32; 2],
    /// Layer size.
    pub size: [f32; 2],
    /// Source texels per layer pixel; negative across a mirrored layer.
    pub to_source: [f32; 2],
    /// Where the layer's top-left corner falls in the source, in texels:
    /// the crop's top-left corner, or its top-right corner when the layer
    /// is mirrored.
    pub crop_origin: [f32; 2],
    /// Crop texel bounds: x0, y0, x1, y1 (end exclusive).
    pub crop: [i32; 4],
    /// Opacity, 0 to 1.
    pub opacity: f32,
    /// Sampling filter.
    pub filter: Filter,
    /// The filter asked for, which the CPU preview reads: its own choice
    /// for Automatic is not `filter`.
    pub scale_filter: ScaleFilter,
    /// Canvas pixels the layer may cover: x0, y0, x1, y1 (end exclusive),
    /// clamped to the canvas. Empty when the layer is off the canvas.
    pub bounds: [u32; 4],
    /// How the layer is mixed with the canvas under it (ADR-0103).
    pub blend: LayerBlend,
    /// How far the layer leans right per pixel below its center.
    pub skew: f32,
    /// The lines the layer is cut along, on the canvas.
    pub clip: LayerClip,
}

impl LayerGeometry {
    /// Whether no canvas pixel can be covered.
    pub fn is_empty(&self) -> bool {
        self.bounds[0] >= self.bounds[2] || self.bounds[1] >= self.bounds[3]
    }

    /// Where the canvas point `position` falls in the layer, from its
    /// top-left corner, in canvas pixels before the rotation; `None` where
    /// the layer does not reach or is cut. As `main()` of layer.hlsl.
    pub fn local(&self, position: [f32; 2]) -> Option<[f32; 2]> {
        for edge in self.clip.edges() {
            if edge.normal[0] * position[0] + edge.normal[1] * position[1] < edge.offset {
                return None;
            }
        }
        let dx = position[0] - self.center[0];
        let dy = position[1] - self.center[1];
        let below = dy * self.rotation[0] - dx * self.rotation[1];
        let mut lx = dx * self.rotation[0] + dy * self.rotation[1] + self.half_size[0];
        if self.skew != 0.0 {
            lx -= self.skew * below;
        }
        let ly = below + self.half_size[1];
        let inside = lx >= 0.0 && ly >= 0.0 && lx < self.size[0] && ly < self.size[1];
        inside.then_some([lx, ly])
    }
}

/// Largest source or crop side, so texel coordinates fit `i32` and `f32`
/// exactly (Direct3D 11 textures are at most 16384 wide).
const MAX_SOURCE_SIDE: u32 = 16_384;

/// Check `layer` (number `index` in the scene) against its source of
/// `source_size` and derive its geometry on a canvas of `canvas` pixels.
pub(crate) fn layer_geometry(
    index: usize,
    layer: &Layer,
    source_size: (u32, u32),
    canvas: (u32, u32),
) -> Result<LayerGeometry, CompositorError> {
    let invalid = |reason: String| CompositorError::Unsupported(format!("layer {index}: {reason}"));
    let Rect {
        x,
        y,
        width,
        height,
    } = layer.rect;
    check_finite(layer).map_err(invalid)?;
    if width <= 0.0 || height <= 0.0 {
        return Err(invalid(format!(
            "the rectangle must have a positive size, not {width}x{height}"
        )));
    }
    if !(0.0..=1.0).contains(&layer.opacity) {
        return Err(invalid(format!(
            "opacity {} is outside 0 to 1",
            layer.opacity
        )));
    }
    let (source_width, source_height) = source_size;
    if source_width == 0
        || source_height == 0
        || source_width > MAX_SOURCE_SIDE
        || source_height > MAX_SOURCE_SIDE
    {
        return Err(invalid(format!(
            "source {} is {source_width}x{source_height}; sides must be 1 to {MAX_SOURCE_SIDE}",
            layer.source
        )));
    }
    let crop = layer.crop.unwrap_or(Crop {
        x: 0,
        y: 0,
        width: source_width,
        height: source_height,
    });
    if crop.width == 0
        || crop.height == 0
        || crop
            .x
            .checked_add(crop.width)
            .is_none_or(|end| end > source_width)
        || crop
            .y
            .checked_add(crop.height)
            .is_none_or(|end| end > source_height)
    {
        return Err(invalid(format!(
            "crop {crop:?} is empty or outside the {source_width}x{source_height} source"
        )));
    }

    let half_size = [width * 0.5, height * 0.5];
    let center = [x + half_size[0], y + half_size[1]];
    let rotation = rotation(layer.rotation_degrees);
    let mut to_source = [as_f32(crop.width) / width, as_f32(crop.height) / height];
    // Exact by construction: `rotation` returns exact quarter turns.
    #[allow(clippy::float_cmp)]
    let axis_aligned = rotation == [1.0, 0.0] && layer.skew == 0.0;
    let shrunk = axis_aligned && to_source[0] >= 1.0 && to_source[1] >= 1.0;
    let filter = match layer.scale_filter {
        ScaleFilter::Automatic if shrunk => Filter::Area,
        ScaleFilter::Automatic | ScaleFilter::Bilinear => Filter::Bilinear,
        ScaleFilter::Nearest => Filter::Nearest,
        ScaleFilter::Bicubic => Filter::Bicubic,
        // Over the pixel's square in the layer, turned and leaning
        // with it.
        ScaleFilter::Area => Filter::Area,
    };
    let mut crop_origin = [as_f32(crop.x), as_f32(crop.y)];
    if layer.mirrored {
        // Read from the crop's right edge leftwards: the samplers take
        // `crop_origin + local * to_source` either way. Below 2^14, so exact.
        crop_origin[0] = as_f32(crop.x + crop.width);
        to_source[0] = -to_source[0];
    }
    let texel = |value: u32| i32::try_from(value).unwrap_or(i32::MAX);
    Ok(LayerGeometry {
        center,
        rotation,
        half_size,
        size: [width, height],
        to_source,
        crop_origin,
        crop: [
            texel(crop.x),
            texel(crop.y),
            texel(crop.x + crop.width),
            texel(crop.y + crop.height),
        ],
        opacity: layer.opacity,
        filter,
        scale_filter: layer.scale_filter,
        bounds: bounds(center, half_size, rotation, layer.skew, canvas),
        blend: LayerBlend::from(layer.blend),
        skew: layer.skew,
        clip: layer.clip,
    })
}

/// Why the numbers of `layer` cannot be drawn: one of them is infinite or
/// not a number.
fn check_finite(layer: &Layer) -> Result<(), String> {
    let Rect {
        x,
        y,
        width,
        height,
    } = layer.rect;
    let edges = layer.clip.edges();
    let clip = edges
        .iter()
        .flat_map(|edge| [edge.normal[0], edge.normal[1], edge.offset]);
    let finite = [x, y, width, height]
        .into_iter()
        .chain([layer.rotation_degrees, layer.skew, layer.opacity])
        .chain(clip)
        .all(f32::is_finite);
    if finite {
        Ok(())
    } else {
        Err(format!(
            "rectangle {:?}, rotation {}, lean {}, opacity {} and clip {edges:?} must be finite",
            layer.rect, layer.rotation_degrees, layer.skew, layer.opacity
        ))
    }
}

/// Cosine and sine of `degrees`, exact for multiples of 90 so that quarter
/// turns map pixel centers onto texel centers.
fn rotation(degrees: f32) -> [f32; 2] {
    let turn = f64::from(degrees).rem_euclid(360.0);
    #[allow(clippy::float_cmp)] // exact quarter turns are meant
    let exact = [
        (0.0, [1.0, 0.0]),
        (90.0, [0.0, 1.0]),
        (180.0, [-1.0, 0.0]),
        (270.0, [0.0, -1.0]),
    ]
    .into_iter()
    .find(|(angle, _)| turn == *angle);
    if let Some((_, value)) = exact {
        return value;
    }
    let radians = turn.to_radians();
    #[allow(clippy::cast_possible_truncation)] // f64 to f32 rounds, as intended
    [radians.cos() as f32, radians.sin() as f32]
}

/// Canvas pixels a layer may cover: its leaning, rotated corners' bounding box, one
/// pixel wider on each side, clamped to the canvas.
fn bounds(
    center: [f32; 2],
    half_size: [f32; 2],
    [cos, sin]: [f32; 2],
    skew: f32,
    (canvas_width, canvas_height): (u32, u32),
) -> [u32; 4] {
    let (mut min, mut max) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let v = f64::from(half_size[1]) * sy;
        let u = f64::from(half_size[0]) * sx + f64::from(skew) * v;
        let corner = [
            f64::from(center[0]) + u * f64::from(cos) - v * f64::from(sin),
            f64::from(center[1]) + u * f64::from(sin) + v * f64::from(cos),
        ];
        for axis in 0..2 {
            min[axis] = min[axis].min(corner[axis]);
            max[axis] = max[axis].max(corner[axis]);
        }
    }
    let clamp = |value: f64, limit: u32| -> u32 {
        // In range by the clamp, so the conversion is exact.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let clamped = value.clamp(0.0, f64::from(limit)) as u32;
        clamped
    };
    [
        clamp(min[0].floor() - 1.0, canvas_width),
        clamp(min[1].floor() - 1.0, canvas_height),
        clamp(max[0].ceil() + 1.0, canvas_width),
        clamp(max[1].ceil() + 1.0, canvas_height),
    ]
}

/// `value` as `f32`, exact below 2^24 (sources are at most 16384 wide).
#[allow(clippy::cast_precision_loss)]
fn as_f32(value: u32) -> f32 {
    value as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn geometry(layer: &Layer) -> LayerGeometry {
        layer_geometry(0, layer, (64, 32), (128, 72)).unwrap()
    }

    #[test]
    fn an_unrotated_layer_maps_its_rectangle_onto_the_crop() {
        let mut layer = Layer::new(0, Rect::new(10.0, 20.0, 32.0, 16.0));
        layer.crop = Some(Crop {
            x: 8,
            y: 4,
            width: 32,
            height: 16,
        });
        let g = geometry(&layer);
        assert_eq!(g.center, [26.0, 28.0]);
        assert_eq!(g.half_size, [16.0, 8.0]);
        assert_eq!(g.rotation, [1.0, 0.0]);
        assert_eq!(g.to_source, [1.0, 1.0]);
        assert_eq!(g.crop_origin, [8.0, 4.0]);
        assert_eq!(g.crop, [8, 4, 40, 20]);
        assert_eq!(g.filter, Filter::Area);
        assert_eq!(g.bounds, [9, 19, 43, 37]);
    }

    #[test]
    fn rotation_and_upscaling_select_bilinear_sampling() {
        let mut layer = Layer::new(0, Rect::new(0.0, 0.0, 128.0, 64.0));
        assert_eq!(geometry(&layer).filter, Filter::Bilinear, "upscaled");
        layer.rect = Rect::new(0.0, 0.0, 32.0, 16.0);
        assert_eq!(geometry(&layer).filter, Filter::Area, "downscaled");
        layer.rotation_degrees = 30.0;
        assert_eq!(geometry(&layer).filter, Filter::Bilinear, "rotated");
    }

    #[test]
    fn a_filter_asked_for_is_used_at_any_size_and_angle() {
        for (asked, filter) in [
            (ScaleFilter::Nearest, Filter::Nearest),
            (ScaleFilter::Bilinear, Filter::Bilinear),
            (ScaleFilter::Bicubic, Filter::Bicubic),
            (ScaleFilter::Area, Filter::Area),
        ] {
            for (width, turn) in [(128.0, 0.0), (32.0, 0.0), (32.0, 30.0)] {
                let layer = Layer {
                    rotation_degrees: turn,
                    scale_filter: asked,
                    ..Layer::new(0, Rect::new(0.0, 0.0, width, width / 2.0))
                };
                assert_eq!(geometry(&layer).filter, filter, "{asked:?}");
            }
        }
    }

    #[test]
    fn quarter_turns_are_exact_and_other_angles_are_not_snapped() {
        assert_eq!(rotation(0.0), [1.0, 0.0]);
        assert_eq!(rotation(90.0), [0.0, 1.0]);
        assert_eq!(rotation(-90.0), [0.0, -1.0]);
        assert_eq!(rotation(180.0), [-1.0, 0.0]);
        assert_eq!(rotation(450.0), [0.0, 1.0]);
        let [cos, sin] = rotation(30.0);
        assert!((cos - 0.866_025_4).abs() < 1e-6 && (sin - 0.5).abs() < 1e-6);
    }

    #[test]
    fn bounds_cover_the_rotated_corners_and_stay_on_the_canvas() {
        let mut layer = Layer::new(0, Rect::new(40.0, 20.0, 40.0, 20.0));
        layer.rotation_degrees = 90.0;
        // A 40x20 layer turned a quarter covers 20x40 about (60, 30).
        assert_eq!(geometry(&layer).bounds, [49, 9, 71, 51]);
        layer.rect = Rect::new(-500.0, -500.0, 10.0, 10.0);
        assert!(geometry(&layer).is_empty());
        layer.rect = Rect::new(100.0, 50.0, 400.0, 400.0);
        assert_eq!(geometry(&layer).bounds[2..], [128, 72]);
    }

    #[test]
    fn invalid_layers_are_rejected_with_their_index() {
        let valid = Layer::new(0, Rect::new(0.0, 0.0, 10.0, 10.0));
        let cases = [
            Layer {
                rect: Rect::new(0.0, 0.0, 0.0, 10.0),
                ..valid
            },
            Layer {
                rect: Rect::new(f32::NAN, 0.0, 10.0, 10.0),
                ..valid
            },
            Layer {
                opacity: 1.5,
                ..valid
            },
            Layer {
                rotation_degrees: f32::INFINITY,
                ..valid
            },
            Layer {
                crop: Some(Crop {
                    x: 60,
                    y: 0,
                    width: 10,
                    height: 10,
                }),
                ..valid
            },
            Layer {
                crop: Some(Crop {
                    x: 0,
                    y: 0,
                    width: 0,
                    height: 10,
                }),
                ..valid
            },
        ];
        for layer in cases {
            let error = layer_geometry(3, &layer, (64, 32), (128, 72)).unwrap_err();
            assert!(error.to_string().contains("layer 3"), "{error}");
        }
    }
}
