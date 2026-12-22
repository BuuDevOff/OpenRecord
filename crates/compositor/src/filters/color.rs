//! Color correction: gamma, contrast, brightness, saturation and hue shift
//! on straight R'G'B' in 0 to 1. Alpha is kept.
//!
//! Per channel, in this order:
//!
//! 1. gamma: `v = 2^(log2(v) / gamma)` for `v > 0` (0 stays 0), only when
//!    gamma is not 1; above 1 it lightens the midtones;
//! 2. contrast: `v = (v − 0.5) · contrast + 0.5`;
//! 3. brightness: `v = v + brightness`;
//!
//! then the color is multiplied by one 3×3 matrix, the hue rotation about
//! the gray axis times the saturation matrix around BT.709 luma, derived
//! once in `f64` and rounded to `f32`. The identity correction gives the
//! identity matrix exactly, so it returns the source codes unchanged.

use std::sync::Arc;

use openrecord_application::ports::compositor::CompositorError;
use openrecord_media_core::VideoFrame;

use super::{check_range, quantize, unit, Work, LUMA_WEIGHTS};

/// User parameters of a color correction. [`Default`] changes nothing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorCorrection {
    /// Added to every channel, −1 to 1.
    pub brightness: f32,
    /// Multiplies the distance from mid-gray, 0 (flat gray) to 4.
    pub contrast: f32,
    /// 0 (luma only) to 4; 1 keeps the colors.
    pub saturation: f32,
    /// 0.1 to 10; the channels are raised to `1 / gamma`.
    pub gamma: f32,
    /// Hue rotation in degrees, −180 to 180; +120 turns red into green.
    pub hue_shift_degrees: f32,
}

impl Default for ColorCorrection {
    fn default() -> Self {
        Self {
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            gamma: 1.0,
            hue_shift_degrees: 0.0,
        }
    }
}

/// What both implementations of [`ColorCorrection`] compute with: the
/// layout of the shader's constant buffer, minus padding.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorConstants {
    /// Rows of the color matrix: `out.r = m[0][0]·r + m[0][1]·g + m[0][2]·b`.
    pub matrix: [[f32; 3]; 3],
    /// `1 / gamma`.
    pub inverse_gamma: f32,
    /// Whether gamma is applied (gamma is not 1).
    pub apply_gamma: bool,
    /// Contrast factor.
    pub contrast: f32,
    /// Brightness offset.
    pub brightness: f32,
}

impl ColorCorrection {
    /// Check every parameter: finite and in its documented range.
    pub fn check(&self) -> Result<(), CompositorError> {
        check_range("brightness", self.brightness, -1.0..=1.0)?;
        check_range("contrast", self.contrast, 0.0..=4.0)?;
        check_range("saturation", self.saturation, 0.0..=4.0)?;
        check_range("gamma", self.gamma, 0.1..=10.0)?;
        check_range("hue shift", self.hue_shift_degrees, -180.0..=180.0)
    }

    /// The checked constants of this correction.
    pub fn constants(&self) -> Result<ColorConstants, CompositorError> {
        self.check()?;
        #[allow(clippy::float_cmp)] // exactly 1 means "no gamma"
        let apply_gamma = self.gamma != 1.0;
        Ok(ColorConstants {
            matrix: color_matrix(self.saturation, self.hue_shift_degrees),
            inverse_gamma: 1.0 / self.gamma,
            apply_gamma,
            contrast: self.contrast,
            brightness: self.brightness,
        })
    }
}

/// Hue rotation by `degrees` about the gray axis times the saturation
/// matrix around BT.709 luma, in `f64`, rounded to `f32`. Exactly the
/// identity for saturation 1 and no rotation.
#[allow(clippy::cast_possible_truncation)] // rounding to f32 is the point
fn color_matrix(saturation: f32, degrees: f32) -> [[f32; 3]; 3] {
    let s = f64::from(saturation);
    let luma = LUMA_WEIGHTS.map(f64::from);
    // Saturation: s · I + (1 − s) · (each row the luma weights).
    let saturate: [[f64; 3]; 3] = std::array::from_fn(|row| {
        std::array::from_fn(|column| {
            let identity = if row == column { s } else { 0.0 };
            identity + (1.0 - s) * luma[column]
        })
    });
    // Rotation about (1, 1, 1) / √3: cos·I + sin·[u]× + (1 − cos)·u·uᵀ.
    let angle = f64::from(degrees).to_radians();
    #[allow(clippy::float_cmp)] // no rotation at all must be exact
    let (sin, cos) = if degrees == 0.0 {
        (0.0, 1.0)
    } else {
        angle.sin_cos()
    };
    let k = (1.0 - cos) / 3.0;
    let q = sin / 3.0_f64.sqrt();
    let rotate = [
        [cos + k, k - q, k + q],
        [k + q, cos + k, k - q],
        [k - q, k + q, cos + k],
    ];
    std::array::from_fn(|row| {
        std::array::from_fn(|column| {
            (0..3)
                .map(|i| rotate[row][i] * saturate[i][column])
                .sum::<f64>() as f32
        })
    })
}

