//! Where decoded samples go in a file's time (ADR-0333).
//!
//! The engine counts frames: the frame it asks for is the one due at the
//! instant of the picture beside it. What a decoder gives must therefore
//! be counted from the file's own timestamps, not only added up. A track
//! may start late, hold a gap, or give its samples a little more often
//! than its rate says; added up alone, the sound would then leave the
//! picture and never come back.

/// How far, in frames at 48 kHz, samples may be from their timestamp
/// before they are moved to it: 15 ms, under one picture at 60 fps. Below
/// that they follow the ones before without a cut, as timestamps are
/// rounded, to the millisecond in Matroska.
pub(super) const TOLERANCE: u64 = 720;

/// Longest silence written in one gap, in frames: ten minutes. A damaged
/// timestamp further ahead is not believed.
const LONGEST_GAP: u64 = 600 * 48_000;

/// What to do with a run of samples so that they are heard on time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Placed {
    /// Frames of silence before them.
    pub silence: u64,
    /// Frames of theirs to drop: they are already past.
    pub skip: u64,
}

/// Place `frames` frames stamped to start at frame `starts` when the next
/// frame to give is `next`: before 0 for what comes before the file's
/// start. `exact`: after a seek, they go where they are stamped, however
/// close.
pub(super) fn place(next: u64, starts: i64, frames: u64, exact: bool) -> Placed {
    let tolerance = if exact { 0 } else { TOLERANCE };
    let after = i128::from(starts) - i128::from(next);
    let late = u64::try_from(after).unwrap_or(0);
    let early = u64::try_from(-after).unwrap_or(0);
    if late > tolerance && (exact || late <= LONGEST_GAP) {
        Placed {
            silence: late,
            skip: 0,
        }
    } else if early > tolerance {
        Placed {
            silence: 0,
            skip: early.min(frames),
        }
    } else {
        Placed {
            silence: 0,
            skip: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AS_IS: Placed = Placed {
        silence: 0,
        skip: 0,
    };

    #[test]
    fn rounded_timestamps_leave_the_samples_as_they_are() {
        for off in [0, 1, 47, 720] {
            assert_eq!(place(96_000, 96_000 + off, 1_024, false), AS_IS);
            assert_eq!(place(96_000, 96_000 - off, 1_024, false), AS_IS);
        }
    }

    #[test]
    fn a_gap_is_silence_and_what_is_past_is_dropped() {
        let gap = place(96_000, 100_000, 1_024, false);
        assert_eq!((gap.silence, gap.skip), (4_000, 0));
        let past = place(96_000, 95_000, 1_024, false);
        assert_eq!((past.silence, past.skip), (0, 1_000));
        let all = place(96_000, 90_000, 1_024, false);
        assert_eq!((all.silence, all.skip), (0, 1_024));
        assert_eq!(place(0, i64::MAX, 1_024, false), AS_IS, "not believed");
    }

    #[test]
    fn after_a_seek_the_first_samples_go_where_they_are_stamped() {
        assert_eq!(place(1_000, 1_010, 1_024, true).silence, 10);
        assert_eq!(place(1_000, 990, 1_024, true).skip, 10);
        // Before the file's start: what the encoder added.
        assert_eq!(place(0, -1_024, 1_024, true).skip, 1_024);
        assert_eq!(place(0, -24, 1_024, true).skip, 24);
    }

    /// A track whose samples come one part in 3000 too often, as one
    /// recorded on a slow clock: 1.2 s in an hour, added up.
    #[test]
    fn an_hour_of_a_track_on_another_clock_stays_within_a_picture() {
        let (mut next, mut worst) = (0_u64, 0);
        for run in 0..168_750_u64 {
            let starts = run * 1_024 * 3_000 / 3_001;
            let stamped = i64::try_from(starts).unwrap();
            let placed = place(next, stamped, 1_024, false);
            next += placed.silence;
            let heard = next - placed.skip.min(next);
            worst = worst.max(heard.abs_diff(starts));
            next += 1_024 - placed.skip;
        }
        assert!(next > 48_000 * 3_595, "{next}: an hour of it");
        assert!(worst <= TOLERANCE, "{worst} frames away at most");
    }
}
