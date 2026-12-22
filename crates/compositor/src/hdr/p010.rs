//! P010 frames to and from 8-bit BGRA or RGBA on the CPU (ADR-0105).

use std::sync::Arc;

use openrecord_application::ports::compositor::CompositorError;
use openrecord_media_core::{ColorSpace, PixelFormat, VideoFrame};

use super::{HdrConversion, HdrOptions};

/// Bytes of a P010 frame of `width` × `height` with rows `stride` bytes
/// apart: `height` luma rows and `height / 2` chroma rows. `None` when the
/// size is odd or empty, or the stride is shorter than a row.
#[must_use]
pub fn p010_len(width: u32, height: u32, stride: u32) -> Option<usize> {
    let (width, height, stride) = (width as usize, height as usize, stride as usize);
    let valid = width >= 2
        && height >= 2
        && width.is_multiple_of(2)
        && height.is_multiple_of(2)
        && stride >= width * 2;
    valid.then(|| stride * (height + height / 2))
}

/// A P010 or 8-bit CPU frame's fields, checked.
struct Pixels<'a> {
    format: PixelFormat,
    width: usize,
    height: usize,
    stride: usize,
    data: &'a [u8],
    color_space: ColorSpace,
}

fn cpu_frame(frame: &VideoFrame) -> Result<Pixels<'_>, CompositorError> {
    let VideoFrame::Cpu {
        format,
        width,
        height,
        stride,
        data,
        color_space,
        ..
    } = frame
    else {
        return Err(CompositorError::Unsupported(
            "the CPU HDR conversion needs CPU frames".into(),
        ));
    };
    Ok(Pixels {
        format: *format,
        width: *width as usize,
        height: *height as usize,
        stride: *stride as usize,
        data,
        color_space: *color_space,
    })
}

fn invalid(pixels: &Pixels<'_>) -> CompositorError {
    CompositorError::InvalidFrame(format!(
        "{}x{} {:?} with stride {} does not fit {} bytes",
        pixels.width,
        pixels.height,
        pixels.format,
        pixels.stride,
        pixels.data.len()
    ))
}

fn even_size(pixels: &Pixels<'_>) -> Result<(), CompositorError> {
    let even = pixels.width >= 2
        && pixels.height >= 2
        && pixels.width.is_multiple_of(2)
        && pixels.height.is_multiple_of(2);
    if even {
        Ok(())
    } else {
        Err(CompositorError::Unsupported(format!(
            "4:2:0 needs an even width and height of at least 2, not {}x{}",
            pixels.width, pixels.height
        )))
    }
}

/// Red and blue byte offsets of a BGRA or RGBA pixel.
fn channel_order(format: PixelFormat) -> Result<(usize, usize), CompositorError> {
    match format {
        PixelFormat::Bgra8 => Ok((2, 0)),
        PixelFormat::Rgba8 => Ok((0, 2)),
        other => Err(CompositorError::Unsupported(format!(
            "8-bit frames are BGRA or RGBA, not {other:?}"
        ))),
    }
}

fn sample(data: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([data[offset], data[offset + 1]]) >> 6
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // clamped to 0..=255
fn to_u8(value: f64) -> u8 {
    (value * 255.0 + 0.5).floor().clamp(0.0, 255.0) as u8
}

/// A P010 CPU frame whose size, stride and length were checked.
pub(super) struct P010Frame<'a> {
    pixels: Pixels<'a>,
}

impl<'a> P010Frame<'a> {
    /// `frame` when it is a P010 CPU frame of even size whose data holds
    /// both planes.
    pub(super) fn check(frame: &'a VideoFrame) -> Result<Self, CompositorError> {
        let pixels = cpu_frame(frame)?;
        if pixels.format != PixelFormat::P010 {
            return Err(CompositorError::Unsupported(format!(
                "expected P010, not {:?}",
                pixels.format
            )));
        }
        even_size(&pixels)?;
        let needed = p010_len(
            u32::try_from(pixels.width).unwrap_or(u32::MAX),
            u32::try_from(pixels.height).unwrap_or(u32::MAX),
            u32::try_from(pixels.stride).unwrap_or(0),
        );
        if needed.is_none_or(|needed| pixels.data.len() < needed) {
            return Err(invalid(&pixels));
        }
        Ok(Self { pixels })
    }

    /// Width and height in pixels.
    pub(super) fn size(&self) -> (usize, usize) {
        (self.pixels.width, self.pixels.height)
    }

