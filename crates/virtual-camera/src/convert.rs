//! Converts program frames to the format a camera consumer negotiated.
//!
//! Adapters cannot use the compositor's converter (ADR-0002), and the
//! Windows media source must only copy bytes because it runs inside a
//! system service, so the conversion happens here, in the app. The frame
//! is fitted into the target size keeping its aspect ratio, on black
//! (Y = 16, Cb = Cr = 128). Shrinking averages the covered area, growing
//! interpolates bilinearly. R'G'B' input uses BT.709 limited-range
//! coefficients; Y'CbCr input is passed through as BT.709 limited range.
//!
//! Plane layout of 4:2:0 input (as the compositor produces it): the luma
//! plane has `stride` bytes per row; NV12 chroma follows at
//! `stride * height` with `stride` bytes per row; I420 Cb follows at
//! `stride * height` and Cr after it, both with `ceil(stride / 2)` bytes
//! per row. Odd sizes have `ceil(size / 2)` chroma samples.

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};

use openrecord_application::ApplicationError;
use openrecord_media_core::{PixelFormat, VideoFrame};
use tracing::warn;

use crate::shared::formats::{copy_rows, Fourcc, MediaFormat};

/// Luma of black in limited range.
const BLACK_Y: u8 = 16;
/// Neutral chroma.
const NEUTRAL_C: u8 = 128;

/// Why a frame cannot be converted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConvertError {
    /// GPU frames need a GPU path that does not exist yet.
    Gpu,
    /// The pixel format is not one of NV12, I420, BGRA8 or RGBA8.
    Unsupported(PixelFormat),
    /// Size, stride or buffer length are inconsistent.
    InvalidFrame(String),
    /// The target is not a valid NV12 or YUY2 size.
    InvalidTarget,
}

impl fmt::Display for ConvertError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gpu => f.write_str("GPU frames are not supported"),
            Self::Unsupported(format) => write!(f, "{format:?} frames are not supported"),
            Self::InvalidFrame(why) => write!(f, "invalid frame: {why}"),
            Self::InvalidTarget => f.write_str("invalid target size"),
        }
    }
}

impl std::error::Error for ConvertError {}

/// One channel of one plane of the source frame.
#[derive(Debug, Clone, Copy)]
struct Plane<'a> {
    data: &'a [u8],
    offset: usize,
    stride: usize,
    width: usize,
    height: usize,
    /// Bytes per pixel in this plane.
    step: usize,
    /// Byte of the pixel holding this channel.
    channel: usize,
}

impl Plane<'_> {
    fn at(&self, x: usize, y: usize) -> u32 {
        let index = self.offset + y * self.stride + x * self.step + self.channel;
        self.data.get(index).copied().map_or(0, u32::from)
    }
}

/// A validated CPU frame.
#[derive(Debug, Clone, Copy)]
pub struct Source<'a> {
    format: PixelFormat,
    width: usize,
    height: usize,
    stride: usize,
    data: &'a [u8],
}

fn half(value: usize) -> usize {
    value.div_ceil(2)
}

impl<'a> Source<'a> {
    /// Check that `frame` is a CPU frame in a supported format whose
    /// buffer holds every row it announces.
    pub fn new(frame: &'a VideoFrame) -> Result<Self, ConvertError> {
        let VideoFrame::Cpu {
            format,
            width,
            height,
            stride,
            data,
            ..
        } = frame
        else {
            return Err(ConvertError::Gpu);
        };
        let (width, height, stride) = (*width as usize, *height as usize, *stride as usize);
        let invalid = |why: &str| {
            Err(ConvertError::InvalidFrame(format!(
                "{width}x{height} {format:?} with stride {stride} and {} bytes: {why}",
                data.len()
            )))
        };
        if width == 0 || height == 0 {
            return invalid("empty");
        }
        // Sizes are checked: absurd metadata must be refused, not overflow
        // (a panic in debug builds, a wrapped and too small bound otherwise).
        let (rows_fit, needed) = match format {
            PixelFormat::Bgra8 | PixelFormat::Rgba8 => (
                width.checked_mul(4).is_some_and(|row| stride >= row),
                stride
                    .checked_mul(height - 1)
                    .and_then(|rows| rows.checked_add(width.checked_mul(4)?)),
            ),
            PixelFormat::Nv12 => (
                stride >= width.max(half(width) * 2),
                stride
                    .checked_mul(height)
                    .and_then(|luma| luma.checked_add(stride.checked_mul(half(height) - 1)?))
                    .and_then(|rows| rows.checked_add(half(width) * 2)),
            ),
            PixelFormat::I420 => {
                let chroma_stride = half(stride);
                (
                    stride >= width && chroma_stride >= half(width),
                    chroma_stride
                        .checked_mul(half(height))
                        .and_then(|plane| plane.checked_mul(2))
                        .and_then(|chroma| chroma.checked_add(stride.checked_mul(height)?))
                        .and_then(|all| all.checked_sub(chroma_stride))
                        .and_then(|rows| rows.checked_add(half(width))),
                )
            }
            other => return Err(ConvertError::Unsupported(*other)),
        };
        if !rows_fit {
            return invalid("stride shorter than a row");
        }
        let Some(needed) = needed else {
            return invalid("size out of range");
        };
        if data.len() < needed {
            return invalid("buffer too short");
        }
        Ok(Self {
            format: *format,
            width,
            height,
            stride,
            data,
        })
    }

