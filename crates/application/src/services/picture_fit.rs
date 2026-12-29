//! Pictures made to fit the room they are shown in (ADR-0354): the
//! player's, the photo viewer's and the thumbnails of the library. A 4K
//! picture is 33 MB; the interface only gets the pixels it draws.
//!
//! Each pixel of the result is the mean of up to [`TAPS`] by [`TAPS`]
//! pixels spread evenly over the area it covers, so the cost follows the
//! room and not the picture. A picture is never enlarged: the interface
//! does that as it draws.

use std::sync::Arc;

use openrecord_media_core::{PixelFormat, VideoFrame};

/// Pixels read across and down for one pixel of the result, at most.
const TAPS: u32 = 3;

/// A picture ready to be drawn: opaque BGRA8 rows, `width * 4` bytes each.
#[derive(Clone, PartialEq, Eq)]
pub struct Fitted {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// The rows, top to bottom.
    pub bgra: Arc<Vec<u8>>,
}

impl std::fmt::Debug for Fitted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Fitted")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

/// The largest size with the shape of `size` that fits in `room`, never
/// larger than `size` and at least one pixel a side. An empty `room` does
/// not limit anything.
#[must_use]
pub fn fit_size(size: (u32, u32), room: (u32, u32)) -> (u32, u32) {
    let (width, height) = (u64::from(size.0.max(1)), u64::from(size.1.max(1)));
    if room.0 == 0 || room.1 == 0 {
        return (size.0.max(1), size.1.max(1));
    }
    let (across, down) = (u64::from(room.0).min(width), u64::from(room.1).min(height));
    let (fit_width, fit_height) = if across * height <= down * width {
        (across, across * height / width)
    } else {
        (down * width / height, down)
    };
    let pixels = |side: u64| u32::try_from(side.max(1)).unwrap_or(u32::MAX);
    (pixels(fit_width), pixels(fit_height))
}

/// `frame` made to fit `room`; `None` when it is not a CPU picture in
/// BGRA8 or RGBA8, or its bytes do not match its size.
#[must_use]
pub fn fitted(frame: &VideoFrame, room: (u32, u32)) -> Option<Fitted> {
    let VideoFrame::Cpu {
        format,
        width,
        height,
        stride,
        data,
        ..
    } = frame
    else {
        return None;
    };
    // Where blue, green and red are in a pixel.
    let order = match format {
        PixelFormat::Bgra8 => [0, 1, 2],
        PixelFormat::Rgba8 => [2, 1, 0],
        _ => return None,
    };
    let (width, height, stride) = (*width as usize, *height as usize, *stride as usize);
    let row_len = width.checked_mul(4)?;
    if width == 0 || height == 0 || stride < row_len {
        return None;
    }
    if data.len() < stride.checked_mul(height - 1)?.checked_add(row_len)? {
        return None;
    }
    let size = (u32::try_from(width).ok()?, u32::try_from(height).ok()?);
    let (fit_width, fit_height) = fit_size(size, room);
    if (fit_width, fit_height) == size {
        return Some(as_it_is(data, (width, height, stride), order));
    }
    let across = columns(size.0, fit_width);
    let down = columns(size.1, fit_height);
    let taps = across.taps * down.taps;
    let mut out = Vec::with_capacity(fit_width as usize * fit_height as usize * 4);
    for rows in down.at.chunks_exact(down.taps) {
        for columns in across.at.chunks_exact(across.taps) {
            let mut sum = [0_u32; 3];
            for &y in rows {
                let row = &data[y * stride..y * stride + row_len];
                for &x in columns {
                    let pixel = &row[x * 4..x * 4 + 4];
                    for (sum, &at) in sum.iter_mut().zip(&order) {
                        *sum += u32::from(pixel[at]);
                    }
                }
            }
            let divisor = u32::try_from(taps).unwrap_or(1);
            #[allow(clippy::cast_possible_truncation)] // A mean of bytes.
            out.extend(sum.map(|sum| ((sum + divisor / 2) / divisor) as u8));
            out.push(u8::MAX);
        }
    }
    Some(Fitted {
        width: fit_width,
        height: fit_height,
        bgra: Arc::new(out),
    })
}

/// The picture in `data` at its own size: the rows without what follows
/// them, blue first and opaque. A video that fits its room takes this way
/// for each of its pictures.
fn as_it_is(
    data: &[u8],
    (width, height, stride): (usize, usize, usize),
    order: [usize; 3],
) -> Fitted {
    let row_len = width * 4;
    let mut out = vec![u8::MAX; row_len * height];
    for (to, from) in out.chunks_exact_mut(row_len).zip(data.chunks(stride)) {
        for (to, from) in to
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(from.as_chunks::<4>().0)
        {
            to[0] = from[order[0]];
            to[1] = from[order[1]];
            to[2] = from[order[2]];
        }
    }
    Fitted {
        width: u32::try_from(width).unwrap_or(u32::MAX),
        height: u32::try_from(height).unwrap_or(u32::MAX),
        bgra: Arc::new(out),
    }
}

