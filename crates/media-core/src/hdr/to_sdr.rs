//! P010 pictures down to 8-bit SDR, fast enough for every picture of a
//! video (ADR-0303).
//!
//! [`HdrConversion::decode_pixel`] is the reference: `f64` arithmetic and
//! several powers per pixel. [`P010ToBgra`] computes the same thing in
//! `f32` with the powers read from tables built once per colour space, and
//! splits large pictures over a few threads. The tests keep it within one
//! code of the reference.

use std::thread;

use super::{bt1886_inverse_eotf, hlg_system_gamma, Curve, HdrConversion, HdrError, HdrOptions};
use crate::ColorSpace;

/// Entries of the table a signal is looked up in: four for each 10-bit
/// code.
const SIGNAL_STEPS: u16 = 4096;

/// Pictures below this many pixels are converted on the calling thread:
/// starting threads would cost more than they save.
const SPLIT_ABOVE: usize = 640 * 480;

/// Most threads one picture is split over.
const MAX_THREADS: usize = 8;

/// Bits of an `f32`'s fraction.
const FRACTION_BITS: u32 = 23;

/// A function of a positive number, read from a table whose entries are
/// spaced as `f32` itself is: `2^BITS` of them each time the number
/// doubles, from `2^from` up. Light and gains spread over many doublings,
/// so this takes neither a root nor an interpolation to stay exact.
#[derive(Debug, Clone)]
pub(super) struct Doublings<T, const BITS: u32> {
    /// Where the table starts.
    pub(super) least: f32,
    values: Vec<T>,
}

impl<T: Copy, const BITS: u32> Doublings<T, BITS> {
    /// `f` over `doublings` doublings from `2^from`.
    pub(super) fn of(from: i32, doublings: u32, f: impl Fn(f64) -> T) -> Self {
        let least = 2.0_f32.powi(from);
        let step = 1_u32 << (FRACTION_BITS - BITS);
        Self {
            least,
            values: (0..doublings << BITS)
                // The middle of each entry's span.
                .map(|index| least.to_bits() + index * step + step / 2)
                .map(|bits| f(f64::from(f32::from_bits(bits))))
                .collect(),
        }
    }

    /// The function at `x`, held to the table's ends.
    pub(super) fn at(&self, x: f32) -> T {
        let bits = x.max(self.least).to_bits() - self.least.to_bits();
        let index = (bits >> (FRACTION_BITS - BITS)) as usize;
        self.values[index.min(self.values.len() - 1)]
    }
}

/// The planes of a P010 picture in memory: 16-bit little-endian samples
/// with the 10-bit code in their high bits, Cb and Cr interleaved at half
/// the width and half the height.
#[derive(Debug, Clone, Copy)]
pub struct P010Planes<'a> {
    /// The luma plane.
    pub luma: &'a [u8],
    /// Bytes from one luma row to the next.
    pub luma_pitch: usize,
    /// The Cb Cr plane.
    pub chroma: &'a [u8],
    /// Bytes from one chroma row to the next.
    pub chroma_pitch: usize,
}

/// The part of a picture to convert, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PictureArea {
    /// Left edge.
    pub x: usize,
    /// Top edge.
    pub y: usize,
    /// Width.
    pub width: usize,
    /// Height.
    pub height: usize,
}

/// P010 pictures of one colour space to opaque 8-bit BGRA, SDR BT.709.
#[derive(Debug, Clone)]
pub struct P010ToBgra {
    /// 10-bit code offsets and scales, luma then chroma.
    luma: [f32; 2],
    chroma: [f32; 2],
    /// Red from Cr, green from Cb and Cr, blue from Cb.
    red_cr: f32,
    green: [f32; 2],
    blue_cb: f32,
    light: Option<Light>,
}