    /// Colour space the frame says it is in.
    pub(super) fn color_space(&self) -> ColorSpace {
        self.pixels.color_space
    }

    /// 10-bit Y, Cb and Cr codes of pixel `(x, y)`: its own luma and the
    /// chroma of its 2×2 block.
    pub(super) fn codes(&self, x: usize, y: usize) -> [u16; 3] {
        let (data, stride) = (self.pixels.data, self.pixels.stride);
        let chroma = stride * self.pixels.height + (y / 2) * stride + (x / 2) * 4;
        [
            sample(data, y * stride + x * 2),
            sample(data, chroma),
            sample(data, chroma + 2),
        ]
    }
}

/// Convert a P010 CPU frame (SDR, PQ or HLG, as its colour space says) to
/// 8-bit `out` (BGRA or RGBA) SDR BT.709, opaque, rows `4 · width` bytes.
pub fn p010_to_rgb8(
    frame: &VideoFrame,
    out: PixelFormat,
    options: HdrOptions,
) -> Result<VideoFrame, CompositorError> {
    let pixels = P010Frame::check(frame)?;
    let (red, blue) = channel_order(out)?;
    let conversion = HdrConversion::decode(pixels.color_space(), options)?;
    let q = conversion.quantizer;
    let (width, height) = pixels.size();
    let mut rgb = vec![0_u8; width * height * 4];
    for y in 0..height {
        for x in 0..width {
            let [luma, cb, cr] = pixels.codes(x, y);
            let ycbcr = [q.luma_value(luma), q.chroma_value(cb), q.chroma_value(cr)];
            let [r, g, b] = conversion.decode_pixel(ycbcr).map(to_u8);
            let pixel = &mut rgb[(y * width + x) * 4..][..4];
            pixel[red] = r;
            pixel[1] = g;
            pixel[blue] = b;
            pixel[3] = 255;
        }
    }
    Ok(VideoFrame::Cpu {
        format: out,
        width: frame.size().0,
        height: frame.size().1,
        stride: frame.size().0 * 4,
        data: Arc::from(rgb.into_boxed_slice()),
        color_space: conversion.rgb_color_space(pixels.color_space().transfer),
        pts: frame.pts(),
    })
}

/// Convert an 8-bit BGRA or RGBA CPU frame (sRGB or BT.709 transfer, as
/// its colour space says) to P010 in `target`, rows `2 · width` bytes.
/// Alpha is ignored.
pub fn rgb8_to_p010(
    frame: &VideoFrame,
    target: ColorSpace,
    options: HdrOptions,
) -> Result<VideoFrame, CompositorError> {
    let pixels = cpu_frame(frame)?;
    let (red, blue) = channel_order(pixels.format)?;
    even_size(&pixels)?;
    let (width, height, stride, data) = (pixels.width, pixels.height, pixels.stride, pixels.data);
    if stride < width * 4 || data.len() < stride * (height - 1) + width * 4 {
        return Err(invalid(&pixels));
    }
    let conversion = HdrConversion::encode(pixels.color_space, target, options)?;
    let (matrix, q) = (conversion.matrix, conversion.quantizer);

    // P010 side R'G'B' of every pixel.
    let mut encoded = Vec::with_capacity(width * height);
    for row in data.chunks(stride).take(height) {
        for pixel in row[..width * 4].as_chunks::<4>().0 {
            let rgb = [pixel[red], pixel[1], pixel[blue]].map(|c| f64::from(c) / 255.0);
            encoded.push(conversion.encode_pixel(rgb));
        }
    }

    let out_stride = width * 2;
    let mut out = vec![0_u8; out_stride * (height + height / 2)];
    let (luma_plane, chroma_plane) = out.split_at_mut(out_stride * height);
    for (index, rgb) in encoded.iter().enumerate() {
        let code = q.luma(matrix.encode(*rgb)[0]) << 6;
        luma_plane[index * 2..index * 2 + 2].copy_from_slice(&code.to_le_bytes());
    }
    for cy in 0..height / 2 {
        for cx in 0..width / 2 {
            let mut sum = [0.0; 3];
            for (dy, dx) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                let rgb = encoded[(cy * 2 + dy) * width + cx * 2 + dx];
                for (total, channel) in sum.iter_mut().zip(rgb) {
                    *total += channel;
                }
            }
            let [_, cb, cr] = matrix.encode(sum.map(|total| total / 4.0));
            let at = cy * out_stride + cx * 4;
            chroma_plane[at..at + 2].copy_from_slice(&(q.chroma(cb) << 6).to_le_bytes());
            chroma_plane[at + 2..at + 4].copy_from_slice(&(q.chroma(cr) << 6).to_le_bytes());
        }
    }
    Ok(VideoFrame::Cpu {
        format: PixelFormat::P010,
        width: frame.size().0,
        height: frame.size().1,
        stride: frame.size().0 * 2,
        data: Arc::from(out.into_boxed_slice()),
        color_space: target,
        pts: frame.pts(),
    })
}

