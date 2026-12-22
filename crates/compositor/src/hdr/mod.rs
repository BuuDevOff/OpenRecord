//! HDR and 10-bit video on the CPU: P010 frames, PQ and HLG, tone mapping
//! to SDR, gamut conversion and limited or full range (ADR-0105).
//!
//! This is the reference the Direct3D 11 pass (`D3d11HdrConverter`,
//! Windows) is tested against. It favours clarity over speed: every pixel
//! goes through `f64` arithmetic.
//!
//! Two directions, both resolved once into an [`HdrConversion`] that the
//! CPU and the GPU compute alike:
//!
//! - **Decode** ([`p010_to_rgb8`]): P010 (SDR, PQ or HLG; any primaries;
//!   limited or full range) to 8-bit BGRA or RGBA SDR BT.709. HDR is
//!   brought to display light, tone mapped with the BT.2390 EETF so the
//!   source peak lands on SDR white ([`HdrOptions::sdr_white_nits`]),
//!   converted to BT.709 primaries, clipped, and encoded with the inverse
//!   BT.1886 EOTF (gamma 1/2.4).
//! - **Encode** ([`rgb8_to_p010`]): 8-bit BGRA or RGBA (sRGB or BT.709
//!   transfer) to P010 in a target colour space. SDR white is placed at
//!   [`HdrOptions::sdr_white_nits`] of display light (BT.2408), converted
//!   to the target primaries and encoded with PQ or HLG. No inverse tone
//!   mapping: SDR content is not expanded.
//!
//! When both sides are SDR with the same primaries the R'G'B' values are
//! carried over unchanged, as the NV12 converter does (ADR-0011).
//!
//! P010 layout: 16-bit little-endian samples holding the 10-bit code in
//! their high bits (`code << 6`); the luma plane (`height` rows of `stride`
//! bytes) is followed by the interleaved Cb, Cr plane (`height / 2` rows
//! of the same stride). Width and height are even. Chroma samples are
//! taken as centred in their 2×2 block: encoding averages the block,
//! decoding repeats the sample over it.
//!
//! Static HDR metadata (ADR-0238): [`HdrOptions::with_metadata`] takes
//! the PQ source peak from a stream's mastering display and content light
//! level, and [`ContentLightMeter`] measures MaxCLL and MaxFALL on PQ
//! frames.

mod gamut;
mod light_level;
mod p010;
mod tone_map;
mod transfer;
mod ycbcr;

use openrecord_application::ports::compositor::CompositorError;
use openrecord_media_core::{
    ColorPrimaries, ColorRange, ColorSpace, HdrMetadata, MatrixCoefficients, TransferFunction,
};

pub use gamut::{
    chromaticities, conversion, luminance_weights, multiply_vector, rgb_to_xyz, Matrix3, IDENTITY,
};
pub use light_level::{frame_light, ContentLightMeter, FrameLight};
pub use p010::{p010_len, p010_to_rgb8, rgb8_to_p010};
pub use tone_map::Bt2390;
pub use transfer::{
    bt1886_eotf, bt1886_inverse_eotf, bt709_inverse_oetf, bt709_oetf, hlg_c, hlg_inverse_oetf,
    hlg_inverse_ootf, hlg_oetf, hlg_ootf, hlg_system_gamma, pq_eotf, pq_inverse_eotf, srgb_eotf,
    srgb_inverse_eotf, HDR_REFERENCE_WHITE_NITS, HLG_A, HLG_B, HLG_NOMINAL_PEAK_NITS, PQ_PEAK_NITS,
};
pub use ycbcr::{Quantizer, YcbcrMatrix};

/// The choices an HDR conversion leaves open (ADR-0105).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HdrOptions {
    /// Display light of SDR white: where SDR white goes in an HDR signal,
    /// and the luminance that becomes SDR white when HDR is tone mapped.
    /// 203 nits, HDR reference white of ITU-R BT.2408.
    pub sdr_white_nits: f64,
    /// Peak of PQ sources, the light the tone mapping brings down to SDR
    /// white. 1000 nits, a common mastering peak, when the stream carries
    /// no mastering metadata.
    pub pq_source_peak_nits: f64,
    /// Peak of the display HLG is rendered for (its OOTF). 1000 nits, the
    /// nominal display of BT.2100.
    pub hlg_peak_nits: f64,
}

