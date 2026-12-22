//! Summary statistics of the benchmark harness (ADR-0221): the
//! percentiles, mean and variance of a set of measurements, the frame
//! times of a stage inside a measured window, and a byte rate
//! (ADR-0281).

use std::time::{Duration, Instant};

/// What [`summarize`] reports about a set of values.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Summary {
    /// Finite values summarized.
    pub count: usize,
    /// The smallest value.
    pub min: f64,
    /// The largest value.
    pub max: f64,
    /// Arithmetic mean.
    pub mean: f64,
    /// Sample variance (divided by `count - 1`); 0 for a single value.
    pub variance: f64,
    /// Square root of the variance.
    pub std_dev: f64,
    /// Median, by nearest rank.
    pub p50: f64,
    /// 95th percentile, by nearest rank.
    pub p95: f64,
    /// 99th percentile, by nearest rank.
    pub p99: f64,
}

/// Summarize the finite values of `values` (NaN and infinities are left
/// out); `None` when none is left.
///
/// Percentiles use the nearest-rank rule: the value of rank
/// `ceil(p / 100 × n)` in ascending order, always one of the values.
#[must_use]
pub fn summarize(values: &[f64]) -> Option<Summary> {
    let mut sorted: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();
    if sorted.is_empty() {
        return None;
    }
    sorted.sort_by(f64::total_cmp);
    #[allow(clippy::cast_precision_loss)] // sample counts are far below 2^52
    let count = sorted.len() as f64;
    let mean = sorted.iter().sum::<f64>() / count;
    let variance = if sorted.len() < 2 {
        0.0
    } else {
        sorted
            .iter()
            .map(|value| (value - mean) * (value - mean))
            .sum::<f64>()
            / (count - 1.0)
    };
    Some(Summary {
        count: sorted.len(),
        min: sorted[0],
        max: sorted[sorted.len() - 1],
        mean,
        variance,
        std_dev: variance.sqrt(),
        p50: nearest_rank(&sorted, 50.0),
        p95: nearest_rank(&sorted, 95.0),
        p99: nearest_rank(&sorted, 99.0),
    })
}

/// The `percent` percentile of ascending, non-empty `sorted`, by nearest
/// rank.
fn nearest_rank(sorted: &[f64], percent: f64) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    let count = sorted.len() as f64;
    let rank = (percent / 100.0 * count).ceil();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // 1 ≤ rank ≤ count
    let index = (rank.max(1.0) as usize).min(sorted.len()) - 1;
    sorted[index]
}

/// The frames a stage handled inside a measured window: how long each
/// took and the time between the starts of consecutive frames, both in
/// milliseconds and exact (not bucketed).
#[derive(Debug, Clone)]
pub struct FrameTimes {
    from: Instant,
    to: Instant,
    took_ms: Vec<f64>,
    intervals_ms: Vec<f64>,
    previous: Option<Instant>,
}

impl FrameTimes {
    /// Count the frames that start in `[from, to)`.
    #[must_use]
    pub fn new(from: Instant, to: Instant) -> Self {
        Self {
            from,
            to,
            took_ms: Vec::new(),
            intervals_ms: Vec::new(),
            previous: None,
        }
    }

    /// A frame started at `at` and took `took`. Frames outside the
    /// window are left out; an interval is counted only between two
    /// frames inside it.
    pub fn record(&mut self, at: Instant, took: Duration) {
        if at < self.from || at >= self.to {
            return;
        }
        self.took_ms.push(took.as_secs_f64() * 1e3);
        if let Some(previous) = self.previous {
            self.intervals_ms
                .push(at.saturating_duration_since(previous).as_secs_f64() * 1e3);
        }
        self.previous = Some(at);
    }

    /// Frames counted.
    #[must_use]
    pub fn frames(&self) -> usize {
        self.took_ms.len()
    }

    /// How long each frame took.
    #[must_use]
    pub fn took(&self) -> Option<Summary> {
        summarize(&self.took_ms)
    }

    /// Time between the starts of consecutive frames.
    #[must_use]
    pub fn intervals(&self) -> Option<Summary> {
        summarize(&self.intervals_ms)
    }

