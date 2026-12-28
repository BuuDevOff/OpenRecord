//! What the engines of every graphics API draw with: the geometry and the
//! appearance of a layer, the mix of a transition and the Y'CbCr matrix, as
//! plain values. The caller (the compositor crate) computes them once, for
//! its CPU reference and for the engine alike (ADR-0017, ADR-0393).

use crate::GpuError;

/// Most source texels one canvas pixel may average (1024 × 1024). Scaling
/// down averages every texel under a pixel in one shader thread; past this,
/// a thread could run long enough for Windows to reset the GPU (TDR). Real
/// sources and canvases stay far below it.
pub const MAX_TEXELS_PER_PIXEL: f64 = 1_048_576.0;

/// [`GpuError::Invalid`] when averaging `per_pixel` source texels (per
/// axis) for each canvas pixel exceeds [`MAX_TEXELS_PER_PIXEL`].
pub(crate) fn check_downscale(per_pixel: [f64; 2], what: &str) -> Result<(), GpuError> {
    let taps = (per_pixel[0].ceil() + 1.0) * (per_pixel[1].ceil() + 1.0);
    if taps.is_finite() && taps <= MAX_TEXELS_PER_PIXEL {
        Ok(())
    } else {
        Err(GpuError::Invalid(format!(
            "{what} scales down by {:.0}x{:.0} source texels per pixel, more than one \
             shader thread may average",
            per_pixel[0], per_pixel[1]
        )))
    }
}

/// The f32 nearest to 1 / 255, which the layer shader writes as the bits
/// `0x3B808081` so that both sides use the same constant.
pub const ALPHA_SCALE: f32 = 1.0 / 255.0;

/// Integer R'G'B' to Y'CbCr coefficients scaled by 65536, as the CPU
/// converter uses them: `Y = ((luma · rgb + 32768) >> 16) + luma_offset`,
/// `Cb = ((cb · rgb + 32768) >> 16) + 128`, likewise Cr. Limited range has
/// a luma offset of 16 and scaled coefficients, full range an offset of 0
/// (ADR-0238).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct YuvMatrix {
    /// Luma coefficients for R', G', B'.
    pub luma: [i32; 3],
    /// Cb coefficients.
    pub cb: [i32; 3],
    /// Cr coefficients.
    pub cr: [i32; 3],
    /// Code of black luma: 16 in limited range, 0 in full range.
    pub luma_offset: i32,
}

/// Where the fit pipeline puts the scaled source on the canvas, in pixels.
/// All four values must be even (4:2:0 chroma blocks never straddle an
/// edge), and the rectangle must lie inside the canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FitPlacement {
    /// Left edge.
    pub x: u32,
    /// Top edge.
    pub y: u32,
    /// Width of the scaled image.
    pub width: u32,
    /// Height of the scaled image.
    pub height: u32,
}

impl FitPlacement {
    /// [`GpuError::Invalid`] unless the placement is an even rectangle
    /// inside a `width` × `height` canvas.
    pub(crate) fn check(self, (width, height): (u32, u32)) -> Result<(), GpuError> {
        let even = [self.x, self.y, self.width, self.height]
            .iter()
            .all(|value| value.is_multiple_of(2));
        let inside = |start: u32, length: u32, limit: u32| {
            length > 0 && start.checked_add(length).is_some_and(|end| end <= limit)
        };
        if even && inside(self.x, self.width, width) && inside(self.y, self.height, height) {
            Ok(())
        } else {
            Err(GpuError::Invalid(format!(
                "placement {self:?} is not an even rectangle inside the {width}x{height} canvas"
            )))
        }
    }
}

/// How a layer samples its source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerFilter {
    /// Area average over each pixel's footprint: for axis-aligned layers
    /// drawn at their source size or smaller, exact at any size. The
    /// footprint is a square turned with the layer.
    Area,
    /// Bilinear interpolation, for rotated layers and upscaling.
    Bilinear,
    /// The texel under the pixel's centre.
    Nearest,
    /// A Catmull-Rom curve through the sixteen texels around the pixel's
    /// centre, kept in the range of a premultiplied colour.
    Bicubic,
}

impl LayerFilter {
    /// The number the layer shaders read for the filter.
    pub(crate) const fn shader_value(self) -> u32 {
        match self {
            Self::Area => 0,
            Self::Bilinear => 1,
            Self::Nearest => 2,
            Self::Bicubic => 3,
        }
    }
}

/// Most lines one layer can be cut along.
pub const MAX_CLIP_LINES: usize = 8;

/// The lines a layer is cut along, on the canvas.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ClipLines {
    /// `[x, y, offset]`: pixels whose center `p` has `x * p.x + y * p.y >=
    /// offset` are kept.
    pub lines: [[f32; 3]; MAX_CLIP_LINES],
    /// How many of them are used.
    pub count: usize,
}

