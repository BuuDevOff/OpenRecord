//! The pictures of video devices to BGRA.

use std::borrow::Cow;
use std::io::Cursor;
use std::sync::Arc;

use image::{ImageFormat, ImageReader, Limits};
use openrecord_application::ports::video_devices::DevicePixelFormat;

use super::sys::PixelLayout;
use super::yuv::{nv12_to_bgra, Area, Coefficients, Nv12, Tint, YuvMatrix};
use crate::linux::pixels::{Order, Picture};

// Values of `linux/videodev2.h`.
const COLORSPACE_REC709: u32 = 3;
const COLORSPACE_JPEG: u32 = 7;
const COLORSPACE_DCI_P3: u32 = 12;
const ENCODING_601: u32 = 1;
const ENCODING_709: u32 = 2;
const QUANTIZATION_FULL: u32 = 1;
const QUANTIZATION_LIMITED: u32 = 2;

/// The format a FOURCC of the kernel's stands for.
pub(super) fn format_of(fourcc: u32) -> DevicePixelFormat {
    match &fourcc.to_le_bytes() {
        b"NV12" => DevicePixelFormat::Nv12,
        b"YUYV" => DevicePixelFormat::Yuy2,
        b"UYVY" => DevicePixelFormat::Uyvy,
        b"YU12" => DevicePixelFormat::I420,
        b"BGR4" | b"XR24" | b"AR24" => DevicePixelFormat::Rgb32,
        b"BGR3" => DevicePixelFormat::Rgb24,
        b"MJPG" | b"JPEG" => DevicePixelFormat::Mjpeg,
        b"H264" => DevicePixelFormat::H264,
        // P010 among them, which is not read here.
        _ => DevicePixelFormat::Other(fourcc),
    }
}

/// Whether [`to_bgra`] reads `format`.
pub(super) const fn is_read(format: DevicePixelFormat) -> bool {
    !matches!(
        format,
        DevicePixelFormat::P010 | DevicePixelFormat::H264 | DevicePixelFormat::Other(_)
    )
}

/// The coefficients and the range of the colours of `layout`, by the rules
/// of the kernel's header where the driver leaves them out.
fn colours(layout: &PixelLayout) -> (YuvMatrix, bool) {
    let matrix = match (layout.ycbcr_encoding, layout.colorspace) {
        (ENCODING_601, _) => YuvMatrix::Bt601,
        (ENCODING_709, _) | (_, COLORSPACE_REC709 | COLORSPACE_DCI_P3) => YuvMatrix::Bt709,
        // The driver says nothing at all.
        (_, 0) => YuvMatrix::guess(layout.height),
        _ => YuvMatrix::Bt601,
    };
    let full = match layout.quantization {
        QUANTIZATION_FULL => true,
        QUANTIZATION_LIMITED => false,
        _ => layout.colorspace == COLORSPACE_JPEG,
    };
    (matrix, full)
}

/// Opaque BGRA pixels, rows tightly packed, and the size they make.
pub(super) type Pixels = (Arc<[u8]>, (u32, u32));

/// The picture `bytes` hold as opaque BGRA, rows tightly packed, with its
/// size, or `None` when it cannot be read.
pub(super) fn to_bgra(bytes: &[u8], layout: &PixelLayout) -> Option<Pixels> {
    let size = (layout.width, layout.height);
    let format = format_of(layout.fourcc);
    // Zero when the driver has nothing to say about it.
    let stride = |packed: u32| layout.bytes_per_line.max(packed) as usize;
    let pixels = match format {
        DevicePixelFormat::Nv12 => {
            let pitch = stride(size.0);
            let (luma, chroma) = bytes.split_at_checked(pitch * size.1 as usize)?;
            from_nv12(luma, pitch, chroma, pitch, layout)?
        }
        DevicePixelFormat::I420 => from_i420(bytes, stride(size.0), layout)?,
        DevicePixelFormat::Yuy2 => from_packed(bytes, stride(size.0 * 2), layout, true)?,
        DevicePixelFormat::Uyvy => from_packed(bytes, stride(size.0 * 2), layout, false)?,
        DevicePixelFormat::Rgb32 => Picture {
            bytes,
            stride: stride(size.0 * 4),
            size,
            order: Order::Bgr,
        }
        .copy()?,
        DevicePixelFormat::Rgb24 => {
            let row = size.0 as usize * 3;
            let mut rows = bytes.chunks(stride(size.0 * 3));
            opaque(size, |at| {
                let row = rows.next()?.get(..row)?;
                for (pixel, bgr) in at.iter_mut().zip(row.as_chunks::<3>().0) {
                    pixel[..3].copy_from_slice(bgr);
                }
                Some(())
            })?
        }
        DevicePixelFormat::Mjpeg => return from_jpeg(bytes),
        DevicePixelFormat::P010 | DevicePixelFormat::H264 | DevicePixelFormat::Other(_) => {
            return None;
        }
    };
    Some((pixels, size))
}

