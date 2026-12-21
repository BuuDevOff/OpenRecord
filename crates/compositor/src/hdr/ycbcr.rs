//! Y'CbCr matrices and quantization of limited and full range, at any bit
//! depth from 8 to 16 (ADR-0105).
//!
//! Quantization follows the digital representation of ITU-R BT.2100:
//!
//! - Limited ("narrow", "video") range: `Y = round((219 · Y' + 16) · 2^(n−8))`,
//!   `C = round((224 · C' + 128) · 2^(n−8))`; 10-bit black is 64, white 940,
//!   chroma 64..=960 around 512.
//! - Full range: `Y = round((2^n − 1) · Y')`,
//!   `C = round((2^n − 1) · C' + 2^(n−1))`; 10-bit luma 0..=1023, chroma
//!   1..=1023 around 512.
//!
//! Codes are clamped to `0..=2^n − 1`.

use openrecord_media_core::{ColorRange, MatrixCoefficients};

/// The non-constant-luminance matrix of `Kr`, `Kb` (`Kg = 1 − Kr − Kb`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct YcbcrMatrix {
    /// Red weight of luma.
    pub kr: f64,
    /// Blue weight of luma.
    pub kb: f64,
}

impl YcbcrMatrix {
    /// BT.709: Kr 0.2126, Kb 0.0722.
    pub const BT709: Self = Self {
        kr: 0.2126,
        kb: 0.0722,
    };
    /// BT.601: Kr 0.299, Kb 0.114.
    pub const BT601: Self = Self {
        kr: 0.299,
        kb: 0.114,
    };
    /// BT.2020 and BT.2100 non-constant luminance: Kr 0.2627, Kb 0.0593.
    pub const BT2020_NCL: Self = Self {
        kr: 0.2627,
        kb: 0.0593,
    };

    /// The matrix of `coefficients`, or `None` for the identity (RGB),
    /// which has no Y'CbCr form.
    #[must_use]
    pub fn of(coefficients: MatrixCoefficients) -> Option<Self> {
        match coefficients {
            MatrixCoefficients::Bt709 => Some(Self::BT709),
            MatrixCoefficients::Bt601 => Some(Self::BT601),
            MatrixCoefficients::Bt2020Ncl => Some(Self::BT2020_NCL),
            MatrixCoefficients::Identity => None,
        }
    }

    /// Green weight of luma.
    #[must_use]
    pub fn kg(&self) -> f64 {
        1.0 - self.kr - self.kb
    }

    /// `[Y', Cb, Cr]` of `R'G'B'`: `Y'` in `0..=1`, chroma in
    /// `−0.5..=0.5` for inputs in `0..=1`.
    #[must_use]
    pub fn encode(&self, [r, g, b]: [f64; 3]) -> [f64; 3] {
        let y = self.kr * r + self.kg() * g + self.kb * b;
        [
            y,
            (b - y) / (2.0 * (1.0 - self.kb)),
            (r - y) / (2.0 * (1.0 - self.kr)),
        ]
    }

    /// `R'G'B'` of `[Y', Cb, Cr]`, unclamped.
    #[must_use]
    pub fn decode(&self, [y, cb, cr]: [f64; 3]) -> [f64; 3] {
        let r = y + 2.0 * (1.0 - self.kr) * cr;
        let b = y + 2.0 * (1.0 - self.kb) * cb;
        let g = (y - self.kr * r - self.kb * b) / self.kg();
        [r, g, b]
    }
}

/// Integer codes of one bit depth and range.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quantizer {
    /// Code of `Y' = 0`.
    pub luma_offset: f64,
    /// Codes from `Y' = 0` to `Y' = 1`.
    pub luma_scale: f64,
    /// Code of `C' = 0`.
    pub chroma_offset: f64,
    /// Codes from `C' = −0.5` to `C' = 0.5`.
    pub chroma_scale: f64,
    /// Largest code, `2^bits − 1`.
    pub max_code: f64,
}

impl Quantizer {
    /// Codes of `bits` (clamped to `8..=16`) in `range`.
    #[must_use]
    pub fn new(bits: u32, range: ColorRange) -> Self {
        let bits = bits.clamp(8, 16);
        let step = f64::from(1_u32 << (bits - 8));
        let max_code = f64::from((1_u32 << bits) - 1);
        let half = f64::from(1_u32 << (bits - 1));
        match range {
            ColorRange::Limited => Self {
                luma_offset: 16.0 * step,
                luma_scale: 219.0 * step,
                chroma_offset: 128.0 * step,
                chroma_scale: 224.0 * step,
                max_code,
            },
            ColorRange::Full => Self {
                luma_offset: 0.0,
                luma_scale: max_code,
                chroma_offset: half,
                chroma_scale: max_code,
                max_code,
            },
        }
    }

