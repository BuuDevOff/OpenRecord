//! Y'CbCr 4:2:0 pictures to BGRA, for the pictures of video files
//! (ADR-0193).
//!
//! Decoders hand video pictures over as NV12: a plane of luma, then a
//! plane of interleaved Cb and Cr at half the width and half the height.
//! The scene inputs draw BGRA, so each picture is converted once, here,
//! with the coefficients the file names (BT.601 or BT.709) in limited or
//! full range. The arithmetic is integer, 16 fractional bits, rounded to
//! the nearest value and clamped.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::Arc;

/// Pictures of the reading thread whose memory is used again: the one shown,
/// the one waiting and the one being written. New memory for each picture
/// had the system clear 8 MB for every picture of a 1080p file.
const KEPT: usize = 3;

thread_local! {
    static PICTURES: RefCell<VecDeque<Arc<[u8]>>> = const { RefCell::new(VecDeque::new()) };
}

/// `bytes` bytes of opaque BGRA to be written over, in the memory the
/// picture then keeps. They are white, or an earlier picture that
/// [`keep`] was given and that nobody shows any more.
pub(crate) fn opaque(bytes: usize) -> Arc<[u8]> {
    PICTURES
        .with_borrow_mut(|pictures| {
            let free = pictures
                .iter_mut()
                .position(|picture| picture.len() == bytes && Arc::get_mut(picture).is_some())?;
            pictures.remove(free)
        })
        .unwrap_or_else(|| std::iter::repeat_n(u8::MAX, bytes).collect())
}

/// `picture`, whose memory is used again on this thread once nobody shows
/// it.
pub(crate) fn keep(picture: Arc<[u8]>) -> Arc<[u8]> {
    PICTURES.with_borrow_mut(|pictures| {
        if pictures.len() >= KEPT {
            pictures.pop_front();
        }
        pictures.push_back(Arc::clone(&picture));
    });
    picture
}

/// Lets go of the pictures of this thread, once its file is closed.
#[derive(Debug)]
pub(crate) struct LetGo;

impl Drop for LetGo {
    fn drop(&mut self) {
        let _ = PICTURES.try_with(|pictures| {
            if let Ok(mut pictures) = pictures.try_borrow_mut() {
                pictures.clear();
            }
        });
    }
}

/// Which coefficients turn Y'CbCr into R'G'B'.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum YuvMatrix {
    /// ITU-R BT.601 (standard definition).
    Bt601,
    /// ITU-R BT.709 (high definition).
    Bt709,
}

impl YuvMatrix {
    /// The matrix a picture of `height` rows most likely uses when its
    /// file does not say: BT.709 from 720 rows up, BT.601 below.
    #[must_use]
    pub(crate) const fn guess(height: u32) -> Self {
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
pub(crate) struct Nv12<'a> {
    /// The luma plane, `luma_pitch` bytes per row.
    pub(crate) luma: &'a [u8],
    /// Bytes from one luma row to the next.
    pub(crate) luma_pitch: usize,
    /// The interleaved Cb Cr plane, `chroma_pitch` bytes per row of two
    /// luma rows.
    pub(crate) chroma: &'a [u8],
    /// Bytes from one chroma row to the next.
    pub(crate) chroma_pitch: usize,
}

/// The part of a picture to convert, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Area {
    /// Left edge.
    pub(crate) x: u32,
    /// Top edge.
    pub(crate) y: u32,
    /// Width.
    pub(crate) width: u32,
    /// Height.
    pub(crate) height: u32,
}

/// Fixed-point coefficients, 16 fractional bits.
pub(crate) struct Coefficients {
    luma: i32,
    luma_offset: i32,
    red_cr: i32,
    green_cb: i32,
    green_cr: i32,
    blue_cb: i32,
}