/// The pixels read along one side.
struct Columns {
    /// How many for each pixel of the result.
    taps: usize,
    /// Where they are, `taps` in a row for each pixel of the result.
    at: Vec<usize>,
}

/// The pixels read along a side of `from` pixels made `to` long.
fn columns(from: u32, to: u32) -> Columns {
    let taps = from.div_ceil(to).clamp(1, TAPS);
    let parts = u64::from(to) * u64::from(taps);
    let at = (0..parts)
        // The middle of each part of the side.
        .map(|part| (part * 2 + 1) * u64::from(from) / (parts * 2))
        .map(|at| usize::try_from(at).unwrap_or(0))
        .collect();
    Columns {
        taps: taps as usize,
        at,
    }
}

#[cfg(test)]
mod tests {
    use openrecord_media_core::{ColorSpace, Timestamp};

    use super::*;

    fn frame(
        format: PixelFormat,
        width: u32,
        height: u32,
        stride: u32,
        data: Vec<u8>,
    ) -> VideoFrame {
        VideoFrame::Cpu {
            format,
            width,
            height,
            stride,
            data: Arc::from(data),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::from_nanos(0),
        }
    }

    #[test]
    fn a_picture_keeps_its_shape_and_is_never_enlarged() {
        assert_eq!(fit_size((1920, 1080), (960, 960)), (960, 540));
        assert_eq!(fit_size((1080, 1920), (960, 960)), (540, 960));
        assert_eq!(fit_size((640, 360), (1920, 1080)), (640, 360));
        assert_eq!(fit_size((4000, 2), (100, 100)), (100, 1));
        assert_eq!(fit_size((640, 360), (0, 0)), (640, 360));
        assert_eq!(fit_size((0, 0), (10, 10)), (1, 1));
        for room in 1..400 {
            let (width, height) = fit_size((1920, 1080), (room, 200));
            assert!(width <= room && height <= 200, "{room}");
        }
    }

    #[test]
    fn a_picture_that_fits_is_copied_as_opaque_bgra() {
        // Two pixels a row and four bytes nobody reads.
        let rows = vec![
            1, 2, 3, 9, 4, 5, 6, 9, 0, 0, 0, 0, 7, 8, 9, 9, 10, 11, 12, 9,
        ];
        let bgra = fitted(&frame(PixelFormat::Bgra8, 2, 2, 12, rows.clone()), (9, 9)).unwrap();
        assert_eq!((bgra.width, bgra.height), (2, 2));
        assert_eq!(
            *bgra.bgra,
            [1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255]
        );
        let rgba = fitted(&frame(PixelFormat::Rgba8, 2, 2, 12, rows), (0, 0)).unwrap();
        assert_eq!(rgba.bgra[..8], [3, 2, 1, 255, 6, 5, 4, 255]);
    }

    #[test]
    fn a_smaller_picture_is_the_mean_of_the_pixels_it_covers() {
        // A chequered picture becomes an even grey, and halves stay halves.
        let chequered: Vec<u8> = (0..8 * 8)
            .flat_map(|at| [if (at / 8 + at) % 2 == 0 { 0 } else { 200 }; 4])
            .collect();
        let grey = fitted(&frame(PixelFormat::Bgra8, 8, 8, 32, chequered), (4, 4)).unwrap();
        assert!(grey
            .bgra
            .chunks(4)
            .all(|pixel| pixel == [100, 100, 100, 255]));
        let halves: Vec<u8> = (0..300 * 2)
            .flat_map(|at| [if at % 300 < 150 { 0 } else { 255 }; 4])
            .collect();
        let half = fitted(&frame(PixelFormat::Bgra8, 300, 2, 1200, halves), (10, 10)).unwrap();
        assert_eq!((half.width, half.height), (10, 1));
        let across: Vec<u8> = half.bgra.chunks(4).map(|pixel| pixel[0]).collect();
        assert_eq!(across, [0, 0, 0, 0, 0, 255, 255, 255, 255, 255]);
    }

    #[test]
    fn a_frame_that_cannot_be_drawn_is_refused() {
        let short = frame(PixelFormat::Bgra8, 4, 4, 16, vec![0; 63]);
        assert!(fitted(&short, (4, 4)).is_none());
        let narrow = frame(PixelFormat::Bgra8, 4, 1, 8, vec![0; 64]);
        assert!(fitted(&narrow, (4, 4)).is_none());
        let planar = frame(PixelFormat::I420, 4, 4, 4, vec![0; 64]);
        assert!(fitted(&planar, (4, 4)).is_none());
    }
}
