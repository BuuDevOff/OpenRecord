//! How long a drag on the canvas takes to show (ADR-0029).
//!
//! Each pointer move of a drag is timed from the event to the first frame
//! the stage renders with it: once for the picture, the preview frame on
//! screen, and once for the outline drawn over it. A move is "in" a frame
//! when the scenes the frame was drawn from are at least at the revision
//! the move's edit made. Moves merged into one edit count each from their
//! own event. The stage logs the summary at debug level when the drag
//! ends: durations and counts only.

use std::time::{Duration, Instant};

/// How long a finished drag waits for frames before it is summed up with
/// moves still unshown.
pub const GIVE_UP_AFTER: Duration = Duration::from_secs(2);

/// The moves of one drag and how long each took to show.
#[derive(Debug, Default)]
pub struct DragLatency {
    /// Pointer moves whose edit is not made yet.
    moved: Vec<Instant>,
    /// Moves not in a rendered picture yet: the revision that holds them,
    /// and when they happened.
    picture: Vec<(u64, Instant)>,
    /// The same, for the outline.
    outline: Vec<(u64, Instant)>,
    picture_delays: Vec<Duration>,
    outline_delays: Vec<Duration>,
    /// When the drag ended.
    ended: Option<Instant>,
}

impl DragLatency {
    /// The pointer moved at `at`.
    pub fn moved(&mut self, at: Instant) {
        if self.ended.is_none() {
            self.moved.push(at);
        }
    }

    /// The moves so far are applied: the scenes are at `revision`.
    pub fn applied(&mut self, revision: u64) {
        for at in self.moved.drain(..) {
            self.picture.push((revision, at));
            self.outline.push((revision, at));
        }
    }

    /// The stage rendered at `at`, its outline from the scenes at
    /// `outline` and its picture, if any, from the scenes at `picture`.
    pub fn rendered(&mut self, outline: u64, picture: Option<u64>, at: Instant) {
        settle(&mut self.outline, &mut self.outline_delays, outline, at);
        if let Some(picture) = picture {
            settle(&mut self.picture, &mut self.picture_delays, picture, at);
        }
    }

    /// The drag ended at `at`; moves never applied are dropped.
    pub fn end(&mut self, at: Instant) {
        self.moved.clear();
        self.ended.get_or_insert(at);
    }

    /// Whether the drag ended, and every move showed or the wait is over.
    pub fn finished(&self, now: Instant) -> bool {
        self.ended.is_some_and(|ended| {
            (self.picture.is_empty() && self.outline.is_empty())
                || now.saturating_duration_since(ended) >= GIVE_UP_AFTER
        })
    }

    /// The delays of the picture, then of the outline.
    pub fn summary(&self) -> (Stats, Stats) {
        (
            Stats::of(&self.picture_delays, self.picture.len()),
            Stats::of(&self.outline_delays, self.outline.len()),
        )
    }
}

/// Move the entries of `waiting` that `revision` holds to `delays`.
fn settle(
    waiting: &mut Vec<(u64, Instant)>,
    delays: &mut Vec<Duration>,
    revision: u64,
    at: Instant,
) {
    waiting.retain(|(needed, moved)| {
        let shown = *needed <= revision;
        if shown {
            delays.push(at.saturating_duration_since(*moved));
        }
        !shown
    });
}

/// Delays of one kind, in milliseconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stats {
    /// Moves that showed.
    pub count: usize,
    /// Moves that never showed.
    pub unshown: usize,
    /// Median delay.
    pub median_ms: f64,
    /// 95th percentile, nearest rank.
    pub p95_ms: f64,
    /// Longest delay.
    pub max_ms: f64,
}

impl Stats {
    fn of(delays: &[Duration], unshown: usize) -> Self {
        let mut sorted: Vec<f64> = delays
            .iter()
            .map(|delay| delay.as_secs_f64() * 1000.0)
            .collect();
        sorted.sort_by(f64::total_cmp);
        let rank = |fraction: f64| -> f64 {
            if sorted.is_empty() {
                return 0.0;
            }
            // Nearest rank: the smallest value at or above `fraction` of
            // the values. Counts stay far below 2^52.
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                clippy::cast_precision_loss
            )]
            let index = ((fraction * sorted.len() as f64).ceil() as usize).max(1) - 1;
            sorted[index.min(sorted.len() - 1)]
        };
        Self {
            count: sorted.len(),
            unshown,
            median_ms: rank(0.5),
            p95_ms: rank(0.95),
            max_ms: sorted.last().copied().unwrap_or(0.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    #[test]
    fn a_move_counts_until_the_first_frame_that_holds_it() {
        let start = Instant::now();
        let mut latency = DragLatency::default();
        latency.moved(start);
        latency.moved(start + ms(4));
        latency.applied(7);
        latency.moved(start + ms(10));
        latency.applied(8);
        // The outline holds revision 8 at once; the picture is older.
        latency.rendered(8, Some(6), start + ms(16));
        latency.rendered(8, Some(7), start + ms(40));
        latency.end(start + ms(41));
        assert!(!latency.finished(start + ms(41)));
        latency.rendered(8, Some(9), start + ms(60));
        assert!(latency.finished(start + ms(60)));
        let (picture, outline) = latency.summary();
        assert_eq!((picture.count, picture.unshown), (3, 0));
        // 36, 40 and 50 ms.
        assert!((picture.median_ms - 40.0).abs() < 1e-6, "{picture:?}");
        assert!((picture.p95_ms - 50.0).abs() < 1e-6, "{picture:?}");
        assert!((picture.max_ms - 50.0).abs() < 1e-6, "{picture:?}");
        assert_eq!(outline.count, 3);
        assert!((outline.max_ms - 16.0).abs() < 1e-6, "{outline:?}");
    }

    #[test]
    fn a_drag_without_frames_gives_up_and_says_so() {
        let start = Instant::now();
        let mut latency = DragLatency::default();
        latency.moved(start);
        latency.applied(3);
        latency.rendered(3, None, start + ms(5));
        latency.end(start + ms(6));
        // Moves after the end are not counted.
        latency.moved(start + ms(7));
        latency.applied(4);
        assert!(!latency.finished(start + ms(100)));
        assert!(latency.finished(start + ms(6) + GIVE_UP_AFTER));
        let (picture, outline) = latency.summary();
        assert_eq!((picture.count, picture.unshown), (0, 1));
        assert!(picture.max_ms.abs() < 1e-9);
        assert_eq!((outline.count, outline.unshown), (1, 0));
    }
}
