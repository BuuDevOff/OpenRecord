//! What a PipeWire buffer holds: a picture, and notes about it and the
//! pointer.
//!
//! The other side writes these buffers, so every offset and length in them
//! is checked before it is followed.

use super::pod::{BGRA, BGRX, RGBA, RGBX};
use super::sys::{SpaBuffer, SpaChunk};
use crate::linux::pixels::{Order, Picture};
use crate::linux::pointer::PointerShape;

/// `SPA_META_VideoCrop` and `SPA_META_Cursor`.
pub(super) const META_CROP: u32 = 2;
pub(super) const META_CURSOR: u32 = 5;

/// The sizes of the C structures.
pub(super) const CROP_BYTES: u32 = 16;
const CURSOR_BYTES: u32 = 28;
const BITMAP_BYTES: u32 = 20;

/// The largest side of a pointer's picture taken.
const MAX_POINTER: u32 = 256;

/// `SPA_CHUNK_FLAG_CORRUPTED`.
const CHUNK_CORRUPTED: u32 = 1;

/// The bytes the notes on a pointer of `side` x `side` pixels take.
pub(super) const fn cursor_bytes(side: u32) -> u32 {
    CURSOR_BYTES + BITMAP_BYTES + side * side * 4
}

/// The order of the bytes of a pixel format, `None` for one not asked for.
pub(super) const fn order_of(format: u32) -> Option<Order> {
    match format {
        BGRX | BGRA => Some(Order::Bgr),
        RGBX | RGBA => Some(Order::Rgb),
        _ => None,
    }
}

/// The first notes of `kind`.
///
/// # Safety
///
/// `buffer` must be a buffer of the library's this side holds.
unsafe fn notes(buffer: &SpaBuffer, kind: u32) -> Option<&[u8]> {
    if buffer.metas.is_null() {
        return None;
    }
    // SAFETY: the library fills the list, of this length.
    let metas = unsafe { std::slice::from_raw_parts(buffer.metas, buffer.meta_count as usize) };
    let meta = metas
        .iter()
        .find(|meta| meta.kind == kind && !meta.data.is_null())?;
    // SAFETY: each entry names this many bytes, which stay as long as the
    // buffer.
    Some(unsafe { std::slice::from_raw_parts(meta.data.cast(), meta.size as usize) })
}

fn word(bytes: &[u8], index: usize) -> Option<u32> {
    let bytes = bytes.get(index * 4..index * 4 + 4)?;
    Some(u32::from_ne_bytes(bytes.try_into().ok()?))
}

fn signed(bytes: &[u8], index: usize) -> Option<i32> {
    word(bytes, index).map(u32::cast_signed)
}

/// The picture in `buffer`, of the agreed `size` and `order`, cut to the
/// part the sender says is meant. `None` when there is none: some buffers
/// only tell that the pointer moved.
///
/// # Safety
///
/// `buffer` must be a buffer of the library's this side holds, and stay so
/// as long as the picture.
pub(super) unsafe fn picture(
    buffer: &SpaBuffer,
    size: (u32, u32),
    order: Order,
) -> Option<Picture<'_>> {
    if buffer.data_count == 0 || buffer.datas.is_null() {
        return None;
    }
    // SAFETY: the list has an entry.
    let data = unsafe { &*buffer.datas };
    if data.data.is_null() || data.chunk.is_null() {
        return None;
    }
    // SAFETY: the library sets it for each entry.
    let chunk: SpaChunk = unsafe { data.chunk.read() };
    if chunk.size == 0 || chunk.flags & CHUNK_CORRUPTED != 0 {
        return None;
    }
    // SAFETY: the memory the library mapped, of this size.
    let bytes: &[u8] =
        unsafe { std::slice::from_raw_parts(data.data.cast(), data.max_size as usize) };
    let bytes = bytes.get(chunk.offset as usize..)?;
    let stride = match usize::try_from(chunk.stride).ok()? {
        0 => size.0 as usize * 4,
        stride => stride,
    };
    // SAFETY: as asked of the caller.
    let crop = unsafe { notes(buffer, META_CROP) }.and_then(|crop| {
        let start = (signed(crop, 0)?, signed(crop, 1)?);
        cropped(start, (word(crop, 2)?, word(crop, 3)?), size)
    });
    let ((x, y), size) = crop.unwrap_or(((0, 0), size));
    let start = (y as usize)
        .checked_mul(stride)?
        .checked_add(x as usize * 4)?;
    Some(Picture {
        bytes: bytes.get(start..)?,
        stride,
        size,
        order,
    })
}

