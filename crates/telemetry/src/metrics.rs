//! Bounded, lock-free metric primitives.
//!
//! Every type here has a fixed size: recording a sample never allocates
//! and never takes a lock. [`Counter`] and [`Histogram`] may be shared
//! between threads; [`TotalDelta`] and [`RollingRate`] belong to the one
//! thread that samples a source (wrap them when they are shared).
//!
//! None of these types holds a name, an identifier or a label: only
//! numbers.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use openrecord_application::ports::performance_reports::Spread;
use openrecord_application::services::encode_loop::{
    LatencyHistogram, RecentLatencies, LATENCY_BUCKETS_MICROS, RECENT_LATENCIES,
};

/// Buckets of a [`Histogram`]: one per bound of
/// [`LATENCY_BUCKETS_MICROS`], then one for everything slower. The same
/// buckets as the encode loop's [`LatencyHistogram`], so one merges into
/// the other exactly.
pub const BUCKETS: usize = LATENCY_BUCKETS_MICROS.len() + 1;

fn saturating_add(cell: &AtomicU64, amount: u64, order: Ordering) {
    cell.update(order, Ordering::Relaxed, |value| {
        value.saturating_add(amount)
    });
}

/// A monotonic count, shared between threads.
#[derive(Debug, Default)]
pub struct Counter(AtomicU64);

impl Counter {
    /// A counter at zero.
    #[must_use]
    pub const fn new() -> Self {
        Self(AtomicU64::new(0))
    }

    /// Add `amount`, saturating at `u64::MAX`.
    pub fn add(&self, amount: u64) {
        if amount > 0 {
            saturating_add(&self.0, amount, Ordering::Relaxed);
        }
    }

    /// The count so far.
    #[must_use]
    pub fn get(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

/// p50, p95, p99, mean and maximum of a [`Histogram`].
///
/// Quantiles are those of the last [`RECENT_LATENCIES`] samples, to the
/// microsecond (ADR-0445): what the video does now, as measured. Count,
/// mean and maximum are those of every sample.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LatencySummary {
    /// Samples recorded.
    pub count: u64,
    /// Mean of the samples; `None` without samples.
    pub mean: Option<Duration>,
    /// Median.
    pub p50: Option<Duration>,
    /// 95th percentile.
    pub p95: Option<Duration>,
    /// 99th percentile.
    pub p99: Option<Duration>,
    /// The largest sample.
    pub max: Option<Duration>,
}

/// A histogram of durations in fixed buckets, shared between threads.
///
/// [`Self::record`] is five atomic updates and a compare loop on the sum; it never allocates or locks. A summary taken while another
/// thread records may count a sample in the sum and not yet in its
/// bucket: its mean is then a little high for that one read.
#[derive(Debug)]
pub struct Histogram {
    counts: [AtomicU64; BUCKETS],
    total_nanos: AtomicU64,
    max_nanos: AtomicU64,
    /// The last samples in microseconds, a ring, and how many were written.
    recent: [AtomicU32; RECENT_LATENCIES],
    written: AtomicU64,
}

impl Default for Histogram {
    fn default() -> Self {
        Self::new()
    }
}

fn nanos(duration: Duration) -> u64 {
    u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX)
}

fn bucket_of(duration: Duration) -> usize {
    let micros = u64::try_from(duration.as_micros()).unwrap_or(u64::MAX);
    LATENCY_BUCKETS_MICROS.partition_point(|bound| *bound < micros)
}

