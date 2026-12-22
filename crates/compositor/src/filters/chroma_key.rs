//! Chroma key: pixels whose color difference is near the key color's
//! become transparent, and the key's tint is taken out of what remains.
//!
//! Colors are compared in the BT.709 color-difference plane, unscaled:
//! `Y = 0.2126·R + 0.7152·G + 0.0722·B`, `Cb = (B − Y) / 1.8556`,
//! `Cr = (R − Y) / 1.5748`, each in −0.5 to 0.5, so brightness does not
//! matter (a shadow on a green screen is still green). With `d` the
//! distance from the pixel's (Cb, Cr) to the key's:
//!
//! - alpha is multiplied by `smoothstep((d − similarity) / smoothness)`,
//!   or by 0 or 1 at `d = similarity` when smoothness is 0;
//! - spill reduction removes `spill` times the part of the pixel's
//!   (Cb, Cr) that points toward the key's, when it does, and rebuilds
//!   R'G'B' at the same luma. A pixel tinted away from the key is left
//!   alone.

use std::sync::Arc;

use openrecord_application::ports::compositor::CompositorError;
use openrecord_media_core::VideoFrame;

use super::{check_range, quantize, unit, Work, LUMA_WEIGHTS};

/// User parameters of a chroma key.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChromaKey {
    /// The key color, R, G, B codes.
    pub key: [u8; 3],
    /// Color-difference distance at or below which pixels are removed,
    /// 0 to 1.
    pub similarity: f32,
    /// Width of the soft edge past `similarity`, 0 (hard) to 1.
    pub smoothness: f32,
    /// Fraction of the key's tint removed from the kept pixels, 0 to 1.
    pub spill: f32,
}

impl Default for ChromaKey {
    /// A green screen: pure green, similarity 0.4, smoothness 0.08 and
    /// spill reduction 0.1.
    fn default() -> Self {
        Self {
            key: [0, 255, 0],
            similarity: 0.4,
            smoothness: 0.08,
            spill: 0.1,
        }
    }
}

/// What both implementations of [`ChromaKey`] compute with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChromaKeyConstants {
    /// BT.709 luma weights.
    pub luma: [f32; 3],
    /// `1 / 1.8556` and `1 / 1.5748`: B − Y and R − Y to Cb and Cr.
    pub to_chroma: [f32; 2],
    /// `1.8556` and `1.5748`: Cb and Cr back to B − Y and R − Y.
    pub from_chroma: [f32; 2],
    /// `1 / 0.7152`, to solve G from Y, R and B.
    pub inverse_green: f32,
    /// The key color's Cb and Cr.
    pub key_chroma: [f32; 2],
    /// The key's (Cb, Cr) as a unit vector; zero for a gray key.
    pub spill_direction: [f32; 2],
    /// Similarity.
    pub similarity: f32,
    /// `1 / smoothness`, or 0 for a hard edge.
    pub inverse_smoothness: f32,
    /// Spill reduction; 0 when the key is gray (it has no tint).
    pub spill: f32,
}

impl ChromaKey {
    /// Check every parameter: finite and in its documented range.
    pub fn check(&self) -> Result<(), CompositorError> {
        check_range("similarity", self.similarity, 0.0..=1.0)?;
        check_range("smoothness", self.smoothness, 0.0..=1.0)?;
        check_range("spill reduction", self.spill, 0.0..=1.0)
    }

    /// The checked constants of this key.
    #[allow(clippy::cast_possible_truncation)] // rounding to f32 is meant
    pub fn constants(&self) -> Result<ChromaKeyConstants, CompositorError> {
        self.check()?;
        let [wr, wg, wb] = LUMA_WEIGHTS.map(f64::from);
        let from_chroma = [2.0 * (1.0 - wb), 2.0 * (1.0 - wr)];
        let mut constants = ChromaKeyConstants {
            luma: LUMA_WEIGHTS,
            to_chroma: from_chroma.map(|scale| (1.0 / scale) as f32),
            from_chroma: from_chroma.map(|scale| scale as f32),
            inverse_green: (1.0 / wg) as f32,
            key_chroma: [0.0; 2],
            spill_direction: [0.0; 2],
            similarity: self.similarity,
            inverse_smoothness: if self.smoothness > 0.0 {
                1.0 / self.smoothness
            } else {
                0.0
            },
            spill: self.spill,
        };
        // The key goes through the pixels' own arithmetic, so a pixel of
        // the key color is at distance 0 exactly.
        let [r, g, b] = self.key.map(unit);
        let (_, cb, cr) = chroma([r, g, b], &constants);
        constants.key_chroma = [cb, cr];
        let length = f64::from(cb).hypot(f64::from(cr));
        if length > 1e-3 {
            constants.spill_direction = [
                (f64::from(cb) / length) as f32,
                (f64::from(cr) / length) as f32,
            ];
        } else {
            constants.spill = 0.0;
        }
        Ok(constants)
    }
}

