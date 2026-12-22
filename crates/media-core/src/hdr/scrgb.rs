//! The picture of an HDR desktop down to 8-bit SDR (ADR-0303).
//!
//! Windows composes an HDR desktop in scRGB: linear light in half floats,
//! BT.709 primaries, 1 for 80 cd/m². What SDR applications draw sits at
//! the white level the user set for the display, so that level becomes SDR
//! white here and their windows keep their colours exactly. Brighter
//! pixels are brought down to it with their hue kept; colours outside
//! BT.709 (negative channels) are clipped.
//!
//! The Direct3D 11 pass of `openrecord-gpu` (`scrgb_to_bgra.hlsl`)
//! computes the same thing.

use super::srgb_inverse_eotf;
use super::to_sdr::{bgra_rows, code, narrow, Doublings};

/// Light an scRGB value of 1 stands for, in cd/m².
pub const SCRGB_UNIT_NITS: f32 = 80.0;

/// Largest finite half float: infinities are held to it.
const HALF_MAX: f32 = 65_504.0;

/// The value of a half float's bits.
fn half(bits: u16) -> f32 {
    let sign = u32::from(bits & 0x8000) << 16;
    let exponent = u32::from(bits >> 10 & 0x1F);
    let fraction = u32::from(bits & 0x3FF);
    match exponent {
        0 => {
            // Zero or subnormal: steps of 2^-24.
            #[allow(clippy::cast_precision_loss)] // 10 bits
            let magnitude = fraction as f32 * 2.0_f32.powi(-24);
            f32::from_bits(magnitude.to_bits() | sign)
        }
        0x1F => f32::from_bits(sign | 0x7F80_0000 | fraction << 13),
        _ => f32::from_bits(sign | (exponent + 112) << 23 | fraction << 13),
    }
}

/// scRGB pictures of one display to opaque 8-bit BGRA, sRGB.
#[derive(Debug, Clone)]
pub struct ScrgbToBgra {
    gain: f32,
    /// 8-bit sRGB signal by light over SDR white.
    signal: Doublings<u8, 8>,
}

impl ScrgbToBgra {
    /// The conversion for a display whose SDR white is `sdr_white_nits`,
    /// held to at least 1 cd/m².
    #[must_use]
    pub fn new(sdr_white_nits: f32) -> Self {
        Self {
            gain: Self::gain(sdr_white_nits),
            // Below 2^-13 the signal rounds to black.
            signal: Doublings::of(-13, 13, |light| {
                code(narrow(srgb_inverse_eotf(light) * 255.0))
            }),
        }
    }

    /// What scRGB values are multiplied by so that SDR white is 1.
    #[must_use]
    pub fn gain(sdr_white_nits: f32) -> f32 {
        SCRGB_UNIT_NITS / sdr_white_nits.max(1.0)
    }

    /// `width` × `height` RGBA half-float pixels, `pitch` bytes from one
    /// row to the next, as opaque BGRA rows of `width * 4` bytes, or `None`
    /// when `bytes` is too short.
    #[must_use]
    pub fn convert(
        &self,
        bytes: &[u8],
        pitch: usize,
        width: usize,
        height: usize,
    ) -> Option<Vec<u8>> {
        bgra_rows(width, height, |from, part| {
            for (index, line) in part.chunks_exact_mut(width * 4).enumerate() {
                let start = (from + index) * pitch;
                let source = bytes.get(start..start + width * 8)?;
                let pixels = source.as_chunks::<8>().0.iter();
                for (out, pixel) in line.as_chunks_mut::<4>().0.iter_mut().zip(pixels) {
                    let channel = |at: usize| half(u16::from_le_bytes([pixel[at], pixel[at + 1]]));
                    let [red, green, blue] = self.pixel([channel(0), channel(2), channel(4)]);
                    *out = [blue, green, red, u8::MAX];
                }
            }
            Some(())
        })
    }