    fn plane(&self, offset: usize, stride: usize, size: (usize, usize), step: usize) -> Plane<'a> {
        Plane {
            data: self.data,
            offset,
            stride,
            width: size.0,
            height: size.1,
            step,
            channel: 0,
        }
    }

    /// The luma plane and the two chroma planes of 4:2:0 input.
    fn yuv_planes(&self) -> Option<[Plane<'a>; 3]> {
        let luma = self.plane(0, self.stride, (self.width, self.height), 1);
        let chroma_size = (half(self.width), half(self.height));
        let chroma_offset = self.stride * self.height;
        match self.format {
            PixelFormat::Nv12 => {
                let cb = self.plane(chroma_offset, self.stride, chroma_size, 2);
                Some([luma, cb, Plane { channel: 1, ..cb }])
            }
            PixelFormat::I420 => {
                let chroma_stride = half(self.stride);
                let cb = self.plane(chroma_offset, chroma_stride, chroma_size, 1);
                let cr_offset = chroma_offset + chroma_stride * chroma_size.1;
                Some([
                    luma,
                    cb,
                    Plane {
                        offset: cr_offset,
                        ..cb
                    },
                ])
            }
            _ => None,
        }
    }

    /// The red, green and blue channels of R'G'B' input.
    fn rgb_planes(&self) -> Option<[Plane<'a>; 3]> {
        let (red, blue) = match self.format {
            PixelFormat::Bgra8 => (2, 0),
            PixelFormat::Rgba8 => (0, 2),
            _ => return None,
        };
        let pixel = self.plane(0, self.stride, (self.width, self.height), 4);
        Some([
            Plane {
                channel: red,
                ..pixel
            },
            Plane {
                channel: 1,
                ..pixel
            },
            Plane {
                channel: blue,
                ..pixel
            },
        ])
    }
}

/// The `push_frame` checks shared by every backend: GPU frames are not
/// supported yet (warned once), other frames must be valid CPU frames in
/// NV12, I420, BGRA8 or RGBA8.
pub fn check_frame(frame: &VideoFrame, gpu_warned: &AtomicBool) -> Result<(), ApplicationError> {
    match Source::new(frame) {
        Ok(_) => Ok(()),
        Err(ConvertError::Gpu) => {
            if !gpu_warned.swap(true, Ordering::Relaxed) {
                warn!("virtual camera: GPU frames are not supported yet; they are refused");
            }
            Err(ApplicationError::NotImplemented(
                "virtual camera: GPU frames",
            ))
        }
        Err(error) => Err(ApplicationError::Adapter(format!(
            "virtual camera: {error}"
        ))),
    }
}

/// Where the fitted picture sits in the target; all values even.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Placement {
    x: usize,
    y: usize,
    width: usize,
    height: usize,
}

/// Fit `width`x`height` into the target keeping the aspect ratio.
fn place(width: usize, height: usize, target_width: usize, target_height: usize) -> Placement {
    let (fit_width, fit_height) = if width * target_height >= height * target_width {
        (target_width, (height * target_width / width).max(2))
    } else {
        ((width * target_height / height).max(2), target_height)
    };
    let fit_width = (fit_width & !1).min(target_width);
    let fit_height = (fit_height & !1).min(target_height);
    Placement {
        x: ((target_width - fit_width) / 2) & !1,
        y: ((target_height - fit_height) / 2) & !1,
        width: fit_width,
        height: fit_height,
    }
}

