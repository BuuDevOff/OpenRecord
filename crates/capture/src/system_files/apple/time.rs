//! Times of Core Media in nanoseconds, and back.

use objc2_core_media::{kCMTimePositiveInfinity, CMTime, CMTimeFlags, CMTimeRange};

const SECOND: i32 = 1_000_000_000;

/// `time` in nanoseconds; `None` for one that is not a number.
pub(super) fn nanos(time: CMTime) -> Option<i64> {
    let (value, scale, flags) = (time.value, time.timescale, time.flags);
    let numbers = CMTimeFlags::Valid | CMTimeFlags::ImpliedValueFlagsMask;
    let scale = u32::try_from(scale).ok().filter(|&scale| scale > 0)?;
    (flags & numbers == CMTimeFlags::Valid).then(|| super::super::media::nanos(value, scale))
}

/// `ns` nanoseconds.
pub(super) fn from_nanos(ns: i64) -> CMTime {
    // SAFETY: a plain computation on numbers.
    unsafe { CMTime::new(ns, SECOND) }
}

/// From `ns` nanoseconds to the end.
pub(super) fn from_there(ns: i64) -> CMTimeRange {
    CMTimeRange {
        start: from_nanos(ns),
        // SAFETY: a constant of Core Media.
        duration: unsafe { kCMTimePositiveInfinity },
    }
}