/// Opaque white pixels of `size`, each row written over by `fill`.
fn opaque(
    size: (u32, u32),
    mut fill: impl FnMut(&mut [[u8; 4]]) -> Option<()>,
) -> Option<Arc<[u8]>> {
    let row = size.0 as usize * 4;
    let mut pixels = super::yuv::opaque(row * size.1 as usize);
    for row in Arc::get_mut(&mut pixels)?.chunks_exact_mut(row.max(1)) {
        fill(row.as_chunks_mut::<4>().0)?;
    }
    Some(super::yuv::keep(pixels))
}

fn from_nv12(
    luma: &[u8],
    luma_pitch: usize,
    chroma: &[u8],
    chroma_pitch: usize,
    layout: &PixelLayout,
) -> Option<Arc<[u8]>> {
    let (matrix, full_range) = colours(layout);
    let picture = Nv12 {
        luma,
        luma_pitch,
        chroma,
        chroma_pitch,
    };
    let area = Area {
        x: 0,
        y: 0,
        width: layout.width,
        height: layout.height,
    };
    nv12_to_bgra(&picture, area, matrix, full_range)
}

fn from_i420(bytes: &[u8], pitch: usize, layout: &PixelLayout) -> Option<Arc<[u8]>> {
    let rows = layout.height as usize;
    let (luma, chroma) = bytes.split_at_checked(pitch * rows)?;
    let plane = pitch.div_ceil(2) * rows.div_ceil(2);
    let (cb, cr) = (chroma.get(..plane)?, chroma.get(plane..plane * 2)?);
    let pairs: Vec<u8> = cb.iter().zip(cr).flat_map(|(&cb, &cr)| [cb, cr]).collect();
    from_nv12(luma, pitch, &pairs, pitch.div_ceil(2) * 2, layout)
}

/// Rows of pairs of pixels that share their colour: Y Cb Y Cr when
/// `luma_first`, Cb Y Cr Y otherwise.
fn from_packed(
    bytes: &[u8],
    pitch: usize,
    layout: &PixelLayout,
    luma_first: bool,
) -> Option<Arc<[u8]>> {
    let (matrix, full_range) = colours(layout);
    let coefficients = Coefficients::new(matrix, full_range);
    let width = layout.width as usize;
    let even = width.next_multiple_of(2);
    let (mut luma, mut chroma) = (vec![0; even], vec![0; even]);
    let mut tint = Tint::of_width(width);
    let (y, c) = if luma_first { (0, 1) } else { (1, 0) };
    let mut rows = bytes.chunks(pitch);
    opaque((layout.width, layout.height), |out| {
        let row = rows.next()?.get(..even * 2)?;
        let row = row.as_chunks::<2>().0;
        for ((luma, chroma), pair) in luma.iter_mut().zip(&mut chroma).zip(row) {
            *luma = pair[y];
            *chroma = pair[c];
        }
        coefficients.tint(0, &chroma, &mut tint);
        coefficients.row(out.as_flattened_mut(), &luma[..width], &tint);
        Some(())
    })
}

/// Whether the JPEG picture `bytes` brings Huffman tables, before its
/// first scan.
fn has_huffman_tables(bytes: &[u8]) -> bool {
    const HUFFMAN_TABLES: u8 = 0xC4;
    const START_OF_SCAN: u8 = 0xDA;
    let mut rest = bytes.get(2..).unwrap_or_default();
    // Segments follow each other: 0xFF, a marker, and a length that counts
    // itself.
    while let [0xFF, marker, high, low, ..] = *rest {
        match marker {
            HUFFMAN_TABLES => return true,
            START_OF_SCAN => return false,
            // A filler byte before the marker.
            0xFF => rest = &rest[1..],
            _ => {
                let length = usize::from(u16::from_be_bytes([high, low]));
                rest = rest.get(2 + length..).unwrap_or_default();
            }
        }
    }
    false
}