impl HdrOptions {
    /// These options with the PQ source peak taken from `metadata`:
    /// MaxCLL when known and not above the mastering peak, otherwise the
    /// mastering peak ([`HdrMetadata::content_peak_nits`]). Unchanged when
    /// the stream carries neither (ADR-0238).
    #[must_use]
    pub fn with_metadata(self, metadata: &HdrMetadata) -> Self {
        Self {
            pq_source_peak_nits: metadata
                .content_peak_nits()
                .unwrap_or(self.pq_source_peak_nits),
            ..self
        }
    }
}

impl Default for HdrOptions {
    fn default() -> Self {
        Self {
            sdr_white_nits: HDR_REFERENCE_WHITE_NITS,
            pq_source_peak_nits: 1000.0,
            hlg_peak_nits: HLG_NOMINAL_PEAK_NITS,
        }
    }
}

/// A transfer function as the conversion applies it. The discriminants
/// are the codes the GPU shader uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Curve {
    /// BT.1886 display (gamma 2.4, black at zero): SDR video, whose
    /// streams are signalled with the BT.709 transfer.
    Bt1886 = 0,
    /// IEC 61966-2-1 sRGB: desktop content.
    Srgb = 1,
    /// SMPTE ST 2084.
    Pq = 2,
    /// BT.2100 HLG.
    Hlg = 3,
}

impl Curve {
    /// The curve of `transfer`, or `None` for linear light, which 8- and
    /// 10-bit integer frames do not carry.
    #[must_use]
    pub fn of(transfer: TransferFunction) -> Option<Self> {
        match transfer {
            TransferFunction::Bt709 => Some(Self::Bt1886),
            TransferFunction::Srgb => Some(Self::Srgb),
            TransferFunction::SmpteSt2084 => Some(Self::Pq),
            TransferFunction::HlgBt2100 => Some(Self::Hlg),
            TransferFunction::Linear => None,
        }
    }

    /// Whether the curve is an SDR one.
    #[must_use]
    pub fn is_sdr(self) -> bool {
        matches!(self, Self::Bt1886 | Self::Srgb)
    }
}

/// Which way an [`HdrConversion`] goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// P010 to 8-bit SDR.
    Decode,
    /// 8-bit SDR to P010.
    Encode,
}

/// A conversion between P010 and 8-bit SDR R'G'B', resolved from the two
/// colour spaces. The GPU pass receives exactly these values.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HdrConversion {
    /// Which way the conversion goes.
    pub direction: Direction,
    /// Y'CbCr matrix of the P010 side.
    pub matrix: YcbcrMatrix,
    /// 10-bit codes of the P010 side.
    pub quantizer: Quantizer,
    /// Both sides SDR with the same primaries: R'G'B' is carried over.
    pub passthrough: bool,
    /// Curve of the P010 side.
    pub p010_curve: Curve,
    /// Curve of the 8-bit side (always [`Curve::Bt1886`] when decoding).
    pub rgb_curve: Curve,
    /// Tone mapping applied when decoding (identity for SDR sources).
    pub tone_map: Bt2390,
    /// Linear light from the source's primaries to the destination's.
    pub gamut: Matrix3,
    /// Luminance weights of the HLG side's primaries (its OOTF).
    pub hlg_luma: [f64; 3],
    /// Display peak of the HLG OOTF, in nits.
    pub hlg_peak_nits: f64,
    /// Display light of SDR white, in nits.
    pub sdr_white_nits: f64,
}