    /// Code of luma `y`.
    #[must_use]
    pub fn luma(&self, y: f64) -> u16 {
        self.code(self.luma_offset + self.luma_scale * y)
    }

    /// Code of chroma `c`.
    #[must_use]
    pub fn chroma(&self, c: f64) -> u16 {
        self.code(self.chroma_offset + self.chroma_scale * c)
    }

    /// `Y'` of luma code `code`, unclamped.
    #[must_use]
    pub fn luma_value(&self, code: u16) -> f64 {
        (f64::from(code) - self.luma_offset) / self.luma_scale
    }

    /// `C'` of chroma code `code`, unclamped.
    #[must_use]
    pub fn chroma_value(&self, code: u16) -> f64 {
        (f64::from(code) - self.chroma_offset) / self.chroma_scale
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // clamped to 0..=65535
    fn code(&self, value: f64) -> u16 {
        (value + 0.5).floor().clamp(0.0, self.max_code) as u16
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limited_range_codes_follow_bt2100() {
        let ten = Quantizer::new(10, ColorRange::Limited);
        assert_eq!(ten.luma(0.0), 64);
        assert_eq!(ten.luma(1.0), 940);
        assert_eq!(ten.chroma(0.0), 512);
        assert_eq!(ten.chroma(-0.5), 64);
        assert_eq!(ten.chroma(0.5), 960);
        let eight = Quantizer::new(8, ColorRange::Limited);
        assert_eq!((eight.luma(0.0), eight.luma(1.0)), (16, 235));
        assert_eq!((eight.chroma(-0.5), eight.chroma(0.5)), (16, 240));
        // Overshoot is kept up to the largest code.
        assert_eq!(ten.luma(1.05), 984);
        assert_eq!(ten.luma(2.0), 1023);
        assert_eq!(ten.luma(-1.0), 0);
    }

    #[test]
    fn full_range_codes_follow_bt2100() {
        let ten = Quantizer::new(10, ColorRange::Full);
        assert_eq!((ten.luma(0.0), ten.luma(1.0)), (0, 1023));
        assert_eq!(ten.chroma(0.0), 512);
        assert_eq!(ten.chroma(-0.5), 1);
        assert_eq!(ten.chroma(0.5), 1023);
        let eight = Quantizer::new(8, ColorRange::Full);
        assert_eq!((eight.luma(0.0), eight.luma(1.0)), (0, 255));
        assert_eq!(eight.chroma(0.0), 128);
    }

    #[test]
    fn codes_round_trip_through_values() {
        for range in [ColorRange::Limited, ColorRange::Full] {
            for bits in [8, 10, 12] {
                let q = Quantizer::new(bits, range);
                for code in 0..=u16::try_from((1_u32 << bits) - 1).unwrap() {
                    assert_eq!(q.luma(q.luma_value(code)), code);
                    assert_eq!(q.chroma(q.chroma_value(code)), code);
                }
            }
        }
    }

    #[test]
    fn matrices_keep_grays_neutral_and_invert() {
        for matrix in [
            YcbcrMatrix::BT709,
            YcbcrMatrix::BT601,
            YcbcrMatrix::BT2020_NCL,
        ] {
            let [y, cb, cr] = matrix.encode([0.4; 3]);
            assert!((y - 0.4).abs() < 1e-15 && cb.abs() < 1e-15 && cr.abs() < 1e-15);
            // Pure blue and red reach the chroma extremes.
            assert!((matrix.encode([0.0, 0.0, 1.0])[1] - 0.5).abs() < 1e-15);
            assert!((matrix.encode([1.0, 0.0, 0.0])[2] - 0.5).abs() < 1e-15);
            for rgb in [[0.1, 0.7, 0.3], [1.0, 0.0, 0.5], [0.0, 1.0, 1.0]] {
                let back = matrix.decode(matrix.encode(rgb));
                for (a, b) in back.iter().zip(rgb) {
                    assert!((a - b).abs() < 1e-12, "{back:?} != {rgb:?}");
                }
            }
        }
        assert_eq!(YcbcrMatrix::of(MatrixCoefficients::Identity), None);
        assert_eq!(
            YcbcrMatrix::of(MatrixCoefficients::Bt2020Ncl),
            Some(YcbcrMatrix::BT2020_NCL)
        );
    }
}