/// `bytes` with the mark of an AVI file's Motion JPEG when they bring no
/// Huffman tables: many cameras leave them out, as the standard ones are
/// meant, and the decoder uses those only for a picture with the mark.
fn marked(bytes: &[u8]) -> Cow<'_, [u8]> {
    const START: [u8; 2] = [0xFF, 0xD8];
    const MARK: &[u8] = b"\xFF\xE0\x00\x10AVI1\0\0\0\0\0\0\0\0\0\0";
    match bytes.strip_prefix(&START) {
        Some(rest) if !has_huffman_tables(bytes) => Cow::Owned([&START, MARK, rest].concat()),
        _ => Cow::Borrowed(bytes),
    }
}

/// A picture of Motion JPEG.
fn from_jpeg(bytes: &[u8]) -> Option<Pixels> {
    let bytes = marked(bytes);
    let mut reader = ImageReader::with_format(Cursor::new(&bytes[..]), ImageFormat::Jpeg);
    let mut limits = Limits::default();
    limits.max_image_width = Some(crate::MAX_SIDE);
    limits.max_image_height = Some(crate::MAX_SIDE);
    reader.limits(limits);
    let picture = reader.decode().ok()?.into_rgb8();
    let size = picture.dimensions();
    let mut rows = picture.as_raw().chunks_exact((size.0 as usize * 3).max(1));
    let pixels = opaque(size, |out| {
        for (pixel, &[red, green, blue]) in out.iter_mut().zip(rows.next()?.as_chunks::<3>().0) {
            *pixel = [blue, green, red, 0xFF];
        }
        Some(())
    })?;
    Some((pixels, size))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(fourcc: [u8; 4], width: u32, height: u32, bytes_per_line: u32) -> PixelLayout {
        PixelLayout {
            width,
            height,
            fourcc: u32::from_le_bytes(fourcc),
            bytes_per_line,
            ycbcr_encoding: ENCODING_601,
            quantization: QUANTIZATION_LIMITED,
            ..PixelLayout::default()
        }
    }

    fn assert_close(got: &[u8], want: &[[u8; 4]], by: u8) {
        assert_eq!(got.len(), want.len() * 4);
        for (got, want) in got.iter().zip(want.as_flattened()) {
            assert!(got.abs_diff(*want) <= by, "{got} for {want}");
        }
    }

    const RED: [u8; 4] = [0, 0, 255, 255];
    const BLUE: [u8; 4] = [255, 0, 0, 255];
    const WHITE: [u8; 4] = [255, 255, 255, 255];
    const BLACK: [u8; 4] = [0, 0, 0, 255];

    // Limited-range BT.601: red is 81 90 240, blue 41 240 110.

    #[test]
    fn packed_rows_are_read_with_their_padding() {
        // Red then blue, each a pair of pixels; the second row grey.
        let mut yuyv = vec![81, 90, 81, 240, 41, 240, 41, 110, 7, 7];
        yuyv.extend([235, 128, 16, 128, 235, 128, 16, 128]);
        let (pixels, size) = to_bgra(&yuyv, &layout(*b"YUYV", 4, 2, 10)).unwrap();
        assert_eq!(size, (4, 2));
        assert_close(
            &pixels,
            &[RED, RED, BLUE, BLUE, WHITE, BLACK, WHITE, BLACK],
            1,
        );
        let uyvy = [90, 81, 240, 81, 240, 41, 110, 41];
        let (pixels, _) = to_bgra(&uyvy, &layout(*b"UYVY", 4, 1, 0)).unwrap();
        assert_close(&pixels, &[RED, RED, BLUE, BLUE], 1);
        assert!(to_bgra(&uyvy[..7], &layout(*b"UYVY", 4, 1, 0)).is_none());
    }

    #[test]
    fn planes_are_found_after_the_luma() {
        let nv12 = [81, 81, 0, 81, 81, 0, 90, 240, 0];
        let (pixels, _) = to_bgra(&nv12, &layout(*b"NV12", 2, 2, 3)).unwrap();
        assert_close(&pixels, &[RED; 4], 1);
        let i420 = [41, 41, 41, 41, 240, 110];
        let (pixels, _) = to_bgra(&i420, &layout(*b"YU12", 2, 2, 2)).unwrap();
        assert_close(&pixels, &[BLUE; 4], 1);
        assert!(to_bgra(&i420[..5], &layout(*b"YU12", 2, 2, 2)).is_none());
        assert!(to_bgra(&nv12[..5], &layout(*b"NV12", 2, 2, 3)).is_none());
    }

    #[test]
    fn rgb_is_copied() {
        let (pixels, _) = to_bgra(&[1, 2, 3, 0], &layout(*b"XR24", 1, 1, 0)).unwrap();
        assert_eq!(pixels[..], [1, 2, 3, 255]);
        let bgr = [1, 2, 3, 4, 5, 6, 0, 0, 7, 8, 9, 10, 11, 12];
        let (pixels, _) = to_bgra(&bgr, &layout(*b"BGR3", 2, 2, 8)).unwrap();
        assert_eq!(
            pixels[..],
            [1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255]
        );
    }

    #[test]
    fn colours_left_out_follow_the_rules_of_the_kernel() {
        let of = |colorspace, ycbcr_encoding, quantization, height| {
            colours(&PixelLayout {
                height,
                colorspace,
                ycbcr_encoding,
                quantization,
                ..PixelLayout::default()
            })
        };
        assert_eq!(of(8, 0, 0, 1080), (YuvMatrix::Bt601, false));
        assert_eq!(of(3, 0, 0, 480), (YuvMatrix::Bt709, false));
        assert_eq!(of(7, 0, 0, 480), (YuvMatrix::Bt601, true));
        assert_eq!(of(8, 2, 1, 480), (YuvMatrix::Bt709, true));
        assert_eq!(of(0, 0, 0, 1080), (YuvMatrix::Bt709, false));
    }

    /// A 16 x 16 red picture as a camera sends it.
    fn jpeg() -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        image::RgbImage::from_pixel(16, 16, image::Rgb([200, 30, 40]))
            .write_to(&mut bytes, ImageFormat::Jpeg)
            .unwrap();
        bytes.into_inner()
    }

    /// `jpeg` without the segments marked `marker`.
    fn without(jpeg: &[u8], marker: u8) -> Vec<u8> {
        let mut kept = jpeg[..2].to_vec();
        let mut at = 2;
        // Up to the start of the scan, segments follow each other.
        while jpeg[at + 1] != 0xDA {
            let length = usize::from(u16::from_be_bytes([jpeg[at + 2], jpeg[at + 3]]));
            let segment = &jpeg[at..at + 2 + length];
            if segment[1] != marker {
                kept.extend_from_slice(segment);
            }
            at += segment.len();
        }
        kept.extend_from_slice(&jpeg[at..]);
        kept
    }

    #[test]
    fn motion_jpeg_is_decoded_also_without_its_tables() {
        const HUFFMAN_TABLES: u8 = 0xC4;
        let whole = jpeg();
        let bare = without(&whole, HUFFMAN_TABLES);
        assert!(bare.len() < whole.len());
        assert!(has_huffman_tables(&whole) && !has_huffman_tables(&bare));
        assert!(matches!(marked(&whole), Cow::Borrowed(_)));
        for bytes in [&whole, &bare] {
            let (pixels, size) = to_bgra(bytes, &layout(*b"MJPG", 16, 16, 0)).unwrap();
            assert_eq!(size, (16, 16));
            assert_close(&pixels, &[[40, 30, 200, 255]; 256], 4);
        }
        assert!(to_bgra(&whole[..40], &layout(*b"MJPG", 16, 16, 0)).is_none());
        assert!(to_bgra(&[], &layout(*b"MJPG", 16, 16, 0)).is_none());
    }

    #[test]
    fn formats_not_read_are_said_so() {
        assert!(is_read(format_of(u32::from_le_bytes(*b"YUYV"))));
        assert!(!is_read(format_of(u32::from_le_bytes(*b"H264"))));
        let ten_bit = format_of(u32::from_le_bytes(*b"P010"));
        assert!(!is_read(ten_bit));
        assert_eq!(ten_bit.preference_rank(), None);
    }
}
