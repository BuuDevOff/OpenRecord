//! The blurred background of a layer (ADR-0446): a small, blurred copy of
//! a part of the source, which the layer draws enlarged over its canvas.
//!
//! Three passes. The first averages the part into a picture of
//! [`LONG_SIDE`] pixels on its longer side: each of its pixels is the mean
//! of [`GRID`] by [`GRID`] texels spread evenly over the cell it stands
//! for, so its cost does not depend on the source's size. The other two
//! blur that picture along its rows, then its columns, with the weights of
//! a Gaussian of two pixels, the edge pixels repeated past the edges.
//!
//! Colours are weighted by their alpha, and everything is computed in
//! integers, so the processor and the graphics card give the same bytes.

use std::sync::Arc;

use openrecord_application::ports::compositor::{CompositorError, Crop};
use openrecord_media_core::{PixelFormat, VideoFrame};

use super::straight;
use crate::cpu_scene::RgbaImage;

/// Pixels of the longer side of the blurred picture.
const LONG_SIDE: u32 = 96;

/// Texels read along each side of a cell by the first pass.
pub(crate) const GRID: u32 = 8;

/// Weights of a pixel and of those one to six pixels away; with both sides
/// they add up to [`WEIGHTS_SUM`].
pub(crate) const WEIGHTS: [u32; 7] = [816, 722, 496, 266, 111, 36, 9];

/// What the weights of a blur pass add up to.
const WEIGHTS_SUM: u32 = 4096;

/// What both implementations compute with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackdropConstants {
    /// Left and top of the part of the source, in texels.
    pub origin: [u32; 2],
    /// Its width and height.
    pub part: [u32; 2],
    /// Width and height of the blurred picture.
    pub cells: [u32; 2],
}

impl BackdropConstants {
    /// The constants for `crop` of a source of this size.
    pub fn new(crop: Option<Crop>, (width, height): (u32, u32)) -> Result<Self, CompositorError> {
        // Keeps (2k + 1) · side within u32.
        const MAX_SIDE: u32 = 16_384;
        let crop = crop.unwrap_or(Crop {
            x: 0,
            y: 0,
            width,
            height,
        });
        let inside = |start: u32, length: u32, side: u32| {
            length > 0
                && side <= MAX_SIDE
                && start.checked_add(length).is_some_and(|end| end <= side)
        };
        if !(inside(crop.x, crop.width, width) && inside(crop.y, crop.height, height)) {
            return Err(CompositorError::Unsupported(format!(
                "a background of {crop:?} of a {width}x{height} source; sides must be 1 to \
                 {MAX_SIDE}"
            )));
        }
        let long = crop.width.max(crop.height);
        let cells = |side: u32| ((2 * side * LONG_SIDE + long) / (2 * long)).max(1);
        Ok(Self {
            origin: [crop.x, crop.y],
            part: [crop.width, crop.height],
            cells: [cells(crop.width), cells(crop.height)],
        })
    }
}

/// Alpha and colours times alpha, added up.
#[derive(Clone, Copy, Default)]
struct Sum {
    alpha: u32,
    colour: [u32; 3],
}

impl Sum {
    fn add(&mut self, [r, g, b, a]: [u8; 4], weight: u32) {
        let alpha = u32::from(a) * weight;
        self.alpha += alpha;
        for (sum, code) in self.colour.iter_mut().zip([r, g, b]) {
            *sum += u32::from(code) * alpha;
        }
    }

    /// The straight mean, of weights that add up to `total`, rounded.
    fn mean(self, total: u32) -> [u8; 4] {
        let code = |value: u32| u8::try_from(value).unwrap_or(u8::MAX);
        let half = self.alpha / 2;
        let [r, g, b] = self
            .colour
            .map(|sum| code((sum + half).checked_div(self.alpha).unwrap_or(0)));
        [r, g, b, code((self.alpha + total / 2) / total)]
    }
}

/// The blurred background of `crop` of `source` (a CPU BGRA8 or RGBA8
/// frame), the whole of it when `None`: a small frame like `source`.
pub fn backdrop(crop: Option<Crop>, source: &VideoFrame) -> Result<VideoFrame, CompositorError> {
    let image = RgbaImage::of(source)?;
    let constants = BackdropConstants::new(crop, (image.width, image.height))?;
    let [width, height] = constants.cells;
    let texel = |k: u32, axis: usize| {
        constants.origin[axis]
            + ((2 * k + 1) * constants.part[axis]) / (2 * GRID * constants.cells[axis])
    };
    let mut cells = Vec::with_capacity(width as usize * height as usize);
    for y in 0..height {
        for x in 0..width {
            let mut sum = Sum::default();
            for row in 0..GRID {
                for column in 0..GRID {
                    let at = (texel(x * GRID + column, 0), texel(y * GRID + row, 1));
                    sum.add(straight(&image, at.0, at.1), 1);
                }
            }
            cells.push(sum.mean(GRID * GRID));
        }
    }
    let cells = blur(&blur(&cells, constants.cells, 0), constants.cells, 1);
    let bytes: Vec<u8> = cells
        .into_iter()
        .flat_map(|[r, g, b, a]| match image.format {
            PixelFormat::Bgra8 => [b, g, r, a],
            _ => [r, g, b, a],
        })
        .collect();
    Ok(VideoFrame::Cpu {
        format: image.format,
        width,
        height,
        stride: width * 4,
        data: Arc::from(bytes),
        color_space: source.color_space(),
        pts: source.pts(),
    })
}