impl HdrConversion {
    /// P010 frames of `source` to 8-bit SDR BT.709 R'G'B'.
    pub fn decode(source: ColorSpace, options: HdrOptions) -> Result<Self, CompositorError> {
        let (matrix, quantizer, p010_curve) = p010_side(source)?;
        let source_peak = match p010_curve {
            Curve::Pq => options.pq_source_peak_nits,
            Curve::Hlg => options.hlg_peak_nits,
            Curve::Bt1886 | Curve::Srgb => options.sdr_white_nits,
        };
        Ok(Self {
            direction: Direction::Decode,
            matrix,
            quantizer,
            passthrough: p010_curve.is_sdr() && source.primaries == ColorPrimaries::Bt709,
            p010_curve,
            rgb_curve: Curve::Bt1886,
            tone_map: Bt2390::new(source_peak, options.sdr_white_nits),
            gamut: conversion(source.primaries, ColorPrimaries::Bt709),
            hlg_luma: luminance_weights(source.primaries),
            hlg_peak_nits: options.hlg_peak_nits,
            sdr_white_nits: options.sdr_white_nits,
        })
    }

    /// 8-bit R'G'B' frames of `input` (sRGB or BT.709 transfer) to P010
    /// frames of `target`.
    pub fn encode(
        input: ColorSpace,
        target: ColorSpace,
        options: HdrOptions,
    ) -> Result<Self, CompositorError> {
        let rgb_curve = Curve::of(input.transfer)
            .filter(|curve| curve.is_sdr())
            .ok_or_else(|| {
                CompositorError::Unsupported(format!(
                    "8-bit input must be sRGB or BT.709, not {:?}",
                    input.transfer
                ))
            })?;
        let (matrix, quantizer, p010_curve) = p010_side(target)?;
        Ok(Self {
            direction: Direction::Encode,
            matrix,
            quantizer,
            passthrough: p010_curve.is_sdr() && input.primaries == target.primaries,
            p010_curve,
            rgb_curve,
            tone_map: Bt2390::new(options.sdr_white_nits, options.sdr_white_nits),
            gamut: conversion(input.primaries, target.primaries),
            hlg_luma: luminance_weights(target.primaries),
            hlg_peak_nits: options.hlg_peak_nits,
            sdr_white_nits: options.sdr_white_nits,
        })
    }

    /// Colour space of the frames this conversion produces when decoding:
    /// BT.709 primaries, RGB, full range, with the source's SDR transfer
    /// when carried over and BT.709 (BT.1886) otherwise.
    #[must_use]
    pub fn rgb_color_space(&self, source_transfer: TransferFunction) -> ColorSpace {
        ColorSpace {
            primaries: ColorPrimaries::Bt709,
            transfer: if self.passthrough {
                source_transfer
            } else {
                TransferFunction::Bt709
            },
            matrix: MatrixCoefficients::Identity,
            range: ColorRange::Full,
        }
    }

    /// Decode: 8-bit side R'G'B' (`0..=1`) of the P010 side's Y'CbCr
    /// values (luma `0..=1`, chroma `−0.5..=0.5`).
    #[must_use]
    pub fn decode_pixel(&self, ycbcr: [f64; 3]) -> [f64; 3] {
        let rgb = self.matrix.decode(ycbcr).map(|c| c.clamp(0.0, 1.0));
        if self.passthrough {
            return rgb;
        }
        let nits = self.display_light(rgb, self.p010_curve);
        let mapped = self.tone_map.map_rgb(nits);
        let converted = multiply_vector(&self.gamut, mapped);
        converted.map(|c| bt1886_inverse_eotf(c / self.sdr_white_nits))
    }

    /// Encode: P010 side R'G'B' (`0..=1`) of 8-bit side R'G'B'.
    #[must_use]
    pub fn encode_pixel(&self, rgb: [f64; 3]) -> [f64; 3] {
        if self.passthrough {
            return rgb;
        }
        let nits = self.display_light(rgb, self.rgb_curve);
        let converted = multiply_vector(&self.gamut, nits).map(|c| c.max(0.0));
        match self.p010_curve {
            Curve::Pq => converted.map(pq_inverse_eotf),
            Curve::Hlg => {
                hlg_inverse_ootf(converted, self.hlg_luma, self.hlg_peak_nits).map(hlg_oetf)
            }
            Curve::Bt1886 => converted.map(|c| bt1886_inverse_eotf(c / self.sdr_white_nits)),
            Curve::Srgb => converted.map(|c| srgb_inverse_eotf(c / self.sdr_white_nits)),
        }
    }

