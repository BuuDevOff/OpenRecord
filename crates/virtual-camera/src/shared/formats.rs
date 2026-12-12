//! The media types the camera advertises, and frame size arithmetic.
//!
//! The table is static because the Windows Camera Frame Server enumerates
//! the source's media types before Open Record runs. Frames in the ring
//! are tightly packed: the stride equals the row size.

/// Pixel layouts the camera produces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Fourcc {
    /// 4:2:0, a Y plane followed by one interleaved Cb/Cr plane.
    Nv12,
    /// 4:2:2 packed as Y0 Cb Y1 Cr. Linux calls it YUYV. Microsoft
    /// recommends it for applications that predate NV12 support.
    Yuy2,
}

impl Fourcc {
    /// The little-endian FOURCC code (`MAKEFOURCC`).
    #[must_use]
    pub const fn code(self) -> u32 {
        match self {
            Self::Nv12 => u32::from_le_bytes(*b"NV12"),
            Self::Yuy2 => u32::from_le_bytes(*b"YUY2"),
        }
    }

    /// The layout whose code is `code`.
    #[must_use]
    pub fn from_code(code: u32) -> Option<Self> {
        [Self::Nv12, Self::Yuy2]
            .into_iter()
            .find(|fourcc| fourcc.code() == code)
    }
}

/// One media type: size, layout and frame rate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MediaFormat {
    /// Width in pixels, even.
    pub width: u32,
    /// Height in pixels, even.
    pub height: u32,
    /// Pixel layout.
    pub fourcc: Fourcc,
    /// Frame rate numerator.
    pub fps_num: u32,
    /// Frame rate denominator.
    pub fps_den: u32,
}

/// 100 ns units per second, the Media Foundation time unit.
pub const UNITS_PER_SECOND: u64 = 10_000_000;

impl MediaFormat {
    /// A media type.
    #[must_use]
    pub const fn new(width: u32, height: u32, fourcc: Fourcc, fps_num: u32, fps_den: u32) -> Self {
        Self {
            width,
            height,
            fourcc,
            fps_num,
            fps_den,
        }
    }

    /// Bytes per row of the first plane, or `None` for an invalid size.
    #[must_use]
    pub fn stride(&self) -> Option<u32> {
        if self.width == 0
            || self.height == 0
            || !self.width.is_multiple_of(2)
            || !self.height.is_multiple_of(2)
        {
            return None;
        }
        match self.fourcc {
            Fourcc::Nv12 => Some(self.width),
            Fourcc::Yuy2 => self.width.checked_mul(2),
        }
    }

    /// Size of one tightly packed frame in bytes.
    #[must_use]
    pub fn frame_len(&self) -> Option<usize> {
        let stride = usize::try_from(self.stride()?).ok()?;
        let height = usize::try_from(self.height).ok()?;
        let plane = stride.checked_mul(height)?;
        match self.fourcc {
            // The chroma plane has half the rows of the luma plane.
            Fourcc::Nv12 => plane.checked_add(plane.checked_div(2)?),
            Fourcc::Yuy2 => Some(plane),
        }
    }

    /// Duration of one frame in 100 ns units, rounded down.
    #[must_use]
    pub fn frame_interval(&self) -> Option<u64> {
        if self.fps_num == 0 || self.fps_den == 0 {
            return None;
        }
        UNITS_PER_SECOND
            .checked_mul(u64::from(self.fps_den))?
            .checked_div(u64::from(self.fps_num))
    }
}

/// The default media type: 1920x1080 NV12 at 30 fps.
pub const DEFAULT_FORMAT: MediaFormat = MediaFormat::new(1920, 1080, Fourcc::Nv12, 30, 1);

/// Every media type the camera advertises, default first.
pub const MEDIA_FORMATS: [MediaFormat; 12] = [
    DEFAULT_FORMAT,
    MediaFormat::new(1280, 720, Fourcc::Nv12, 30, 1),
    MediaFormat::new(960, 540, Fourcc::Nv12, 30, 1),
    MediaFormat::new(640, 360, Fourcc::Nv12, 30, 1),
    MediaFormat::new(1920, 1080, Fourcc::Yuy2, 30, 1),
    MediaFormat::new(1280, 720, Fourcc::Yuy2, 30, 1),
    MediaFormat::new(960, 540, Fourcc::Yuy2, 30, 1),
    MediaFormat::new(640, 360, Fourcc::Yuy2, 30, 1),
    MediaFormat::new(1920, 1080, Fourcc::Nv12, 60, 1),
    MediaFormat::new(1280, 720, Fourcc::Nv12, 60, 1),
    MediaFormat::new(1920, 1080, Fourcc::Yuy2, 60, 1),
    MediaFormat::new(1280, 720, Fourcc::Yuy2, 60, 1),
];