/// One straight color (0 to 1 per channel) through `constants`, before
/// quantization: as `channel` and `main` in filter_color.hlsl.
#[must_use]
pub fn correct_color(color: [f32; 3], constants: &ColorConstants) -> [f32; 3] {
    mix(color.map(|v| tone(v, constants)), constants)
}

/// One channel through gamma, contrast and brightness: `channel` in
/// filter_color.hlsl.
fn tone(mut v: f32, constants: &ColorConstants) -> f32 {
    if constants.apply_gamma {
        v = if v > 0.0 {
            (v.log2() * constants.inverse_gamma).exp2()
        } else {
            0.0
        };
    }
    v = (v - 0.5) * constants.contrast + 0.5;
    v + constants.brightness
}

/// Toned channels through the saturation and hue matrix.
fn mix(c: [f32; 3], constants: &ColorConstants) -> [f32; 3] {
    let m = &constants.matrix;
    std::array::from_fn(|row| m[row][0] * c[0] + m[row][1] * c[1] + m[row][2] * c[2])
}

/// `source` (a CPU BGRA8 or RGBA8 frame) color-corrected on the CPU.
pub fn color_correct(
    correction: &ColorCorrection,
    source: &VideoFrame,
) -> Result<VideoFrame, CompositorError> {
    color_pass(correction, Work::Source(source), None)
}

/// `work` color-corrected, written as [`Work::map`] writes. A channel's
/// tone depends on its code alone, so the 256 tones are computed once,
/// with the same operations as [`correct_color`], and looked up: the
/// same bytes without a power curve per pixel.
pub(crate) fn color_pass(
    correction: &ColorCorrection,
    work: Work<'_>,
    spare: Option<Arc<[u8]>>,
) -> Result<VideoFrame, CompositorError> {
    let constants = correction.constants()?;
    let mut tones = [0.0_f32; 256];
    for (code, value) in (0..=u8::MAX).zip(&mut tones) {
        *value = tone(unit(code), &constants);
    }
    work.map(spare, |_, _, [r, g, b, a]| {
        let channels = [
            tones[usize::from(r)],
            tones[usize::from(g)],
            tones[usize::from(b)],
        ];
        let [r, g, b] = mix(channels, &constants).map(quantize);
        [r, g, b, a]
    })
}

#[cfg(test)]
mod tests {
    use openrecord_media_core::PixelFormat;

    use super::super::test_support::{frame, hash, rgba};
    use super::*;

    fn pattern(format: PixelFormat) -> VideoFrame {
        frame(format, 16, 16, |x, y| {
            [hash(x, y, 1), hash(x, y, 2), hash(x, y, 3), hash(x, y, 4)]
        })
    }

    fn corrected(correction: ColorCorrection, rgb: [u8; 3]) -> [u8; 4] {
        let source = frame(PixelFormat::Bgra8, 1, 1, |_, _| {
            [rgb[0], rgb[1], rgb[2], 77]
        });
        rgba(&color_correct(&correction, &source).unwrap(), 0, 0)
    }

    #[test]
    fn the_default_correction_returns_every_code_unchanged() {
        for format in [PixelFormat::Bgra8, PixelFormat::Rgba8] {
            let source = pattern(format);
            let out = color_correct(&ColorCorrection::default(), &source).unwrap();
            for y in 0..16 {
                for x in 0..16 {
                    assert_eq!(rgba(&out, x, y), rgba(&source, x, y), "({x}, {y})");
                }
            }
        }
        // Every code, not only the hashed ones.
        let constants = ColorCorrection::default().constants().unwrap();
        for code in 0..=255 {
            let v = unit(code);
            assert_eq!(correct_color([v; 3], &constants).map(quantize), [code; 3]);
        }
    }

