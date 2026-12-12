//! Aligning audio samples with video timestamps (ADR-0020).
//!
//! Audio and video share the media clock but count it in different
//! units: an engine block's pts counts samples of the 48 kHz grid, a
//! canvas frame's pts counts ticks of the canvas frame rate (ADR-0012).
//! A video timestamp rarely falls on a sample boundary (frame 1 at
//! 30000/1001 fps starts 1601.6 samples in), so cutting audio "at" a
//! video frame needs a rounding rule. These helpers convert exactly with
//! 128-bit integers and name the rule; [`Timestamp::rescale`], which
//! rounds to the nearest tick, is not used for cuts.
//!
//! Because the engine stamps every block with the capture time of its
//! first sample (drift-corrected, see [`super::controller`]), the audio
//! sample [`sample_containing`] a video frame's pts was captured at the
//! same media time as that frame, to within the controller's residual.

use openrecord_media_core::{MediaError, Timestamp};

use crate::config::{BLOCK_FRAMES, SAMPLE_RATE};

/// Where a sample falls in the block stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockPosition {
    /// Pts of the block that holds the sample (48 kHz grid).
    pub block_pts: i64,
    /// Index of the sample inside that block, `0..480`.
    pub offset: usize,
}

fn scaled(ts: Timestamp) -> Result<(i128, i128), MediaError> {
    if ts.time_base_hz == 0 {
        return Err(MediaError::InvalidTimeBase);
    }
    Ok((
        i128::from(ts.ticks) * i128::from(SAMPLE_RATE),
        i128::from(ts.time_base_hz),
    ))
}

fn narrow(samples: i128) -> Result<i64, MediaError> {
    i64::try_from(samples).map_err(|_| MediaError::TimeBaseOverflow)
}

/// Index of the 48 kHz sample whose interval `[n, n + 1) / 48000 s`
/// contains `ts` (floor).
pub fn sample_containing(ts: Timestamp) -> Result<i64, MediaError> {
    let (numerator, denominator) = scaled(ts)?;
    narrow(numerator.div_euclid(denominator))
}

/// Index of the first 48 kHz sample that starts at or after `ts`
/// (ceiling): where audio starts when it must not begin before a video
/// frame.
pub fn first_sample_at_or_after(ts: Timestamp) -> Result<i64, MediaError> {
    let (numerator, denominator) = scaled(ts)?;
    let floor = numerator.div_euclid(denominator);
    let ceiling = if numerator.rem_euclid(denominator) == 0 {
        floor
    } else {
        floor + 1
    };
    narrow(ceiling)
}

/// The block holding `sample`, on the grid whose blocks start at
/// `grid_origin + 480·k`.
#[must_use]
pub fn locate(sample: i64, grid_origin: i64) -> BlockPosition {
    let block = i64::try_from(BLOCK_FRAMES).unwrap_or(i64::MAX);
    let offset = (sample - grid_origin).rem_euclid(block);
    BlockPosition {
        block_pts: sample - offset,
        // `rem_euclid` of a positive divisor is in `0..480`.
        offset: usize::try_from(offset).unwrap_or(0),
    }
}

/// The media time at which `sample` starts, in the 1/48000 time base.
#[must_use]
pub fn sample_timestamp(sample: i64) -> Timestamp {
    Timestamp::new(sample, SAMPLE_RATE)
}

#[cfg(test)]
mod tests {
    use openrecord_media_core::FrameRate;

    use super::*;

    #[test]
    fn integer_rates_fall_on_sample_boundaries() {
        for (rate, samples_per_frame) in [(FrameRate::FPS_30, 1600), (FrameRate::FPS_60, 800)] {
            for frame in [0, 1, 7, 108_000] {
                let pts = rate.pts(frame);
                let expected = frame * samples_per_frame;
                assert_eq!(sample_containing(pts).unwrap(), expected);
                assert_eq!(first_sample_at_or_after(pts).unwrap(), expected);
            }
        }
        // 24000/1001: 1001/24000 s is exactly 2002 samples.
        assert_eq!(sample_containing(FrameRate::FILM.pts(1)).unwrap(), 2002);
    }

    #[test]
    fn fractional_frame_starts_are_rounded_by_the_named_rule() {
        let ntsc = FrameRate {
            num: 30_000,
            den: 1_001,
        };
        // 1001/30000 s × 48000 = 1601.6 samples.
        assert_eq!(sample_containing(ntsc.pts(1)).unwrap(), 1601);
        assert_eq!(first_sample_at_or_after(ntsc.pts(1)).unwrap(), 1602);
        // Five frames are exactly 8008 samples.
        assert_eq!(sample_containing(ntsc.pts(5)).unwrap(), 8008);
        assert_eq!(first_sample_at_or_after(ntsc.pts(5)).unwrap(), 8008);
        // Negative times round towards negative infinity, and up.
        let before = Timestamp::from_nanos(-1);
        assert_eq!(sample_containing(before).unwrap(), -1);
        assert_eq!(first_sample_at_or_after(before).unwrap(), 0);
    }

    #[test]
    fn the_first_sample_never_starts_before_the_frame() {
        let ntsc = FrameRate {
            num: 30_000,
            den: 1_001,
        };
        for frame in 0..200 {
            let pts = ntsc.pts(frame);
            let sample = first_sample_at_or_after(pts).unwrap();
            let start = i128::from(sample) * i128::from(ntsc.num);
            let frame_start = i128::from(pts.ticks) * i128::from(SAMPLE_RATE);
            // sample / 48000 >= ticks / 30000, by less than one sample.
            assert!(start >= frame_start);
            assert!(start - frame_start < i128::from(ntsc.num));
        }
    }

    #[test]
    fn samples_are_located_in_their_block() {
        let at = |sample| locate(sample, 100);
        assert_eq!(
            at(100),
            BlockPosition {
                block_pts: 100,
                offset: 0
            }
        );
        assert_eq!(
            at(579),
            BlockPosition {
                block_pts: 100,
                offset: 479
            }
        );
        assert_eq!(
            at(580),
            BlockPosition {
                block_pts: 580,
                offset: 0
            }
        );
        assert_eq!(
            at(99),
            BlockPosition {
                block_pts: -380,
                offset: 479
            }
        );
        assert_eq!(sample_timestamp(48_000).as_nanos().unwrap(), 1_000_000_000);
    }

    #[test]
    fn bad_time_bases_and_overflows_are_errors() {
        assert_eq!(
            sample_containing(Timestamp::new(1, 0)),
            Err(MediaError::InvalidTimeBase)
        );
        assert_eq!(
            first_sample_at_or_after(Timestamp::new(i64::MAX, 1)),
            Err(MediaError::TimeBaseOverflow)
        );
    }
}