    /// Frames a second over the window, `None` for an empty window.
    #[must_use]
    pub fn per_second(&self) -> Option<f64> {
        let seconds = self.to.saturating_duration_since(self.from).as_secs_f64();
        #[allow(clippy::cast_precision_loss)] // frame counts are far below 2^52
        (seconds > 0.0).then(|| self.took_ms.len() as f64 / seconds)
    }
}

/// Kilobits a second for `bytes` over `seconds`; `None` when no time
/// passed.
#[must_use]
pub fn kbps(bytes: u64, seconds: f64) -> Option<f64> {
    #[allow(clippy::cast_precision_loss)] // byte counts of a run are far below 2^52
    (seconds > 0.0).then(|| bytes as f64 * 8.0 / seconds / 1e3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_to_a_hundred() {
        let values: Vec<f64> = (1..=100).rev().map(f64::from).collect();
        let summary = summarize(&values).unwrap();
        assert_eq!(summary.count, 100);
        assert_eq!((summary.min, summary.max), (1.0, 100.0));
        assert_eq!(summary.mean, 50.5);
        // Sample variance of 1..=n is n (n + 1) / 12.
        assert!((summary.variance - 100.0 * 101.0 / 12.0).abs() < 1e-9);
        assert_eq!((summary.p50, summary.p95, summary.p99), (50.0, 95.0, 99.0));
    }

    #[test]
    fn nearest_rank_on_few_values() {
        // Ranks: ceil(0.5 × 5) = 3, ceil(0.95 × 5) = 5.
        let summary = summarize(&[3.0, 1.0, 4.0, 1.0, 5.0]).unwrap();
        assert_eq!((summary.p50, summary.p95, summary.p99), (3.0, 5.0, 5.0));
        assert_eq!(summary.mean, 2.8);
        // Deviations -1.8 -1.8 0.2 1.2 2.2: squares sum to 12.8, over 4.
        assert!((summary.variance - 3.2).abs() < 1e-12);
        assert!((summary.std_dev - 3.2_f64.sqrt()).abs() < 1e-12);
    }

    #[test]
    fn one_value_and_no_values() {
        let one = summarize(&[7.5]).unwrap();
        assert_eq!(
            (one.min, one.p50, one.p99, one.variance),
            (7.5, 7.5, 7.5, 0.0)
        );
        assert_eq!(summarize(&[]), None);
        assert_eq!(summarize(&[f64::NAN, f64::INFINITY]), None);
        assert_eq!(summarize(&[f64::NAN, 2.0]).unwrap().count, 1);
    }

    #[test]
    fn frame_times_inside_the_window_only() {
        let from = Instant::now();
        let ms = Duration::from_millis;
        let mut times = FrameTimes::new(from + ms(100), from + ms(300));
        times.record(from, ms(50)); // before the window
        times.record(from + ms(100), ms(4));
        times.record(from + ms(120), ms(6));
        times.record(from + ms(170), ms(8));
        times.record(from + ms(300), ms(9)); // at its end: outside
        assert_eq!(times.frames(), 3);
        let took = times.took().unwrap();
        assert_eq!((took.min, took.p50, took.max), (4.0, 6.0, 8.0));
        let intervals = times.intervals().unwrap();
        assert_eq!(intervals.count, 2);
        assert!((intervals.min - 20.0).abs() < 1e-9);
        assert!((intervals.max - 50.0).abs() < 1e-9);
        assert!((times.per_second().unwrap() - 15.0).abs() < 1e-9);
    }

    #[test]
    fn an_empty_window_has_no_figures() {
        let at = Instant::now();
        let times = FrameTimes::new(at, at);
        assert_eq!(
            (times.frames(), times.took(), times.intervals()),
            (0, None, None)
        );
        assert_eq!(times.per_second(), None);
    }

    #[test]
    fn kilobits_a_second() {
        assert_eq!(kbps(125_000, 1.0), Some(1000.0));
        assert_eq!(kbps(250_000, 4.0), Some(500.0));
        assert_eq!(kbps(1, 0.0), None);
    }
}