    #[test]
    fn brightness_and_contrast_move_codes_as_stated_and_alpha_is_kept() {
        let brighter = ColorCorrection {
            brightness: 0.2,
            ..ColorCorrection::default()
        };
        // 100 / 255 + 0.2 = 151 / 255.
        assert_eq!(corrected(brighter, [100, 0, 250]), [151, 51, 255, 77]);

        let flat = ColorCorrection {
            contrast: 0.0,
            ..ColorCorrection::default()
        };
        assert_eq!(corrected(flat, [0, 90, 255]), [128, 128, 128, 77]);

        let stronger = ColorCorrection {
            contrast: 1.5,
            ..ColorCorrection::default()
        };
        // 1.5 · (c − 127.5) + 127.5: 64 → 32.25, 128 → 128.25, 192 → 224.25.
        assert_eq!(corrected(stronger, [64, 128, 192]), [32, 128, 224, 77]);
    }

    #[test]
    fn zero_saturation_gives_bt709_luma_on_every_channel() {
        let gray = ColorCorrection {
            saturation: 0.0,
            ..ColorCorrection::default()
        };
        // 0.2126 · 255 = 54.2 for red, 0.7152 · 255 = 182.4 for green.
        assert_eq!(corrected(gray, [255, 0, 0]), [54, 54, 54, 77]);
        assert_eq!(corrected(gray, [0, 255, 0]), [182, 182, 182, 77]);
        assert_eq!(corrected(gray, [0, 0, 255]), [18, 18, 18, 77]);
        // Gray stays gray whatever the saturation.
        let vivid = ColorCorrection {
            saturation: 3.0,
            ..ColorCorrection::default()
        };
        assert_eq!(corrected(vivid, [90, 90, 90]), [90, 90, 90, 77]);
    }

    #[test]
    fn hue_shifts_turn_primaries_around_the_wheel_and_keep_grays() {
        let shift = |degrees| ColorCorrection {
            hue_shift_degrees: degrees,
            ..ColorCorrection::default()
        };
        assert_eq!(corrected(shift(120.0), [255, 0, 0]), [0, 255, 0, 77]);
        assert_eq!(corrected(shift(120.0), [0, 255, 0]), [0, 0, 255, 77]);
        assert_eq!(corrected(shift(-120.0), [255, 0, 0]), [0, 0, 255, 77]);
        assert_eq!(
            corrected(shift(180.0), [200, 200, 200]),
            [200, 200, 200, 77]
        );
        // A half-turn of pure red is its complement around the gray axis.
        let cyanish = corrected(shift(180.0), [255, 0, 0]);
        assert_eq!(cyanish[0], 0);
        assert_eq!(cyanish[1], cyanish[2]);
    }

    #[test]
    fn gamma_above_one_lightens_midtones_and_keeps_black_and_white() {
        let light = ColorCorrection {
            gamma: 2.0,
            ..ColorCorrection::default()
        };
        // sqrt(64 / 255) · 255 = 127.75.
        assert_eq!(corrected(light, [0, 64, 255]), [0, 128, 255, 77]);
        let dark = ColorCorrection {
            gamma: 0.5,
            ..ColorCorrection::default()
        };
        // (128 / 255)² · 255 = 64.25.
        assert_eq!(corrected(dark, [0, 128, 255]), [0, 64, 255, 77]);
    }

    #[test]
    fn out_of_range_or_non_finite_parameters_are_refused() {
        let base = ColorCorrection::default();
        for bad in [
            ColorCorrection {
                brightness: 1.5,
                ..base
            },
            ColorCorrection {
                contrast: -0.1,
                ..base
            },
            ColorCorrection {
                saturation: f32::NAN,
                ..base
            },
            ColorCorrection { gamma: 0.0, ..base },
            ColorCorrection {
                hue_shift_degrees: 270.0,
                ..base
            },
        ] {
            let error = color_correct(&bad, &pattern(PixelFormat::Bgra8)).unwrap_err();
            assert!(matches!(error, CompositorError::Unsupported(_)), "{bad:?}");
        }
    }
}
