//! Content light level of PQ frames, as CTA-861.3 defines it (ADR-0238).
//!
//! A pixel's light is the largest of its linear R, G and B in cd/m², in
//! the stream's own primaries. MaxCLL is the brightest pixel of the whole
//! stream, MaxFALL the brightest frame average of those values. This is
//! what a recording writes into its content light level SEI or `clli`
//! box, measured on the frames actually encoded.
//!
//! Chroma is taken as the NV12 and P010 conversions take it: each sample
//! repeated over its 2×2 block, no interpolation.

use openrecord_application::ports::compositor::CompositorError;
use openrecord_media_core::{ContentLightLevel, TransferFunction, VideoFrame};

use super::p010::P010Frame;
use super::{p010_side, pq_eotf, PQ_PEAK_NITS};

/// The light of one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameLight {
    /// Brightest pixel, cd/m².
    pub max_nits: f64,
    /// Average over the frame of each pixel's light, cd/m².
    pub average_nits: f64,
}

/// Measures MaxCLL and MaxFALL over the P010 PQ frames given to it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ContentLightMeter {
    max_cll: f64,
    max_fall: f64,
    frames: u64,
}

impl ContentLightMeter {
    /// A meter that has seen no frame.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Measure `frame`, a P010 CPU frame with the PQ transfer, and add it
    /// to the stream's levels. Frames of another format or transfer are
    /// refused and leave the levels as they were.
    pub fn measure(&mut self, frame: &VideoFrame) -> Result<FrameLight, CompositorError> {
        let light = frame_light(frame)?;
        self.max_cll = self.max_cll.max(light.max_nits);
        self.max_fall = self.max_fall.max(light.average_nits);
        self.frames += 1;
        Ok(light)
    }

