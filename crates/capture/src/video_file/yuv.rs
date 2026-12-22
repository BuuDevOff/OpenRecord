//! Y'CbCr 4:2:0 pictures to BGRA, for the pictures of video files
//! (ADR-0193).
//!
//! Decoders hand video pictures over as NV12: a plane of luma, then a
//! plane of interleaved Cb and Cr at half the width and half the height.
//! The scene inputs draw BGRA, so each picture is converted once, here,
//! with the coefficients the file names (BT.601 or BT.709) in limited or
//! full range. The arithmetic is integer, 16 fractional bits, rounded to
//! the nearest value and clamped.

/// Which coefficients turn Y'CbCr into R'G'B'.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum YuvMatrix {
    /// ITU-R BT.601 (standard definition).
    Bt601,
    /// ITU-R BT.709 (high definition).
    Bt709,
}

impl YuvMatrix {
    /// The matrix a picture of `height` rows most likely uses when its
    /// file does not say: BT.709 from 720 rows up, BT.601 below.
    #[must_use]
    pub(super) const fn guess(height: u32) -> Self {
        if height >= 720 {
            Self::Bt709
        } else {
            Self::Bt601
        }
    }

    const fn weights(self) -> (f64, f64) {
        match self {
            Self::Bt601 => (0.299, 0.114),
            Self::Bt709 => (0.2126, 0.0722),
        }
    }
}

/// An NV12 picture in memory.
#[derive(Debug, Clone, Copy)]
pub(super) struct Nv12<'a> {
    /// The luma plane, `luma_pitch` bytes per row.
    pub(super) luma: &'a [u8],
    /// Bytes from one luma row to the next.
    pub(super) luma_pitch: usize,
    /// The interleaved Cb Cr plane, `chroma_pitch` bytes per row of two
    /// luma rows.
    pub(super) chroma: &'a [u8],
    /// Bytes from one chroma row to the next.
    pub(super) chroma_pitch: usize,
}

/// The part of a picture to convert, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Area {
    /// Left edge.
    pub(super) x: u32,
    /// Top edge.
    pub(super) y: u32,
    /// Width.
    pub(super) width: u32,
    /// Height.
    pub(super) height: u32,
}

/// Fixed-point coefficients, 16 fractional bits.
struct Coefficients {
    luma: i32,
    luma_offset: i32,
    red_cr: i32,
    green_cb: i32,
    green_cr: i32,
    blue_cb: i32,
}

impl Coefficients {
    #[allow(clippy::cast_possible_truncation)]
    fn new(matrix: YuvMatrix, full_range: bool) -> Self {
        let (kr, kb) = matrix.weights();
        let kg = 1.0 - kr - kb;
        let (luma_scale, chroma_scale, luma_offset) = if full_range {
            (1.0, 1.0, 0)
        } else {
            (255.0 / 219.0, 255.0 / 224.0, 16)
        };
        let fixed = |value: f64| (value * 65_536.0).round() as i32;
        Self {
            luma: fixed(luma_scale),
            luma_offset,
            red_cr: fixed(chroma_scale * 2.0 * (1.0 - kr)),
            green_cb: fixed(chroma_scale * 2.0 * (1.0 - kb) * kb / kg),
            green_cr: fixed(chroma_scale * 2.0 * (1.0 - kr) * kr / kg),
            blue_cb: fixed(chroma_scale * 2.0 * (1.0 - kb)),
        }
    }

    fn bgra(&self, y: u8, cb: u8, cr: u8) -> [u8; 4] {
        let luma = (i32::from(y) - self.luma_offset) * self.luma;
        let cb = i32::from(cb) - 128;
        let cr = i32::from(cr) - 128;
        let channel = |value: i32| {
            let rounded = (value + 32_768) >> 16;
            u8::try_from(rounded.clamp(0, 255)).unwrap_or(u8::MAX)
        };
        [
            channel(luma + self.blue_cb * cb),
            channel(luma - self.green_cb * cb - self.green_cr * cr),
            channel(luma + self.red_cr * cr),
            u8::MAX,
        ]
    }
}

