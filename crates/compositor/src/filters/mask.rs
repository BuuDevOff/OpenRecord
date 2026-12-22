//! Image mask: a second image decides how much of the source shows.
//!
//! The mask is stretched over the source with nearest sampling, in integer
//! arithmetic so both implementations pick the same texel: source pixel
//! `x` of a `w`-wide source reads mask column `((2x + 1) · mw) / (2w)` of
//! an `mw`-wide mask (the texel under the pixel center), likewise rows.
//! The mask value `m` (0 to 1) is the mask's alpha, or its BT.709 luma
//! times its alpha; inverted, it is `1 − m`. The source's alpha is
//! multiplied by `m`; its color codes are kept exactly.

use std::sync::Arc;

use openrecord_application::ports::compositor::CompositorError;
use openrecord_media_core::VideoFrame;

use super::{quantize, straight, unit, Work, LUMA_WEIGHTS};
use crate::cpu_scene::RgbaImage;

/// Which part of the mask image is the mask.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MaskChannel {
    /// The mask's alpha: transparent hides, opaque shows.
    #[default]
    Alpha,
    /// The mask's BT.709 luma times its alpha: black or transparent hides,
    /// white shows.
    Luma,
}

/// User parameters of an image mask; the image is passed alongside.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ImageMask {
    /// Which part of the mask image is used.
    pub channel: MaskChannel,
    /// Show where the mask hides, and hide where it shows.
    pub invert: bool,
}

/// What both implementations of [`ImageMask`] compute with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MaskConstants {
    /// BT.709 luma weights.
    pub luma: [f32; 3],
    /// The mask channel.
    pub channel: MaskChannel,
    /// Whether the mask is inverted.
    pub invert: bool,
    /// Source width and height.
    pub source_size: [u32; 2],
    /// Mask width and height.
    pub mask_size: [u32; 2],
}

impl ImageMask {
    /// The constants for a source and a mask of these sizes.
    pub fn constants(
        &self,
        source_size: (u32, u32),
        mask_size: (u32, u32),
    ) -> Result<MaskConstants, CompositorError> {
        // Keeps (2x + 1) · mw within u32: both sides are at most 16384.
        const MAX_SIDE: u32 = 16_384;
        for (what, (width, height)) in [("source", source_size), ("mask", mask_size)] {
            if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
                return Err(CompositorError::Unsupported(format!(
                    "the {what} is {width}x{height}; sides must be 1 to {MAX_SIDE}"
                )));
            }
        }
        Ok(MaskConstants {
            luma: LUMA_WEIGHTS,
            channel: self.channel,
            invert: self.invert,
            source_size: [source_size.0, source_size.1],
            mask_size: [mask_size.0, mask_size.1],
        })
    }
}

/// The mask texel under source pixel `(x, y)`.
#[must_use]
pub fn mask_texel(x: u32, y: u32, constants: &MaskConstants) -> (u32, u32) {
    let [width, height] = constants.source_size;
    let [mask_width, mask_height] = constants.mask_size;
    (
        ((2 * x + 1) * mask_width) / (2 * width),
        ((2 * y + 1) * mask_height) / (2 * height),
    )
}

/// The mask value of a straight mask texel (0 to 1 per channel): as
/// `main` in filter_mask.hlsl.
#[must_use]
#[allow(clippy::many_single_char_names)] // the shader's names
pub fn mask_value(texel: [f32; 4], constants: &MaskConstants) -> f32 {
    let [r, g, b, a] = texel;
    let m = match constants.channel {
        MaskChannel::Alpha => a,
        MaskChannel::Luma => {
            (constants.luma[0] * r + constants.luma[1] * g + constants.luma[2] * b) * a
        }
    };
    if constants.invert {
        1.0 - m
    } else {
        m
    }
}

/// `source` (a CPU BGRA8 or RGBA8 frame) masked by `mask` (a CPU BGRA8 or
/// RGBA8 frame of any size) on the CPU.
pub fn image_mask(
    params: &ImageMask,
    source: &VideoFrame,
    mask: &VideoFrame,
) -> Result<VideoFrame, CompositorError> {
    mask_pass(*params, Work::Source(source), mask, None)
}