/// `cells`, a picture of `size`, blurred along `axis`.
fn blur(cells: &[[u8; 4]], size: [u32; 2], axis: usize) -> Vec<[u8; 4]> {
    let mut blurred = Vec::with_capacity(cells.len());
    for y in 0..size[1] {
        for x in 0..size[0] {
            let mut sum = Sum::default();
            for (away, weight) in (0_u32..).zip(WEIGHTS) {
                let mut add = |along: u32| {
                    let mut at = [x, y];
                    at[axis] = along;
                    sum.add(cells[(at[1] * size[0] + at[0]) as usize], weight);
                };
                let here = [x, y][axis];
                add((here + away).min(size[axis] - 1));
                if away > 0 {
                    add(here.saturating_sub(away));
                }
            }
            blurred.push(sum.mean(WEIGHTS_SUM));
        }
    }
    blurred
}

#[cfg(test)]
mod tests {
    use super::super::test_support::{frame, rgba};
    use super::*;

    #[test]
    fn a_flat_picture_keeps_its_colour_and_the_long_side_is_fixed() {
        assert_eq!(
            WEIGHTS[0] + 2 * WEIGHTS[1..].iter().sum::<u32>(),
            WEIGHTS_SUM
        );
        for (width, height, cells) in [
            (1920, 1080, (96, 54)),
            (1080, 1920, (54, 96)),
            (3, 2, (96, 64)),
            (500, 1, (96, 1)),
        ] {
            let flat = frame(PixelFormat::Rgba8, width, height, |_, _| [200, 17, 3, 255]);
            let blurred = backdrop(None, &flat).unwrap();
            assert_eq!(blurred.size(), cells);
            for y in 0..cells.1 {
                for x in 0..cells.0 {
                    assert_eq!(rgba(&blurred, x, y), [200, 17, 3, 255]);
                }
            }
        }
    }

    #[test]
    fn an_edge_becomes_a_slope_and_what_is_cropped_or_transparent_adds_nothing() {
        // Black then white, with red outside the crop and green where
        // nothing is opaque.
        let source = frame(PixelFormat::Bgra8, 400, 200, |x, y| match (x, y) {
            (0..=39, _) => [255, 0, 0, 255],
            (_, 0..=99) => [0, 255, 0, 0],
            (40..=219, _) => [0, 0, 0, 255],
            _ => [255, 255, 255, 255],
        });
        let crop = Crop {
            x: 40,
            y: 0,
            width: 360,
            height: 200,
        };
        let blurred = backdrop(Some(crop), &source).unwrap();
        let (width, height) = blurred.size();
        assert_eq!((width, height), (96, 53));
        let last = height - 1;
        let row: Vec<_> = (0..width).map(|x| rgba(&blurred, x, last)).collect();
        assert_eq!(row[0], [0, 0, 0, 255]);
        assert_eq!(row[95], [255, 255, 255, 255]);
        assert!(row.is_sorted(), "a slope without a step back");
        let between = row.iter().filter(|p| (1..255).contains(&p[0])).count();
        assert!((8..=14).contains(&between), "{between}");
        assert!(row.iter().all(|p| p[0] == p[1] && p[1] == p[2]));
        // Halfway down, alpha fades and the colour stays.
        assert_eq!(rgba(&blurred, 0, 0)[3], 0);
        assert!((100..156).contains(&rgba(&blurred, 0, 26)[3]));
        assert_eq!(rgba(&blurred, 0, 26)[..3], [0, 0, 0]);
    }

    #[test]
    fn a_crop_outside_the_source_is_refused() {
        let source = frame(PixelFormat::Bgra8, 8, 8, |_, _| [1, 2, 3, 255]);
        for (x, width) in [(4, 5), (0, 0), (u32::MAX, 2)] {
            let crop = Crop {
                x,
                y: 0,
                width,
                height: 8,
            };
            assert!(backdrop(Some(crop), &source).is_err());
        }
    }
}