/// Where a cut starts, and its size.
type Cut = ((u32, u32), (u32, u32));

/// The cut from `start` of `part` within a picture of `size`; `None` when
/// it is not set or does not fit.
fn cropped(start: (i32, i32), part: (u32, u32), size: (u32, u32)) -> Option<Cut> {
    let start = (u32::try_from(start.0).ok()?, u32::try_from(start.1).ok()?);
    let fits = |start: u32, part: u32, size: u32| {
        part > 0 && start.checked_add(part).is_some_and(|end| end <= size)
    };
    (fits(start.0, part.0, size.0) && fits(start.1, part.1, size.1)).then_some((start, part))
}

/// What a buffer tells about the pointer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PointerNotes {
    /// Where it is, `None` when it is not over the source.
    pub at: Option<(i32, i32)>,
    /// Its picture, when it changed.
    pub shape: Option<PointerShape>,
}

/// The notes on the pointer in `buffer`, if it has any.
///
/// # Safety
///
/// As for [`picture`].
pub(super) unsafe fn pointer(buffer: &SpaBuffer) -> Option<PointerNotes> {
    // SAFETY: as asked of the caller.
    read_pointer(unsafe { notes(buffer, META_CURSOR) }?)
}

fn read_pointer(notes: &[u8]) -> Option<PointerNotes> {
    if word(notes, 0)? == 0 {
        return Some(PointerNotes {
            at: None,
            shape: None,
        });
    }
    let at = (signed(notes, 2)?, signed(notes, 3)?);
    let hotspot = (signed(notes, 4)?, signed(notes, 5)?);
    let bitmap = word(notes, 6)?;
    let shape = if bitmap >= CURSOR_BYTES {
        read_shape(notes.get(bitmap as usize..)?, hotspot)
    } else {
        None
    };
    Some(PointerNotes {
        at: Some(at),
        shape,
    })
}

fn read_shape(bitmap: &[u8], hotspot: (i32, i32)) -> Option<PointerShape> {
    let format = word(bitmap, 0)?;
    // No new picture.
    if format == 0 {
        return None;
    }
    let (width, height) = (word(bitmap, 1)?, word(bitmap, 2)?);
    let stride = usize::try_from(signed(bitmap, 3)?).ok()?;
    let offset = word(bitmap, 4)?;
    // An empty picture hides the pointer.
    if offset < BITMAP_BYTES || width == 0 || height == 0 {
        return Some(PointerShape::default());
    }
    if width > MAX_POINTER || height > MAX_POINTER {
        return None;
    }
    let order = order_of(format)?;
    let bytes = bitmap.get(offset as usize..)?;
    let (width, height) = (width as usize, height as usize);
    let mut pixels = Vec::with_capacity(width * height);
    for row in 0..height {
        let start = row.checked_mul(stride)?;
        let row = bytes.get(start..start.checked_add(width * 4)?)?;
        pixels.extend(row.as_chunks::<4>().0.iter().map(|&pixel| match order {
            Order::Bgr => pixel,
            Order::Rgb => [pixel[2], pixel[1], pixel[0], pixel[3]],
        }));
    }
    Some(PointerShape {
        width,
        height,
        pixels,
        hotspot,
    })
}

#[cfg(test)]
mod tests {
    use std::ptr;

    use super::super::sys::{SpaData, SpaMeta};
    use super::*;

    fn bytes(words: &[i32]) -> Vec<u8> {
        words.iter().flat_map(|word| word.to_ne_bytes()).collect()
    }

    fn format(format: u32) -> i32 {
        i32::try_from(format).unwrap()
    }

    /// The picture and the notes of a buffer of `pixels` four pixels wide.
    fn read(
        pixels: &[u8],
        chunk: SpaChunk,
        crop: Option<[i32; 4]>,
        size: (u32, u32),
    ) -> Option<(Vec<u8>, (u32, u32))> {
        let crop = crop.map(|crop| bytes(&crop));
        let metas: Vec<SpaMeta> = crop
            .iter()
            .map(|crop| SpaMeta {
                kind: META_CROP,
                size: CROP_BYTES,
                data: crop.as_ptr().cast(),
            })
            .collect();
        let data = SpaData {
            kind: 2,
            flags: 0,
            fd: -1,
            map_offset: 0,
            max_size: u32::try_from(pixels.len()).unwrap(),
            data: pixels.as_ptr().cast(),
            chunk: &raw const chunk,
        };
        let buffer = SpaBuffer {
            meta_count: u32::try_from(metas.len()).unwrap(),
            data_count: 1,
            metas: metas.as_ptr(),
            datas: &raw const data,
        };
        // SAFETY: a buffer built above, of memory that is still there.
        let picture = unsafe { picture(&buffer, size, Order::Bgr) }?;
        Some((picture.copy()?.to_vec(), picture.size))
    }