#[cfg(test)]
mod tests {
    use openrecord_media_core::{
        ColorPrimaries, ColorRange, MatrixCoefficients, Timestamp, TransferFunction,
    };

    use super::*;

    const HLG: ColorSpace = ColorSpace {
        transfer: TransferFunction::HlgBt2100,
        ..ColorSpace::BT2020_HDR10
    };

    const BT709_VIDEO: ColorSpace = ColorSpace {
        primaries: ColorPrimaries::Bt709,
        transfer: TransferFunction::Bt709,
        matrix: MatrixCoefficients::Identity,
        range: ColorRange::Full,
    };

    /// An 8-bit frame filled by `pixel(x, y) -> [r, g, b]`.
    fn rgb8(
        format: PixelFormat,
        space: ColorSpace,
        (width, height): (u32, u32),
        pixel: impl Fn(u32, u32) -> [u8; 3],
    ) -> VideoFrame {
        let mut data = Vec::new();
        for y in 0..height {
            for x in 0..width {
                let [r, g, b] = pixel(x, y);
                let bytes = if format == PixelFormat::Bgra8 {
                    [b, g, r, 255]
                } else {
                    [r, g, b, 255]
                };
                data.extend_from_slice(&bytes);
            }
        }
        VideoFrame::Cpu {
            format,
            width,
            height,
            stride: width * 4,
            data: Arc::from(data.into_boxed_slice()),
            color_space: space,
            pts: Timestamp::new(5, 60),
        }
    }

    fn bytes(frame: &VideoFrame) -> &[u8] {
        let VideoFrame::Cpu { data, .. } = frame else {
            unreachable!()
        };
        data
    }

    fn luma_code(frame: &VideoFrame, x: usize, y: usize) -> u16 {
        let VideoFrame::Cpu { stride, data, .. } = frame else {
            unreachable!()
        };
        let at = y * *stride as usize + x * 2;
        u16::from_le_bytes([data[at], data[at + 1]])
    }

    /// Largest difference between two 8-bit frames of the same size.
    fn max_difference(a: &VideoFrame, b: &VideoFrame) -> u8 {
        bytes(a)
            .iter()
            .zip(bytes(b))
            .map(|(x, y)| x.abs_diff(*y))
            .max()
            .unwrap_or(0)
    }

    /// Every 2×2 block one colour, so chroma subsampling loses nothing.
    fn blocks(x: u32, y: u32) -> [u8; 3] {
        let block = (x / 2) * 37 + (y / 2) * 101;
        [block, block * 7 + 3, block * 13 + 11].map(|c| u8::try_from(c % 256).unwrap())
    }

    #[test]
    fn p010_samples_sit_in_the_high_bits() {
        let white = rgb8(PixelFormat::Bgra8, ColorSpace::SRGB, (2, 2), |_, _| {
            [255; 3]
        });
        let sdr = rgb8_to_p010(&white, ColorSpace::BT709_SDR, HdrOptions::default()).unwrap();
        assert_eq!(sdr.format(), PixelFormat::P010);
        // 10-bit limited white is 940, stored as 940 << 6.
        assert_eq!(luma_code(&sdr, 0, 0), 940 << 6);
        assert_eq!(luma_code(&sdr, 1, 1), 940 << 6);
        let chroma = &bytes(&sdr)[2 * 2 * 2..];
        assert_eq!(u16::from_le_bytes([chroma[0], chroma[1]]), 512 << 6);
        assert_eq!(u16::from_le_bytes([chroma[2], chroma[3]]), 512 << 6);
        assert_eq!(p010_len(2, 2, 4), Some(12));
        assert_eq!(bytes(&sdr).len(), 12);
        // HDR10: SDR white at 203 nits is code 573; HLG: code 721.
        let pq = rgb8_to_p010(&white, ColorSpace::BT2020_HDR10, HdrOptions::default()).unwrap();
        assert_eq!(luma_code(&pq, 0, 0) >> 6, 573);
        let hlg = rgb8_to_p010(&white, HLG, HdrOptions::default()).unwrap();
        assert_eq!(luma_code(&hlg, 0, 0) >> 6, 721);
    }