impl Histogram {
    /// An empty histogram.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            counts: [const { AtomicU64::new(0) }; BUCKETS],
            total_nanos: AtomicU64::new(0),
            max_nanos: AtomicU64::new(0),
            recent: [const { AtomicU32::new(0) }; RECENT_LATENCIES],
            written: AtomicU64::new(0),
        }
    }

    /// Keep `micros` as the newest sample.
    fn keep(&self, micros: u32) {
        let at = self.written.fetch_add(1, Ordering::Relaxed);
        #[allow(clippy::cast_possible_truncation)] // Less than the room.
        let place = (at % RECENT_LATENCIES as u64) as usize;
        self.recent[place].store(micros, Ordering::Relaxed);
    }

    /// The last samples, those of `extra` after them.
    fn recent_with(&self, extra: &LatencyHistogram) -> RecentLatencies {
        let mut recent = RecentLatencies::default();
        let written = self.written.load(Ordering::Relaxed);
        let room = RECENT_LATENCIES as u64;
        for at in written.saturating_sub(room)..written {
            #[allow(clippy::cast_possible_truncation)] // Less than the room.
            let place = (at % room) as usize;
            recent.push(self.recent[place].load(Ordering::Relaxed));
        }
        recent.extend(extra.recent());
        recent
    }

    /// Count one sample.
    pub fn record(&self, latency: Duration) {
        self.keep(RecentLatencies::micros(latency));
        let nanos = nanos(latency);
        // The maximum and the sum first, so a reader that sees the
        // sample in its bucket also sees it in both.
        self.max_nanos.fetch_max(nanos, Ordering::Relaxed);
        saturating_add(&self.total_nanos, nanos, Ordering::Relaxed);
        self.counts[bucket_of(latency)].fetch_add(1, Ordering::Release);
    }

    /// Add every sample of an encode loop's histogram.
    pub fn merge(&self, other: &LatencyHistogram) {
        let Some(max) = other.max() else {
            return;
        };
        self.max_nanos.fetch_max(nanos(max), Ordering::Relaxed);
        saturating_add(&self.total_nanos, nanos(other.sum()), Ordering::Relaxed);
        for (cell, count) in self.counts.iter().zip(other.bucket_counts()) {
            if count > 0 {
                saturating_add(cell, count, Ordering::Release);
            }
        }
        for micros in other.recent().iter() {
            self.keep(micros);
        }
    }

    /// Samples per bucket, in the order of [`LATENCY_BUCKETS_MICROS`],
    /// then the bucket of everything slower.
    #[must_use]
    pub fn bucket_counts(&self) -> [u64; BUCKETS] {
        std::array::from_fn(|bucket| self.counts[bucket].load(Ordering::Acquire))
    }

    /// The samples so far with those of `extra` added, which are not kept.
    #[must_use]
    pub fn counts_with(&self, extra: &LatencyHistogram) -> LatencyCounts {
        let mut counts = self.bucket_counts();
        for (count, more) in counts.iter_mut().zip(extra.bucket_counts()) {
            *count = count.saturating_add(more);
        }
        LatencyCounts(counts)
    }

    /// Samples recorded.
    #[must_use]
    pub fn count(&self) -> u64 {
        self.bucket_counts()
            .iter()
            .fold(0, |sum, count| sum.saturating_add(*count))
    }

    /// The current figures.
    #[must_use]
    pub fn summary(&self) -> LatencySummary {
        self.summary_with(&LatencyHistogram::default())
    }

    /// The current figures with the samples of `extra` added, which are
    /// not kept: a running encode loop's, read at each sample while its
    /// stop report has not added them for good.
    #[must_use]
    pub fn summary_with(&self, extra: &LatencyHistogram) -> LatencySummary {
        let mut counts = self.bucket_counts();
        for (count, more) in counts.iter_mut().zip(extra.bucket_counts()) {
            *count = count.saturating_add(more);
        }
        let max = Duration::from_nanos(self.max_nanos.load(Ordering::Relaxed))
            .max(extra.max().unwrap_or_default());
        let total = self
            .total_nanos
            .load(Ordering::Relaxed)
            .saturating_add(nanos(extra.sum()));
        let count = counts
            .iter()
            .fold(0_u64, |sum, count| sum.saturating_add(*count));
        if count == 0 {
            return LatencySummary::default();
        }
        let [p50, p95, p99] = self
            .recent_with(extra)
            .quantiles([500, 950, 990])
            .map_or([None; 3], |found| found.map(Some));
        LatencySummary {
            count,
            mean: Some(Duration::from_nanos(total / count)),
            p50,
            p95,
            p99,
            max: Some(max),
        }
    }
}

/// The samples of a [`Histogram`] at one moment, to tell those of a part
/// of the run by [`since`](Self::since) (ADR-0368).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LatencyCounts([u64; BUCKETS]);

impl LatencyCounts {
    /// What came after `earlier`.
    #[must_use]
    pub fn since(&self, earlier: &Self) -> Self {
        Self(std::array::from_fn(|bucket| {
            self.0[bucket].saturating_sub(earlier.0[bucket])
        }))
    }

    /// Samples counted.
    #[must_use]
    pub fn count(&self) -> u64 {
        self.0
            .iter()
            .fold(0, |sum, count| sum.saturating_add(*count))
    }