    const CHUNK: SpaChunk = SpaChunk {
        offset: 0,
        size: 32,
        stride: 16,
        flags: 0,
    };

    /// Two rows of four pixels, numbered.
    fn pixels() -> Vec<u8> {
        (0..8).flat_map(|n| [n, n, n, 255]).collect()
    }

    #[test]
    fn a_picture_is_cut_to_the_part_that_is_meant() {
        let whole = read(&pixels(), CHUNK, None, (4, 2)).unwrap();
        assert_eq!(whole, (pixels(), (4, 2)));
        let (cut, size) = read(&pixels(), CHUNK, Some([1, 1, 2, 1]), (4, 2)).unwrap();
        assert_eq!((cut, size), (vec![5, 5, 5, 255, 6, 6, 6, 255], (2, 1)));
        // Not set, or outside: the whole picture.
        for crop in [[0; 4], [3, 0, 2, 1], [-1, 0, 2, 1]] {
            let (_, size) = read(&pixels(), CHUNK, Some(crop), (4, 2)).unwrap();
            assert_eq!(size, (4, 2));
        }
    }

    #[test]
    fn a_buffer_without_a_picture_has_none() {
        let empty = SpaChunk { size: 0, ..CHUNK };
        assert!(read(&pixels(), empty, None, (4, 2)).is_none());
        let damaged = SpaChunk { flags: 1, ..CHUNK };
        assert!(read(&pixels(), damaged, None, (4, 2)).is_none());
        let outside = SpaChunk {
            offset: 1000,
            ..CHUNK
        };
        assert!(read(&pixels(), outside, None, (4, 2)).is_none());
        let backwards = SpaChunk {
            stride: -16,
            ..CHUNK
        };
        assert!(read(&pixels(), backwards, None, (4, 2)).is_none());
        // More rows than the memory holds.
        assert!(read(&pixels(), CHUNK, None, (4, 3)).is_none());
        let nothing = SpaBuffer {
            meta_count: 0,
            data_count: 0,
            metas: ptr::null(),
            datas: ptr::null(),
        };
        // SAFETY: an empty buffer.
        assert!(unsafe { picture(&nothing, (4, 2), Order::Bgr) }.is_none());
        // SAFETY: as above.
        assert!(unsafe { pointer(&nothing) }.is_none());
    }

    #[test]
    fn a_pointer_is_read_with_its_picture() {
        let mut notes = bytes(&[1, 0, 30, 40, 1, 2, 28]);
        notes.extend(bytes(&[format(RGBA), 1, 2, 8, 20]));
        notes.extend([1, 2, 3, 4, 0, 0, 0, 0, 5, 6, 7, 8]);
        let read = read_pointer(&notes).unwrap();
        assert_eq!(read.at, Some((30, 40)));
        let shape = read.shape.unwrap();
        assert_eq!((shape.width, shape.height, shape.hotspot), (1, 2, (1, 2)));
        assert_eq!(shape.pixels, [[3, 2, 1, 4], [7, 6, 5, 8]]);
        // Cut short, it keeps the picture it had.
        let read = read_pointer(&notes[..notes.len() - 1]).unwrap();
        assert_eq!((read.at, read.shape), (Some((30, 40)), None));
    }

    #[test]
    fn a_pointer_that_moved_or_left_has_no_picture() {
        let moved = read_pointer(&bytes(&[1, 0, 3, 4, 0, 0, 0])).unwrap();
        assert_eq!((moved.at, moved.shape), (Some((3, 4)), None));
        let left = read_pointer(&bytes(&[0; 7])).unwrap();
        assert_eq!((left.at, left.shape), (None, None));
        assert!(read_pointer(&[1, 0]).is_none());
        let mut hidden = bytes(&[1, 0, 3, 4, 0, 0, 28]);
        hidden.extend(bytes(&[format(BGRA), 0, 0, 0, 0]));
        let hidden = read_pointer(&hidden).unwrap();
        assert_eq!(hidden.shape, Some(PointerShape::default()));
    }
}