    /// Frames measured so far.
    #[must_use]
    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// The levels so far, rounded up to whole cd/m² so that no pixel is
    /// brighter than what is stated. Unknown (0, 0) before the first
    /// frame; a stream of black frames also reads 0, which CTA-861.3 takes
    /// as unknown.
    #[must_use]
    pub fn level(&self) -> ContentLightLevel {
        let max_cll = whole_nits(self.max_cll);
        let max_fall = whole_nits(self.max_fall).min(max_cll);
        ContentLightLevel::new(max_cll, max_fall).unwrap_or_default()
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // clamped first
fn whole_nits(nits: f64) -> u16 {
    nits.ceil().clamp(0.0, PQ_PEAK_NITS) as u16
}

/// The light of `frame`, a P010 CPU frame with the PQ transfer.
pub fn frame_light(frame: &VideoFrame) -> Result<FrameLight, CompositorError> {
    let pixels = P010Frame::check(frame)?;
    let space = pixels.color_space();
    if space.transfer != TransferFunction::SmpteSt2084 {
        return Err(CompositorError::Unsupported(format!(
            "content light level is measured on PQ frames, not {:?}",
            space.transfer
        )));
    }
    let (matrix, q, _) = p010_side(space)?;
    let (width, height) = pixels.size();
    let (mut max_nits, mut total) = (0.0_f64, 0.0_f64);
    for y in 0..height {
        for x in 0..width {
            let [luma, cb, cr] = pixels.codes(x, y);
            let rgb = matrix.decode([q.luma_value(luma), q.chroma_value(cb), q.chroma_value(cr)]);
            let light = rgb
                .map(|channel| pq_eotf(channel.clamp(0.0, 1.0)))
                .into_iter()
                .fold(0.0, f64::max);
            max_nits = max_nits.max(light);
            total += light;
        }
    }
    #[allow(clippy::cast_precision_loss)] // exact below 2^53 pixels
    let count = (width * height) as f64;
    Ok(FrameLight {
        max_nits,
        average_nits: total / count,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use openrecord_media_core::{ColorRange, ColorSpace, PixelFormat, Timestamp};

    use super::*;
    use crate::hdr::{pq_inverse_eotf, rgb8_to_p010, HdrOptions, Quantizer, YcbcrMatrix};

    const FULL_HDR10: ColorSpace = ColorSpace {
        range: ColorRange::Full,
        ..ColorSpace::BT2020_HDR10
    };

    /// A P010 frame of `space` whose pixel `(x, y)` has the 10-bit codes
    /// `codes(x, y)`; chroma is taken from the top-left pixel of a block.
    fn p010(
        space: ColorSpace,
        (width, height): (usize, usize),
        codes: impl Fn(usize, usize) -> [u16; 3],
    ) -> VideoFrame {
        let stride = width * 2;
        let mut data = vec![0_u8; stride * (height + height / 2)];
        for y in 0..height {
            for x in 0..width {
                let [luma, cb, cr] = codes(x, y);
                data[y * stride + x * 2..][..2].copy_from_slice(&(luma << 6).to_le_bytes());
                if x % 2 == 0 && y % 2 == 0 {
                    let at = stride * height + (y / 2) * stride + x * 2;
                    data[at..at + 2].copy_from_slice(&(cb << 6).to_le_bytes());
                    data[at + 2..at + 4].copy_from_slice(&(cr << 6).to_le_bytes());
                }
            }
        }
        VideoFrame::Cpu {
            format: PixelFormat::P010,
            width: u32::try_from(width).unwrap(),
            height: u32::try_from(height).unwrap(),
            stride: u32::try_from(stride).unwrap(),
            data: Arc::from(data.into_boxed_slice()),
            color_space: space,
            pts: Timestamp::from_nanos(0),
        }
    }

    /// The neutral full-range code nearest `nits`, and the light it holds.
    fn gray(nits: f64) -> (u16, f64) {
        let q = Quantizer::new(10, ColorRange::Full);
        let code = q.luma(pq_inverse_eotf(nits));
        (code, pq_eotf(q.luma_value(code)))
    }

    fn close(actual: f64, expected: f64, tolerance: f64) {
        assert!(
            (actual - expected).abs() <= tolerance,
            "{actual} is not within {tolerance} of {expected}"
        );
    }

    #[test]
    fn a_uniform_gray_frame_has_its_light_as_maximum_and_average() {
        let (code, nits) = gray(1000.0);
        let frame = p010(FULL_HDR10, (4, 2), |_, _| [code, 512, 512]);
        let light = frame_light(&frame).unwrap();
        close(light.max_nits, nits, 1e-9);
        close(light.average_nits, nits, 1e-9);
        // One 10-bit code near 1000 cd/m² is about 1 % of light.
        close(nits, 1000.0, 10.0);
    }

    #[test]
    fn the_maximum_is_the_brightest_pixel_and_the_average_covers_all() {
        let (bright, bright_nits) = gray(4000.0);
        let (dim, dim_nits) = gray(100.0);
        // One bright 2×2 block in a 4×4 frame of dim pixels.
        let frame = p010(FULL_HDR10, (4, 4), |x, y| {
            let code = if x < 2 && y < 2 { bright } else { dim };
            [code, 512, 512]
        });
        let light = frame_light(&frame).unwrap();
        close(light.max_nits, bright_nits, 1e-9);
        close(
            light.average_nits,
            (4.0 * bright_nits + 12.0 * dim_nits) / 16.0,
            1e-9,
        );
    }

    #[test]
    fn a_saturated_colour_counts_its_largest_channel_not_its_luminance() {
        // Pure BT.2020 red at 1000 cd/m²: luminance is 0.2627 of it.
        let matrix = YcbcrMatrix::of(FULL_HDR10.matrix).unwrap();
        let q = Quantizer::new(10, ColorRange::Full);
        let [y, cb, cr] = matrix.encode([pq_inverse_eotf(1000.0), 0.0, 0.0]);
        let codes = [q.luma(y), q.chroma(cb), q.chroma(cr)];
        let light = frame_light(&p010(FULL_HDR10, (2, 2), |_, _| codes)).unwrap();
        // Quantizing Y'CbCr moves the decoded red by a few codes.
        close(light.max_nits, 1000.0, 30.0);
    }

    #[test]
    fn the_meter_keeps_the_brightest_pixel_and_the_brightest_average() {
        let (peak, peak_nits) = gray(2000.0);
        let (mid, mid_nits) = gray(400.0);
        let (low, _) = gray(10.0);
        let mut meter = ContentLightMeter::new();
        assert_eq!(meter.level(), ContentLightLevel::default());
        // Frame 1: a 2000 cd/m² highlight pixel on a dark frame.
        let frame = p010(FULL_HDR10, (4, 4), |x, y| {
            [if x == 0 && y == 0 { peak } else { low }, 512, 512]
        });
        let first = meter.measure(&frame).unwrap();
        // Frame 2: uniformly 400 cd/m², a brighter average.
        meter
            .measure(&p010(FULL_HDR10, (4, 4), |_, _| [mid, 512, 512]))
            .unwrap();
        assert!(first.average_nits < mid_nits);
        assert_eq!(meter.frames(), 2);
        let level = meter.level();
        assert_eq!(f64::from(level.max_cll()), peak_nits.ceil());
        assert_eq!(f64::from(level.max_fall()), mid_nits.ceil());
    }

    #[test]
    fn sdr_white_encoded_as_pq_reads_about_203_nits() {
        // The SDR canvas encoded for HDR10 (ADR-0105): white lands on HDR
        // reference white, so its light level is about 203 cd/m².
        let rgb = VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width: 4,
            height: 2,
            stride: 16,
            data: Arc::from(vec![255_u8; 32].into_boxed_slice()),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::from_nanos(0),
        };
        let hdr10 = rgb8_to_p010(&rgb, ColorSpace::BT2020_HDR10, HdrOptions::default()).unwrap();
        let light = frame_light(&hdr10).unwrap();
        close(light.max_nits, 203.0, 2.0);
        close(light.average_nits, light.max_nits, 1e-9);
    }

    #[test]
    fn frames_other_than_pq_p010_are_refused_and_not_counted() {
        let hlg = ColorSpace {
            transfer: TransferFunction::HlgBt2100,
            ..FULL_HDR10
        };
        let mut meter = ContentLightMeter::new();
        assert!(meter
            .measure(&p010(hlg, (2, 2), |_, _| [512, 512, 512]))
            .is_err());
        let bgra = VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width: 2,
            height: 2,
            stride: 8,
            data: Arc::from(vec![0_u8; 16].into_boxed_slice()),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::from_nanos(0),
        };
        assert!(meter.measure(&bgra).is_err());
        assert_eq!(meter.frames(), 0);
        assert_eq!(meter.level(), ContentLightLevel::default());
    }
}
