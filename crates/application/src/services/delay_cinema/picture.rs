//! A decoded picture as the converters of the app read one (`TASK.md`
//! 17.7d, ADR-0301): decoders give NV12, and the compositors that feed an
//! encoder read BGRA.

use std::sync::Arc;

use openrecord_media_core::{ColorRange, ColorSpace, MatrixCoefficients, PixelFormat, VideoFrame};

/// The inverse of a Y'CbCr matrix, in 65536ths.
#[derive(Debug, Clone, Copy)]
struct Inverse {
    luma_offset: i32,
    luma: i32,
    red_cr: i32,
    green_cb: i32,
    green_cr: i32,
    blue_cb: i32,
}

impl Inverse {
    /// The matrix of `space`; BT.709 for one with no matrix of its own.
    fn of(space: ColorSpace) -> Self {
        // Kr and Kb of each standard, as the scaled sums they give.
        let (kr, kb) = match space.matrix {
            MatrixCoefficients::Bt601 => (0.299, 0.114),
            MatrixCoefficients::Bt2020Ncl => (0.2627, 0.0593),
            MatrixCoefficients::Bt709 | MatrixCoefficients::Identity => (0.2126, 0.0722),
        };
        let (offset, luma, chroma) = match space.range {
            ColorRange::Limited => (16, 255.0 / 219.0, 255.0 / 224.0),
            ColorRange::Full => (0, 1.0, 1.0),
        };
        let kg = 1.0 - kr - kb;
        #[allow(clippy::cast_possible_truncation)] // at most 2.2 in 65536ths
        let fixed = |value: f64| (value * 65_536.0).round() as i32;
        Self {
            luma_offset: offset,
            luma: fixed(luma),
            red_cr: fixed(2.0 * (1.0 - kr) * chroma),
            green_cb: fixed(2.0 * (1.0 - kb) * kb / kg * chroma),
            green_cr: fixed(2.0 * (1.0 - kr) * kr / kg * chroma),
            blue_cb: fixed(2.0 * (1.0 - kb) * chroma),
        }
    }

    fn bgra(self, y: u8, cb: u8, cr: u8) -> [u8; 4] {
        let y = (i32::from(y) - self.luma_offset) * self.luma + 32_768;
        let (cb, cr) = (i32::from(cb) - 128, i32::from(cr) - 128);
        let channel = |value: i32| u8::try_from((value >> 16).clamp(0, 255)).unwrap_or(u8::MAX);
        [
            channel(y + self.blue_cb * cb),
            channel(y - self.green_cb * cb - self.green_cr * cr),
            channel(y + self.red_cr * cr),
            u8::MAX,
        ]
    }
}

/// `frame` in BGRA when it is NV12 in CPU memory; as it is otherwise.
#[must_use]
pub fn to_bgra(frame: &VideoFrame) -> VideoFrame {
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
    if pitch < w || data.len() < pitch * (h + h.div_ceil(2)) {
        return frame.clone();
    }
    let inverse = Inverse::of(*color_space);
    let mut bgra = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let luma = &data[y * pitch..y * pitch + w];
        let chroma = &data[(h + y / 2) * pitch..];
        for (x, luma) in luma.iter().enumerate() {
            let at = x & !1;
            bgra.extend_from_slice(&inverse.bgra(*luma, chroma[at], chroma[at + 1]));
        }
    }
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: *width,
        height: *height,
        stride: *width * 4,
        data: Arc::from(bgra),
        color_space: ColorSpace {
            matrix: MatrixCoefficients::Identity,
            range: ColorRange::Full,
            ..*color_space
        },
        pts: *pts,
    }
}

#[cfg(test)]
mod tests {
    use openrecord_media_core::Timestamp;

    use super::*;

    fn one(space: ColorSpace, y: u8, cb: u8, cr: u8) -> [u8; 4] {
        // Two by two pixels in rows of four bytes.
        let data = vec![y, y, 9, 9, y, y, 9, 9, cb, cr, 9, 9];
        let frame = to_bgra(&VideoFrame::Cpu {
            format: PixelFormat::Nv12,
            width: 2,
            height: 2,
            stride: 4,
            data: Arc::from(data),
            color_space: space,
            pts: Timestamp::new(3, 30),
        });
        assert_eq!((frame.size(), frame.format()), ((2, 2), PixelFormat::Bgra8));
        assert_eq!(frame.pts(), Timestamp::new(3, 30));
        let VideoFrame::Cpu { data, .. } = &frame else {
            panic!("a CPU frame")
        };
        assert_eq!(data[..4], data[12..16], "every pixel alike");
        data[..4].try_into().unwrap()
    }

    #[test]
    fn the_primaries_come_back_from_their_codes() {
        let near = |got: [u8; 4], bgr: [u8; 3]| {
            assert_eq!(got[3], 255);
            for (got, wanted) in got.iter().zip(bgr) {
                assert!(got.abs_diff(wanted) <= 2, "{got} for {wanted}");
            }
        };
        // BT.709 in limited range, from the standard's 8-bit codes.
        let hd = ColorSpace::BT709_SDR;
        near(one(hd, 16, 128, 128), [0, 0, 0]);
        near(one(hd, 235, 128, 128), [255, 255, 255]);
        near(one(hd, 63, 102, 240), [0, 0, 255]);
        near(one(hd, 173, 42, 26), [0, 255, 0]);
        near(one(hd, 32, 240, 118), [255, 0, 0]);
        // BT.601 and full range.
        let sd = ColorSpace {
            matrix: MatrixCoefficients::Bt601,
            ..hd
        };
        near(one(sd, 81, 90, 240), [0, 0, 255]);
        let full = ColorSpace {
            range: ColorRange::Full,
            ..hd
        };
        near(one(full, 128, 128, 128), [128, 128, 128]);
        near(one(full, 54, 99, 255), [0, 0, 254]);
    }

    #[test]
    fn a_picture_in_another_format_is_left_alone() {
        let frame = VideoFrame::Cpu {
            format: PixelFormat::I420,
            width: 2,
            height: 2,
            stride: 2,
            data: Arc::from(vec![5_u8; 6]),
            color_space: ColorSpace::BT709_SDR,
            pts: Timestamp::new(0, 30),
        };
        assert_eq!(to_bgra(&frame).format(), PixelFormat::I420);
    }
}