/// `work` masked by `mask`, written as [`Work::map`] writes. The mask
/// column of every source column is found once per frame and the mask
/// values once per mask row, as [`mask_texel`] and [`mask_value`] give
/// them.
pub(crate) fn mask_pass(
    params: ImageMask,
    work: Work<'_>,
    mask: &VideoFrame,
    spare: Option<Arc<[u8]>>,
) -> Result<VideoFrame, CompositorError> {
    let mask = RgbaImage::of(mask)?;
    let source_image = RgbaImage::of(work.frame())?;
    let constants = params.constants(
        (source_image.width, source_image.height),
        (mask.width, mask.height),
    )?;
    // The mask column under each source column, in order, so the same
    // column comes in a run; each distinct one is read once per mask row.
    let columns: Vec<u32> = (0..source_image.width)
        .map(|x| mask_texel(x, 0, &constants).0)
        .collect();
    let mut distinct = columns.clone();
    distinct.dedup();
    let mut read = vec![0.0_f32; distinct.len()];
    let mut values = vec![0.0_f32; columns.len()];
    // The source row and the mask row the values are for.
    let mut rows: Option<(u32, u32)> = None;
    work.map(spare, |x, y, [r, g, b, a]| {
        if rows.is_none_or(|(row, _)| row != y) {
            let (_, my) = mask_texel(0, y, &constants);
            if rows.is_none_or(|(_, mask_row)| mask_row != my) {
                for (value, mx) in read.iter_mut().zip(&distinct) {
                    *value = mask_value(straight(&mask, *mx, my).map(unit), &constants);
                }
                let mut next = read.iter().zip(&distinct).peekable();
                for (value, column) in values.iter_mut().zip(&columns) {
                    while next.peek().is_some_and(|(_, mx)| *mx != column) {
                        next.next();
                    }
                    *value = *next.peek().expect("every column is among the distinct").0;
                }
            }
            rows = Some((y, my));
        }
        [r, g, b, quantize(unit(a) * values[x as usize])]
    })
}

#[cfg(test)]
mod tests {
    use openrecord_media_core::PixelFormat;

    use super::super::test_support::{frame, hash, rgba};
    use super::*;

    fn source() -> VideoFrame {
        frame(PixelFormat::Bgra8, 8, 6, |x, y| {
            [hash(x, y, 1), hash(x, y, 2), hash(x, y, 3), 255]
        })
    }

    #[test]
    fn an_alpha_mask_multiplies_alpha_and_keeps_color_codes() {
        let source = frame(PixelFormat::Bgra8, 8, 6, |x, y| {
            [hash(x, y, 1), hash(x, y, 2), hash(x, y, 3), 200]
        });
        // Left half opaque, right half transparent, one column at 50 %.
        let mask = frame(PixelFormat::Rgba8, 8, 6, |x, _| {
            let a = match x {
                0..=2 => 255,
                3 => 128,
                _ => 0,
            };
            [9, 9, 9, a]
        });
        let out = image_mask(&ImageMask::default(), &source, &mask).unwrap();
        for y in 0..6 {
            for x in 0..8 {
                let [r, g, b, a] = rgba(&out, x, y);
                let [sr, sg, sb, _] = rgba(&source, x, y);
                assert_eq!([r, g, b], [sr, sg, sb]);
                let expected = match x {
                    0..=2 => 200,
                    // 200 · 128 / 255 = 100.39.
                    3 => 100,
                    _ => 0,
                };
                assert_eq!(a, expected, "({x}, {y})");
            }
        }
    }

    #[test]
    fn a_luma_mask_uses_brightness_and_inversion_flips_it() {
        let mask = frame(PixelFormat::Bgra8, 2, 1, |x, _| {
            if x == 0 {
                [255, 255, 255, 255]
            } else {
                [0, 0, 0, 255]
            }
        });
        let luma = ImageMask {
            channel: MaskChannel::Luma,
            invert: false,
        };
        let out = image_mask(&luma, &source(), &mask).unwrap();
        // The 2-wide mask stretched over 8 columns: 0..4 white, 4..8 black.
        for x in 0..8 {
            assert_eq!(rgba(&out, x, 0)[3], if x < 4 { 255 } else { 0 }, "{x}");
        }
        let inverted = image_mask(
            &ImageMask {
                invert: true,
                ..luma
            },
            &source(),
            &mask,
        )
        .unwrap();
        for x in 0..8 {
            assert_eq!(rgba(&inverted, x, 0)[3], if x < 4 { 0 } else { 255 }, "{x}");
        }
        // Mid gray: 0.2126 + 0.7152 + 0.0722 of 128 / 255.
        let gray = frame(PixelFormat::Bgra8, 1, 1, |_, _| [128, 128, 128, 255]);
        let out = image_mask(&luma, &source(), &gray).unwrap();
        assert_eq!(rgba(&out, 5, 5)[3], 128);
    }

    #[test]
    fn mask_texels_are_the_ones_under_pixel_centers() {
        let constants = ImageMask::default().constants((4, 3), (8, 2)).unwrap();
        let columns: Vec<u32> = (0..4).map(|x| mask_texel(x, 0, &constants).0).collect();
        assert_eq!(columns, [1, 3, 5, 7]);
        let rows: Vec<u32> = (0..3).map(|y| mask_texel(0, y, &constants).1).collect();
        assert_eq!(rows, [0, 1, 1]);
        // The largest sides do not overflow and stay in the mask.
        let big = ImageMask::default()
            .constants((16_384, 1), (16_384, 1))
            .unwrap();
        assert_eq!(mask_texel(16_383, 0, &big), (16_383, 0));
    }

    #[test]
    fn empty_or_oversized_images_are_refused() {
        let params = ImageMask::default();
        assert!(params.constants((0, 4), (4, 4)).is_err());
        assert!(params.constants((4, 4), (16_385, 4)).is_err());
    }
}