/// Source range averaged into output index `index` of `out_len`.
fn span(index: usize, out_len: usize, src_len: usize) -> (usize, usize) {
    let start = index * src_len / out_len;
    let end = ((index + 1) * src_len / out_len)
        .max(start + 1)
        .min(src_len);
    (start, end)
}

/// Bilinear tap for output index `index`: the two source indices and the
/// weight of the second one, in 1/256.
fn tap(index: usize, out_len: usize, src_len: usize) -> (usize, usize, u32) {
    // Centre of the output sample in source coordinates, in 1/256 pixel.
    let centre = ((2 * index + 1) * src_len * 128 / out_len).saturating_sub(128);
    let first = (centre >> 8).min(src_len - 1);
    let second = (first + 1).min(src_len - 1);
    let weight = if first == src_len - 1 {
        0
    } else {
        u32::try_from(centre & 0xFF).unwrap_or(0)
    };
    (first, second, weight)
}

/// Resample `plane` to `width`x`height` into `out`.
fn scale(plane: &Plane<'_>, width: usize, height: usize, out: &mut Vec<u8>) {
    out.clear();
    out.reserve(width * height);
    if width <= plane.width && height <= plane.height {
        let columns: Vec<(usize, usize)> =
            (0..width).map(|x| span(x, width, plane.width)).collect();
        for y in 0..height {
            let (y0, y1) = span(y, height, plane.height);
            for &(x0, x1) in &columns {
                let mut sum = 0u32;
                for sy in y0..y1 {
                    for sx in x0..x1 {
                        sum += plane.at(sx, sy);
                    }
                }
                let count = u32::try_from((x1 - x0) * (y1 - y0)).unwrap_or(1);
                out.push(u8::try_from((sum + count / 2) / count).unwrap_or(u8::MAX));
            }
        }
    } else {
        let columns: Vec<(usize, usize, u32)> =
            (0..width).map(|x| tap(x, width, plane.width)).collect();
        for y in 0..height {
            let (y0, y1, wy) = tap(y, height, plane.height);
            for &(x0, x1, wx) in &columns {
                let top = plane.at(x0, y0) * (256 - wx) + plane.at(x1, y0) * wx;
                let bottom = plane.at(x0, y1) * (256 - wx) + plane.at(x1, y1) * wx;
                let value = (top * (256 - wy) + bottom * wy + 32_768) >> 16;
                out.push(u8::try_from(value).unwrap_or(u8::MAX));
            }
        }
    }
}

/// BT.709 R'G'B' to limited-range Y'CbCr, scaled by 65536. Each chroma
/// row sums to zero so that grays stay neutral.
const LUMA: [i32; 3] = [11_966, 40_254, 4_064];
const CB: [i32; 3] = [-6_596, -22_189, 28_785];
const CR: [i32; 3] = [28_785, -26_145, -2_640];

fn clamp(value: i32) -> u8 {
    u8::try_from(value.clamp(0, 255)).unwrap_or(u8::MAX)
}

fn dot(coefficients: [i32; 3], rgb: [i32; 3]) -> i32 {
    (coefficients[0] * rgb[0] + coefficients[1] * rgb[1] + coefficients[2] * rgb[2] + 32_768) >> 16
}

/// Converts frames, reusing its buffers between calls.
#[derive(Debug, Default)]
pub struct Converter {
    planes: [Vec<u8>; 3],
}

