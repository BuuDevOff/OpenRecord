//! Drawing the pointer into a captured frame.

/// The picture of a pointer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct PointerShape {
    pub width: usize,
    pub height: usize,
    /// Premultiplied BGRA, `width * height` pixels, rows tightly packed.
    pub pixels: Vec<[u8; 4]>,
    /// The point of the picture that points.
    pub hotspot: (i32, i32),
}

/// Draw `shape` into opaque BGRA `pixels` of `size`, rows tightly packed,
/// with its hotspot at `at`. What falls outside is cut off.
pub(super) fn draw(pixels: &mut [u8], size: (u32, u32), shape: &PointerShape, at: (i32, i32)) {
    let (width, height) = (size.0 as usize, size.1 as usize);
    let left = i64::from(at.0) - i64::from(shape.hotspot.0);
    let top = i64::from(at.1) - i64::from(shape.hotspot.1);
    let (pixels, _) = pixels.as_chunks_mut::<4>();
    let inside = |start: i64, offset: usize, limit: usize| {
        usize::try_from(start + i64::try_from(offset).ok()?)
            .ok()
            .filter(|&at| at < limit)
    };
    if shape.width == 0 {
        return;
    }
    for (row, source) in shape
        .pixels
        .chunks_exact(shape.width)
        .take(shape.height)
        .enumerate()
    {
        let Some(y) = inside(top, row, height) else {
            continue;
        };
        for (column, source) in source.iter().enumerate() {
            let Some(x) = inside(left, column, width) else {
                continue;
            };
            if let Some(pixel) = pixels.get_mut(y * width + x) {
                blend(pixel, *source);
            }
        }
    }
}

/// Whether any pixel of `shape`, its hotspot at `at`, falls inside a
/// picture of `size`.
pub(super) fn touches(shape: &PointerShape, at: (i32, i32), size: (u32, u32)) -> bool {
    let overlaps = |at: i32, hotspot: i32, length: usize, limit: u32| {
        let start = i64::from(at) - i64::from(hotspot);
        let end = start.saturating_add(i64::try_from(length).unwrap_or(i64::MAX));
        length > 0 && end > 0 && start < i64::from(limit)
    };
    overlaps(at.0, shape.hotspot.0, shape.width, size.0)
        && overlaps(at.1, shape.hotspot.1, shape.height, size.1)
}

/// Premultiplied `source` over an opaque pixel.
fn blend(pixel: &mut [u8; 4], source: [u8; 4]) {
    let left = 255 - u32::from(source[3]);
    for channel in 0..3 {
        let under = (u32::from(pixel[channel]) * left + 127) / 255;
        let sum = under + u32::from(source[channel]);
        pixel[channel] = u8::try_from(sum).unwrap_or(u8::MAX);
    }
    pixel[3] = u8::MAX;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame() -> Vec<u8> {
        [100, 100, 100, 255].repeat(9)
    }

    fn at(frame: &[u8], x: usize, y: usize) -> [u8; 4] {
        frame.as_chunks::<4>().0[y * 3 + x]
    }

    #[test]
    fn a_pointer_is_blended_around_its_hotspot() {
        let shape = PointerShape {
            width: 2,
            height: 1,
            pixels: vec![[0, 0, 255, 255], [0, 100, 0, 128]],
            hotspot: (1, 0),
        };
        let mut pixels = frame();
        draw(&mut pixels, (3, 3), &shape, (1, 2));
        assert_eq!(at(&pixels, 0, 2), [0, 0, 255, 255]);
        assert_eq!(at(&pixels, 1, 2), [50, 150, 50, 255]);
        assert_eq!(at(&pixels, 2, 2), [100, 100, 100, 255]);
        assert_eq!(at(&pixels, 0, 1), [100, 100, 100, 255]);
    }

    #[test]
    fn what_falls_outside_is_cut_off() {
        let shape = PointerShape {
            width: 2,
            height: 2,
            pixels: vec![[9, 9, 9, 255]; 4],
            hotspot: (0, 0),
        };
        let mut pixels = frame();
        draw(&mut pixels, (3, 3), &shape, (-1, -1));
        draw(&mut pixels, (3, 3), &shape, (2, 2));
        draw(&mut pixels, (3, 3), &shape, (i32::MAX, i32::MIN));
        let drawn = pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| pixel[0] == 9)
            .count();
        assert_eq!(drawn, 2);
        assert_eq!(at(&pixels, 0, 0)[0], 9);
        assert_eq!(at(&pixels, 2, 2)[0], 9);
    }

    #[test]
    fn a_pointer_counts_only_where_it_shows() {
        let shape = PointerShape {
            width: 4,
            height: 4,
            pixels: vec![[0; 4]; 16],
            hotspot: (1, 1),
        };
        assert!(touches(&shape, (5, 5), (10, 10)));
        assert!(touches(&shape, (-2, 5), (10, 10)));
        assert!(!touches(&shape, (-3, 5), (10, 10)));
        assert!(touches(&shape, (10, 5), (10, 10)));
        assert!(!touches(&shape, (11, 5), (10, 10)));
        assert!(!touches(&shape, (5, 40), (10, 10)));
        assert!(!touches(&PointerShape::default(), (5, 5), (10, 10)));
    }
}
