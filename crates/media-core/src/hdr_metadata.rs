//! Static HDR metadata of a video stream (ADR-0238): the mastering display
//! colour volume of SMPTE ST 2086 and the content light level of
//! CTA-861.3.
//!
//! Values are kept in the integer units the bitstreams and containers
//! carry, so they survive a round trip unchanged and compare exactly:
//!
//! - chromaticities in steps of 0.00002 (`0..=50_000` is `0..=1`), as the
//!   HEVC and H.264 mastering display SEI, the ISOBMFF `mdcv` box, the
//!   NVENC and DXGI HDR10 structures use them;
//! - mastering luminances in steps of 0.0001 cd/m² (`u32`), as the HEVC
//!   SEI and the `mdcv` box use them;
//! - MaxCLL and MaxFALL in whole cd/m² (`u16`), as the HEVC content light
//!   level SEI, the `clli` box and CTA-861.3 use them, 0 meaning unknown.
//!
//! The order of the primaries here is red, green, blue; writers that need
//! another order (the HEVC SEI lists green, blue, red) reorder them.

use thiserror::Error;

use crate::ColorPrimaries;

/// Chromaticity step of ST 2086: 0.00002.
pub const CHROMATICITY_UNIT: f64 = 0.000_02;

/// Mastering luminance step of ST 2086: 0.0001 cd/m².
pub const LUMINANCE_UNIT: f64 = 0.000_1;

/// Highest chromaticity code: 50 000 steps of 0.00002 is 1.
pub const MAX_CHROMATICITY: u16 = 50_000;

/// Highest mastering luminance, 10 000 cd/m², the top of the PQ curve.
pub const MAX_LUMINANCE: u32 = 100_000_000;

/// Why a piece of HDR metadata was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum HdrMetadataError {
    /// A chromaticity coordinate is above 1 (50 000 steps).
    #[error("a chromaticity coordinate is above 1")]
    ChromaticityOutOfRange,
    /// A chromaticity has `y` = 0, which describes no colour.
    #[error("a chromaticity has y = 0")]
    ZeroChromaticityY,
    /// The maximum mastering luminance is 0 or above 10 000 cd/m².
    #[error("the mastering peak must be above 0 and at most 10 000 cd/m²")]
    PeakOutOfRange,
    /// The minimum mastering luminance is not below the maximum.
    #[error("the mastering black must be below the mastering peak")]
    BlackNotBelowPeak,
    /// A luminance given in cd/m² is not a finite number.
    #[error("a luminance is not a finite number")]
    NotFinite,
    /// MaxFALL is above MaxCLL: a frame average cannot exceed its
    /// brightest pixel.
    #[error("MaxFALL is above MaxCLL")]
    AverageAboveMaximum,
}

/// A CIE 1931 chromaticity `(x, y)` in steps of 0.00002.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Chromaticity {
    /// `x`, `0..=50_000`.
    pub x: u16,
    /// `y`, `0..=50_000`.
    pub y: u16,
}

impl Chromaticity {
    /// The steps nearest to `(x, y)`, clamped to `0..=1`.
    #[must_use]
    pub fn from_xy(x: f64, y: f64) -> Self {
        Self {
            x: chromaticity_code(x),
            y: chromaticity_code(y),
        }
    }

    /// `(x, y)` as numbers.
    #[must_use]
    pub fn xy(self) -> [f64; 2] {
        [
            f64::from(self.x) * CHROMATICITY_UNIT,
            f64::from(self.y) * CHROMATICITY_UNIT,
        ]
    }