    /// The percentiles, in milliseconds, each the upper bound of its
    /// bucket: `None` when slower than every bound, since nothing then says
    /// how slow, and when the samples are too few to place it. The buckets
    /// tell no other statistic. `None` altogether without samples.
    #[must_use]
    pub fn spread(&self) -> Option<Spread> {
        let samples = self.count();
        let at = |per_mille| {
            enough_for(samples, per_mille)
                .then(|| quantile(&self.0, samples, Duration::MAX, per_mille))
                .filter(|found| *found != Duration::MAX)
                .map(|found| found.as_secs_f64() * 1000.0)
        };
        (samples > 0).then(|| Spread {
            samples,
            p50: at(500),
            p90: at(900),
            p95: at(950),
            p99: at(990),
            p999: at(999),
            ..Spread::default()
        })
    }
}

impl From<&LatencyHistogram> for LatencyCounts {
    fn from(histogram: &LatencyHistogram) -> Self {
        Self(histogram.bucket_counts())
    }
}

/// Whether one of `samples` at least stands above the `per_mille`/1000
/// quantile: with fewer, it would only repeat the largest.
#[must_use]
pub const fn enough_for(samples: u64, per_mille: u64) -> bool {
    samples.saturating_mul(1000 - per_mille) >= 1000
}

/// The `per_mille`/1000 quantile of `counts` (nearest rank), as the
/// encode loop's [`LatencyHistogram::quantile`] computes it.
fn quantile(counts: &[u64; BUCKETS], count: u64, max: Duration, per_mille: u64) -> Duration {
    let rank = count
        .saturating_mul(per_mille.min(1000))
        .div_ceil(1000)
        .max(1);
    let mut seen = 0_u64;
    for (bucket, bucket_count) in counts.iter().enumerate() {
        seen = seen.saturating_add(*bucket_count);
        if seen >= rank {
            return LATENCY_BUCKETS_MICROS
                .get(bucket)
                .map_or(max, |micros| Duration::from_micros(*micros).min(max));
        }
    }
    max
}

/// Turns the running totals of a source that counts on its own (a
/// destination's bytes sent, an audio source's underruns) into the
/// increase since the previous reading.
///
/// It starts at zero, so the first reading of a source that started at
/// zero counts in full. A total lower than the previous one means the
/// source started again (a new stream, a source taken out of the plan):
/// that reading becomes the new baseline and counts nothing, so a restart
/// never shows as a spike.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TotalDelta {
    last: u64,
}

impl TotalDelta {
    /// A tracker whose source is at zero.
    #[must_use]
    pub const fn new() -> Self {
        Self { last: 0 }
    }

    /// A tracker whose source already counted `total`: only what comes
    /// after it counts.
    #[must_use]
    pub const fn starting_at(total: u64) -> Self {
        Self { last: total }
    }

    /// The increase since the previous reading; zero when `total` went
    /// back (the source started again).
    pub fn delta(&mut self, total: u64) -> u64 {
        let delta = total.saturating_sub(self.last);
        self.last = total;
        delta
    }
}

/// Readings a [`RollingRate`] keeps.
pub const RATE_SAMPLES: usize = 16;

/// The rate of an amount (bytes, frames) over the last `window` of
/// readings, for a sampler that reads about once a second.
///
/// Times are given by the caller (time since any fixed origin, such as
/// the start of the stream), never read from a clock here. A ring of
/// [`RATE_SAMPLES`] readings bounds the memory: with readings closer than
/// `window / RATE_SAMPLES`, the rate covers less than the window.
#[derive(Debug, Clone)]
pub struct RollingRate {
    window: Duration,
    /// `(time, running total)`, oldest at `head` once full.
    samples: [(Duration, u64); RATE_SAMPLES],
    len: usize,
    head: usize,
    total: u64,
}

impl RollingRate {
    /// A rate over `window`.
    #[must_use]
    pub const fn new(window: Duration) -> Self {
        Self {
            window,
            samples: [(Duration::ZERO, 0); RATE_SAMPLES],
            len: 0,
            head: 0,
            total: 0,
        }
    }

    /// Count `amount` at time `at`. A time earlier than the previous
    /// reading is taken as the previous reading's time.
    pub fn add(&mut self, at: Duration, amount: u64) {
        let at = self.newest().map_or(at, |(newest, _)| at.max(newest));
        self.total = self.total.saturating_add(amount);
        let sample = (at, self.total);
        if self.len < RATE_SAMPLES {
            self.samples[(self.head + self.len) % RATE_SAMPLES] = sample;
            self.len += 1;
        } else {
            self.samples[self.head] = sample;
            self.head = (self.head + 1) % RATE_SAMPLES;
        }
    }

    fn newest(&self) -> Option<(Duration, u64)> {
        (self.len > 0).then(|| self.samples[(self.head + self.len - 1) % RATE_SAMPLES])
    }