    /// Display light in nits of R'G'B' encoded with `curve`.
    fn display_light(&self, rgb: [f64; 3], curve: Curve) -> [f64; 3] {
        match curve {
            Curve::Pq => rgb.map(pq_eotf),
            Curve::Hlg => hlg_ootf(rgb.map(hlg_inverse_oetf), self.hlg_luma, self.hlg_peak_nits),
            Curve::Bt1886 => rgb.map(|c| bt1886_eotf(c) * self.sdr_white_nits),
            Curve::Srgb => rgb.map(|c| srgb_eotf(c) * self.sdr_white_nits),
        }
    }
}

/// Matrix, 10-bit quantizer and curve of a P010 colour space.
fn p010_side(space: ColorSpace) -> Result<(YcbcrMatrix, Quantizer, Curve), CompositorError> {
    let matrix = YcbcrMatrix::of(space.matrix).ok_or_else(|| {
        CompositorError::Unsupported("P010 needs a Y'CbCr matrix, not identity".into())
    })?;
    let curve = Curve::of(space.transfer)
        .ok_or_else(|| CompositorError::Unsupported("P010 cannot carry linear light".into()))?;
    Ok((matrix, Quantizer::new(10, space.range), curve))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hlg() -> ColorSpace {
        ColorSpace {
            transfer: TransferFunction::HlgBt2100,
            ..ColorSpace::BT2020_HDR10
        }
    }

    #[test]
    fn sdr_white_lands_on_hdr_reference_white() {
        let options = HdrOptions::default();
        let pq =
            HdrConversion::encode(ColorSpace::SRGB, ColorSpace::BT2020_HDR10, options).unwrap();
        let white = pq.encode_pixel([1.0; 3]);
        let [y, cb, cr] = pq.matrix.encode(white);
        // ITU-R BT.2408: reference white is 58 % PQ, 75 % HLG.
        assert!((y - 0.58).abs() < 0.001, "{y}");
        assert!(cb.abs() < 1e-9 && cr.abs() < 1e-9);
        assert_eq!(pq.quantizer.luma(y), 573);

        let hlg = HdrConversion::encode(ColorSpace::SRGB, hlg(), options).unwrap();
        let [y, ..] = hlg.matrix.encode(hlg.encode_pixel([1.0; 3]));
        assert!((y - 0.75).abs() < 0.001, "{y}");
        assert_eq!(hlg.quantizer.luma(y), 721);
    }

    #[test]
    fn the_pq_source_peak_becomes_sdr_white_and_black_stays_black() {
        let decode =
            HdrConversion::decode(ColorSpace::BT2020_HDR10, HdrOptions::default()).unwrap();
        let peak = pq_inverse_eotf(1000.0);
        let white = decode.decode_pixel([peak, 0.0, 0.0]);
        for channel in white {
            assert!((channel - 1.0).abs() < 1e-9, "{white:?}");
        }
        assert_eq!(decode.decode_pixel([0.0, 0.0, 0.0]), [0.0; 3]);
        // Reference white is compressed a little by the roll-off, and the
        // ramp stays ordered.
        let reference = decode.decode_pixel([0.58, 0.0, 0.0])[0];
        assert!(reference > 0.85 && reference < 1.0, "{reference}");
        let mut previous = -1.0;
        for step in 0..=100 {
            let value = decode.decode_pixel([f64::from(step) / 100.0, 0.0, 0.0])[1];
            assert!(value >= previous);
            previous = value;
        }
    }

    #[test]
    fn hlg_reference_white_decodes_near_sdr_white() {
        let decode = HdrConversion::decode(hlg(), HdrOptions::default()).unwrap();
        // 75 % HLG is 203 nits on a 1000 nit display; the roll-off then
        // brings it a little below SDR white, as it does for PQ.
        let pq = HdrConversion::decode(ColorSpace::BT2020_HDR10, HdrOptions::default()).unwrap();
        let nits = hlg_ootf(
            [hlg_inverse_oetf(0.75); 3],
            decode.hlg_luma,
            decode.hlg_peak_nits,
        )[0];
        assert!((nits - 203.0).abs() < 0.5, "{nits}");
        let from_hlg = decode.decode_pixel([0.75, 0.0, 0.0])[0];
        let from_pq = pq.decode_pixel([pq_inverse_eotf(nits), 0.0, 0.0])[0];
        assert!((from_hlg - from_pq).abs() < 1e-9, "{from_hlg} vs {from_pq}");
    }

    #[test]
    fn sdr_on_both_sides_is_carried_over() {
        let options = HdrOptions::default();
        let sdr10 = ColorSpace::BT709_SDR;
        let encode = HdrConversion::encode(ColorSpace::SRGB, sdr10, options).unwrap();
        assert!(encode.passthrough);
        assert_eq!(encode.encode_pixel([0.3, 0.6, 0.9]), [0.3, 0.6, 0.9]);
        let decode = HdrConversion::decode(sdr10, options).unwrap();
        assert!(decode.passthrough);
        // SDR in BT.2020 primaries goes through light and back.
        let wide = ColorSpace {
            primaries: ColorPrimaries::Bt2020,
            ..sdr10
        };
        let decode = HdrConversion::decode(wide, options).unwrap();
        assert!(!decode.passthrough && decode.tone_map.is_identity());
        let gray = decode.decode_pixel([0.5, 0.0, 0.0]);
        for channel in gray {
            assert!((channel - 0.5).abs() < 1e-12, "{gray:?}");
        }
    }

    #[test]
    fn the_source_peak_follows_the_stream_metadata() {
        use openrecord_media_core::{ContentLightLevel, MasteringDisplay};

        let defaults = HdrOptions::default();
        assert_eq!(defaults.with_metadata(&HdrMetadata::default()), defaults);
        let display =
            MasteringDisplay::from_nits(ColorPrimaries::DisplayP3, 4000.0, 0.005).unwrap();
        let graded = HdrMetadata {
            mastering_display: Some(display),
            content_light: None,
        };
        assert!((defaults.with_metadata(&graded).pq_source_peak_nits - 4000.0).abs() < 1e-9);
        let measured = HdrMetadata {
            content_light: Some(ContentLightLevel::new(600, 200).unwrap()),
            ..graded
        };
        let options = defaults.with_metadata(&measured);
        assert!((options.pq_source_peak_nits - 600.0).abs() < 1e-9);
        assert_eq!(options.sdr_white_nits, defaults.sdr_white_nits);
        // A 600 cd/m² peak now lands on SDR white, where the 1000 cd/m²
        // default leaves it below.
        let decode = HdrConversion::decode(ColorSpace::BT2020_HDR10, options).unwrap();
        let white = decode.decode_pixel([pq_inverse_eotf(600.0), 0.0, 0.0]);
        for channel in white {
            assert!((channel - 1.0).abs() < 1e-9, "{white:?}");
        }
        let default = HdrConversion::decode(ColorSpace::BT2020_HDR10, defaults).unwrap();
        let below = default.decode_pixel([pq_inverse_eotf(600.0), 0.0, 0.0])[0];
        assert!(below < 1.0 - 1e-6, "{below}");
    }

    #[test]
    fn unsupported_colour_spaces_are_refused() {
        let options = HdrOptions::default();
        let rgb = ColorSpace {
            matrix: MatrixCoefficients::Identity,
            ..ColorSpace::BT2020_HDR10
        };
        assert!(HdrConversion::decode(rgb, options).is_err());
        let linear = ColorSpace {
            transfer: TransferFunction::Linear,
            ..ColorSpace::BT2020_HDR10
        };
        assert!(HdrConversion::decode(linear, options).is_err());
        assert!(
            HdrConversion::encode(ColorSpace::BT2020_HDR10, ColorSpace::BT2020_HDR10, options)
                .is_err()
        );
    }
}