    /// 8-bit sRGB of one scRGB pixel.
    fn pixel(&self, scrgb: [f32; 3]) -> [u8; 3] {
        let light = scrgb.map(|c| c.clamp(0.0, HALF_MAX) * self.gain);
        let over = light[0].max(light[1]).max(light[2]).max(1.0);
        light.map(|c| {
            let c = c / over;
            if c < self.signal.least {
                0
            } else {
                // A NaN reads as the table's start, which is black.
                self.signal.at(c)
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hdr::srgb_eotf;

    /// Half-float bits of `value`, exact for the values used here.
    fn bits(value: f32) -> u16 {
        if value == 0.0 {
            return 0;
        }
        let bits = value.to_bits();
        let exponent = u16::try_from((bits >> 23 & 0xFF) - 112).unwrap();
        let fraction = u16::try_from(bits >> 13 & 0x3FF).unwrap();
        u16::try_from(bits >> 31).unwrap() << 15 | exponent << 10 | fraction
    }

    #[test]
    fn half_floats_are_read_exactly() {
        for value in [0.0, 1.0, -2.5, 0.125, 65_504.0, 6.103_515_6e-5] {
            assert_eq!(half(bits(value)).to_bits(), f32::to_bits(value), "{value}");
        }
        assert_eq!(half(0x0001).to_bits(), 2.0_f32.powi(-24).to_bits());
        assert!(half(0x7C00).is_infinite());
        assert!(half(0x7E00).is_nan());
    }

    #[test]
    fn what_sdr_windows_draw_comes_back_as_they_drew_it() {
        // The desktop places an sRGB code at its light times SDR white.
        for white in [80.0_f32, 203.0, 480.0] {
            let convert = ScrgbToBgra::new(white);
            for want in 0..=u8::MAX {
                let light = narrow(srgb_eotf(f64::from(want) / 255.0)) * white / SCRGB_UNIT_NITS;
                let got = convert.pixel([light; 3]);
                assert!(
                    got.iter().all(|got| got.abs_diff(want) <= 1),
                    "{want} at {white} nits came back as {got:?}"
                );
            }
            assert_eq!(convert.pixel([white / SCRGB_UNIT_NITS; 3]), [255; 3]);
        }
    }

    #[test]
    fn highlights_keep_their_hue_and_odd_values_do_no_harm() {
        let convert = ScrgbToBgra::new(200.0);
        // 1000 nits of white, and a red highlight four times SDR white
        // with a quarter of it in green.
        assert_eq!(convert.pixel([12.5; 3]), [255; 3]);
        let [red, green, blue] = convert.pixel([10.0, 2.5, 0.0]);
        assert_eq!((red, blue), (255, 0));
        assert_eq!(green, 137, "a quarter of the light, in sRGB");
        assert_eq!(convert.pixel([-0.5, f32::NAN, 0.0]), [0; 3]);
        assert_eq!(convert.pixel([f32::INFINITY, 0.0, 0.0]), [255, 0, 0]);
    }

    #[test]
    fn rows_follow_the_pitch_and_a_short_buffer_is_refused() {
        let pixel = |r: f32, g: f32, b: f32| -> Vec<u8> {
            [r, g, b, 1.0]
                .iter()
                .flat_map(|&c| bits(c).to_le_bytes())
                .collect()
        };
        let mut bytes = [pixel(1.0, 0.0, 0.0), pixel(0.0, 1.0, 0.0)].concat();
        bytes.extend_from_slice(&[0xEE; 8]);
        bytes.extend([pixel(0.0, 0.0, 1.0), pixel(1.0, 1.0, 1.0)].concat());
        let convert = ScrgbToBgra::new(80.0);
        assert_eq!(
            convert.convert(&bytes, 24, 2, 2).unwrap(),
            [0, 0, 255, 255, 0, 255, 0, 255, 255, 0, 0, 255, 255, 255, 255, 255]
        );
        assert!(convert.convert(&bytes[..39], 24, 2, 2).is_none());
    }
}
