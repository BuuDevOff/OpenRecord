//! Color description of video streams (ITU-T H.273 / ISO/IEC 23091-2).

/// Color primaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ColorPrimaries {
    /// BT.709, sRGB primaries.
    Bt709,
    /// BT.601 NTSC 525 lines.
    Bt601Ntsc,
    /// BT.601 PAL 625 lines.
    Bt601Pal,
    /// BT.2020 ultra-high-definition.
    Bt2020,
    /// DCI-P3 D65.
    DisplayP3,
}

/// Transfer function (opto-electronic transfer function family).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TransferFunction {
    /// BT.709 curve, applied to SDR video.
    Bt709,
    /// IEC 61966-2-1 sRGB curve, used by desktop and window content.
    Srgb,
    /// SMPTE ST 2084 Perceptual Quantizer, used by HDR10.
    SmpteSt2084,
    /// Hybrid Log-Gamma (BT.2100 HLG).
    HlgBt2100,
    /// Linear light (floating-point workflows).
    Linear,
}

/// Matrix coefficients mapping R'G'B' to Y'CbCr.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MatrixCoefficients {
    /// BT.709 non-constant luminance.
    Bt709,
    /// BT.601.
    Bt601,
    /// BT.2020 non-constant luminance.
    Bt2020Ncl,
    /// Identity (RGB).
    Identity,
}

/// Quantization range for Y'CbCr formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ColorRange {
    /// Limited / "video" range (16..=235 for 8-bit).
    Limited,
    /// Full / "PC" range (0..=255 for 8-bit).
    Full,
}

impl ColorPrimaries {
    /// Code point in ITU-T H.273 (`ColourPrimaries`).
    #[must_use]
    pub const fn h273_code(self) -> u8 {
        match self {
            Self::Bt709 => 1,
            Self::Bt601Pal => 5,
            Self::Bt601Ntsc => 6,
            Self::Bt2020 => 9,
            Self::DisplayP3 => 12,
        }
    }

    /// CIE 1931 chromaticities `(x, y)` of red, green, blue and the white
    /// point. Every primaries set here uses D65 white.
    #[must_use]
    pub const fn chromaticities(self) -> [[f64; 2]; 4] {
        const D65: [f64; 2] = [0.3127, 0.3290];
        match self {
            // ITU-R BT.709.
            Self::Bt709 => [[0.64, 0.33], [0.30, 0.60], [0.15, 0.06], D65],
            // SMPTE 170M (BT.601 525 lines).
            Self::Bt601Ntsc => [[0.630, 0.340], [0.310, 0.595], [0.155, 0.070], D65],
            // EBU Tech 3213 (BT.601 625 lines).
            Self::Bt601Pal => [[0.64, 0.33], [0.29, 0.60], [0.15, 0.06], D65],
            // ITU-R BT.2020.
            Self::Bt2020 => [[0.708, 0.292], [0.170, 0.797], [0.131, 0.046], D65],
            // SMPTE EG 432-1 (P3 primaries, D65 white).
            Self::DisplayP3 => [[0.680, 0.320], [0.265, 0.690], [0.150, 0.060], D65],
        }
    }
}

impl TransferFunction {
    /// Code point in ITU-T H.273 (`TransferCharacteristics`).
    #[must_use]
    pub const fn h273_code(self) -> u8 {
        match self {
            Self::Bt709 => 1,
            Self::Linear => 8,
            Self::Srgb => 13,
            Self::SmpteSt2084 => 16,
            Self::HlgBt2100 => 18,
        }
    }
}

impl MatrixCoefficients {
    /// Code point in ITU-T H.273 (`MatrixCoefficients`). BT.601 maps to
    /// SMPTE 170M (6), which has the same coefficients as BT.470 BG (5).
    #[must_use]
    pub const fn h273_code(self) -> u8 {
        match self {
            Self::Identity => 0,
            Self::Bt709 => 1,
            Self::Bt601 => 6,
            Self::Bt2020Ncl => 9,
        }
    }
}

/// Opto-colorimetric description of a video stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ColorSpace {
    /// Primaries.
    pub primaries: ColorPrimaries,
    /// Transfer function.
    pub transfer: TransferFunction,
    /// Matrix coefficients.
    pub matrix: MatrixCoefficients,
    /// Quantization range.
    pub range: ColorRange,
}

impl ColorSpace {
    /// Standard SDR 1080p / 4K-SDR description: BT.709, limited range.
    pub const BT709_SDR: Self = Self {
        primaries: ColorPrimaries::Bt709,
        transfer: TransferFunction::Bt709,
        matrix: MatrixCoefficients::Bt709,
        range: ColorRange::Limited,
    };

    /// Desktop content as captured from a compositor: sRGB, RGB (identity
    /// matrix), full range.
    pub const SRGB: Self = Self {
        primaries: ColorPrimaries::Bt709,
        transfer: TransferFunction::Srgb,
        matrix: MatrixCoefficients::Identity,
        range: ColorRange::Full,
    };

    /// HDR10 description: BT.2020 primaries, PQ transfer, limited range.
    pub const BT2020_HDR10: Self = Self {
        primaries: ColorPrimaries::Bt2020,
        transfer: TransferFunction::SmpteSt2084,
        matrix: MatrixCoefficients::Bt2020Ncl,
        range: ColorRange::Limited,
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_space_constants_describe_bt709_and_hdr10() {
        assert_eq!(ColorSpace::BT709_SDR.range, ColorRange::Limited);
        assert_eq!(
            ColorSpace::BT2020_HDR10.transfer,
            TransferFunction::SmpteSt2084
        );
    }
}
