//! What a series of samples comes down to, in memory that does not grow
//! with it (ADR-0369): a session of twelve hours takes what one of a
//! minute takes.
//!
//! The smallest, the largest, the first and the last value, the mean and
//! the standard deviation are exact. A percentile comes from a histogram
//! whose bounds grow by [`STEP`], so it is within 2 % of the sample it
//! stands for. One too few samples could place is absent.

use std::time::Duration;

use openrecord_application::ports::performance_reports::{Spread, Trend};

use crate::metrics::enough_for;

/// Each bucket's upper bound over the one before it.
const STEP: f64 = 1.04;
/// The upper bound of the first bucket: smaller values are told by the
/// smallest value alone.
const FIRST: f64 = 0.01;
/// The last bucket ends near 10 million: percents, milliseconds, MiB and
/// kbit/s all fit.
const BUCKETS: usize = 530;
/// A line through fewer minutes than this says nothing of an hour.
const TREND_TIME: Duration = Duration::from_mins(20);
/// What fills up as a session begins is not a leak.
const SETTLING: Duration = Duration::from_mins(5);

/// The samples of one figure.
#[derive(Debug, Clone)]
pub struct Distribution {
    count: u64,
    mean: f64,
    /// The sum of the squared distances to the mean (Welford).
    squares: f64,
    min: f64,
    max: f64,
    first: f64,
    last: f64,
    buckets: Box<[u32; BUCKETS]>,
    line: Line,
}

/// The least-squares line through the samples, over hours.
#[derive(Debug, Clone, Copy, Default)]
struct Line {
    count: f64,
    time: f64,
    value: f64,
    time_squares: f64,
    products: f64,
    from: Option<Duration>,
    to: Duration,
}

impl Line {
    fn add(&mut self, value: f64, at: Duration) {
        if at < SETTLING {
            return;
        }
        self.from.get_or_insert(at);
        self.to = at;
        let hours = at.as_secs_f64() / 3600.0;
        self.count += 1.0;
        let (off_time, off_value) = (hours - self.time, value - self.value);
        self.time += off_time / self.count;
        self.value += off_value / self.count;
        self.time_squares += off_time * (hours - self.time);
        self.products += off_time * (value - self.value);
    }

    fn slope(&self) -> Option<f64> {
        let from = self.from?;
        (self.to.saturating_sub(from) >= TREND_TIME && self.time_squares > 0.0)
            .then(|| self.products / self.time_squares)
    }
}

impl Distribution {
    /// A series that begins with `value`, read `at` that time into the
    /// session.
    #[must_use]
    pub fn new(value: f64, at: Duration) -> Self {
        let mut new = Self {
            count: 0,
            mean: 0.0,
            squares: 0.0,
            min: value,
            max: value,
            first: value,
            last: value,
            buckets: Box::new([0; BUCKETS]),
            line: Line::default(),
        };
        new.add(value, at);
        new
    }

    /// Add `value`, read `at` that time into the session. Allocates
    /// nothing.
    #[allow(clippy::cast_precision_loss)]
    pub fn add(&mut self, value: f64, at: Duration) {
        self.count += 1;
        let off = value - self.mean;
        self.mean += off / self.count as f64;
        self.squares += off * (value - self.mean);
        self.min = self.min.min(value);
        self.max = self.max.max(value);
        self.last = value;
        let bucket = &mut self.buckets[bucket(value)];
        *bucket = bucket.saturating_add(1);
        self.line.add(value, at);
    }