/// One layer's geometry and appearance, as the layer shader reads it.
/// Values are computed by the caller (the compositor crate), which also
/// uses them for its CPU reference.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayerParams {
    /// Canvas position of the layer's center.
    pub center: [f32; 2],
    /// Cosine and sine of the clockwise rotation.
    pub rotation: [f32; 2],
    /// Half the layer size, in canvas pixels.
    pub half_size: [f32; 2],
    /// Layer size, in canvas pixels.
    pub size: [f32; 2],
    /// Source texels per layer pixel, horizontally and vertically;
    /// negative horizontally when the layer is mirrored left to right.
    pub to_source: [f32; 2],
    /// The source texel under the layer's top-left corner: the crop's
    /// top-left corner, or its top-right corner when mirrored.
    pub crop_origin: [f32; 2],
    /// Crop texel bounds: x0, y0, x1, y1 (end exclusive), inside the source.
    pub crop: [i32; 4],
    /// Opacity, 0 to 1.
    pub opacity: f32,
    /// Sampling filter.
    pub filter: LayerFilter,
    /// Canvas pixels the layer may cover: x0, y0, x1, y1 (end exclusive),
    /// inside the canvas. Pixels outside are not evaluated.
    pub bounds: [u32; 4],
    /// How the layer is mixed with the canvas under it (ADR-0103).
    pub blend: LayerBlend,
    /// How far the layer leans right per pixel below its center, before
    /// the rotation.
    pub skew: f32,
    /// The lines the layer is cut along.
    pub clip: ClipLines,
}

/// The incoming scene's weight at each pixel of a transition (ADR-0079),
/// computed once per frame on the CPU, as the CPU reference computes it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TransitionMix {
    /// The same weight everywhere: a fade.
    Uniform(f32),
    /// A wipe: with `s` the pixel center's coordinate on `axis` (0 for x,
    /// 1 for y), measured from the far side (`extent − coordinate`) when
    /// `reversed`, the weight is `clamp((front − s) · inverse_band, 0,
    /// 1)`, or for a hard edge (`inverse_band == 0`) 1 where `s < front`
    /// and 0 elsewhere.
    Wipe {
        /// 0 for x, 1 for y.
        axis: u32,
        /// Measured from the far side.
        reversed: bool,
        /// The canvas's size along the axis, in pixels.
        extent: f32,
        /// Where the front is, in pixels.
        front: f32,
        /// One over the soft band's width; 0 for a hard edge.
        inverse_band: f32,
    },
}

/// How a layer is mixed with the canvas under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LayerBlend {
    /// Source over: the layer covers the canvas by its alpha.
    #[default]
    Normal,
    /// The layer's premultiplied color added to the canvas (linear dodge).
    /// Sums above 255 are kept on the float canvas and clamped when it is
    /// quantized.
    Additive,
    /// The canvas multiplied by the layer's color, mixed by its alpha:
    /// white leaves the canvas as it is, black makes it black.
    Multiply,
    /// The inverse of multiplying the inverses: black leaves the canvas as
    /// it is, white makes it white.
    Screen,
}

impl LayerBlend {
    /// Every mode, in the order of their shader numbers.
    pub const ALL: [Self; 4] = [Self::Normal, Self::Additive, Self::Multiply, Self::Screen];

    /// The number the layer shaders read for the mode.
    #[must_use]
    pub(crate) const fn shader_value(self) -> u32 {
        match self {
            Self::Normal => 0,
            Self::Additive => 1,
            Self::Multiply => 2,
            Self::Screen => 3,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extreme_downscales_are_refused_before_drawing() {
        // A 16384-texel source on 64 pixels, the largest texture on a small
        // canvas, stays allowed.
        assert!(check_downscale([256.0, 256.0], "the fit").is_ok());
        assert!(check_downscale([16384.0 / 18.0, 1.0], "a layer").is_ok());
        // A whole 16384x16384 texture on 8x8 pixels is not.
        let error = check_downscale([2048.0, 2048.0], "the fit").unwrap_err();
        assert!(matches!(error, GpuError::Invalid(_)), "{error:?}");
        assert!(check_downscale([f64::NAN, 1.0], "a layer").is_err());
        assert!(check_downscale([f64::INFINITY, 1.0], "a layer").is_err());
    }

    #[test]
    fn a_placement_is_an_even_rectangle_inside_the_canvas() {
        let placement = |x, y, width, height| FitPlacement {
            x,
            y,
            width,
            height,
        };
        assert!(placement(0, 0, 64, 36).check((64, 36)).is_ok());
        assert!(placement(16, 0, 32, 36).check((64, 36)).is_ok());
        for wrong in [
            placement(1, 0, 32, 36),
            placement(0, 0, 0, 36),
            placement(34, 0, 32, 36),
            placement(u32::MAX - 1, 0, 32, 36),
        ] {
            assert!(wrong.check((64, 36)).is_err(), "{wrong:?}");
        }
    }
}