impl Converter {
    /// Convert `source` to a tightly packed `width`x`height` frame in
    /// `fourcc`, written to `out` (resized to the frame length).
    pub fn convert(
        &mut self,
        source: &Source<'_>,
        width: u32,
        height: u32,
        fourcc: Fourcc,
        out: &mut Vec<u8>,
    ) -> Result<(), ConvertError> {
        let target = MediaFormat::new(width, height, fourcc, 30, 1);
        let len = target.frame_len().ok_or(ConvertError::InvalidTarget)?;
        let (width, height) = (width as usize, height as usize);
        out.clear();
        out.resize(len, NEUTRAL_C);

        if fourcc == Fourcc::Nv12
            && source.format == PixelFormat::Nv12
            && (source.width, source.height) == (width, height)
        {
            // Already in the negotiated format: copy the rows.
            let (luma, chroma) = out.split_at_mut(width * height);
            let copied = copy_rows(source.data, source.stride, luma, width, width, height)
                && copy_rows(
                    source
                        .data
                        .get(source.stride * height..)
                        .unwrap_or_default(),
                    source.stride,
                    chroma,
                    width,
                    width,
                    height / 2,
                );
            return if copied {
                Ok(())
            } else {
                Err(ConvertError::InvalidFrame("short NV12 frame".into()))
            };
        }

        let placement = place(source.width, source.height, width, height);
        // Chroma resolution of the target: 4:2:0 or 4:2:2.
        let chroma_height = match fourcc {
            Fourcc::Nv12 => placement.height / 2,
            Fourcc::Yuy2 => placement.height,
        };
        let [luma, cb, cr] = &mut self.planes;
        if let Some([y, u, v]) = source.yuv_planes() {
            scale(&y, placement.width, placement.height, luma);
            scale(&u, placement.width / 2, chroma_height, cb);
            scale(&v, placement.width / 2, chroma_height, cr);
        } else if let Some(rgb) = source.rgb_planes() {
            rgb_to_yuv(&rgb, placement, chroma_height, [luma, cb, cr]);
        } else {
            return Err(ConvertError::Unsupported(source.format));
        }
        write(fourcc, (width, height), placement, &self.planes, out);
        Ok(())
    }
}

