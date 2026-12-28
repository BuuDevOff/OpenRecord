//! The picture shown when there is no live frame (ADR-0412): the Open
//! Record logo over its name, on a dark frame. The app and the camera
//! media source draw it from the same bytes, `standby.bin`, made by
//! `tools/virtual-camera/standby.py` for a frame of 1080 lines and made
//! smaller for the others.

use super::formats::{Fourcc, MediaFormat};

/// Luma of the background, near black in limited range.
pub const BACKGROUND_LUMA: u8 = 26;
/// Cb of the background.
pub const BACKGROUND_CB: u8 = 132;
/// Cr of the background.
pub const BACKGROUND_CR: u8 = 128;

/// The size of the drawing on a frame of [`LINES`] lines.
const WIDTH: usize = 400;
const HEIGHT: usize = 340;
/// The shorter side of the frame the drawing is made for.
const LINES: usize = 1080;

/// Its BT.709 limited-range luma, then its interleaved Cb and Cr at half
/// the size.
static DRAWING: [u8; WIDTH * HEIGHT * 3 / 2] = *include_bytes!("standby.bin");

/// One channel of the drawing.
#[derive(Clone, Copy)]
struct Channel<'a> {
    data: &'a [u8],
    width: usize,
    height: usize,
    /// Bytes from one value to the next in a row.
    step: usize,
}

impl Channel<'_> {
    /// The mean of what lies under pixel (`x`, `y`) when the channel is
    /// drawn `width` by `height`.
    fn at(&self, (x, y): (usize, usize), (width, height): (usize, usize)) -> Option<u8> {
        // The pixels of `size` under the pixel at `at` of `drawn`.
        let under = |at: usize, drawn: usize, size: usize| {
            let from = at.checked_mul(size)?.checked_div(drawn)?;
            let to = at.checked_add(1)?.checked_mul(size)?.checked_div(drawn)?;
            Some((from, to.max(from.checked_add(1)?)))
        };
        let (left, right) = under(x, width, self.width)?;
        let (top, bottom) = under(y, height, self.height)?;
        let row_bytes = self.width.checked_mul(self.step)?;
        let (mut sum, mut count) = (0usize, 0usize);
        for row in self.data.chunks(row_bytes).take(bottom).skip(top) {
            for value in row.iter().step_by(self.step).take(right).skip(left) {
                sum = sum.saturating_add(usize::from(*value));
                count = count.saturating_add(1);
            }
        }
        u8::try_from(sum.checked_div(count)?).ok()
    }
}

/// Where the drawing goes in a frame: its size and its left top corner,
/// all even so that luma and chroma keep together.
struct Place {
    size: (usize, usize),
    left: usize,
    top: usize,
}

impl Place {
    fn in_frame(width: usize, height: usize) -> Option<Self> {
        let lines = width.min(height);
        let even = |value: usize| Some(value.checked_div(2)?.saturating_mul(2));
        let scaled = |value: usize| even(value.checked_mul(lines)?.checked_div(LINES)?);
        let size = (scaled(WIDTH)?, scaled(HEIGHT)?);
        Some(Self {
            size,
            left: even(width.checked_sub(size.0)?.checked_div(2)?)?,
            top: even(height.checked_sub(size.1)?.checked_div(2)?)?,
        })
    }

    /// Set each value of `row` that the drawing covers. A value stands for
    /// `per` pixels across and `per_row` rows, is `step` bytes from the
    /// next and the first is at `first`; `y` is the row's number.
    fn draw(&self, channel: Channel<'_>, row: &mut [u8], y: usize, grid: &Grid) -> Option<()> {
        let size = (
            self.size.0.checked_div(grid.per)?,
            self.size.1.checked_div(grid.per_row)?,
        );
        let y = y.checked_sub(self.top.checked_div(grid.per_row)?)?;
        if y >= size.1 {
            return None;
        }
        let left = self.left.checked_div(grid.per)?;
        let values = row
            .iter_mut()
            .skip(grid.first)
            .step_by(grid.step)
            .skip(left)
            .take(size.0);
        for (x, value) in values.enumerate() {
            if let Some(drawn) = channel.at((x, y), size) {
                *value = drawn;
            }
        }
        Some(())
    }
}

/// How the values of a channel lie in the rows of a frame.
struct Grid {
    /// Pixels across each value stands for.
    per: usize,
    /// Rows each value stands for.
    per_row: usize,
    /// The first value of a row.
    first: usize,
    /// Bytes from one value to the next.
    step: usize,
}

const fn grid(per: usize, per_row: usize, first: usize, step: usize) -> Grid {
    Grid {
        per,
        per_row,
        first,
        step,
    }
}

