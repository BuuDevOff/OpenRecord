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

mod chroma_key;
mod color;
mod layer;
mod mask;

use std::sync::Arc;

use openrecord_application::ports::compositor::CompositorError;
use openrecord_media_core::{PixelFormat, VideoFrame};

use crate::cpu_scene::{RgbaImage, ALPHA_SCALE};

pub use chroma_key::{chroma_key, key_pixel, ChromaKey, ChromaKeyConstants};
pub use color::{color_correct, correct_color, ColorConstants, ColorCorrection};
pub use layer::{apply_layer_filter, filter_scene};
#[cfg(windows)]
pub(crate) use layer::{filter_scene_with, image_mask_params, mask_image};
pub use mask::{image_mask, mask_texel, mask_value, ImageMask, MaskChannel, MaskConstants};

/// BT.709 luma weights of R', G' and B': the luma of color correction's
/// saturation, of the chroma key's color difference and of luma masks.
pub const LUMA_WEIGHTS: [f32; 3] = [0.2126, 0.7152, 0.0722];

/// `v` (0 to 1) as an 8-bit code: `floor(clamp(v, 0, 1) · 255 + 0.5)`, as
/// the filter shaders quantize. NaN gives 0.
#[must_use]
pub fn quantize(v: f32) -> u8 {
    let code = (v.clamp(0.0, 1.0) * 255.0 + 0.5).floor();
    // In 0..=255 by the clamp; NaN casts to 0.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let code = code as u8;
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

/// A frame like `source` (a CPU BGRA8 or RGBA8 frame) whose pixels are
/// `pixel(x, y, [r, g, b, a])`, also R, G, B, A. Rows are packed.
fn map_frame(
    source: &VideoFrame,
    mut pixel: impl FnMut(u32, u32, [u8; 4]) -> [u8; 4],
) -> Result<VideoFrame, CompositorError> {
    let image = RgbaImage::of(source)?;
    let VideoFrame::Cpu {
        color_space, pts, ..
    } = source
    else {
        unreachable!("RgbaImage::of accepts CPU frames only");
    };
    let mut data = Vec::with_capacity(image.width as usize * image.height as usize * 4);
    for y in 0..image.height {
        for x in 0..image.width {
            let [r, g, b, a] = pixel(x, y, straight(&image, x, y));
            if image.format == PixelFormat::Bgra8 {
                data.extend_from_slice(&[b, g, r, a]);
            } else {
                data.extend_from_slice(&[r, g, b, a]);
            }
        }
    }
    Ok(VideoFrame::Cpu {
        format: image.format,
        width: image.width,
        height: image.height,
        stride: image.width * 4,
        data: Arc::from(data),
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
    use super::test_support::{frame, rgba};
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
}