/// Scale R'G'B' planes to the placement and convert them to Y'CbCr
/// planes, chroma averaged down to `chroma_height` rows.
fn rgb_to_yuv(
    rgb: &[Plane<'_>; 3],
    placement: Placement,
    chroma_height: usize,
    [luma, cb, cr]: [&mut Vec<u8>; 3],
) {
    let (width, height) = (placement.width, placement.height);
    let mut channels: [Vec<u8>; 3] = Default::default();
    for (plane, channel) in rgb.iter().zip(channels.iter_mut()) {
        scale(plane, width, height, channel);
    }
    let pixel = |x: usize, y: usize| {
        let index = y * width + x;
        channels
            .each_ref()
            .map(|channel| channel.get(index).copied().map_or(0, i32::from))
    };
    luma.clear();
    for y in 0..height {
        for x in 0..width {
            luma.push(clamp(dot(LUMA, pixel(x, y)) + 16));
        }
    }
    cb.clear();
    cr.clear();
    let rows_per_chroma = height / chroma_height.max(1);
    for cy in 0..chroma_height {
        for cx in 0..width / 2 {
            let mut sum = [0i32; 3];
            let mut count = 0;
            for dy in 0..rows_per_chroma {
                for dx in 0..2 {
                    let rgb = pixel(cx * 2 + dx, cy * rows_per_chroma + dy);
                    for (total, value) in sum.iter_mut().zip(rgb) {
                        *total += value;
                    }
                    count += 1;
                }
            }
            let mean = sum.map(|total| (total + count / 2) / count);
            cb.push(clamp(dot(CB, mean) + 128));
            cr.push(clamp(dot(CR, mean) + 128));
        }
    }
}

/// Write the placed planes into a black `fourcc` frame.
fn write(
    fourcc: Fourcc,
    (width, height): (usize, usize),
    placement: Placement,
    [luma, cb, cr]: &[Vec<u8>; 3],
    out: &mut [u8],
) {
    let chroma_width = placement.width / 2;
    match fourcc {
        Fourcc::Nv12 => {
            let (plane, chroma) = out.split_at_mut(width * height);
            plane.fill(BLACK_Y);
            chroma.fill(NEUTRAL_C);
            for (y, row) in luma.chunks(placement.width.max(1)).enumerate() {
                let start = (placement.y + y) * width + placement.x;
                if let Some(target) = plane.get_mut(start..start + row.len()) {
                    target.copy_from_slice(row);
                }
            }
            let rows = cb
                .chunks(chroma_width.max(1))
                .zip(cr.chunks(chroma_width.max(1)));
            for (cy, (us, vs)) in rows.enumerate() {
                let start = (placement.y / 2 + cy) * width + placement.x;
                if let Some(target) = chroma.get_mut(start..start + us.len() * 2) {
                    for ((pair, &u), &v) in target.chunks_mut(2).zip(us).zip(vs) {
                        pair.copy_from_slice(&[u, v]);
                    }
                }
            }
        }
        Fourcc::Yuy2 => {
            for pixels in out.chunks_mut(4) {
                pixels.copy_from_slice(&[BLACK_Y, NEUTRAL_C, BLACK_Y, NEUTRAL_C]);
            }
            let rows = luma
                .chunks(placement.width.max(1))
                .zip(cb.chunks(chroma_width.max(1)))
                .zip(cr.chunks(chroma_width.max(1)));
            for (y, ((ys, us), vs)) in rows.enumerate() {
                let start = ((placement.y + y) * width + placement.x) * 2;
                if let Some(target) = out.get_mut(start..start + ys.len() * 2) {
                    let pairs = target.chunks_mut(4).zip(ys.chunks(2)).zip(us).zip(vs);
                    for (((pixels, y2), &u), &v) in pairs {
                        if let [y0, y1] = *y2 {
                            pixels.copy_from_slice(&[y0, u, y1, v]);
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
mod tests {
    use std::sync::Arc;

    use openrecord_media_core::{ColorSpace, Timestamp};

    use super::*;

    fn cpu(format: PixelFormat, width: u32, height: u32, stride: u32, data: Vec<u8>) -> VideoFrame {
        VideoFrame::Cpu {
            format,
            width,
            height,
            stride,
            data: Arc::from(data.into_boxed_slice()),
            color_space: ColorSpace::BT709_SDR,
            pts: Timestamp::new(0, 30),
        }
    }

    /// A BGRA frame of `width`x`height` filled with `[r, g, b]`.
    fn solid_bgra(width: u32, height: u32, [r, g, b]: [u8; 3]) -> VideoFrame {
        let data = [b, g, r, 255].repeat((width * height) as usize);
        cpu(PixelFormat::Bgra8, width, height, width * 4, data)
    }

    fn convert(frame: &VideoFrame, width: u32, height: u32, fourcc: Fourcc) -> Vec<u8> {
        let mut out = Vec::new();
        Converter::default()
            .convert(
                &Source::new(frame).unwrap(),
                width,
                height,
                fourcc,
                &mut out,
            )
            .unwrap();
        out
    }

    /// BT.709 limited-range reference values from the equations.
    fn reference([r, g, b]: [u8; 3]) -> [f64; 3] {
        let [r, g, b] = [r, g, b].map(|c| f64::from(c) / 255.0);
        let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        [
            16.0 + 219.0 * y,
            128.0 + 224.0 * (b - y) / 1.8556,
            128.0 + 224.0 * (r - y) / 1.5748,
        ]
    }

    fn assert_close(actual: u8, expected: f64, what: &str) {
        assert!(
            (f64::from(actual) - expected).abs() <= 1.0,
            "{what}: {actual} vs {expected:.2}"
        );
    }

    #[test]
    fn primaries_and_grays_match_bt709_within_one() {
        for rgb in [
            [0, 0, 0],
            [255, 255, 255],
            [128, 128, 128],
            [255, 0, 0],
            [0, 255, 0],
            [0, 0, 255],
            [255, 255, 0],
        ] {
            for fourcc in [Fourcc::Nv12, Fourcc::Yuy2] {
                let out = convert(&solid_bgra(4, 4, rgb), 4, 4, fourcc);
                let [y, u, v] = reference(rgb);
                let (luma, cb, cr) = match fourcc {
                    Fourcc::Nv12 => (out[0], out[16], out[17]),
                    Fourcc::Yuy2 => (out[0], out[1], out[3]),
                };
                assert_close(luma, y, &format!("{rgb:?} Y"));
                assert_close(cb, u, &format!("{rgb:?} Cb"));
                assert_close(cr, v, &format!("{rgb:?} Cr"));
                if rgb[0] == rgb[1] && rgb[1] == rgb[2] {
                    assert_eq!((cb, cr), (128, 128), "grays stay neutral");
                }
            }
        }
    }

    #[test]
    fn rgba_input_swaps_red_and_blue() {
        let red = cpu(PixelFormat::Rgba8, 2, 2, 8, [255, 0, 0, 255].repeat(4));
        let out = convert(&red, 2, 2, Fourcc::Nv12);
        assert_close(out[0], reference([255, 0, 0])[0], "Y");
    }

    #[test]
    fn a_4_3_frame_is_pillarboxed_in_a_16_9_target() {
        let out = convert(&solid_bgra(40, 30, [255, 255, 255]), 32, 18, Fourcc::Nv12);
        let row = &out[9 * 32..10 * 32];
        // 18 rows * 4/3 = 24 columns, centred: 4 black columns each side.
        assert_eq!(&row[..4], &[16; 4]);
        assert_eq!(&row[4..28], &[235; 24]);
        assert_eq!(&row[28..], &[16; 4]);
        assert!(out[32 * 18..].iter().all(|&c| c == 128));

        let out = convert(&solid_bgra(40, 30, [255, 255, 255]), 32, 18, Fourcc::Yuy2);
        let row = &out[9 * 64..10 * 64];
        assert_eq!(&row[..8], &[16, 128, 16, 128, 16, 128, 16, 128]);
        assert_eq!(&row[8..12], &[235, 128, 235, 128]);
    }

    #[test]
    fn odd_sizes_are_handled() {
        for (width, height) in [(33, 17), (1, 1), (3, 101)] {
            for fourcc in [Fourcc::Nv12, Fourcc::Yuy2] {
                let out = convert(&solid_bgra(width, height, [255, 255, 255]), 64, 36, fourcc);
                assert_eq!(
                    out.len(),
                    MediaFormat::new(64, 36, fourcc, 30, 1).frame_len().unwrap()
                );
                assert!(out.contains(&235), "{width}x{height} {fourcc:?}");
            }
        }
        // Odd 4:2:0 input (5x3, stride 6): 3x2 chroma samples.
        let mut nv12 = vec![200u8; 6 * 3];
        nv12.extend(std::iter::repeat_n([90u8, 160u8], 3 * 2).flatten());
        let frame = cpu(PixelFormat::Nv12, 5, 3, 6, nv12);
        let out = convert(&frame, 10, 6, Fourcc::Nv12);
        assert!(out[..60].iter().all(|&y| y == 200));
        assert!(out[60..].chunks(2).all(|c| c == [90, 160]));
    }

    #[test]
    fn padded_strides_give_the_same_picture() {
        let (width, height) = (8usize, 4usize);
        let luma: Vec<u8> = (0..width * height).map(|i| (i * 7) as u8).collect();
        let chroma: Vec<u8> = (0..width * height / 2).map(|i| (100 + i) as u8).collect();
        let tight = [luma.clone(), chroma.clone()].concat();
        let pad = |plane: &[u8]| -> Vec<u8> {
            plane
                .chunks(width)
                .flat_map(|row| [row, &[0xEE; 4][..]].concat())
                .collect()
        };
        let padded = [pad(&luma), pad(&chroma)].concat();
        let a = cpu(PixelFormat::Nv12, 8, 4, 8, tight);
        let b = cpu(PixelFormat::Nv12, 8, 4, 12, padded);
        for (w, h, fourcc) in [
            (8, 4, Fourcc::Nv12),
            (16, 8, Fourcc::Yuy2),
            (4, 2, Fourcc::Nv12),
        ] {
            assert_eq!(convert(&a, w, h, fourcc), convert(&b, w, h, fourcc));
        }
        // Same size NV12 is a plain copy.
        let copy = convert(&b, 8, 4, Fourcc::Nv12);
        assert_eq!(&copy[..32], &luma[..]);
        assert_eq!(&copy[32..], &chroma[..]);

        let mut bgra = [10u8, 20, 30, 255].repeat(width * height);
        let padded_bgra: Vec<u8> = bgra
            .chunks(width * 4)
            .flat_map(|row| [row, &[0xEE; 8][..]].concat())
            .collect();
        let tight = cpu(PixelFormat::Bgra8, 8, 4, 32, std::mem::take(&mut bgra));
        let wide = cpu(PixelFormat::Bgra8, 8, 4, 40, padded_bgra);
        assert_eq!(
            convert(&tight, 16, 8, Fourcc::Yuy2),
            convert(&wide, 16, 8, Fourcc::Yuy2)
        );
    }

    #[test]
    fn i420_becomes_nv12_and_nv12_becomes_yuy2() {
        let mut i420 = vec![50u8; 4 * 2];
        i420.extend([60, 61]); // Cb, 2x1
        i420.extend([70, 71]); // Cr, 2x1
        let frame = cpu(PixelFormat::I420, 4, 2, 4, i420);
        let out = convert(&frame, 4, 2, Fourcc::Nv12);
        assert_eq!(out, [50, 50, 50, 50, 50, 50, 50, 50, 60, 70, 61, 71]);

        let mut nv12 = vec![80u8; 4 * 2];
        nv12.extend([60, 70, 61, 71]);
        let frame = cpu(PixelFormat::Nv12, 4, 2, 4, nv12);
        let out = convert(&frame, 4, 2, Fourcc::Yuy2);
        assert_eq!(
            out,
            [80, 60, 80, 70, 80, 61, 80, 71, 80, 60, 80, 70, 80, 61, 80, 71]
        );
    }

    #[test]
    fn downscaling_averages_and_upscaling_interpolates() {
        // A 4x2 luma ramp 0, 100, 200, 250 (NV12) halved to 2x1... kept 4:2:0
        // legal by halving to 2x2 from 4x4.
        let mut nv12 = Vec::new();
        for _ in 0..4 {
            nv12.extend([0, 100, 200, 250]);
        }
        nv12.extend([128; 8]);
        let frame = cpu(PixelFormat::Nv12, 4, 4, 4, nv12);
        let out = convert(&frame, 2, 2, Fourcc::Nv12);
        assert_eq!(&out[..4], &[50, 225, 50, 225]);

        let flat = cpu(PixelFormat::Nv12, 2, 2, 2, vec![40, 40, 40, 40, 128, 128]);
        let up = convert(&flat, 8, 8, Fourcc::Nv12);
        assert!(up[..64].iter().all(|&y| y == 40));
        let ramp = cpu(PixelFormat::Nv12, 2, 2, 2, vec![0, 200, 0, 200, 128, 128]);
        let up = convert(&ramp, 8, 8, Fourcc::Nv12);
        let row = &up[..8];
        assert!(row.windows(2).all(|w| w[0] <= w[1]), "{row:?}");
        assert_eq!((row[0], row[7]), (0, 200));
    }

    #[test]
    fn invalid_frames_are_rejected() {
        let short = cpu(PixelFormat::Bgra8, 4, 4, 16, vec![0; 63]);
        assert!(matches!(
            Source::new(&short),
            Err(ConvertError::InvalidFrame(_))
        ));
        let narrow = cpu(PixelFormat::Bgra8, 4, 4, 15, vec![0; 64]);
        assert!(matches!(
            Source::new(&narrow),
            Err(ConvertError::InvalidFrame(_))
        ));
        let short_nv12 = cpu(PixelFormat::Nv12, 4, 4, 4, vec![0; 23]);
        assert!(matches!(
            Source::new(&short_nv12),
            Err(ConvertError::InvalidFrame(_))
        ));
        let short_i420 = cpu(PixelFormat::I420, 4, 4, 4, vec![0; 23]);
        assert!(matches!(
            Source::new(&short_i420),
            Err(ConvertError::InvalidFrame(_))
        ));
        let empty = cpu(PixelFormat::Nv12, 0, 4, 4, vec![0; 64]);
        assert!(matches!(
            Source::new(&empty),
            Err(ConvertError::InvalidFrame(_))
        ));
        // Metadata whose size overflows is refused, not computed.
        for format in [PixelFormat::Nv12, PixelFormat::I420] {
            let huge = cpu(format, 2, u32::MAX, u32::MAX, vec![0; 64]);
            assert!(matches!(
                Source::new(&huge),
                Err(ConvertError::InvalidFrame(why)) if why.contains("out of range")
            ));
        }
        let p010 = cpu(PixelFormat::P010, 4, 4, 8, vec![0; 96]);
        assert_eq!(
            Source::new(&p010).unwrap_err(),
            ConvertError::Unsupported(PixelFormat::P010)
        );
        let ok = solid_bgra(4, 4, [0, 0, 0]);
        let mut out = Vec::new();
        assert_eq!(
            Converter::default().convert(&Source::new(&ok).unwrap(), 5, 4, Fourcc::Nv12, &mut out),
            Err(ConvertError::InvalidTarget)
        );
    }
}