/// Fill the start of `out` with the picture in `format`, tightly packed.
/// Returns `false`, writing nothing, if `out` is too short or the format
/// is invalid.
#[must_use]
pub fn fill(format: &MediaFormat, out: &mut [u8]) -> bool {
    let (Some(len), Some(stride)) = (format.frame_len(), format.stride()) else {
        return false;
    };
    let (Ok(width), Ok(height), Ok(stride)) = (
        usize::try_from(format.width),
        usize::try_from(format.height),
        usize::try_from(stride),
    ) else {
        return false;
    };
    let (Some(out), Some(place)) = (out.get_mut(..len), Place::in_frame(width, height)) else {
        return false;
    };
    let (luma, chroma) = DRAWING.split_at(WIDTH.saturating_mul(HEIGHT));
    let luma = Channel {
        data: luma,
        width: WIDTH,
        height: HEIGHT,
        step: 1,
    };
    let half = |data| Channel {
        data,
        width: WIDTH / 2,
        height: HEIGHT / 2,
        step: 2,
    };
    let (cb, cr) = (half(chroma), half(chroma.get(1..).unwrap_or_default()));
    match format.fourcc {
        Fourcc::Nv12 => {
            let (plane, pairs) = out.split_at_mut(len.saturating_sub(len.saturating_div(3)));
            plane.fill(BACKGROUND_LUMA);
            for (y, row) in plane.chunks_mut(stride).enumerate() {
                place.draw(luma, row, y, &grid(1, 1, 0, 1));
            }
            for pair in pairs.chunks_exact_mut(2) {
                pair.copy_from_slice(&[BACKGROUND_CB, BACKGROUND_CR]);
            }
            for (y, row) in pairs.chunks_mut(stride).enumerate() {
                place.draw(cb, row, y, &grid(2, 2, 0, 2));
                place.draw(cr, row, y, &grid(2, 2, 1, 2));
            }
        }
        Fourcc::Yuy2 => {
            for pixels in out.chunks_exact_mut(4) {
                pixels.copy_from_slice(&[
                    BACKGROUND_LUMA,
                    BACKGROUND_CB,
                    BACKGROUND_LUMA,
                    BACKGROUND_CR,
                ]);
            }
            for (y, row) in out.chunks_mut(stride).enumerate() {
                place.draw(luma, row, y, &grid(1, 1, 0, 2));
                place.draw(cb, row, y, &grid(2, 1, 1, 4));
                place.draw(cr, row, y, &grid(2, 1, 3, 4));
            }
        }
    }
    true
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
mod tests {
    use super::super::formats::MEDIA_FORMATS;
    use super::*;

    fn filled(format: &MediaFormat) -> Vec<u8> {
        let mut out = vec![0u8; format.frame_len().unwrap()];
        assert!(fill(format, &mut out));
        out
    }

    /// The Y'CbCr of pixel (`x`, `y`) of `frame`.
    fn pixel(format: &MediaFormat, frame: &[u8], x: usize, y: usize) -> [u8; 3] {
        let (width, height) = (format.width as usize, format.height as usize);
        match format.fourcc {
            Fourcc::Nv12 => {
                let pair = width * height + y / 2 * width + x / 2 * 2;
                [frame[y * width + x], frame[pair], frame[pair + 1]]
            }
            Fourcc::Yuy2 => {
                let pair = y * width * 2 + x / 2 * 4;
                [
                    frame[y * width * 2 + x * 2],
                    frame[pair + 1],
                    frame[pair + 3],
                ]
            }
        }
    }

    #[test]
    fn every_format_shows_the_logo_and_the_name_in_the_middle() {
        const BACKGROUND: [u8; 3] = [BACKGROUND_LUMA, BACKGROUND_CB, BACKGROUND_CR];
        for format in &MEDIA_FORMATS {
            let frame = filled(format);
            let (width, height) = (format.width as usize, format.height as usize);
            for (x, y) in [
                (0, 0),
                (width - 1, 0),
                (0, height - 1),
                (width - 1, height - 1),
            ] {
                assert_eq!(pixel(format, &frame, x, y), BACKGROUND, "{format:?}");
            }
            // The logo's violet and, under it, the white letters.
            let across = |from: usize, to: usize| {
                (height * from / 1080..height * to / 1080)
                    .flat_map(|y| (width * 2 / 5..width * 3 / 5).map(move |x| (x, y)))
                    .map(|(x, y)| pixel(format, &frame, x, y))
                    .collect::<Vec<_>>()
            };
            let violet = |[_, cb, cr]: &[u8; 3]| *cb > 170 && *cr > 130;
            assert!(across(370, 602).iter().any(violet), "{format:?}: no logo");
            let letters = across(620, 700);
            assert!(!letters.iter().any(violet), "{format:?}");
            assert!(letters.iter().any(|[luma, ..]| *luma > 190), "{format:?}");
        }
    }

    #[test]
    fn a_frame_of_1080_lines_holds_the_drawing_as_it_is() {
        let format = MediaFormat::new(1920, 1080, Fourcc::Nv12, 30, 1);
        let frame = filled(&format);
        for y in 0..HEIGHT {
            let at = (370 + y) * 1920 + 760;
            assert_eq!(frame[at..at + WIDTH], DRAWING[y * WIDTH..][..WIDTH], "{y}");
        }
    }

    #[test]
    fn short_buffers_and_invalid_formats_are_refused() {
        let format = MediaFormat::new(64, 54, Fourcc::Nv12, 30, 1);
        let mut out = vec![7u8; 100];
        assert!(!fill(&format, &mut out));
        assert!(out.iter().all(|&b| b == 7));
        let odd = MediaFormat::new(63, 54, Fourcc::Nv12, 30, 1);
        assert!(!fill(&odd, &mut vec![0u8; 10_000]));
        // The smallest frame has no room for the drawing.
        assert!(fill(
            &MediaFormat::new(2, 2, Fourcc::Nv12, 30, 1),
            &mut [0; 6]
        ));
    }
}