/// Convert `area` of `picture` to opaque BGRA rows, `area.width * 4`
/// bytes each, or `None` when the planes are too short for the area.
#[must_use]
pub(super) fn nv12_to_bgra(
    picture: &Nv12<'_>,
    area: Area,
    matrix: YuvMatrix,
    full_range: bool,
) -> Option<Vec<u8>> {
    let coefficients = Coefficients::new(matrix, full_range);
    let width = area.width as usize;
    let mut out = Vec::with_capacity(width * area.height as usize * 4);
    for row in area.y..area.y + area.height {
        let row = row as usize;
        let luma_start = row * picture.luma_pitch + area.x as usize;
        let luma = picture.luma.get(luma_start..luma_start + width)?;
        let chroma_row = (row / 2) * picture.chroma_pitch;
        for (column, &y) in luma.iter().enumerate() {
            // The Cb Cr pair this pixel shares with its even or odd
            // neighbour.
            let pair = chroma_row + ((area.x as usize + column) & !1);
            let chroma = picture.chroma.get(pair..pair + 2)?;
            out.extend_from_slice(&coefficients.bgra(y, chroma[0], chroma[1]));
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One pixel's BGRA from one Y'CbCr triple.
    fn one(y: u8, cb: u8, cr: u8, matrix: YuvMatrix, full_range: bool) -> [u8; 4] {
        let luma = [y, y, y, y];
        let chroma = [cb, cr];
        let picture = Nv12 {
            luma: &luma,
            luma_pitch: 2,
            chroma: &chroma,
            chroma_pitch: 2,
        };
        let area = Area {
            x: 0,
            y: 0,
            width: 1,
            height: 1,
        };
        let out = nv12_to_bgra(&picture, area, matrix, full_range).unwrap();
        [out[0], out[1], out[2], out[3]]
    }

    fn close(got: [u8; 4], want: [u8; 4]) -> bool {
        got.iter()
            .zip(want)
            .all(|(&got, want)| got.abs_diff(want) <= 1)
    }

    #[test]
    fn limited_range_black_and_white_are_exact() {
        for matrix in [YuvMatrix::Bt601, YuvMatrix::Bt709] {
            assert_eq!(one(16, 128, 128, matrix, false), [0, 0, 0, 255]);
            assert_eq!(one(235, 128, 128, matrix, false), [255, 255, 255, 255]);
            assert_eq!(one(0, 128, 128, matrix, true), [0, 0, 0, 255]);
            assert_eq!(one(255, 128, 128, matrix, true), [255, 255, 255, 255]);
        }
    }

    #[test]
    fn primaries_come_back_within_one_code() {
        // Limited-range Y'CbCr of pure red, green and blue, from the
        // forward equations of each matrix.
        let bt709 = [
            ((63, 102, 240), [0, 0, 255, 255]),
            ((173, 42, 26), [0, 255, 0, 255]),
            ((32, 240, 118), [255, 0, 0, 255]),
        ];
        for ((y, cb, cr), bgra) in bt709 {
            let got = one(y, cb, cr, YuvMatrix::Bt709, false);
            assert!(close(got, bgra), "BT.709 {got:?} for {bgra:?}");
        }
        let bt601 = [
            ((81, 90, 240), [0, 0, 255, 255]),
            ((145, 54, 34), [0, 255, 0, 255]),
            ((41, 240, 110), [255, 0, 0, 255]),
        ];
        for ((y, cb, cr), bgra) in bt601 {
            let got = one(y, cb, cr, YuvMatrix::Bt601, false);
            assert!(close(got, bgra), "BT.601 {got:?} for {bgra:?}");
        }
    }

    #[test]
    fn an_area_reads_its_own_rows_and_shared_chroma() {
        // 4 x 2 luma with a pitch of 6; chroma 2 pairs with a pitch of 6.
        let luma = [16, 235, 16, 235, 0, 0, 235, 16, 235, 16, 0, 0];
        let chroma = [128, 128, 128, 128, 0, 0];
        let picture = Nv12 {
            luma: &luma,
            luma_pitch: 6,
            chroma: &chroma,
            chroma_pitch: 6,
        };
        let area = Area {
            x: 1,
            y: 1,
            width: 3,
            height: 1,
        };
        let out = nv12_to_bgra(&picture, area, YuvMatrix::Bt601, false).unwrap();
        assert_eq!(out.len(), 12);
        assert_eq!(&out[0..4], &[0, 0, 0, 255]);
        assert_eq!(&out[4..8], &[255, 255, 255, 255]);
        assert_eq!(&out[8..12], &[0, 0, 0, 255]);
    }

    #[test]
    fn planes_too_short_for_the_area_are_refused() {
        let luma = [16; 4];
        let chroma = [128; 2];
        let picture = Nv12 {
            luma: &luma,
            luma_pitch: 2,
            chroma: &chroma,
            chroma_pitch: 2,
        };
        let area = Area {
            x: 0,
            y: 0,
            width: 2,
            height: 3,
        };
        assert_eq!(nv12_to_bgra(&picture, area, YuvMatrix::Bt709, false), None);
    }

    #[test]
    fn the_guess_follows_the_height() {
        assert_eq!(YuvMatrix::guess(480), YuvMatrix::Bt601);
        assert_eq!(YuvMatrix::guess(720), YuvMatrix::Bt709);
        assert_eq!(YuvMatrix::guess(2160), YuvMatrix::Bt709);
    }
}
