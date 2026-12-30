//! From the pictures of the sources to the ones plugins are handed, and
//! back.

use std::sync::Arc;

use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

use crate::ports::plugin_filters::{RgbaPicture, LONG_SIDE, SHORT_SIDE};

/// Bytes of a pixel.
const PIXEL: usize = 4;

/// Halves and more of a pixel, in 256ths.
const UNIT: u64 = 256;

/// `frame`, a picture in memory of 8 bits a channel, as a plugin is handed
/// it: red first, without padding, and made smaller to fit; `None` for
/// another one, or one whose rows are cut short.
pub(super) fn to_filter(frame: &VideoFrame) -> Option<RgbaPicture> {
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
    let blue_first = match format {
        PixelFormat::Bgra8 => true,
        PixelFormat::Rgba8 => false,
        _ => return None,
    };
    let (columns, rows) = (*width as usize, *height as usize);
    let (stride, row) = (*stride as usize, columns * PIXEL);
    if columns == 0 || rows == 0 || stride < row || data.len() < stride * (rows - 1) + row {
        return None;
    }
    let source = Source { data, stride };
    let (to_width, to_height) = fitted(*width, *height);
    let mut rgba = Vec::with_capacity(to_width as usize * to_height as usize * PIXEL);
    if (to_width, to_height) == (*width, *height) {
        for y in 0..rows {
            rgba.extend_from_slice(&data[y * stride..y * stride + row]);
        }
    } else {
        source.shrink((columns, rows), (to_width, to_height), &mut rgba);
    }
    if blue_first {
        for pixel in rgba.as_chunks_mut::<PIXEL>().0 {
            pixel.swap(0, 2);
        }
    }
    Some(RgbaPicture {
        width: to_width,
        height: to_height,
        rgba,
    })
}

/// The frame of `picture`, which came back from a plugin.
pub(super) fn to_frame(
    picture: RgbaPicture,
    color_space: ColorSpace,
    pts: Timestamp,
) -> VideoFrame {
    VideoFrame::Cpu {
        format: PixelFormat::Rgba8,
        width: picture.width,
        height: picture.height,
        stride: picture.width * 4,
        data: Arc::from(picture.rgba),
        color_space,
        pts,
    }
}

/// The size a picture of `width` by `height` is handed over at.
fn fitted(width: u32, height: u32) -> (u32, u32) {
    let (long, short) = (width.max(height), width.min(height));
    // The side that has to shrink the most: of the two quotients, the least.
    let by_long = u64::from(LONG_SIDE) * u64::from(short);
    let by_short = u64::from(SHORT_SIDE) * u64::from(long);
    let (to, from) = if by_long <= by_short {
        (LONG_SIDE, long)
    } else {
        (SHORT_SIDE, short)
    };
    if to >= from {
        return (width, height);
    }
    let scaled = |side: u32| {
        let (side, to, from) = (u64::from(side), u64::from(to), u64::from(from));
        u32::try_from((side * to + from / 2) / from).map_or(1, |side| side.max(1))
    };
    (scaled(width), scaled(height))
}

struct Source<'a> {
    data: &'a [u8],
    stride: usize,
}

impl Source<'_> {
    /// Append the picture made `to` its size, each pixel mixed from the four
    /// around its centre: exactly their mean at half the size.
    fn shrink(&self, from: (usize, usize), to: (u32, u32), rgba: &mut Vec<u8>) {
        let across: Vec<Mix> = Mix::along(from.0, to.0).collect();
        for down in Mix::along(from.1, to.1) {
            let rows = [down.first, down.second].map(|y| &self.data[y * self.stride..]);
            for column in &across {
                for channel in 0..PIXEL {
                    let at = |row: &[u8], x: usize| u64::from(row[x * PIXEL + channel]);
                    let row = |row: &[u8]| {
                        at(row, column.first) * (UNIT - column.part)
                            + at(row, column.second) * column.part
                    };
                    let sum = row(rows[0]) * (UNIT - down.part) + row(rows[1]) * down.part;
                    let mean = (sum + UNIT * UNIT / 2) / (UNIT * UNIT);
                    rgba.push(u8::try_from(mean).unwrap_or(u8::MAX));
                }
            }
        }
    }
}

/// Two pixels of a line, and how much of the second one is taken.
struct Mix {
    first: usize,
    second: usize,
    part: u64,
}

impl Mix {
    /// What each of `to` pixels of a line of `from` is mixed from.
    fn along(from: usize, to: u32) -> impl Iterator<Item = Self> {
        let last = from - 1;
        let (from, to) = (from as u64, u64::from(to));
        (0..to).map(move |pixel| {
            // Its centre, half a pixel back: between two centres of `from`.
            let centre = (2 * pixel + 1) * from * UNIT / (2 * to);
            let at = centre.saturating_sub(UNIT / 2);
            let first = usize::try_from(at / UNIT).map_or(last, |first| first.min(last));
            Self {
                first,
                second: (first + 1).min(last),
                part: at % UNIT,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(format: PixelFormat, (width, height): (u32, u32), stride: u32) -> VideoFrame {
        // Each pixel tells its place; the padding is 255.
        let mut data = vec![255; stride as usize * height as usize];
        for (y, row) in data.chunks_mut(stride as usize).enumerate() {
            let pixels = row.as_chunks_mut::<PIXEL>().0.iter_mut();
            for (x, pixel) in pixels.take(width as usize).enumerate() {
                let code = |value: usize| u8::try_from(value % 200).unwrap();
                *pixel = [code(x), code(y), 7, 128];
            }
        }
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
    fn a_picture_is_handed_over_red_first_and_without_padding() {
        let bgra = to_filter(&frame(PixelFormat::Bgra8, (3, 2), 16)).unwrap();
        assert_eq!((bgra.width, bgra.height, bgra.rgba.len()), (3, 2, 24));
        assert_eq!(bgra.rgba[20..], [7, 1, 2, 128]);
        let rgba = to_filter(&frame(PixelFormat::Rgba8, (3, 2), 12)).unwrap();
        assert_eq!(rgba.rgba[20..], [2, 1, 7, 128]);
    }

    #[test]
    fn a_picture_too_large_is_made_smaller_in_its_proportions() {
        for (from, to) in [
            ((1920, 1080), (1920, 1080)),
            ((1080, 1920), (1080, 1920)),
            ((3840, 2160), (1920, 1080)),
            ((2560, 1440), (1920, 1080)),
            ((3440, 1440), (1920, 804)),
            ((1600, 1600), (1080, 1080)),
            ((20_000, 1), (1920, 1)),
            ((2, 2), (2, 2)),
        ] {
            assert_eq!(fitted(from.0, from.1), to, "{from:?}");
        }
        let half = to_filter(&frame(PixelFormat::Rgba8, (3840, 4), 3840 * 4)).unwrap();
        assert_eq!((half.width, half.height), (1920, 2));
        // The mean of columns 2 and 3, and of rows 0 and 1.
        assert_eq!(half.rgba[4..8], [3, 1, 7, 128]);
    }

    #[test]
    fn what_is_not_a_whole_picture_is_refused() {
        let VideoFrame::Cpu { data, .. } = frame(PixelFormat::Rgba8, (3, 2), 12) else {
            unreachable!("in memory");
        };
        let cut = VideoFrame::Cpu {
            format: PixelFormat::Rgba8,
            width: 3,
            height: 3,
            stride: 12,
            data,
            color_space: ColorSpace::SRGB,
            pts: Timestamp::from_nanos(0),
        };
        assert!(to_filter(&cut).is_none());
    }
}