impl Coefficients {
    #[allow(clippy::cast_possible_truncation)]
    pub(crate) fn new(matrix: YuvMatrix, full_range: bool) -> Self {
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

    /// What the Cb Cr pair of each pixel adds to its blue, green and red.
    pub(crate) fn tint(&self, first: usize, chroma: &[u8], tint: &mut Tint) {
        let pixels = tint.blue.iter_mut().zip(&mut tint.green);
        for (column, ((blue, green), red)) in pixels.zip(&mut tint.red).enumerate() {
            let at = ((first & 1) + column) & !1;
            let cb = i32::from(chroma[at]) - 128;
            let cr = i32::from(chroma[at + 1]) - 128;
            *blue = self.blue_cb * cb;
            *green = -self.green_cb * cb - self.green_cr * cr;
            *red = self.red_cr * cr;
        }
    }

    /// A row of BGRA `pixels` from its luma and what its colour adds.
    pub(crate) fn row(&self, pixels: &mut [u8], luma: &[u8], tint: &Tint) {
        #[cfg(target_arch = "x86_64")]
        if std::arch::is_x86_feature_detected!("avx2") {
            // SAFETY: this processor has AVX2, which is all it asks.
            unsafe { self.row_avx2(pixels, luma, tint) };
            return;
        }
        self.row_with(pixels, luma, tint);
    }

    /// [`Self::row_with`] compiled for AVX2: the same arithmetic on eight
    /// pixels at once.
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    fn row_avx2(&self, pixels: &mut [u8], luma: &[u8], tint: &Tint) {
        self.row_with(pixels, luma, tint);
    }

    // Compiled into both callers, for the instructions each may use.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    fn row_with(&self, pixels: &mut [u8], luma: &[u8], tint: &Tint) {
        // Plain slices walked together and pixels written whole, for the
        // compiler to convert several at once.
        let (pixels, _) = pixels.as_chunks_mut::<4>();
        let colours = tint.blue.iter().zip(&tint.green).zip(&tint.red);
        for ((pixel, &y), ((&blue, &green), &red)) in pixels.iter_mut().zip(luma).zip(colours) {
            // Rounded to the nearest, once for the three channels.
            let luma = (i32::from(y) - self.luma_offset) * self.luma + 32_768;
            let channel = |tint: i32| ((luma + tint) >> 16).clamp(0, 255).cast_unsigned();
            let packed = channel(blue) | channel(green) << 8 | channel(red) << 16 | 0xFF << 24;
            *pixel = packed.to_le_bytes();
        }
    }
}

/// What the colour of each pixel of a row adds to its channels, the same
/// for two rows.
pub(crate) struct Tint {
    blue: Vec<i32>,
    green: Vec<i32>,
    red: Vec<i32>,
}

impl Tint {
    /// Room for the pixels of a row of `width`.
    pub(crate) fn of_width(width: usize) -> Self {
        Self {
            blue: vec![0; width],
            green: vec![0; width],
            red: vec![0; width],
        }
    }
}

/// Convert `area` of `picture` to opaque BGRA rows, `area.width * 4`
/// bytes each, or `None` when the planes are too short for the area.
#[must_use]
pub(crate) fn nv12_to_bgra(
    picture: &Nv12<'_>,
    area: Area,
    matrix: YuvMatrix,
    full_range: bool,
) -> Option<Arc<[u8]>> {
    let coefficients = Coefficients::new(matrix, full_range);
    let width = area.width as usize;
    let mut pixels = opaque(width * area.height as usize * 4);
    let out = Arc::get_mut(&mut pixels)?;
    let mut tint = Tint::of_width(width);
    let mut tinted = None;
    let first = area.x as usize;
    let rows = out.chunks_exact_mut((width * 4).max(1));
    for (row, pixels) in (area.y as usize..).zip(rows) {
        let luma_start = row * picture.luma_pitch + area.x as usize;
        let luma = picture.luma.get(luma_start..luma_start + width)?;
        if tinted != Some(row / 2) {
            let chroma_row = (row / 2) * picture.chroma_pitch;
            let chroma = picture
                .chroma
                .get(chroma_row + (first & !1)..chroma_row + (first + width).next_multiple_of(2))?;
            coefficients.tint(first, chroma, &mut tint);
            tinted = Some(row / 2);
        }
        coefficients.row(pixels, luma, &tint);
    }
    Some(keep(pixels))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_written_over_only_once_nobody_shows_it() {
        let _end = LetGo;
        let shown = keep(opaque(8));
        let at = shown.as_ptr();
        let next = keep(opaque(8));
        assert_ne!(next.as_ptr(), at);
        drop(shown);
        assert_eq!(opaque(8).as_ptr(), at, "its memory is used again");
        assert_eq!(opaque(4)[..], [u8::MAX; 4], "another size is new");
    }

    #[test]
    fn a_closed_file_keeps_no_picture() {
        let end = LetGo;
        let picture = keep(opaque(8));
        assert_eq!(Arc::strong_count(&picture), 2);
        drop(end);
        assert_eq!(Arc::strong_count(&picture), 1);
    }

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
    #[ignore = "measures the conversion of a 1080p picture"]
    fn a_1080p_picture_takes() {
        let (width, height) = (1920_usize, 1080_usize);
        let luma: Vec<u8> = (0..width * height).map(|at| at.to_le_bytes()[0]).collect();
        let chroma: Vec<u8> = (0..width * height / 2)
            .map(|at| at.to_le_bytes()[0])
            .collect();
        let picture = Nv12 {
            luma: &luma,
            luma_pitch: width,
            chroma: &chroma,
            chroma_pitch: width,
        };
        let area = Area {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        };
        for (memory, kept) in [("new", false), ("kept", true)] {
            let _end = LetGo;
            let begun = std::time::Instant::now();
            for _ in 0..200 {
                std::hint::black_box(nv12_to_bgra(
                    std::hint::black_box(&picture),
                    area,
                    YuvMatrix::Bt709,
                    false,
                ));
                if !kept {
                    drop(LetGo);
                }
            }
            println!("{memory} memory: {:?} a picture", begun.elapsed() / 200);
        }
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