    /// The amount per second between the oldest reading within the window
    /// of the newest one and the newest one; `None` until two readings
    /// are apart in time.
    #[must_use]
    pub fn per_second(&self) -> Option<f64> {
        let (newest_at, newest_total) = self.newest()?;
        let since = newest_at.saturating_sub(self.window);
        let (oldest_at, oldest_total) = (0..self.len)
            .map(|offset| self.samples[(self.head + offset) % RATE_SAMPLES])
            .find(|(at, _)| *at >= since)?;
        let span = newest_at.saturating_sub(oldest_at);
        if span.is_zero() {
            return None;
        }
        #[allow(clippy::cast_precision_loss)] // A rate needs no exact integer.
        let amount = newest_total.saturating_sub(oldest_total) as f64;
        Some(amount / span.as_secs_f64())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    fn ms(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    fn us(micros: u64) -> Duration {
        Duration::from_micros(micros)
    }

    #[test]
    fn the_samples_of_a_part_of_the_run_are_told_apart() {
        let histogram = Histogram::new();
        histogram.record(Duration::from_millis(200));
        let before = histogram.counts_with(&LatencyHistogram::default());
        assert_eq!(before.since(&before).spread(), None);
        for _ in 0..98 {
            histogram.record(Duration::from_millis(2));
        }
        let mut running = LatencyHistogram::default();
        running.record(Duration::from_millis(9));
        running.record(Duration::from_millis(9));
        let part = histogram.counts_with(&running).since(&before);
        assert_eq!(part.count(), 100);
        let found = part.spread().unwrap();
        assert_eq!((found.samples, found.p50), (100, Some(2.0)));
        assert_eq!((found.p95, found.p99), (Some(2.0), Some(10.0)));
        assert_eq!(found.p999, None, "a hundred samples do not place it");
        assert_eq!((found.min, found.average, found.max), (None, None, None));
        // Slower than every bound: nothing is made up.
        let slow = Histogram::new();
        slow.record(Duration::from_secs(9));
        let counts = slow.counts_with(&LatencyHistogram::default());
        let found = counts.spread().unwrap();
        assert_eq!((found.samples, found.p50), (1, None));
        let slow = LatencyCounts([0; BUCKETS]);
        assert_eq!(slow.spread(), None);
    }

    #[test]
    fn counters_add_and_saturate() {
        let counter = Counter::new();
        assert_eq!(counter.get(), 0);
        counter.add(3);
        counter.add(0);
        counter.add(4);
        assert_eq!(counter.get(), 7);
        counter.add(u64::MAX);
        assert_eq!(counter.get(), u64::MAX);
    }

    #[test]
    fn an_empty_histogram_has_no_figures() {
        let histogram = Histogram::new();
        assert_eq!(histogram.summary(), LatencySummary::default());
        assert_eq!(histogram.count(), 0);
    }

    #[test]
    fn the_histogram_reports_p50_p95_p99_as_measured() {
        let histogram = Histogram::new();
        // 90 samples of 1.5 ms, 5 of 7 ms, 4 of 15 ms and one of 40 ms.
        for _ in 0..90 {
            histogram.record(us(1_500));
        }
        for _ in 0..5 {
            histogram.record(ms(7));
        }
        for _ in 0..4 {
            histogram.record(ms(15));
        }
        histogram.record(ms(40));
        let summary = histogram.summary();
        assert_eq!(summary.count, 100);
        assert_eq!(summary.p50, Some(us(1_500)));
        assert_eq!(summary.p95, Some(ms(7)));
        assert_eq!(summary.p99, Some(ms(15)));
        assert_eq!(summary.max, Some(ms(40)));
        // (90 * 1.5 + 5 * 7 + 4 * 15 + 40) / 100 = 2.7 ms.
        assert_eq!(summary.mean, Some(us(2_700)));
    }

    #[test]
    fn quantiles_never_exceed_the_largest_sample() {
        let histogram = Histogram::new();
        histogram.record(us(1_100));
        let summary = histogram.summary();
        assert_eq!(summary.p50, Some(us(1_100)));
        assert_eq!(summary.p99, Some(us(1_100)));
        histogram.record(Duration::from_secs(3));
        assert_eq!(histogram.summary().p99, Some(Duration::from_secs(3)));
    }

    #[test]
    fn the_histogram_agrees_with_the_encode_loop_histogram() {
        let samples: Vec<Duration> = (0..500_u64)
            .map(|index| us(100 + (index * 7_919) % 60_000))
            .collect();
        let ours = Histogram::new();
        let mut theirs = LatencyHistogram::default();
        for sample in &samples {
            ours.record(*sample);
            theirs.record(*sample);
        }
        let summary = ours.summary();
        assert_eq!(summary.count, theirs.count());
        assert_eq!(summary.mean, theirs.mean());
        assert_eq!(summary.max, theirs.max());
        // Every sample fits in the ring: the exact quantiles of both.
        let exact = theirs.recent().quantiles([500, 950, 990]);
        let told = [summary.p50, summary.p95, summary.p99];
        assert_eq!(exact.map(|found| found.map(Some)), Some(told));
        assert_eq!(ours.bucket_counts(), theirs.bucket_counts());
    }

    #[test]
    fn merging_an_encode_loop_histogram_adds_its_samples() {
        let ours = Histogram::new();
        ours.record(ms(1));
        let mut theirs = LatencyHistogram::default();
        theirs.record(ms(3));
        theirs.record(ms(60));
        ours.merge(&theirs);
        // An empty one changes nothing.
        ours.merge(&LatencyHistogram::default());
        let summary = ours.summary();
        assert_eq!(summary.count, 3);
        assert_eq!(summary.max, Some(ms(60)));
        // (1 + 3 + 60) / 3 ms.
        assert_eq!(summary.mean, Some(Duration::from_nanos(21_333_333)));
        assert_eq!(summary.p50, Some(ms(3)));
    }

    #[test]
    fn threads_record_into_one_histogram_without_losing_samples() {
        let histogram = Arc::new(Histogram::new());
        let threads: Vec<_> = (0..4_u64)
            .map(|thread| {
                let histogram = Arc::clone(&histogram);
                std::thread::spawn(move || {
                    for index in 0..1_000_u64 {
                        histogram.record(us(250 * thread + index % 50));
                    }
                })
            })
            .collect();
        for thread in threads {
            thread.join().expect("a recording thread panicked");
        }
        let summary = histogram.summary();
        assert_eq!(summary.count, 4_000);
        assert_eq!(summary.max, Some(us(250 * 3 + 49)));
    }

    #[test]
    fn deltas_count_increases_and_rebase_after_a_restart() {
        let mut tracker = TotalDelta::new();
        assert_eq!(tracker.delta(100), 100);
        assert_eq!(tracker.delta(100), 0);
        assert_eq!(tracker.delta(250), 150);
        // The source started again: no spike, a new baseline.
        assert_eq!(tracker.delta(40), 0);
        assert_eq!(tracker.delta(90), 50);
        let mut attached = TotalDelta::starting_at(1_000);
        assert_eq!(attached.delta(1_010), 10);
    }

    #[test]
    fn the_rate_needs_two_readings_apart_in_time() {
        let mut rate = RollingRate::new(Duration::from_secs(5));
        assert_eq!(rate.per_second(), None);
        rate.add(ms(1_000), 500);
        assert_eq!(rate.per_second(), None);
        rate.add(ms(1_000), 500);
        assert_eq!(rate.per_second(), None);
        rate.add(ms(1_500), 1_000);
        // 1500 counted in the half second after the first reading.
        assert_eq!(rate.per_second(), Some(3_000.0));
    }

    #[test]
    fn the_rate_covers_only_the_window() {
        let mut rate = RollingRate::new(Duration::from_secs(2));
        // 1000 per second for 5 s, then 4000 per second for 2 s.
        for second in 0..=5 {
            rate.add(Duration::from_secs(second), 1_000);
        }
        assert_eq!(rate.per_second(), Some(1_000.0));
        rate.add(Duration::from_secs(6), 4_000);
        rate.add(Duration::from_secs(7), 4_000);
        assert_eq!(rate.per_second(), Some(4_000.0));
        // Idle readings bring it down.
        rate.add(Duration::from_secs(8), 0);
        assert_eq!(rate.per_second(), Some(2_000.0));
        rate.add(Duration::from_secs(9), 0);
        assert_eq!(rate.per_second(), Some(0.0));
    }

    #[test]
    fn the_rate_keeps_a_bounded_ring_and_ignores_time_going_back() {
        let mut rate = RollingRate::new(Duration::from_secs(60));
        for tenth in 0..100_u64 {
            rate.add(ms(100 * tenth), 100);
        }
        // Only the last 16 readings remain: 15 intervals of 100 ms.
        assert_eq!(rate.per_second(), Some(1_000.0));
        // A reading dated before the newest is taken at the newest time.
        rate.add(ms(5_000), 100);
        let rate_now = rate.per_second().expect("a rate");
        assert!((rate_now - 1_500.0 / 1.4).abs() < 1e-6, "{rate_now}");
    }
}
