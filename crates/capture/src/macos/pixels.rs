//! Pictures of Core Video in the CPU's memory, and their times.

use std::sync::Arc;

use objc2_core_media::{CMClock, CMTime, CMTimeFlags};
use objc2_core_video::{
    kCVPixelFormatType_32BGRA, kCVReturnSuccess, CVPixelBuffer, CVPixelBufferGetBaseAddress,
    CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight, CVPixelBufferGetPixelFormatType,
    CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress,
};
use openrecord_application::ports::capture::CaptureRegion;
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

const BYTES_PER_PIXEL: usize = 4;

/// Width and height of `buffer`.
pub(super) fn size_of(buffer: &CVPixelBuffer) -> (u32, u32) {
    let side = |value: usize| u32::try_from(value).unwrap_or(0);
    (
        side(CVPixelBufferGetWidth(buffer)),
        side(CVPixelBufferGetHeight(buffer)),
    )
}

/// A copy of `region` of a BGRA `buffer`, its rows tightly packed. `None`
/// for another format, a region outside the picture, or a buffer whose
/// memory cannot be read.
pub(super) fn copy(
    buffer: &CVPixelBuffer,
    region: CaptureRegion,
    pts: Timestamp,
) -> Option<VideoFrame> {
    if CVPixelBufferGetPixelFormatType(buffer) != kCVPixelFormatType_32BGRA {
        return None;
    }
    let region = region.validate(size_of(buffer)).ok()?;
    let flags = CVPixelBufferLockFlags::ReadOnly;
    // SAFETY: a live buffer, unlocked below with the same flags.
    if unsafe { CVPixelBufferLockBaseAddress(buffer, flags) } != kCVReturnSuccess {
        return None;
    }
    let base = CVPixelBufferGetBaseAddress(buffer)
        .cast::<u8>()
        .cast_const();
    let stride = CVPixelBufferGetBytesPerRow(buffer);
    let rows = CVPixelBufferGetHeight(buffer);
    let pixels = if base.is_null() {
        None
    } else {
        // SAFETY: a locked buffer that is not planar has `rows` rows of
        // `stride` bytes from its base address until it is unlocked.
        let bytes = unsafe { std::slice::from_raw_parts(base, stride * rows) };
        packed(bytes, stride, region)
    };
    // SAFETY: balances the lock above; the bytes are not used past here.
    unsafe { CVPixelBufferUnlockBaseAddress(buffer, flags) };
    Some(VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: region.width,
        height: region.height,
        stride: region.width.checked_mul(4)?,
        data: pixels?,
        color_space: ColorSpace::SRGB,
        pts,
    })
}

/// `region` of rows of `stride` bytes, without what pads them.
fn packed(bytes: &[u8], stride: usize, region: CaptureRegion) -> Option<Arc<[u8]>> {
    let side = |value: u32| usize::try_from(value).ok();
    let left = side(region.x)?.checked_mul(BYTES_PER_PIXEL)?;
    let row = side(region.width)?.checked_mul(BYTES_PER_PIXEL)?;
    let (top, rows) = (side(region.y)?, side(region.height)?);
    if row == 0 || left + row > stride || (top + rows).checked_mul(stride)? > bytes.len() {
        return None;
    }
    if left == 0 && row == stride {
        return Some(Arc::from(&bytes[top * stride..(top + rows) * stride]));
    }
    // Written in the memory the frame keeps: one copy, not two.
    let mut pixels: Arc<[u8]> = std::iter::repeat_n(0, row * rows).collect();
    let target = Arc::get_mut(&mut pixels)?;
    let source = bytes[top * stride..].chunks(stride);
    for (into, from) in target.chunks_exact_mut(row).zip(source) {
        into.copy_from_slice(&from[left..left + row]);
    }
    Some(pixels)
}

/// `time` in nanoseconds, `None` for one that is not a number.
pub(super) fn nanos(time: CMTime) -> Option<i64> {
    let CMTime {
        value,
        timescale,
        flags,
        ..
    } = time;
    let numeric = flags.contains(CMTimeFlags::Valid)
        && !flags.intersects(
            CMTimeFlags::PositiveInfinity | CMTimeFlags::NegativeInfinity | CMTimeFlags::Indefinite,
        );
    if !numeric || timescale <= 0 {
        return None;
    }
    let nanos = i128::from(value) * 1_000_000_000 / i128::from(timescale);
    i64::try_from(nanos).ok()
}

/// The time now on the clock macOS stamps captured frames with, which is
/// also the one the media clock counts (`mach_absolute_time`).
pub(super) fn host_nanos() -> Option<i64> {
    // SAFETY: no arguments; the clock is the system's and always there.
    nanos(unsafe { CMClock::host_time_clock().time() })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two rows of three pixels and a padding of four bytes; each byte is
    /// its place.
    fn rows() -> Vec<u8> {
        (0..32).collect()
    }

    #[test]
    fn rows_lose_their_padding() {
        let pixels = packed(&rows(), 16, CaptureRegion::whole(3, 2)).unwrap();
        let expected: Vec<u8> = (0..12).chain(16..28).collect();
        assert_eq!(&pixels[..], &expected[..]);
        // Nothing to take off.
        let pixels = packed(&rows(), 16, CaptureRegion::whole(4, 2)).unwrap();
        assert_eq!(&pixels[..], &rows()[..]);
    }

    #[test]
    fn only_the_region_is_copied() {
        let pixels = packed(&rows(), 16, CaptureRegion::new(1, 1, 1, 1)).unwrap();
        assert_eq!(&pixels[..], &[20, 21, 22, 23]);
        assert!(packed(&rows(), 16, CaptureRegion::new(3, 0, 2, 1)).is_none());
        assert!(packed(&rows(), 16, CaptureRegion::new(0, 1, 1, 2)).is_none());
        assert!(packed(&rows(), 16, CaptureRegion::new(0, 0, 0, 1)).is_none());
    }

    #[test]
    fn times_are_read_in_nanoseconds() {
        // SAFETY: plain values.
        let time = |value, timescale| unsafe { CMTime::new(value, timescale) };
        assert_eq!(nanos(time(3, 60)), Some(50_000_000));
        assert_eq!(nanos(time(7, 1_000_000_000)), Some(7));
        assert_eq!(nanos(time(1, 0)), None);
        let unknown = CMTime {
            flags: CMTimeFlags::Valid | CMTimeFlags::Indefinite,
            ..time(1, 60)
        };
        assert_eq!(nanos(unknown), None);
    }

    #[test]
    fn the_host_clock_goes_forward_with_the_media_clock() {
        use std::time::{Duration, Instant};
        let (before, started) = (host_nanos().unwrap(), Instant::now());
        std::thread::sleep(Duration::from_millis(20));
        let host = host_nanos().unwrap() - before;
        let elapsed = i64::try_from(started.elapsed().as_nanos()).unwrap();
        assert!((host - elapsed).abs() < 5_000_000, "{host} {elapsed}");
    }
}