/// Y, Cb and Cr of a straight color, as filter_chroma_key.hlsl computes
/// them.
#[allow(clippy::many_single_char_names)] // the shader's names
fn chroma(rgb: [f32; 3], k: &ChromaKeyConstants) -> (f32, f32, f32) {
    let [r, g, b] = rgb;
    let y = k.luma[0] * r + k.luma[1] * g + k.luma[2] * b;
    (y, (b - y) * k.to_chroma[0], (r - y) * k.to_chroma[1])
}

/// One straight pixel (0 to 1 per channel) through the key, before
/// quantization: as `main` in filter_chroma_key.hlsl.
#[must_use]
#[allow(clippy::many_single_char_names)] // the shader's names
pub fn key_pixel(rgba: [f32; 4], k: &ChromaKeyConstants) -> [f32; 4] {
    let [mut r, mut g, mut b, a] = rgba;
    let (y, mut cb, mut cr) = chroma([r, g, b], k);
    let dcb = cb - k.key_chroma[0];
    let dcr = cr - k.key_chroma[1];
    let distance = (dcb * dcb + dcr * dcr).sqrt();
    let over = distance - k.similarity;
    let keep = if k.inverse_smoothness > 0.0 {
        let t = (over * k.inverse_smoothness).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    } else if over > 0.0 {
        1.0
    } else {
        0.0
    };
    let alpha = a * keep;
    if k.spill > 0.0 {
        let along = cb * k.spill_direction[0] + cr * k.spill_direction[1];
        if along > 0.0 {
            let remove = along * k.spill;
            cb -= k.spill_direction[0] * remove;
            cr -= k.spill_direction[1] * remove;
            r = y + cr * k.from_chroma[1];
            b = y + cb * k.from_chroma[0];
            g = (y - k.luma[0] * r - k.luma[2] * b) * k.inverse_green;
        }
    }
    [r, g, b, alpha]
}

/// `source` (a CPU BGRA8 or RGBA8 frame) keyed on the CPU.
pub fn chroma_key(key: &ChromaKey, source: &VideoFrame) -> Result<VideoFrame, CompositorError> {
    key_pass(key, Work::Source(source), None)
}

/// `work` keyed, written as [`Work::map`] writes.
pub(crate) fn key_pass(
    key: &ChromaKey,
    work: Work<'_>,
    spare: Option<Arc<[u8]>>,
) -> Result<VideoFrame, CompositorError> {
    let constants = key.constants()?;
    work.map(spare, |_, _, [r, g, b, a]| {
        key_pixel([unit(r), unit(g), unit(b), unit(a)], &constants).map(quantize)
    })
}

#[cfg(test)]
#[allow(clippy::float_cmp)] // exact values are meant
mod tests {
    use openrecord_media_core::PixelFormat;

    use super::super::test_support::{frame, rgba};
    use super::*;

    fn keyed(key: ChromaKey, pixel: [u8; 4]) -> [u8; 4] {
        let source = frame(PixelFormat::Rgba8, 1, 1, |_, _| pixel);
        rgba(&chroma_key(&key, &source).unwrap(), 0, 0)
    }

    fn no_spill() -> ChromaKey {
        ChromaKey {
            spill: 0.0,
            ..ChromaKey::default()
        }
    }

    #[test]
    fn the_key_color_and_its_shades_become_transparent() {
        let key = ChromaKey::default();
        assert_eq!(keyed(key, [0, 255, 0, 255])[3], 0);
        // Darker and lighter greens: same hue, near in Cb/Cr.
        assert_eq!(keyed(key, [0, 120, 0, 255])[3], 0);
        assert_eq!(keyed(key, [40, 230, 50, 255])[3], 0);
    }

