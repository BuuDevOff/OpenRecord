//! The REPLAY sign on a replayed picture (`TASK.md` 17.7a, ADR-0301).
//!
//! Viewers of a replay must be able to tell it from the live game. The sign
//! is drawn in the top left corner of the decoded picture: light letters on
//! a darkened box, sized by the picture's height. The word is the one
//! broadcasts show in every language. The letters are a bitmap of this
//! file, so no font is loaded and every system draws the same sign.

use std::sync::Arc;

use openrecord_media_core::{PixelFormat, VideoFrame};

/// Rows of a letter.
const ROWS: usize = 7;
/// Columns of a letter; one more parts it from the next.
const COLUMNS: usize = 5;

/// The letters of REPLAY, one bit per column, the leftmost highest.
const WORD: [[u8; ROWS]; 6] = [
    [
        0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001,
    ], // R
    [
        0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111,
    ], // E
    [
        0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000,
    ], // P
    [
        0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111,
    ], // L
    [
        0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
    ], // A
    [
        0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100,
    ], // Y
];

/// Columns of the word, without the gap after its last letter.
const WORD_COLUMNS: usize = WORD.len() * (COLUMNS + 1) - 1;
/// Units between the word and the edge of its box.
const PADDING: usize = 2;

/// Luma of the letters.
pub const LETTER_LUMA: u8 = 235;

/// Where the sign lies in a picture of `width` by `height`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sign {
    /// Pixels of one unit of the letters.
    pub unit: usize,
    /// Left edge of the box.
    pub left: usize,
    /// Top edge of the box.
    pub top: usize,
    /// Width of the box.
    pub width: usize,
    /// Height of the box.
    pub height: usize,
}

impl Sign {
    /// The sign of a picture of `width` by `height`; `None` in one too
    /// small to hold it.
    #[must_use]
    pub fn of(width: usize, height: usize) -> Option<Self> {
        let unit = (height / 200).max(1);
        // Even edges: 4:2:0 chroma covers two pixels.
        let sign = Self {
            unit,
            left: (width / 32) & !1,
            top: (height / 18) & !1,
            width: (WORD_COLUMNS + 2 * PADDING) * unit,
            height: (ROWS + 2 * PADDING) * unit,
        };
        (sign.left + sign.width <= width && sign.top + sign.height <= height).then_some(sign)
    }

    /// Whether `(x, y)` lies in the box.
    #[must_use]
    pub fn covers(&self, x: usize, y: usize) -> bool {
        (self.left..self.left + self.width).contains(&x)
            && (self.top..self.top + self.height).contains(&y)
    }

    /// Whether `(x, y)` lies on a letter.
    #[must_use]
    pub fn on_letter(&self, x: usize, y: usize) -> bool {
        if !self.covers(x, y) {
            return false;
        }
        let column = ((x - self.left) / self.unit).checked_sub(PADDING);
        let row = ((y - self.top) / self.unit).checked_sub(PADDING);
        let (Some(column), Some(row)) = (column, row) else {
            return false;
        };
        let (letter, within) = (column / (COLUMNS + 1), column % (COLUMNS + 1));
        within < COLUMNS
            && WORD
                .get(letter)
                .and_then(|rows| rows.get(row))
                .is_some_and(|bits| bits >> (COLUMNS - 1 - within) & 1 == 1)
    }
}

