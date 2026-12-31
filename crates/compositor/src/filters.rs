//! Source filters (`TASK.md` 4.7): color correction, chroma key and image
//! mask, applied to one source image before it is drawn as a layer.
//!
//! Each filter takes a BGRA8 or RGBA8 frame of straight (not
//! premultiplied) alpha and returns a frame of the same size, format,
//! color space and timestamp. The functions here are the CPU reference:
//! they compute in `f32`, operation for operation and in the same order,
//! what the Direct3D 11 filter shaders compute
//! (`crates/gpu/src/d3d11/shaders/filter_*.hlsl`, compiled with IEEE
//! strictness), from the same derived constants. Every channel is then
//! quantized as `floor(clamp(v, 0, 1) · 255 + 0.5)`.
//!
//! The filters are values: user parameters are checked (finite, in range)
//! and turned into the constants both implementations use, so the GPU never
//! sees a number the CPU reference did not.
//!
//! [`filter_scene`] attaches them to scene layers: one chain of the
//! port's `LayerFilter`s per layer (ADR-0127). Not here yet: the source
//! inspector that edits them.

mod backdrop;
mod cache;
mod chroma_key;
mod color;
mod layer;
mod mask;

use std::sync::Arc;

use openrecord_application::ports::compositor::CompositorError;
use openrecord_media_core::{PixelFormat, VideoFrame};

use crate::cpu_scene::{RgbaImage, ALPHA_SCALE};

#[cfg(windows)]
pub(crate) use backdrop::WEIGHTS as BACKDROP_WEIGHTS;
pub use backdrop::{backdrop, BackdropConstants};
pub(crate) use cache::FilterCache;
pub(crate) use cache::{has_effect, stamped};
pub use chroma_key::{chroma_key, key_pixel, ChromaKey, ChromaKeyConstants};
pub use color::{color_correct, correct_color, ColorConstants, ColorCorrection};
#[cfg(windows)]
pub(crate) use layer::image_mask_params;
pub(crate) use layer::mask_image;
pub use layer::{apply_layer_filter, filter_scene};
pub use mask::{image_mask, mask_texel, mask_value, ImageMask, MaskChannel, MaskConstants};

/// BT.709 luma weights of R', G' and B': the luma of color correction's
/// saturation, of the chroma key's color difference and of luma masks.
pub const LUMA_WEIGHTS: [f32; 3] = [0.2126, 0.7152, 0.0722];

/// `v` (0 to 1) as an 8-bit code: `floor(clamp(v, 0, 1) · 255 + 0.5)`, as
/// the filter shaders quantize. NaN gives 0.
#[must_use]
pub fn quantize(v: f32) -> u8 {
    // After the clamp the sum is 0.5 to 255.5 (or NaN), where the cast's
    // truncation toward zero is the floor: the same code without a call
    // to `floorf` on targets without SSE4.1. NaN casts to 0.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let code = (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    code
}

/// An 8-bit code as the filters read it: `c · (1 / 255)`, with the `f32`
/// nearest to 1 / 255 the layer shader also uses.
#[must_use]
pub fn unit(code: u8) -> f32 {
    f32::from(code) * ALPHA_SCALE
}

/// Fail with [`CompositorError::Unsupported`] naming `what` unless `value`
/// is finite and in `range`.
fn check_range(
    what: &str,
    value: f32,
    range: std::ops::RangeInclusive<f32>,
) -> Result<(), CompositorError> {
    if value.is_finite() && range.contains(&value) {
        Ok(())
    } else {
        Err(CompositorError::Unsupported(format!(
            "{what} {value} is outside {} to {}",
            range.start(),
            range.end()
        )))
    }
}

/// Straight R, G, B, A codes of a pixel of `image`, in that order whatever
/// the byte order.
fn straight(image: &RgbaImage<'_>, x: u32, y: u32) -> [u8; 4] {
    let offset = y as usize * image.stride as usize + x as usize * 4;
    let pixel = &image.data[offset..offset + 4];
    if image.format == PixelFormat::Bgra8 {
        [pixel[2], pixel[1], pixel[0], pixel[3]]
    } else {
        [pixel[0], pixel[1], pixel[2], pixel[3]]
    }
}

/// A pixel of a BGRA8 frame (`BGRA`) or an RGBA8 one as R, G, B, A, or
/// back: the order is its own inverse.
fn swizzle<const BGRA: bool>(pixel: [u8; 4]) -> [u8; 4] {
    let [first, g, third, a] = pixel;
    if BGRA {
        [third, g, first, a]
    } else {
        pixel
    }
}