    #[test]
    fn far_colors_keep_their_codes_and_alpha() {
        let key = no_spill();
        for pixel in [
            [255, 0, 0, 255],
            [0, 0, 255, 200],
            [255, 0, 255, 17],
            [255, 255, 255, 255],
            [128, 128, 128, 90],
        ] {
            assert_eq!(keyed(key, pixel), pixel, "{pixel:?}");
        }
    }

    #[test]
    fn alpha_grows_smoothly_across_the_soft_edge() {
        // Green mixed with gray: the distance grows with the gray share.
        let key = ChromaKey {
            similarity: 0.2,
            smoothness: 0.2,
            spill: 0.0,
            ..ChromaKey::default()
        };
        let alphas: Vec<u8> = (0..=255_u8)
            .step_by(5)
            .map(|gray| {
                let green = 255 - gray / 2;
                keyed(key, [gray / 2, green, gray / 2, 255])[3]
            })
            .collect();
        assert_eq!(alphas[0], 0, "{alphas:?}");
        assert!(alphas.windows(2).all(|w| w[0] <= w[1]), "{alphas:?}");
        assert!(alphas.iter().any(|&a| a > 0 && a < 255), "{alphas:?}");
    }

    #[test]
    fn smoothness_zero_is_a_hard_edge_at_the_similarity() {
        let hard = ChromaKey {
            smoothness: 0.0,
            spill: 0.0,
            ..ChromaKey::default()
        };
        let constants = hard.constants().unwrap();
        for step in 0..=64_u8 {
            let t = f32::from(step) / 64.0;
            // From the key toward white.
            let rgba = [t, 1.0, t, 1.0];
            let alpha = key_pixel(rgba, &constants)[3];
            assert!(alpha == 0.0 || alpha == 1.0, "{alpha}");
        }
    }

    #[test]
    fn spill_reduction_takes_the_key_tint_out_at_the_same_luma() {
        let key = ChromaKey {
            similarity: 0.05,
            smoothness: 0.0,
            spill: 1.0,
            ..ChromaKey::default()
        };
        // A gray with green spill on it.
        let [r, g, b, a] = keyed(key, [120, 170, 120, 255]);
        assert_eq!(a, 255);
        assert!(g < 160, "green reduced: {r} {g} {b}");
        let luma = |r: u8, g: u8, b: u8| {
            0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b)
        };
        assert!((luma(r, g, b) - luma(120, 170, 120)).abs() < 1.0);
        // A full spill reduction leaves no green tint: G ≤ max(R, B).
        assert!(g <= r.max(b) + 1, "{r} {g} {b}");
        // Magenta points away from green: untouched.
        assert_eq!(keyed(key, [200, 90, 200, 255]), [200, 90, 200, 255]);
        // Without spill reduction the codes are kept exactly.
        let off = ChromaKey { spill: 0.0, ..key };
        assert_eq!(keyed(off, [120, 170, 120, 255]), [120, 170, 120, 255]);
    }

    #[test]
    fn a_blue_key_removes_blue_and_keeps_green() {
        let blue = ChromaKey {
            key: [0, 0, 255],
            spill: 0.0,
            ..ChromaKey::default()
        };
        assert_eq!(keyed(blue, [10, 20, 240, 255])[3], 0);
        assert_eq!(keyed(blue, [0, 255, 0, 255]), [0, 255, 0, 255]);
    }

    #[test]
    fn a_gray_key_has_no_spill_direction() {
        let gray = ChromaKey {
            key: [128, 128, 128],
            ..ChromaKey::default()
        };
        let constants = gray.constants().unwrap();
        assert_eq!(constants.spill, 0.0);
        assert_eq!(constants.spill_direction, [0.0, 0.0]);
        assert_eq!(keyed(gray, [128, 128, 128, 255])[3], 0);
    }

    #[test]
    fn out_of_range_or_non_finite_parameters_are_refused() {
        let base = ChromaKey::default();
        for bad in [
            ChromaKey {
                similarity: -0.1,
                ..base
            },
            ChromaKey {
                smoothness: f32::INFINITY,
                ..base
            },
            ChromaKey { spill: 1.5, ..base },
        ] {
            assert!(bad.constants().is_err(), "{bad:?}");
        }
    }
}
