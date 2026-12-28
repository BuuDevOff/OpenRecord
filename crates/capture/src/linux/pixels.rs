//! Copying 32-bit pictures into frames.

use std::sync::Arc;

use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

/// The alpha byte of a BGRA pixel.
const OPAQUE: u32 = u32::from_le_bytes([0, 0, 0, 0xFF]);

/// Order of the bytes of a 32-bit pixel. The fourth byte is alpha or
/// nothing: captured pictures are opaque either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Order {
    /// Blue, green, red.
    Bgr,
    /// Red, green, blue.
    Rgb,
}

/// A picture of 32-bit pixels in memory.
#[derive(Debug, Clone, Copy)]
pub(super) struct Picture<'a> {
    pub bytes: &'a [u8],
    /// Bytes from one row to the next.
    pub stride: usize,
    pub size: (u32, u32),
    pub order: Order,
}

impl Picture<'_> {
    /// An opaque BGRA copy with tightly packed rows, or `None` when the
    /// buffer is too short.
    pub(super) fn copy(&self) -> Option<Arc<[u8]>> {
        let (width, height) = (self.size.0 as usize, self.size.1 as usize);
        let row_bytes = width.checked_mul(4)?;
        let total = row_bytes.checked_mul(height)?;
        if total == 0 || self.stride < row_bytes {
            return None;
        }
        let needed = self
            .stride
            .checked_mul(height - 1)?
            .checked_add(row_bytes)?;
        let bytes = self.bytes.get(..needed)?;
        // Written where the frame keeps it: made apart it would be copied.
        let mut pixels: Arc<[u8]> = std::iter::repeat_n(u8::MAX, total).collect();
        let out = Arc::get_mut(&mut pixels)?;
        for (out, row) in out
            .chunks_exact_mut(row_bytes)
            .zip(bytes.chunks(self.stride))
        {
            let out = out.as_chunks_mut::<4>().0;
            let row = row.as_chunks::<4>().0;
            match self.order {
                Order::Bgr => {
                    for (out, pixel) in out.iter_mut().zip(row) {
                        *out = opaque(*pixel).to_le_bytes();
                    }
                }
                Order::Rgb => {
                    for (out, &[red, green, blue, _]) in out.iter_mut().zip(row) {
                        *out = [blue, green, red, 0xFF];
                    }
                }
            }
        }
        Some(pixels)
    }

    /// Whether this picture shows exactly what `copy` holds.
    pub(super) fn same_as(&self, copy: &[u8]) -> bool {
        let row_bytes = self.size.0 as usize * 4;
        if self.order != Order::Bgr
            || row_bytes == 0
            || self.stride < row_bytes
            || copy.len() != row_bytes * self.size.1 as usize
        {
            return false;
        }
        let mut rows = self.bytes.chunks(self.stride);
        copy.chunks_exact(row_bytes).all(|copy| {
            rows.next().is_some_and(|row| {
                row.len() >= row_bytes
                    && row
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .zip(copy.as_chunks::<4>().0)
                        .fold(0, |differs, (pixel, copy)| {
                            differs | (opaque(*pixel) ^ u32::from_le_bytes(*copy))
                        })
                        == 0
            })
        })
    }
}

fn opaque(pixel: [u8; 4]) -> u32 {
    u32::from_le_bytes(pixel) | OPAQUE
}

/// A frame of tightly packed opaque BGRA `pixels`.
pub(super) fn frame(pixels: Arc<[u8]>, size: (u32, u32), at_nanos: i64) -> VideoFrame {
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: size.0,
        height: size.1,
        stride: size.0 * 4,
        data: pixels,
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(at_nanos),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(bytes: &[u8], order: Order) -> Picture<'_> {
        Picture {
            bytes,
            stride: 12,
            size: (2, 2),
            order,
        }
    }

    // Two rows of two pixels, four bytes of padding after the first.
    const BYTES: [u8; 20] = [
        1, 2, 3, 0, 4, 5, 6, 7, 99, 99, 99, 99, 8, 9, 10, 0, 11, 12, 13, 0,
    ];

    #[test]
    fn a_copy_is_opaque_and_packed() {
        let copy = picture(&BYTES, Order::Bgr).copy().unwrap();
        assert_eq!(
            &copy[..],
            [1, 2, 3, 255, 4, 5, 6, 255, 8, 9, 10, 255, 11, 12, 13, 255]
        );
        let copy = picture(&BYTES, Order::Rgb).copy().unwrap();
        assert_eq!(&copy[..8], [3, 2, 1, 255, 6, 5, 4, 255]);
    }

    #[test]
    fn a_buffer_too_short_is_refused() {
        assert!(picture(&BYTES[..19], Order::Bgr).copy().is_none());
        let empty = Picture {
            size: (0, 2),
            ..picture(&BYTES, Order::Bgr)
        };
        assert!(empty.copy().is_none());
    }

    #[test]
    fn padding_and_unused_bytes_are_no_change() {
        let shown = picture(&BYTES, Order::Bgr);
        let copy = shown.copy().unwrap();
        assert!(shown.same_as(&copy));
        let mut changed = BYTES;
        changed[3] = 42;
        changed[9] = 42;
        assert!(picture(&changed, Order::Bgr).same_as(&copy));
        changed[18] = 42;
        assert!(!picture(&changed, Order::Bgr).same_as(&copy));
        assert!(!shown.same_as(&copy[..12]));
        assert!(!picture(&BYTES[..12], Order::Bgr).same_as(&copy));
    }
}