    fn check(self) -> Result<(), HdrMetadataError> {
        if self.x > MAX_CHROMATICITY || self.y > MAX_CHROMATICITY {
            return Err(HdrMetadataError::ChromaticityOutOfRange);
        }
        if self.y == 0 {
            return Err(HdrMetadataError::ZeroChromaticityY);
        }
        Ok(())
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // clamped first
fn chromaticity_code(value: f64) -> u16 {
    if value.is_nan() {
        return 0;
    }
    (value / CHROMATICITY_UNIT)
        .round()
        .clamp(0.0, f64::from(MAX_CHROMATICITY)) as u16
}

/// The colour volume of the display the content was mastered on (SMPTE
/// ST 2086): its primaries, white point and luminance range. Checked on
/// construction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MasteringDisplay {
    primaries: [Chromaticity; 3],
    white_point: Chromaticity,
    max_luminance: u32,
    min_luminance: u32,
}

impl MasteringDisplay {
    /// A mastering display from its codes: red, green and blue primaries,
    /// white point (steps of 0.00002), peak and black (steps of
    /// 0.0001 cd/m²).
    ///
    /// Refused when a coordinate is above 1 or a `y` is 0, the peak is 0
    /// or above 10 000 cd/m², or the black is not below the peak.
    pub fn new(
        primaries: [Chromaticity; 3],
        white_point: Chromaticity,
        max_luminance: u32,
        min_luminance: u32,
    ) -> Result<Self, HdrMetadataError> {
        for chromaticity in primaries.iter().chain([&white_point]) {
            chromaticity.check()?;
        }
        if max_luminance == 0 || max_luminance > MAX_LUMINANCE {
            return Err(HdrMetadataError::PeakOutOfRange);
        }
        if min_luminance >= max_luminance {
            return Err(HdrMetadataError::BlackNotBelowPeak);
        }
        Ok(Self {
            primaries,
            white_point,
            max_luminance,
            min_luminance,
        })
    }

    /// A display with the primaries and white of `primaries`, a peak of
    /// `peak_nits` and a black of `black_nits` (cd/m², rounded to the
    /// nearest 0.0001). A common HDR10 grade is
    /// `from_nits(ColorPrimaries::DisplayP3, 1000.0, 0.0001)`.
    pub fn from_nits(
        primaries: ColorPrimaries,
        peak_nits: f64,
        black_nits: f64,
    ) -> Result<Self, HdrMetadataError> {
        let [red, green, blue, white] = primaries.chromaticities();
        let point = |[x, y]: [f64; 2]| Chromaticity::from_xy(x, y);
        Self::new(
            [point(red), point(green), point(blue)],
            point(white),
            luminance_code(peak_nits)?,
            luminance_code(black_nits)?,
        )
    }

    /// Red, green and blue primaries.
    #[must_use]
    pub fn primaries(&self) -> [Chromaticity; 3] {
        self.primaries
    }

    /// White point.
    #[must_use]
    pub fn white_point(&self) -> Chromaticity {
        self.white_point
    }

    /// Peak in steps of 0.0001 cd/m².
    #[must_use]
    pub fn max_luminance(&self) -> u32 {
        self.max_luminance
    }

    /// Black in steps of 0.0001 cd/m².
    #[must_use]
    pub fn min_luminance(&self) -> u32 {
        self.min_luminance
    }

    /// Peak in cd/m².
    #[must_use]
    pub fn peak_nits(&self) -> f64 {
        f64::from(self.max_luminance) * LUMINANCE_UNIT
    }

    /// Black in cd/m².
    #[must_use]
    pub fn black_nits(&self) -> f64 {
        f64::from(self.min_luminance) * LUMINANCE_UNIT
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // clamped first
fn luminance_code(nits: f64) -> Result<u32, HdrMetadataError> {
    if !nits.is_finite() {
        return Err(HdrMetadataError::NotFinite);
    }
    // Out-of-range values become codes the constructor refuses.
    Ok((nits / LUMINANCE_UNIT)
        .round()
        .clamp(0.0, f64::from(MAX_LUMINANCE) + 1.0) as u32)
}

/// The content light level of CTA-861.3: the brightest pixel (MaxCLL) and
/// the brightest frame average (MaxFALL) of a stream, in cd/m², where a
/// pixel's light is the largest of its linear R, G and B. 0 means unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ContentLightLevel {
    max_cll: u16,
    max_fall: u16,
}

impl ContentLightLevel {
    /// A content light level; refused when both are known and MaxFALL is
    /// above MaxCLL.
    pub fn new(max_cll: u16, max_fall: u16) -> Result<Self, HdrMetadataError> {
        if max_cll != 0 && max_fall > max_cll {
            return Err(HdrMetadataError::AverageAboveMaximum);
        }
        Ok(Self { max_cll, max_fall })
    }