    #[test]
    fn sdr_round_trips_through_10_bits() {
        for range in [ColorRange::Limited, ColorRange::Full] {
            for format in [PixelFormat::Bgra8, PixelFormat::Rgba8] {
                let target = ColorSpace {
                    range,
                    ..ColorSpace::BT709_SDR
                };
                let source = rgb8(format, ColorSpace::SRGB, (64, 32), blocks);
                let p010 = rgb8_to_p010(&source, target, HdrOptions::default()).unwrap();
                let back = p010_to_rgb8(&p010, format, HdrOptions::default()).unwrap();
                assert_eq!(back.format(), format);
                assert_eq!(back.pts(), source.pts());
                let difference = max_difference(&source, &back);
                assert!(difference <= 1, "{range:?} {format:?}: {difference}");
            }
        }
    }

    #[test]
    fn hdr_round_trips_when_no_tone_mapping_is_needed() {
        // The PQ source peak at SDR white makes the tone mapping the
        // identity, so BT.709 video goes to light, to BT.2020 PQ, and back.
        let options = HdrOptions {
            pq_source_peak_nits: 203.0,
            ..HdrOptions::default()
        };
        for target in [
            ColorSpace::BT2020_HDR10,
            ColorSpace {
                range: ColorRange::Full,
                ..ColorSpace::BT2020_HDR10
            },
        ] {
            let encode = HdrConversion::encode(BT709_VIDEO, target, options).unwrap();
            let decode = HdrConversion::decode(target, options).unwrap();
            let source = rgb8(PixelFormat::Bgra8, BT709_VIDEO, (64, 32), blocks);
            let p010 = rgb8_to_p010(&source, target, options).unwrap();
            let back = p010_to_rgb8(&p010, PixelFormat::Bgra8, options).unwrap();
            let (mut worst, mut worst_cell) = (0.0_f64, 0.0_f64);
            for (before, after) in bytes(&source).chunks(4).zip(bytes(&back).chunks(4)) {
                let rgb = [before[2], before[1], before[0]].map(|c| f64::from(c) / 255.0);
                let ycbcr = encode.matrix.encode(encode.encode_pixel(rgb));
                // Without quantization the round trip is exact.
                let exact = decode.decode_pixel(ycbcr);
                for (a, b) in exact.iter().zip(rgb) {
                    assert!((a - b).abs() < 1e-9, "{rgb:?} came back as {exact:?}");
                }
                // With it, each channel stays within what the 10-bit cell
                // around the exact Y'CbCr allows (its corners decoded), plus
                // one 8-bit code of rounding. Dark channels of bright,
                // saturated colours move most: BT.709 red is a mix of all
                // three BT.2020 channels.
                let q = encode.quantizer;
                let half = [
                    0.5 / q.luma_scale,
                    0.5 / q.chroma_scale,
                    0.5 / q.chroma_scale,
                ];
                let mut low = [f64::MAX; 3];
                let mut high = [f64::MIN; 3];
                for corner in 0..8 {
                    let shifted: [f64; 3] = std::array::from_fn(|i| {
                        let sign = if corner >> i & 1 == 0 { -1.0 } else { 1.0 };
                        ycbcr[i] + sign * half[i]
                    });
                    let decoded = decode.decode_pixel(shifted).map(|c| c * 255.0);
                    for i in 0..3 {
                        low[i] = low[i].min(decoded[i]);
                        high[i] = high[i].max(decoded[i]);
                    }
                }
                let after = [after[2], after[1], after[0]].map(f64::from);
                for i in 0..3 {
                    assert!(
                        after[i] >= low[i] - 1.0 && after[i] <= high[i] + 1.0,
                        "{target:?}: {rgb:?} channel {i} came back as {} outside {}..{}",
                        after[i],
                        low[i],
                        high[i]
                    );
                    worst_cell = worst_cell.max(high[i] - low[i]);
                }
                for (a, b) in rgb.iter().zip(after) {
                    worst = worst.max((a * 255.0 - b).abs());
                }
            }
            println!("{target:?}: max {worst:.0} codes, widest 10-bit cell {worst_cell:.2} codes");
        }
    }