/// `frame` with the REPLAY sign drawn on it. A frame that is not NV12 in
/// CPU memory, or too small for the sign, comes back as it is.
#[must_use]
pub fn draw(frame: &VideoFrame) -> VideoFrame {
    let VideoFrame::Cpu {
        format: PixelFormat::Nv12,
        width,
        height,
        stride,
        data,
        color_space,
        pts,
    } = frame
    else {
        return frame.clone();
    };
    let (w, h, pitch) = (*width as usize, *height as usize, *stride as usize);
    let Some(sign) = Sign::of(w, h).filter(|_| data.len() >= pitch * (h + h / 2)) else {
        return frame.clone();
    };
    let mut drawn = data.to_vec();
    for y in sign.top..sign.top + sign.height {
        for x in sign.left..sign.left + sign.width {
            let luma = &mut drawn[y * pitch + x];
            *luma = if sign.on_letter(x, y) {
                LETTER_LUMA
            } else {
                // The picture shows through at a quarter of its light.
                16 + luma.saturating_sub(16) / 4
            };
        }
    }
    let below = sign.top + sign.height;
    for y in sign.top / 2..below / 2 {
        let start = (h + y) * pitch + sign.left;
        drawn[start..start + (sign.width & !1)].fill(128);
    }
    VideoFrame::Cpu {
        format: PixelFormat::Nv12,
        width: *width,
        height: *height,
        stride: *stride,
        data: Arc::from(drawn),
        color_space: *color_space,
        pts: *pts,
    }
}

#[cfg(test)]
mod tests {
    use openrecord_media_core::{ColorSpace, Timestamp};

    use super::*;

    fn nv12(width: u32, height: u32, stride: u32, luma: u8) -> VideoFrame {
        VideoFrame::Cpu {
            format: PixelFormat::Nv12,
            width,
            height,
            stride,
            data: Arc::from(vec![luma; (stride * (height + height / 2)) as usize]),
            color_space: ColorSpace::BT709_SDR,
            pts: Timestamp::new(7, 30),
        }
    }

    fn data(frame: &VideoFrame) -> &[u8] {
        let VideoFrame::Cpu { data, .. } = frame else {
            panic!("a CPU frame")
        };
        data
    }

    #[test]
    fn the_sign_reads_replay_in_a_dark_box_and_leaves_the_rest_alone() {
        let (width, height, stride) = (640_u32, 360_u32, 672_u32);
        let before = nv12(width, height, stride, 200);
        let after = draw(&before);
        assert_eq!(after.size(), (width, height));
        assert_eq!(after.pts(), before.pts());
        let sign = Sign::of(640, 360).unwrap();
        let mut letters = 0;
        for y in 0..360 {
            for x in 0..672 {
                let luma = data(&after)[y * 672 + x];
                if sign.on_letter(x, y) {
                    letters += 1;
                    assert_eq!(luma, LETTER_LUMA);
                } else if sign.covers(x, y) {
                    assert_eq!(luma, 16 + 184 / 4);
                } else {
                    assert_eq!(luma, 200, "at {x},{y}");
                }
            }
        }
        // The bits of the six letters, one pixel each at this height.
        let bits: u32 = WORD.iter().flatten().map(|row| row.count_ones()).sum();
        assert_eq!(letters, bits);
        // Grey under the sign, the picture's own colour elsewhere.
        let chroma = &data(&after)[(360 + sign.top / 2) * 672..];
        assert_eq!(chroma[sign.left], 128);
        assert_eq!(chroma[sign.left - 1], 200);
    }

    #[test]
    fn the_sign_grows_with_the_picture_and_stays_inside_it() {
        let hd = Sign::of(1_920, 1_080).unwrap();
        assert_eq!(hd.unit, 5);
        assert_eq!((hd.width, hd.height), (39 * 5, 11 * 5));
        for (width, height) in [(160, 90), (608, 1_080), (1_080, 1_920), (3_840, 2_160)] {
            let sign = Sign::of(width, height).unwrap();
            assert!(sign.left + sign.width <= width && sign.top + sign.height <= height);
        }
        assert_eq!(Sign::of(32, 32), None);
    }

    #[test]
    fn a_picture_it_cannot_draw_on_comes_back_as_it_is() {
        let small = nv12(32, 32, 32, 90);
        assert_eq!(data(&draw(&small)), data(&small));
        let bgra = VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width: 640,
            height: 360,
            stride: 2_560,
            data: Arc::from(vec![9_u8; 2_560 * 360]),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::new(0, 30),
        };
        assert_eq!(data(&draw(&bgra)), data(&bgra));
    }
}