    /// What the samples come down to.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn spread(&self) -> Spread {
        Spread {
            samples: self.count,
            min: Some(self.min),
            average: Some(self.mean),
            p50: self.percentile(500),
            p90: self.percentile(900),
            p95: self.percentile(950),
            p99: self.percentile(990),
            p999: self.percentile(999),
            max: Some(self.max),
            deviation: Some((self.squares / self.count as f64).max(0.0).sqrt()),
        }
    }

    /// How the figure moved from the first sample to the last.
    #[must_use]
    pub fn trend(&self) -> Trend {
        Trend {
            first: self.first,
            last: self.last,
            per_hour: self.line.slope(),
        }
    }

    /// The nearest-rank percentile, in thousandths; `None` when the
    /// samples are too few for one of them to stand above it.
    fn percentile(&self, thousandths: u64) -> Option<f64> {
        if !enough_for(self.count, thousandths) {
            return None;
        }
        let rank = (self.count * thousandths).div_ceil(1000);
        let mut seen = 0;
        let at = self.buckets.iter().position(|held| {
            seen += u64::from(*held);
            seen >= rank
        })?;
        // The middle of the bucket, and never beyond what was read.
        let exponent = i32::try_from(at).ok()?;
        let middle = FIRST * STEP.powi(exponent) / STEP.sqrt();
        Some(middle.clamp(self.min, self.max))
    }
}

/// The bucket of `value`: the first whose upper bound is not below it.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn bucket(value: f64) -> usize {
    if value <= FIRST {
        return 0;
    }
    let steps = ((value / FIRST).ln() / STEP.ln()).ceil();
    (steps as usize).min(BUCKETS - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: Duration = Duration::from_secs(5);

    fn of(values: impl IntoIterator<Item = f64>) -> Distribution {
        let mut values = values.into_iter();
        let mut read = Distribution::new(values.next().expect("a value"), Duration::ZERO);
        for (n, value) in values.enumerate() {
            read.add(value, SAMPLE * (u32::try_from(n).expect("few") + 1));
        }
        read
    }

    #[track_caller]
    fn near(found: Option<f64>, wanted: f64) {
        let found = found.expect("a percentile");
        assert!(
            (found - wanted).abs() <= wanted * 0.021,
            "{found} is not near {wanted}"
        );
    }

    #[test]
    fn the_percentiles_are_within_two_percent_of_the_samples() {
        let spread = of((1..=2000).map(|n| f64::from(n) / 10.0)).spread();
        assert_eq!(spread.samples, 2000);
        let is = |found: Option<f64>, wanted: f64, by: f64| {
            assert!((found.unwrap() - wanted).abs() < by, "{found:?} {wanted}");
        };
        is(spread.average, 100.05, 1e-6);
        is(spread.min, 0.1, 1e-9);
        is(spread.max, 200.0, 1e-9);
        is(spread.deviation, 57.735, 0.01);
        near(spread.p50, 100.0);
        near(spread.p90, 180.0);
        near(spread.p95, 190.0);
        near(spread.p99, 198.0);
        near(spread.p999, 199.8);
    }

    #[test]
    fn a_percentile_too_few_samples_could_place_is_absent() {
        let few = of([2.0, 4.0, 3.0]).spread();
        assert!(few.p50.is_some());
        assert_eq!(
            (few.p90, few.p95, few.p99, few.p999),
            (None, None, None, None)
        );
        let twenty = of((1..=20).map(f64::from)).spread();
        assert!(twenty.p95.is_some());
        assert_eq!(twenty.p99, None);
        assert!(of((1..=100).map(f64::from)).spread().p99.is_some());
    }

    #[test]
    fn zeros_and_huge_values_stay_within_what_was_read() {
        let zeros = of([0.0; 40]).spread();
        assert_eq!((zeros.p50, zeros.p95), (Some(0.0), Some(0.0)));
        assert!(zeros.deviation.unwrap().abs() < 1e-9);
        let huge = of([1e12; 40]).spread();
        assert_eq!(huge.p50, Some(1e12));
    }

    #[test]
    fn a_leak_shows_per_hour_once_long_enough_and_settled() {
        // 60 MiB in the first five minutes, then 12 MiB an hour.
        let grows = |minutes: u32| {
            of((0..minutes * 12).map(|n| {
                let at = f64::from(n) * 5.0;
                200.0 + at.min(300.0) / 5.0 + (at - 300.0).max(0.0) * 12.0 / 3600.0
            }))
            .trend()
        };
        assert_eq!(grows(24).per_hour, None);
        let long = grows(120);
        assert!((long.per_hour.expect("two hours") - 12.0).abs() < 0.01);
        assert!((long.first - 200.0).abs() < 1e-9);
        assert!(long.last > 282.0);
    }
}