/// A packed buffer of `len` bytes to write a filtered frame into: `spare`
/// when it is that long and nothing else holds it, a new one otherwise.
fn packed_buffer(len: usize, spare: Option<Arc<[u8]>>) -> Arc<[u8]> {
    if let Some(mut spare) = spare {
        if spare.len() == len && Arc::get_mut(&mut spare).is_some() {
            return spare;
        }
    }
    std::iter::repeat_n(0, len).collect()
}

/// `image`'s pixels through `pixel(x, y, [r, g, b, a])`, also R, G, B,
/// A, written into `out`, whose rows are packed in the image's format.
fn map_into(
    image: &RgbaImage<'_>,
    out: &mut [u8],
    pixel: impl FnMut(u32, u32, [u8; 4]) -> [u8; 4],
) {
    if image.format == PixelFormat::Bgra8 {
        map_rows::<true>(image, out, pixel);
    } else {
        map_rows::<false>(image, out, pixel);
    }
}

/// [`map_into`] for one byte order, known when compiling.
fn map_rows<const BGRA: bool>(
    image: &RgbaImage<'_>,
    out: &mut [u8],
    mut pixel: impl FnMut(u32, u32, [u8; 4]) -> [u8; 4],
) {
    let row = image.width as usize * 4;
    for (y, out_row) in (0..image.height).zip(out.chunks_exact_mut(row)) {
        let start = y as usize * image.stride as usize;
        let (in_pixels, _) = image.data[start..start + row].as_chunks::<4>();
        let (out_pixels, _) = out_row.as_chunks_mut::<4>();
        for ((x, from), to) in (0..image.width).zip(in_pixels).zip(out_pixels) {
            *to = swizzle::<BGRA>(pixel(x, y, swizzle::<BGRA>(*from)));
        }
    }
}

/// The packed `data` of a `width`-wide frame of `format` through
/// `pixel(x, y, [r, g, b, a])`, in place.
fn map_in_place(
    format: PixelFormat,
    width: u32,
    data: &mut [u8],
    pixel: impl FnMut(u32, u32, [u8; 4]) -> [u8; 4],
) {
    if format == PixelFormat::Bgra8 {
        map_rows_in_place::<true>(width, data, pixel);
    } else {
        map_rows_in_place::<false>(width, data, pixel);
    }
}

/// [`map_in_place`] for one byte order, known when compiling.
fn map_rows_in_place<const BGRA: bool>(
    width: u32,
    data: &mut [u8],
    mut pixel: impl FnMut(u32, u32, [u8; 4]) -> [u8; 4],
) {
    for (y, row) in (0..).zip(data.chunks_exact_mut(width as usize * 4)) {
        let (pixels, _) = row.as_chunks_mut::<4>();
        for (x, p) in (0..width).zip(pixels) {
            *p = swizzle::<BGRA>(pixel(x, y, swizzle::<BGRA>(*p)));
        }
    }
}

/// A frame of a filter in progress: the source, which is only read, or a
/// packed buffer of the chain's own, which the next filter overwrites.
pub(crate) enum Work<'a> {
    /// The frame the chain started from.
    Source(&'a VideoFrame),
    /// A packed frame that nothing else holds.
    Owned(VideoFrame),
}

impl Work<'_> {
    /// The frame.
    pub(crate) fn frame(&self) -> &VideoFrame {
        match self {
            Work::Source(frame) => frame,
            Work::Owned(frame) => frame,
        }
    }

    /// This frame's pixels through `pixel(x, y, [r, g, b, a])`, also R,
    /// G, B, A, as a packed frame of the same size, format, color space
    /// and timestamp: written over an owned frame, else into `spare` when
    /// it fits and nothing else holds it, else into a new buffer.
    pub(crate) fn map(
        self,
        spare: Option<Arc<[u8]>>,
        pixel: impl FnMut(u32, u32, [u8; 4]) -> [u8; 4],
    ) -> Result<VideoFrame, CompositorError> {
        let frame = match self {
            Work::Source(frame) => return map_frame_into(frame, spare, pixel),
            Work::Owned(frame) => frame,
        };
        let VideoFrame::Cpu {
            format,
            width,
            height,
            stride,
            mut data,
            color_space,
            pts,
        } = frame
        else {
            return map_frame_into(&frame, spare, pixel);
        };
        let packed = stride == width * 4 && data.len() == stride as usize * height as usize;
        if let Some(bytes) = Arc::get_mut(&mut data).filter(|_| packed) {
            map_in_place(format, width, bytes, pixel);
            return Ok(VideoFrame::Cpu {
                format,
                width,
                height,
                stride,
                data,
                color_space,
                pts,
            });
        }
        let frame = VideoFrame::Cpu {
            format,
            width,
            height,
            stride,
            data,
            color_space,
            pts,
        };
        map_frame_into(&frame, spare, pixel)
    }
}