    #[test]
    fn grays_stay_neutral_and_ordered_through_pq_and_hlg() {
        let ramp = rgb8(PixelFormat::Bgra8, ColorSpace::SRGB, (256, 2), |x, _| {
            [u8::try_from(x).unwrap(); 3]
        });
        for target in [ColorSpace::BT2020_HDR10, HLG] {
            let p010 = rgb8_to_p010(&ramp, target, HdrOptions::default()).unwrap();
            let back = p010_to_rgb8(&p010, PixelFormat::Bgra8, HdrOptions::default()).unwrap();
            let mut previous = 0;
            for pixel in bytes(&back)[..256 * 4].chunks(4) {
                assert!(pixel[0].abs_diff(pixel[1]) <= 1 && pixel[1].abs_diff(pixel[2]) <= 1);
                assert!(pixel[1] >= previous, "{target:?}: the ramp went down");
                previous = pixel[1];
            }
            assert_eq!(&bytes(&back)[..4], &[0, 0, 0, 255]);
        }
    }

    #[test]
    fn wide_gamut_red_is_clipped_to_bt709_red() {
        // Pure BT.2020 red at 1000 nits is outside BT.709: it decodes to
        // the brightest BT.709 red.
        let options = HdrOptions::default();
        let conversion = HdrConversion::decode(ColorSpace::BT2020_HDR10, options).unwrap();
        let red = [super::super::pq_inverse_eotf(1000.0), 0.0, 0.0];
        let ycbcr = conversion.matrix.encode(red);
        let decoded = conversion.decode_pixel(ycbcr).map(to_u8);
        assert_eq!(decoded, [255, 0, 0]);
    }

    #[test]
    fn invalid_frames_are_refused() {
        let options = HdrOptions::default();
        let odd = rgb8(PixelFormat::Bgra8, ColorSpace::SRGB, (3, 2), |_, _| [0; 3]);
        assert!(matches!(
            rgb8_to_p010(&odd, ColorSpace::BT2020_HDR10, options),
            Err(CompositorError::Unsupported(_))
        ));
        let nv12 = VideoFrame::Cpu {
            format: PixelFormat::Nv12,
            width: 2,
            height: 2,
            stride: 2,
            data: Arc::from(vec![0_u8; 6].into_boxed_slice()),
            color_space: ColorSpace::BT709_SDR,
            pts: Timestamp::new(0, 60),
        };
        assert!(p010_to_rgb8(&nv12, PixelFormat::Bgra8, options).is_err());
        assert!(rgb8_to_p010(&nv12, ColorSpace::BT2020_HDR10, options).is_err());
        let short = VideoFrame::Cpu {
            format: PixelFormat::P010,
            width: 4,
            height: 4,
            stride: 8,
            data: Arc::from(vec![0_u8; 40].into_boxed_slice()),
            color_space: ColorSpace::BT2020_HDR10,
            pts: Timestamp::new(0, 60),
        };
        assert!(matches!(
            p010_to_rgb8(&short, PixelFormat::Bgra8, options),
            Err(CompositorError::InvalidFrame(_))
        ));
        let white = rgb8(PixelFormat::Bgra8, ColorSpace::SRGB, (2, 2), |_, _| {
            [255; 3]
        });
        let p010 = rgb8_to_p010(&white, ColorSpace::BT2020_HDR10, options).unwrap();
        assert!(p010_to_rgb8(&p010, PixelFormat::P010, options).is_err());
        assert_eq!(p010_len(3, 2, 6), None);
        assert_eq!(p010_len(4, 2, 6), None);
    }

    #[test]
    fn decoded_frames_say_what_they_hold() {
        let options = HdrOptions::default();
        let white = rgb8(PixelFormat::Bgra8, ColorSpace::SRGB, (2, 2), |_, _| {
            [255; 3]
        });
        let pq = rgb8_to_p010(&white, ColorSpace::BT2020_HDR10, options).unwrap();
        let VideoFrame::Cpu { color_space, .. } =
            p010_to_rgb8(&pq, PixelFormat::Rgba8, options).unwrap()
        else {
            unreachable!()
        };
        assert_eq!(color_space, BT709_VIDEO);
        let sdr = rgb8_to_p010(&white, ColorSpace::BT709_SDR, options).unwrap();
        let VideoFrame::Cpu { color_space, .. } =
            p010_to_rgb8(&sdr, PixelFormat::Rgba8, options).unwrap()
        else {
            unreachable!()
        };
        assert_eq!(color_space.transfer, TransferFunction::Bt709);
    }
}