    /// Brightest pixel, cd/m², 0 when unknown.
    #[must_use]
    pub fn max_cll(&self) -> u16 {
        self.max_cll
    }

    /// Brightest frame average, cd/m², 0 when unknown.
    #[must_use]
    pub fn max_fall(&self) -> u16 {
        self.max_fall
    }
}

/// The static HDR metadata a recording or stream carries beside its
/// colour space: either part may be missing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct HdrMetadata {
    /// Mastering display colour volume (ST 2086).
    pub mastering_display: Option<MasteringDisplay>,
    /// Content light level (CTA-861.3).
    pub content_light: Option<ContentLightLevel>,
}

impl HdrMetadata {
    /// The brightest light the content is said to hold, in cd/m²: MaxCLL
    /// when known and not above the mastering peak, otherwise the
    /// mastering peak, otherwise `None` (ADR-0238).
    #[must_use]
    pub fn content_peak_nits(&self) -> Option<f64> {
        let mastering = self.mastering_display.map(|display| display.peak_nits());
        let cll = self
            .content_light
            .map(|level| f64::from(level.max_cll()))
            .filter(|&nits| nits > 0.0);
        match (cll, mastering) {
            (Some(cll), Some(peak)) => Some(cll.min(peak)),
            (Some(cll), None) => Some(cll),
            (None, peak) => peak,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hdr10_mastering_codes_match_the_published_values() {
        // The P3-D65 1000 cd/m² grade as encoders write it: G(13250,
        // 34500) B(7500, 3000) R(34000, 16000) WP(15635, 16450)
        // L(10000000, 1).
        let display = MasteringDisplay::from_nits(ColorPrimaries::DisplayP3, 1000.0, 0.0001)
            .expect("a valid grade");
        let [red, green, blue] = display.primaries();
        assert_eq!((red.x, red.y), (34_000, 16_000));
        assert_eq!((green.x, green.y), (13_250, 34_500));
        assert_eq!((blue.x, blue.y), (7_500, 3_000));
        let white = display.white_point();
        assert_eq!((white.x, white.y), (15_635, 16_450));
        assert_eq!(display.max_luminance(), 10_000_000);
        assert_eq!(display.min_luminance(), 1);
        assert!((display.peak_nits() - 1000.0).abs() < 1e-9);
        assert!((display.black_nits() - 0.0001).abs() < 1e-12);

        // BT.2020: R(0.708, 0.292) G(0.170, 0.797) B(0.131, 0.046).
        let wide = MasteringDisplay::from_nits(ColorPrimaries::Bt2020, 4000.0, 0.005).unwrap();
        let [red, green, blue] = wide.primaries();
        assert_eq!((red.x, red.y), (35_400, 14_600));
        assert_eq!((green.x, green.y), (8_500, 39_850));
        assert_eq!((blue.x, blue.y), (6_550, 2_300));
        assert_eq!(wide.max_luminance(), 40_000_000);
        assert_eq!(wide.min_luminance(), 50);
    }

    #[test]
    fn chromaticity_codes_round_trip() {
        for code in [0_u16, 1, 15_635, 49_999, 50_000] {
            let point = Chromaticity { x: code, y: code };
            let [x, y] = point.xy();
            assert_eq!(Chromaticity::from_xy(x, y), point);
        }
        assert_eq!(
            Chromaticity::from_xy(2.0, -1.0),
            Chromaticity { x: 50_000, y: 0 }
        );
        assert_eq!(Chromaticity::from_xy(f64::NAN, 0.5).x, 0);
    }

    #[test]
    fn invalid_mastering_displays_are_refused() {
        let ok = Chromaticity {
            x: 15_635,
            y: 16_450,
        };
        let primaries = [ok; 3];
        let too_far = Chromaticity { x: 50_001, y: 10 };
        assert_eq!(
            MasteringDisplay::new([too_far, ok, ok], ok, 10_000_000, 1),
            Err(HdrMetadataError::ChromaticityOutOfRange)
        );
        assert_eq!(
            MasteringDisplay::new(primaries, Chromaticity { x: 10, y: 0 }, 10_000_000, 1),
            Err(HdrMetadataError::ZeroChromaticityY)
        );
        assert_eq!(
            MasteringDisplay::new(primaries, ok, 0, 0),
            Err(HdrMetadataError::PeakOutOfRange)
        );
        assert_eq!(
            MasteringDisplay::new(primaries, ok, MAX_LUMINANCE + 1, 0),
            Err(HdrMetadataError::PeakOutOfRange)
        );
        assert_eq!(
            MasteringDisplay::new(primaries, ok, 1000, 1000),
            Err(HdrMetadataError::BlackNotBelowPeak)
        );
        assert!(MasteringDisplay::new(primaries, ok, MAX_LUMINANCE, 0).is_ok());
        assert_eq!(
            MasteringDisplay::from_nits(ColorPrimaries::Bt2020, f64::INFINITY, 0.0),
            Err(HdrMetadataError::NotFinite)
        );
        assert_eq!(
            MasteringDisplay::from_nits(ColorPrimaries::Bt2020, 20_000.0, 0.0),
            Err(HdrMetadataError::PeakOutOfRange)
        );
        assert_eq!(
            MasteringDisplay::from_nits(ColorPrimaries::Bt2020, -5.0, 0.0),
            Err(HdrMetadataError::PeakOutOfRange)
        );
    }

    #[test]
    fn content_light_levels_are_checked() {
        let level = ContentLightLevel::new(1000, 400).unwrap();
        assert_eq!((level.max_cll(), level.max_fall()), (1000, 400));
        assert_eq!(
            ContentLightLevel::new(400, 1000),
            Err(HdrMetadataError::AverageAboveMaximum)
        );
        // MaxCLL unknown: any MaxFALL is accepted.
        assert!(ContentLightLevel::new(0, 300).is_ok());
        assert_eq!(ContentLightLevel::default().max_cll(), 0);
    }

    #[test]
    fn the_content_peak_prefers_max_cll_within_the_mastering_peak() {
        let display = MasteringDisplay::from_nits(ColorPrimaries::Bt2020, 1000.0, 0.0001).unwrap();
        let level = |cll| ContentLightLevel::new(cll, 0).unwrap();
        let metadata = |mastering_display, content_light| HdrMetadata {
            mastering_display,
            content_light,
        };
        assert_eq!(metadata(None, None).content_peak_nits(), None);
        assert_eq!(
            metadata(Some(display), None).content_peak_nits(),
            Some(display.peak_nits())
        );
        assert_eq!(
            metadata(Some(display), Some(level(600))).content_peak_nits(),
            Some(600.0)
        );
        // MaxCLL above the mastering peak is not believed past it.
        assert_eq!(
            metadata(Some(display), Some(level(4000))).content_peak_nits(),
            Some(display.peak_nits())
        );
        // Unknown MaxCLL falls back to the mastering peak.
        assert_eq!(
            metadata(Some(display), Some(level(0))).content_peak_nits(),
            Some(display.peak_nits())
        );
        assert_eq!(
            metadata(None, Some(level(750))).content_peak_nits(),
            Some(750.0)
        );
    }
}