/// The way through display light, for pictures that are not carried over.
#[derive(Debug, Clone)]
struct Light {
    /// Signal to nits, or to scene light for HLG: the value at each step
    /// and the way to the next one.
    linear: Vec<[f32; 2]>,
    /// The HLG OOTF: luminance weights, and the display light of scene
    /// light by the scene's luminance.
    hlg: Option<([f32; 3], Doublings<f32, 7>)>,
    /// Tone mapping gain, over SDR white, by the light of the largest
    /// channel in nits.
    gain: Doublings<f32, 9>,
    gamut: [[f32; 3]; 3],
    /// 8-bit signal by light over SDR white.
    signal: Doublings<u8, 8>,
}

#[allow(clippy::cast_possible_truncation)] // f32 is the converter's precision
pub(super) fn narrow(value: f64) -> f32 {
    value as f32
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// `value`, `0..=255`, rounded to a code.
pub(super) fn code(value: f32) -> u8 {
    // Clamped to a byte's range first.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let code = (value + 0.5).clamp(0.0, 255.0) as u8;
    code
}

/// BGRA rows of a `width` × `height` picture. `fill` writes the rows from
/// the one it is given on, or refuses; large pictures are split over a few
/// threads. `None` when any part was refused.
pub(super) fn bgra_rows(
    width: usize,
    height: usize,
    fill: impl Fn(usize, &mut [u8]) -> Option<()> + Sync,
) -> Option<Vec<u8>> {
    let row_bytes = width.checked_mul(4)?;
    let mut out = vec![0_u8; row_bytes.checked_mul(height)?];
    if out.is_empty() {
        return Some(out);
    }
    let threads = if width * height > SPLIT_ABOVE {
        thread::available_parallelism().map_or(1, |cores| cores.get().min(MAX_THREADS))
    } else {
        1
    };
    let rows = height.div_ceil(threads);
    let fill = &fill;
    let whole = thread::scope(|scope| {
        let mut parts = out.chunks_mut(rows * row_bytes).enumerate();
        let first = parts.next();
        let others: Vec<_> = parts
            .map(|(index, part)| scope.spawn(move || fill(index * rows, part)))
            .collect();
        let first = first.is_none_or(|(_, part)| fill(0, part).is_some());
        others.into_iter().fold(first, |whole, part| {
            matches!(part.join(), Ok(Some(()))) && whole
        })
    });
    whole.then_some(out)
}

impl Light {
    fn new(conversion: &HdrConversion) -> Self {
        let curve = conversion.p010_curve;
        let tone = conversion.tone_map;
        let white = conversion.sdr_white_nits;
        let peak = conversion.hlg_peak_nits;
        let gamma = hlg_system_gamma(peak) - 1.0;
        let light = |step: u16| {
            let signal = f64::from(step) / f64::from(SIGNAL_STEPS);
            match curve {
                Curve::Hlg => super::hlg_inverse_oetf(signal),
                Curve::Pq => super::pq_eotf(signal),
                Curve::Bt1886 => super::bt1886_eotf(signal) * white,
                Curve::Srgb => super::srgb_eotf(signal) * white,
            }
        };
        Self {
            linear: (0..SIGNAL_STEPS)
                .map(|step| [light(step), light(step + 1) - light(step)].map(narrow))
                .collect(),
            hlg: (curve == Curve::Hlg).then(|| {
                (
                    conversion.hlg_luma.map(narrow),
                    // Scene light from about 2^-24 to 1.
                    Doublings::of(-24, 25, |light| narrow(peak * light.powf(gamma))),
                )
            }),
            // From 1/64 nit to past the 10 000 nits of PQ.
            gain: Doublings::of(-6, 20, |nits| narrow(tone.map_nits(nits) / nits / white)),
            gamut: conversion.gamut.map(|row| row.map(narrow)),
            // Below 2^-20 the signal rounds to black.
            signal: Doublings::of(-20, 20, |light| {
                code(narrow(bt1886_inverse_eotf(light) * 255.0))
            }),
        }
    }

    /// 8-bit R'G'B' of the source's R'G'B' signal.
    fn rgb8(&self, signal: [f32; 3]) -> [u8; 3] {
        // Between two steps, for channels the gamut conversion takes from
        // one another and leaves near black.
        let mut nits = signal.map(|c| {
            let at = c.clamp(0.0, 1.0) * f32::from(SIGNAL_STEPS);
            // Clamped first, so it is a step of the table.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let step = (at as u16).min(SIGNAL_STEPS - 1);
            let [below, above] = self.linear[usize::from(step)];
            below + above * (at - f32::from(step))
        });
        if let Some((weights, scale)) = &self.hlg {
            let scale = scale.at(dot(*weights, nits));
            nits = nits.map(|c| c * scale);
        }
        let gain = self.gain.at(nits[0].max(nits[1]).max(nits[2]));
        let mapped = nits.map(|c| c * gain);
        self.gamut.map(|row| {
            let light = dot(row, mapped);
            if light < self.signal.least {
                0
            } else {
                self.signal.at(light)
            }
        })
    }
}

impl P010ToBgra {
    /// The conversion of pictures in `space`, with `options` for what the
    /// space leaves open.
    ///
    /// # Errors
    ///
    /// A colour space P010 does not carry: linear light, or no Y'CbCr
    /// matrix.
    pub fn new(space: ColorSpace, options: HdrOptions) -> Result<Self, HdrError> {
        let conversion = HdrConversion::decode(space, options)?;
        let quantizer = conversion.quantizer;
        let (kr, kb) = (conversion.matrix.kr, conversion.matrix.kb);
        let kg = conversion.matrix.kg();
        Ok(Self {
            luma: [
                narrow(quantizer.luma_offset),
                narrow(quantizer.luma_scale.recip()),
            ],
            chroma: [
                narrow(quantizer.chroma_offset),
                narrow(quantizer.chroma_scale.recip()),
            ],
            red_cr: narrow(2.0 * (1.0 - kr)),
            green: [
                narrow(-2.0 * (1.0 - kb) * kb / kg),
                narrow(-2.0 * (1.0 - kr) * kr / kg),
            ],
            blue_cb: narrow(2.0 * (1.0 - kb)),
            light: (!conversion.passthrough).then(|| Light::new(&conversion)),
        })
    }

    /// `area` of `picture` as opaque BGRA rows, `area.width * 4` bytes
    /// each, or `None` when the planes are too short for the area.
    #[must_use]
    pub fn convert(&self, picture: &P010Planes<'_>, area: PictureArea) -> Option<Vec<u8>> {
        bgra_rows(area.width, area.height, |from, part| {
            self.rows(picture, area, from, part)
        })
    }

    /// Convert the rows of `area` from `from` on into `out`.
    fn rows(
        &self,
        picture: &P010Planes<'_>,
        area: PictureArea,
        from: usize,
        out: &mut [u8],
    ) -> Option<()> {
        let sample = |bytes: &[u8], at: usize| {
            f32::from(u16::from_le_bytes([bytes[at], bytes[at + 1]]) >> 6)
        };
        for (index, line) in out.chunks_exact_mut(area.width * 4).enumerate() {
            let row = area.y + from + index;
            let start = row * picture.luma_pitch + area.x * 2;
            let luma = picture.luma.get(start..start + area.width * 2)?;
            // The Cb Cr pairs this row's pixels share with the row above
            // or below.
            let first_pair = (row / 2) * picture.chroma_pitch + (area.x & !1) * 2;
            let pairs = (area.x + area.width).div_ceil(2) - area.x / 2;
            let chroma = picture.chroma.get(first_pair..first_pair + pairs * 4)?;
            for (column, pixel) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let y = (sample(luma, column * 2) - self.luma[0]) * self.luma[1];
                let pair = (((area.x & 1) + column) & !1) * 2;
                let cb = (sample(chroma, pair) - self.chroma[0]) * self.chroma[1];
                let cr = (sample(chroma, pair + 2) - self.chroma[0]) * self.chroma[1];
                let [red, green, blue] = self.pixel(y, cb, cr);
                *pixel = [blue, green, red, u8::MAX];
            }
        }
        Some(())
    }

    /// 8-bit R'G'B' of normalized Y'CbCr.
    fn pixel(&self, y: f32, cb: f32, cr: f32) -> [u8; 3] {
        let signal = [
            y + self.red_cr * cr,
            y + self.green[0] * cb + self.green[1] * cr,
            y + self.blue_cb * cb,
        ];
        match &self.light {
            Some(light) => light.rgb8(signal),
            None => signal.map(|c| code(c * 255.0)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ColorPrimaries, ColorRange, MatrixCoefficients, TransferFunction};

    fn hlg() -> ColorSpace {
        ColorSpace {
            transfer: TransferFunction::HlgBt2100,
            ..ColorSpace::BT2020_HDR10
        }
    }

    /// A picture of `width` × 2 whose 2 × 2 blocks hold `codes`, one block
    /// each, padded by `pad` bytes per row.
    fn picture(codes: &[[u16; 3]], pad: usize) -> (Vec<u8>, Vec<u8>, usize) {
        let pitch = codes.len() * 4 + pad;
        let sample = |code: u16| (code << 6).to_le_bytes();
        let mut row = Vec::new();
        let mut chroma = Vec::new();
        for [y, cb, cr] in codes {
            row.extend_from_slice(&sample(*y));
            row.extend_from_slice(&sample(*y));
            chroma.extend_from_slice(&sample(*cb));
            chroma.extend_from_slice(&sample(*cr));
        }
        row.resize(pitch, 0xAA);
        chroma.resize(pitch, 0xAA);
        let luma = [row.clone(), row].concat();
        (luma, chroma, pitch)
    }

    /// Codes over the whole of the 10-bit range, out of video range
    /// included.
    fn grid() -> Vec<[u16; 3]> {
        let steps = |count: u16| (0..=count).map(move |step| step * (1023 / count));
        steps(31)
            .flat_map(|y| steps(7).flat_map(move |cb| steps(7).map(move |cr| [y, cb, cr])))
            .collect()
    }

    #[test]
    fn every_colour_space_stays_within_one_code_of_the_reference() {
        let bright = HdrOptions {
            pq_source_peak_nits: 4000.0,
            ..HdrOptions::default()
        };
        let dim = HdrOptions {
            pq_source_peak_nits: 150.0,
            ..HdrOptions::default()
        };
        let full = |space: ColorSpace| ColorSpace {
            range: ColorRange::Full,
            ..space
        };
        let wide_sdr = ColorSpace {
            transfer: TransferFunction::Bt709,
            ..ColorSpace::BT2020_HDR10
        };
        let bt601 = ColorSpace {
            primaries: ColorPrimaries::Bt601Pal,
            matrix: MatrixCoefficients::Bt601,
            ..ColorSpace::BT709_SDR
        };
        let codes = grid();
        let (luma, chroma, pitch) = picture(&codes, 6);
        let planes = P010Planes {
            luma: &luma,
            luma_pitch: pitch,
            chroma: &chroma,
            chroma_pitch: pitch,
        };
        let area = PictureArea {
            x: 0,
            y: 0,
            width: codes.len() * 2,
            height: 2,
        };
        for (name, space, options) in [
            ("PQ", ColorSpace::BT2020_HDR10, HdrOptions::default()),
            ("PQ, 4000 nits", ColorSpace::BT2020_HDR10, bright),
            ("PQ below SDR white", ColorSpace::BT2020_HDR10, dim),
            ("PQ, full range", full(ColorSpace::BT2020_HDR10), bright),
            ("HLG", hlg(), HdrOptions::default()),
            ("SDR BT.2020", wide_sdr, HdrOptions::default()),
            ("SDR BT.601", bt601, HdrOptions::default()),
            ("SDR BT.709", ColorSpace::BT709_SDR, HdrOptions::default()),
        ] {
            let reference = HdrConversion::decode(space, options).unwrap();
            let fast = P010ToBgra::new(space, options).unwrap();
            let out = fast.convert(&planes, area).unwrap();
            for (block, [y, cb, cr]) in codes.iter().enumerate() {
                let want = reference
                    .decode_pixel([
                        reference.quantizer.luma_value(*y),
                        reference.quantizer.chroma_value(*cb),
                        reference.quantizer.chroma_value(*cr),
                    ])
                    .map(|c| code(narrow(c * 255.0)));
                for (column, row) in [(0, 0), (1, 1)] {
                    let at = (row * area.width + block * 2 + column) * 4;
                    let got = &out[at..at + 4];
                    assert!(
                        got[2].abs_diff(want[0]) <= 1
                            && got[1].abs_diff(want[1]) <= 1
                            && got[0].abs_diff(want[2]) <= 1
                            && got[3] == 255,
                        "{name}: {y} {cb} {cr} gave {got:?}, not {want:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_picture_split_over_threads_is_the_same_as_its_parts() {
        // Large enough to be split: every block row has its own luma.
        let (width, height) = (1024_usize, 602_usize);
        let pitch = width * 2;
        let mut luma = vec![0_u8; pitch * height];
        for (index, sample) in luma.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let value = u16::try_from((index / width * 7 + index % width) % 1024).unwrap();
            *sample = (value << 6).to_le_bytes();
        }
        let mut chroma = vec![0_u8; pitch * height / 2];
        for (index, sample) in chroma.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let value = u16::try_from(400 + index / width % 200).unwrap();
            *sample = (value << 6).to_le_bytes();
        }
        let planes = P010Planes {
            luma: &luma,
            luma_pitch: pitch,
            chroma: &chroma,
            chroma_pitch: pitch,
        };
        let converter = P010ToBgra::new(ColorSpace::BT2020_HDR10, HdrOptions::default()).unwrap();
        let area = |y, height| PictureArea {
            x: 0,
            y,
            width,
            height,
        };
        let whole = converter.convert(&planes, area(0, height)).unwrap();
        let parts: Vec<u8> = (0..height)
            .step_by(43)
            .flat_map(|y| {
                converter
                    .convert(&planes, area(y, 43.min(height - y)))
                    .unwrap()
            })
            .collect();
        assert!(whole == parts, "the split picture differs");
        // Too short by one row, whichever thread meets it.
        assert!(converter.convert(&planes, area(1, height)).is_none());
    }

    #[test]
    fn an_area_at_an_odd_corner_reads_its_own_chroma() {
        let grey = 512;
        let codes = [[940, grey, grey], [64, grey, grey], [500, 960, grey]];
        let (luma, chroma, pitch) = picture(&codes, 2);
        let planes = P010Planes {
            luma: &luma,
            luma_pitch: pitch,
            chroma: &chroma,
            chroma_pitch: pitch,
        };
        let converter = P010ToBgra::new(ColorSpace::BT709_SDR, HdrOptions::default()).unwrap();
        let out = converter
            .convert(
                &planes,
                PictureArea {
                    x: 1,
                    y: 1,
                    width: 4,
                    height: 1,
                },
            )
            .unwrap();
        assert_eq!(&out[..4], &[255, 255, 255, 255]);
        assert_eq!(&out[4..12], &[0, 0, 0, 255, 0, 0, 0, 255]);
        // The blue block: its blue well above its red.
        assert!(out[12] > out[14] + 100, "{:?}", &out[12..16]);
    }

    #[test]
    fn spaces_p010_does_not_carry_are_refused() {
        let linear = ColorSpace {
            transfer: TransferFunction::Linear,
            ..ColorSpace::BT2020_HDR10
        };
        assert!(P010ToBgra::new(linear, HdrOptions::default()).is_err());
        assert!(P010ToBgra::new(ColorSpace::SRGB, HdrOptions::default()).is_err());
    }
}