/// A frame like `source` (a CPU BGRA8 or RGBA8 frame) whose pixels are
/// `pixel(x, y, [r, g, b, a])`, also R, G, B, A. Rows are packed.
#[cfg(test)]
fn map_frame(
    source: &VideoFrame,
    pixel: impl FnMut(u32, u32, [u8; 4]) -> [u8; 4],
) -> Result<VideoFrame, CompositorError> {
    map_frame_into(source, None, pixel)
}

/// [`map_frame`] writing into `spare` when it fits and nothing else holds
/// it.
fn map_frame_into(
    source: &VideoFrame,
    spare: Option<Arc<[u8]>>,
    pixel: impl FnMut(u32, u32, [u8; 4]) -> [u8; 4],
) -> Result<VideoFrame, CompositorError> {
    let image = RgbaImage::of(source)?;
    let VideoFrame::Cpu {
        color_space, pts, ..
    } = source
    else {
        unreachable!("RgbaImage::of accepts CPU frames only");
    };
    let mut data = packed_buffer(image.width as usize * image.height as usize * 4, spare);
    let out = Arc::get_mut(&mut data).expect("a packed buffer is held by nothing else");
    map_into(&image, out, pixel);
    Ok(VideoFrame::Cpu {
        format: image.format,
        width: image.width,
        height: image.height,
        stride: image.width * 4,
        data,
        color_space: *color_space,
        pts: *pts,
    })
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::sync::Arc;

    use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

    /// A CPU frame of `format` filled by `pixel(x, y) -> [r, g, b, a]`,
    /// rows padded by 8 bytes so that strides are honored.
    pub fn frame(
        format: PixelFormat,
        width: u32,
        height: u32,
        pixel: impl Fn(u32, u32) -> [u8; 4],
    ) -> VideoFrame {
        let stride = width * 4 + 8;
        let mut data = vec![0xEE; stride as usize * height as usize];
        for y in 0..height {
            for x in 0..width {
                let [r, g, b, a] = pixel(x, y);
                let bytes = if format == PixelFormat::Bgra8 {
                    [b, g, r, a]
                } else {
                    [r, g, b, a]
                };
                let offset = (y * stride + x * 4) as usize;
                data[offset..offset + 4].copy_from_slice(&bytes);
            }
        }
        VideoFrame::Cpu {
            format,
            width,
            height,
            stride,
            data: Arc::from(data),
            color_space: ColorSpace::BT709_SDR,
            pts: Timestamp::from_nanos(42),
        }
    }

    /// R, G, B, A of pixel `(x, y)` of a packed CPU frame.
    pub fn rgba(frame: &VideoFrame, x: u32, y: u32) -> [u8; 4] {
        let VideoFrame::Cpu {
            format,
            stride,
            data,
            ..
        } = frame
        else {
            panic!("a CPU frame");
        };
        let offset = (y * stride + x * 4) as usize;
        let p = &data[offset..offset + 4];
        if *format == PixelFormat::Bgra8 {
            [p[2], p[1], p[0], p[3]]
        } else {
            [p[0], p[1], p[2], p[3]]
        }
    }

    /// A deterministic pseudo-random byte for `(x, y, salt)`.
    pub fn hash(x: u32, y: u32, salt: u32) -> u8 {
        let mut h = x
            .wrapping_mul(0x9E37_79B1)
            .wrapping_add(y.wrapping_mul(0x85EB_CA77))
            .wrapping_add(salt.wrapping_mul(0xC2B2_AE3D));
        h ^= h >> 15;
        h = h.wrapping_mul(0x2C1B_3C6D);
        h ^= h >> 12;
        h.to_le_bytes()[0]
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::{frame, hash, rgba};
    use super::*;

    #[test]
    fn every_code_survives_unit_and_quantize() {
        for code in 0..=255_u8 {
            assert_eq!(quantize(unit(code)), code);
        }
        assert_eq!(quantize(-0.5), 0);
        assert_eq!(quantize(2.0), 255);
        assert_eq!(quantize(f32::NAN), 0);
    }

    #[test]
    fn quantize_is_the_floor_the_shaders_take() {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let floored = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8;
        // A spread of every sign, exponent and mantissa, then every value
        // within a few hundred steps of each code's rounding boundary.
        for bits in (0..=u32::MAX).step_by(4099) {
            let v = f32::from_bits(bits);
            assert_eq!(quantize(v), floored(v), "{v:e}");
        }
        for code in 0..=256_u16 {
            let boundary = (f32::from(code) - 0.5) / 255.0;
            let mut v = boundary;
            for _ in 0..300 {
                v = v.next_down();
            }
            for _ in 0..600 {
                assert_eq!(quantize(v), floored(v), "{v:e}");
                v = v.next_up();
            }
        }
    }

    #[test]
    fn map_frame_keeps_format_size_and_timestamp_and_packs_rows() {
        for format in [PixelFormat::Bgra8, PixelFormat::Rgba8] {
            let source = frame(format, 5, 3, |x, y| {
                [x.to_le_bytes()[0], y.to_le_bytes()[0], 7, 200]
            });
            let out = map_frame(&source, |_, _, [r, g, b, a]| [b, g, r, a]).unwrap();
            let VideoFrame::Cpu {
                format: out_format,
                width,
                height,
                stride,
                pts,
                ..
            } = &out
            else {
                panic!("a CPU frame");
            };
            assert_eq!((*out_format, *width, *height, *stride), (format, 5, 3, 20));
            assert_eq!(*pts, source.pts());
            assert_eq!(rgba(&out, 4, 2), [7, 2, 4, 200]);
        }
    }

    #[test]
    fn frames_that_are_not_bgra_or_rgba_are_refused() {
        let nv12 = VideoFrame::Cpu {
            format: PixelFormat::Nv12,
            width: 2,
            height: 2,
            stride: 2,
            data: Arc::from(vec![0_u8; 6]),
            color_space: openrecord_media_core::ColorSpace::BT709_SDR,
            pts: openrecord_media_core::Timestamp::from_nanos(0),
        };
        assert!(map_frame(&nv12, |_, _, p| p).is_err());
    }

    /// Every pixel of `source` through `pixel`, one by one, as the first
    /// implementation of the filters read and wrote them.
    fn by_pixel(source: &VideoFrame, pixel: impl Fn(u32, u32, [u8; 4]) -> [u8; 4]) -> Vec<[u8; 4]> {
        let (width, height) = source.size();
        (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .map(|(x, y)| pixel(x, y, rgba(source, x, y)))
            .collect()
    }

    /// Every pixel of a frame, in R, G, B, A.
    fn all(frame: &VideoFrame) -> Vec<[u8; 4]> {
        by_pixel(frame, |_, _, p| p)
    }

    fn noise(format: PixelFormat, width: u32, height: u32, salt: u32) -> VideoFrame {
        frame(format, width, height, |x, y| {
            let green = x < width / 3;
            [
                if green {
                    hash(x, y, salt) / 8
                } else {
                    hash(x, y, salt)
                },
                if green {
                    200 + hash(x, y, salt + 1) / 8
                } else {
                    hash(x, y, salt + 1)
                },
                hash(x, y, salt + 2),
                hash(x, y, salt + 3),
            ]
        })
    }

    fn corrections() -> Vec<ColorCorrection> {
        vec![
            ColorCorrection::default(),
            ColorCorrection {
                brightness: 0.05,
                contrast: 1.3,
                saturation: 1.4,
                gamma: 1.8,
                hue_shift_degrees: 25.0,
            },
            ColorCorrection {
                brightness: -0.3,
                contrast: 0.6,
                saturation: 0.0,
                gamma: 0.4,
                hue_shift_degrees: -150.0,
            },
        ]
    }

    fn keys() -> Vec<ChromaKey> {
        vec![
            ChromaKey::default(),
            ChromaKey {
                key: [10, 210, 30],
                similarity: 0.25,
                smoothness: 0.0,
                spill: 0.7,
            },
            ChromaKey {
                key: [128, 128, 128],
                similarity: 0.1,
                smoothness: 0.3,
                spill: 0.5,
            },
        ]
    }

    fn masks() -> Vec<ImageMask> {
        [MaskChannel::Alpha, MaskChannel::Luma]
            .into_iter()
            .flat_map(|channel| [false, true].map(|invert| ImageMask { channel, invert }))
            .collect()
    }

    #[test]
    fn each_filter_gives_the_bytes_of_its_per_pixel_functions() {
        for format in [PixelFormat::Bgra8, PixelFormat::Rgba8] {
            // Odd sizes, rows padded; masks smaller and larger.
            let source = noise(format, 37, 23, 1);
            for correction in corrections() {
                let constants = correction.constants().unwrap();
                let expected = by_pixel(&source, |_, _, [r, g, b, a]| {
                    let [r, g, b] =
                        correct_color([unit(r), unit(g), unit(b)], &constants).map(quantize);
                    [r, g, b, a]
                });
                let out = color_correct(&correction, &source).unwrap();
                assert_eq!(all(&out), expected, "{format:?} {correction:?}");
            }
            for key in keys() {
                let constants = key.constants().unwrap();
                let expected = by_pixel(&source, |_, _, [r, g, b, a]| {
                    key_pixel([unit(r), unit(g), unit(b), unit(a)], &constants).map(quantize)
                });
                let out = chroma_key(&key, &source).unwrap();
                assert_eq!(all(&out), expected, "{format:?} {key:?}");
            }
            for mask in [
                noise(PixelFormat::Rgba8, 11, 7, 9),
                noise(format, 50, 41, 5),
            ] {
                for params in masks() {
                    let constants = params.constants(source.size(), mask.size()).unwrap();
                    let expected = by_pixel(&source, |x, y, [r, g, b, a]| {
                        let (mx, my) = mask_texel(x, y, &constants);
                        let m = mask_value(rgba(&mask, mx, my).map(unit), &constants);
                        [r, g, b, quantize(unit(a) * m)]
                    });
                    let out = image_mask(&params, &source, &mask).unwrap();
                    assert_eq!(all(&out), expected, "{format:?} {params:?}");
                }
            }
        }
    }

    #[test]
    fn a_chain_written_in_place_gives_the_bytes_of_its_filters_one_by_one() {
        use openrecord_application::ports::compositor::LayerFilter;

        let sources = vec![
            noise(PixelFormat::Bgra8, 37, 23, 1),
            noise(PixelFormat::Rgba8, 11, 7, 9),
        ];
        let chain = vec![
            LayerFilter::ChromaKey(openrecord_domain::scene::ChromaKey {
                key: [10, 210, 30],
                similarity: 0.25,
                smoothness: 0.1,
                spill: 0.7,
            }),
            LayerFilter::ImageMask {
                mask: 1,
                channel: openrecord_domain::scene::MaskChannel::Luma,
                invert: true,
            },
            LayerFilter::ColorCorrection(openrecord_domain::scene::ColorCorrection {
                brightness: 0.05,
                contrast: 1.3,
                saturation: 1.4,
                gamma: 1.8,
                hue_shift_degrees: 25.0,
                opacity: 1.0,
            }),
        ];
        let mut one_by_one = sources[0].clone();
        for filter in &chain {
            one_by_one = apply_layer_filter(filter, &one_by_one, &sources).unwrap();
        }
        let chained = layer::apply_chain(&chain, &sources[0], &sources, None).unwrap();
        assert_eq!(all(&chained), all(&one_by_one));
        assert_eq!(chained.pts(), sources[0].pts());
        // The source is only read.
        assert_eq!(all(&sources[0]), all(&noise(PixelFormat::Bgra8, 37, 23, 1)));
    }

    #[test]
    fn a_spare_buffer_is_written_only_when_it_fits_and_nothing_else_holds_it() {
        let source = noise(PixelFormat::Bgra8, 9, 5, 1);
        let correction = corrections()[1];
        let expected = all(&color_correct(&correction, &source).unwrap());
        let data = |frame: &VideoFrame| match frame {
            VideoFrame::Cpu { data, .. } => Arc::clone(data),
            VideoFrame::Gpu { .. } => panic!("a CPU frame"),
        };

        // Filled with something else first: every byte is written.
        let spare: Arc<[u8]> = Arc::from(vec![0x5A_u8; 9 * 5 * 4]);
        let address = Arc::as_ptr(&spare);
        let out = color::color_pass(&correction, Work::Source(&source), Some(spare)).unwrap();
        assert_eq!(Arc::as_ptr(&data(&out)), address);
        assert_eq!(all(&out), expected);

        // Held elsewhere, or of another size: a new buffer.
        let held: Arc<[u8]> = Arc::from(vec![0_u8; 9 * 5 * 4]);
        let out =
            color::color_pass(&correction, Work::Source(&source), Some(Arc::clone(&held))).unwrap();
        assert!(!Arc::ptr_eq(&data(&out), &held));
        assert!(held.iter().all(|byte| *byte == 0));
        assert_eq!(all(&out), expected);
        let small: Arc<[u8]> = Arc::from(vec![0_u8; 8]);
        let out = color::color_pass(&correction, Work::Source(&source), Some(small)).unwrap();
        assert_eq!(all(&out), expected);
    }
}