/// Largest frame of [`MEDIA_FORMATS`]: 1920x1080 YUY2.
pub const MAX_FRAME_BYTES: usize = 1920 * 1080 * 2;

/// The entry of `table` equal to `format`, if any.
#[must_use]
pub fn find(table: &[MediaFormat], format: &MediaFormat) -> Option<MediaFormat> {
    table.iter().copied().find(|entry| entry == format)
}

/// Copy `rows` rows of `row_bytes` bytes between buffers with their own
/// strides. Returns `false`, copying nothing, when either buffer is too
/// short or a stride is smaller than a row.
#[must_use]
pub fn copy_rows(
    src: &[u8],
    src_stride: usize,
    dst: &mut [u8],
    dst_stride: usize,
    row_bytes: usize,
    rows: usize,
) -> bool {
    if rows == 0 || row_bytes == 0 {
        return true;
    }
    let needed = |stride: usize| {
        stride
            .checked_mul(rows.checked_sub(1)?)?
            .checked_add(row_bytes)
    };
    let fits = src_stride >= row_bytes
        && dst_stride >= row_bytes
        && needed(src_stride).is_some_and(|n| n <= src.len())
        && needed(dst_stride).is_some_and(|n| n <= dst.len());
    if !fits {
        return false;
    }
    for (from, to) in src
        .chunks(src_stride)
        .zip(dst.chunks_mut(dst_stride))
        .take(rows)
    {
        if let (Some(from), Some(to)) = (from.get(..row_bytes), to.get_mut(..row_bytes)) {
            to.copy_from_slice(from);
        }
    }
    true
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn fourcc_codes_match_makefourcc() {
        assert_eq!(Fourcc::Nv12.code(), 0x3231_564E);
        assert_eq!(Fourcc::Yuy2.code(), 0x3259_5559);
        assert_eq!(Fourcc::from_code(0x3259_5559), Some(Fourcc::Yuy2));
        assert_eq!(Fourcc::from_code(0), None);
    }

    #[test]
    fn the_table_has_twelve_valid_unique_types_with_the_default_first() {
        assert_eq!(MEDIA_FORMATS[0], DEFAULT_FORMAT);
        for (i, format) in MEDIA_FORMATS.iter().enumerate() {
            assert!(format.frame_len().unwrap() <= MAX_FRAME_BYTES);
            assert!(format.frame_interval().is_some());
            assert!(!MEDIA_FORMATS[..i].contains(format), "{format:?}");
        }
        let largest = MEDIA_FORMATS
            .iter()
            .filter_map(MediaFormat::frame_len)
            .max();
        assert_eq!(largest, Some(MAX_FRAME_BYTES));
    }

    #[test]
    fn sizes_and_intervals() {
        let nv12 = MediaFormat::new(1280, 720, Fourcc::Nv12, 30, 1);
        assert_eq!(nv12.stride(), Some(1280));
        assert_eq!(nv12.frame_len(), Some(1280 * 720 * 3 / 2));
        assert_eq!(nv12.frame_interval(), Some(333_333));
        let yuy2 = MediaFormat::new(640, 360, Fourcc::Yuy2, 60, 1);
        assert_eq!(yuy2.stride(), Some(1280));
        assert_eq!(yuy2.frame_len(), Some(640 * 360 * 2));
        assert_eq!(yuy2.frame_interval(), Some(166_666));
        assert_eq!(
            MediaFormat::new(641, 360, Fourcc::Nv12, 30, 1).frame_len(),
            None
        );
        assert_eq!(
            MediaFormat::new(640, 0, Fourcc::Yuy2, 30, 1).frame_len(),
            None
        );
        assert_eq!(
            MediaFormat::new(640, 360, Fourcc::Nv12, 0, 1).frame_interval(),
            None
        );
    }

    #[test]
    fn find_only_returns_table_entries() {
        let wanted = MediaFormat::new(960, 540, Fourcc::Yuy2, 30, 1);
        assert_eq!(find(&MEDIA_FORMATS, &wanted), Some(wanted));
        let odd = MediaFormat::new(960, 540, Fourcc::Yuy2, 25, 1);
        assert_eq!(find(&MEDIA_FORMATS, &odd), None);
    }

    #[test]
    fn copy_rows_honours_both_strides_and_rejects_short_buffers() {
        let src: Vec<u8> = (0..12).collect();
        let mut dst = vec![0u8; 10];
        assert!(copy_rows(&src, 4, &mut dst, 5, 3, 2));
        assert_eq!(dst, [0, 1, 2, 0, 0, 4, 5, 6, 0, 0]);
        assert!(!copy_rows(&src, 4, &mut dst, 5, 3, 3));
        assert!(!copy_rows(&src, 2, &mut dst, 5, 3, 1));
    }
}
