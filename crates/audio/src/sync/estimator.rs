//! Device clock estimation against the media clock (ADR-0020).
//!
//! Every packet mark pairs a device position with the media time at which
//! that frame was captured. For a device whose crystal is stable over
//! seconds, the pairs lie on a straight line: its slope is the device's
//! real sample period on the media clock, so its inverse is the real rate
//! and `(rate / nominal − 1) × 10⁶` the drift in parts per million.
//! Timestamps carry jitter (scheduling, interrupt latency, driver
//! rounding); positions are exact frame counts. The estimator therefore
//! regresses *time on position*.
//!
//! # Method
//!
//! - Marks are averaged into bins of [`BIN_NS`] (250 ms). The centroid of
//!   points on a line lies on the line, and averaging the roughly 25 marks
//!   of a bin divides the timestamp jitter by about 5. Sums are kept in
//!   128-bit integers relative to an origin mark, so they are exact.
//! - The last [`WINDOW_BINS`] centroids (32 s) live in a fixed array. Each
//!   time a bin closes, ordinary least squares is recomputed from that
//!   array in two passes (means, then centred sums): at most 128 points
//!   every 250 ms, and no rounding error accumulates over hours.
//! - The fit is used once it holds [`MIN_BINS`] bins (1 s). Before that,
//!   the rate is the prior (nominal, or the last fit after a restart).
//! - A mark further than [`OUTLIER_NS`] from the current line is left out
//!   and counted. [`OUTLIER_STREAK`] outliers in a row mean the device
//!   timeline really moved (a stall whose position did not advance, a
//!   position reset): the window restarts from that mark and keeps the
//!   last rate as its prior. A position jump that stays on the line (the
//!   device kept counting through a stall) keeps the window.
//! - A fit whose rate is more than [`MAX_RATE_DEVIATION`] away from
//!   nominal is not used: that is a broken position or clock, not drift.
//!
//! With uniform ±0.5 ms timestamp jitter and 10 ms packets, the slope's
//! standard error is about 3 ppm with 10 s of data and 0.6 ppm with the
//! full 32 s window; `tests/drift_sim.rs` measures it.
//!
//! Nothing here allocates after construction; it runs on the mixer
//! thread.

use openrecord_application::ports::audio::PacketFlags;

/// Width of one averaging bin, in media-clock nanoseconds.
pub const BIN_NS: i64 = 250_000_000;

/// Bins in the regression window (32 s).
pub const WINDOW_BINS: usize = 128;

/// Closed bins needed before the fit is used.
pub const MIN_BINS: usize = 4;

/// Distance from the line, in nanoseconds, beyond which a mark is an
/// outlier.
pub const OUTLIER_NS: f64 = 3_000_000.0;

/// Consecutive outliers that restart the window.
pub const OUTLIER_STREAK: u32 = 5;

/// Largest relative rate error a fit may show and still be used.
pub const MAX_RATE_DEVIATION: f64 = 0.02;

const NANOS_PER_SECOND: f64 = 1e9;

/// A bin centroid: frames and nanoseconds relative to the origin mark.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Point {
    x: f64,
    y: f64,
}

/// The current least-squares line, relative to the origin mark.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Fit {
    x_mean: f64,
    y_mean: f64,
    ns_per_frame: f64,
    residual_rms_ns: f64,
    bins: usize,
}

/// Estimates one device's clock against the media clock.
#[derive(Debug, Clone)]
pub struct DriftEstimator {
    nominal_rate: f64,
    prior_rate: f64,
    /// Position and time every value is measured from.
    origin: Option<(u64, i64)>,
    bins: [Point; WINDOW_BINS],
    /// Oldest bin.
    head: usize,
    len: usize,
    acc_x: i128,
    acc_y: i128,
    acc_n: u32,
    acc_start_ns: i64,
    fit: Option<Fit>,
    streak: u32,
    marks: u64,
    outliers: u64,
    restarts: u64,
}

impl DriftEstimator {
    /// An estimator for a device whose nominal rate is `nominal_rate` Hz.
    #[must_use]
    pub fn new(nominal_rate: u32) -> Self {
        let nominal = f64::from(nominal_rate.max(1));
        Self {
            nominal_rate: nominal,
            prior_rate: nominal,
            origin: None,
            bins: [Point::default(); WINDOW_BINS],
            head: 0,
            len: 0,
            acc_x: 0,
            acc_y: 0,
            acc_n: 0,
            acc_start_ns: 0,
            fit: None,
            streak: 0,
            marks: 0,
            outliers: 0,
            restarts: 0,
        }
    }

    /// Nominal rate, in frames per second.
    #[must_use]
    pub fn nominal_rate(&self) -> f64 {
        self.nominal_rate
    }

    /// Record the mark of a packet whose first frame, at
    /// `position`, was captured at `time_ns` on the media clock.
    pub fn observe(&mut self, position: u64, time_ns: i64, flags: PacketFlags) {
        if flags.contains(PacketFlags::TIMESTAMP_ERROR) {
            return;
        }
        let Some(origin) = self.origin else {
            self.origin = Some((position, time_ns));
            self.accumulate(position, time_ns);
            return;
        };
        let (x, y) = relative(origin, position, time_ns);
        if let Some((x_ref, y_ref, slope)) = self.line() {
            let predicted = y_ref + (x - x_ref) * slope;
            let mut limit = OUTLIER_NS;
            if !self.is_ready() {
                // The prior slope may be off by the largest plausible
                // drift.
                limit += MAX_RATE_DEVIATION * (y - y_ref).abs();
            }
            if (y - predicted).abs() > limit {
                self.outliers += 1;
                self.streak += 1;
                if self.streak >= OUTLIER_STREAK {
                    self.restart(position, time_ns);
                }
                return;
            }
        }
        self.streak = 0;
        self.accumulate(position, time_ns);
    }

    fn accumulate(&mut self, position: u64, time_ns: i64) {
        let Some(origin) = self.origin else {
            return;
        };
        if self.acc_n > 0 && time_ns.saturating_sub(self.acc_start_ns) >= BIN_NS {
            self.close_bin();
        }
        if self.acc_n == 0 {
            self.acc_start_ns = time_ns;
        }
        self.acc_x += i128::from(position) - i128::from(origin.0);
        self.acc_y += i128::from(time_ns) - i128::from(origin.1);
        self.acc_n += 1;
        self.marks += 1;
    }

    fn close_bin(&mut self) {
        let n = f64::from(self.acc_n);
        #[allow(clippy::cast_precision_loss)]
        let point = Point {
            x: self.acc_x as f64 / n,
            y: self.acc_y as f64 / n,
        };
        if self.len == WINDOW_BINS {
            self.bins[self.head] = point;
            self.head = (self.head + 1) % WINDOW_BINS;
        } else {
            self.bins[(self.head + self.len) % WINDOW_BINS] = point;
            self.len += 1;
        }
        self.acc_x = 0;
        self.acc_y = 0;
        self.acc_n = 0;
        self.refit();
    }

    fn points(&self) -> impl Iterator<Item = Point> + '_ {
        (0..self.len).map(|i| self.bins[(self.head + i) % WINDOW_BINS])
    }

    fn refit(&mut self) {
        self.fit = None;
        if self.len < 2 {
            return;
        }
        #[allow(clippy::cast_precision_loss)]
        let n = self.len as f64;
        let (sum_x, sum_y) = self
            .points()
            .fold((0.0, 0.0), |(sx, sy), p| (sx + p.x, sy + p.y));
        let (x_mean, y_mean) = (sum_x / n, sum_y / n);
        let (sxx, sxy) = self.points().fold((0.0, 0.0), |(sxx, sxy), p| {
            let dx = p.x - x_mean;
            (sxx + dx * dx, sxy + dx * (p.y - y_mean))
        });
        if sxx <= 0.0 {
            return;
        }
        let ns_per_frame = sxy / sxx;
        let rate = NANOS_PER_SECOND / ns_per_frame;
        if !rate.is_finite() || (rate / self.nominal_rate - 1.0).abs() > MAX_RATE_DEVIATION {
            return;
        }
        let rss = self.points().fold(0.0, |acc, p| {
            let residual = p.y - (y_mean + (p.x - x_mean) * ns_per_frame);
            acc + residual * residual
        });
        self.fit = Some(Fit {
            x_mean,
            y_mean,
            ns_per_frame,
            residual_rms_ns: (rss / n).sqrt(),
            bins: self.len,
        });
    }

    /// The line marks are checked against: the fit, or the prior slope
    /// through the newest data.
    fn line(&self) -> Option<(f64, f64, f64)> {
        if let Some(fit) = self.fit {
            return Some((fit.x_mean, fit.y_mean, fit.ns_per_frame));
        }
        let slope = NANOS_PER_SECOND / self.prior_rate;
        if self.acc_n > 0 {
            let n = f64::from(self.acc_n);
            #[allow(clippy::cast_precision_loss)]
            return Some((self.acc_x as f64 / n, self.acc_y as f64 / n, slope));
        }
        (self.len > 0).then(|| {
            let newest = self.bins[(self.head + self.len - 1) % WINDOW_BINS];
            (newest.x, newest.y, slope)
        })
    }

    fn restart(&mut self, position: u64, time_ns: i64) {
        self.prior_rate = self.rate();
        self.origin = Some((position, time_ns));
        self.head = 0;
        self.len = 0;
        self.acc_x = 0;
        self.acc_y = 0;
        self.acc_n = 0;
        self.fit = None;
        self.streak = 0;
        self.restarts += 1;
        self.accumulate(position, time_ns);
    }

    /// Whether the fit is in use.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        self.fit.is_some_and(|fit| fit.bins >= MIN_BINS)
    }

    /// Whether the newest marks disagree with the line (a streak of
    /// outliers shorter than [`OUTLIER_STREAK`]): the device timeline may
    /// have moved, so the fit should not be used to place new data.
    #[must_use]
    pub fn in_outlier_streak(&self) -> bool {
        self.streak > 0
    }

    /// Device position (fractional) captured at `time_ns`, from the fit.
    /// `None` until the fit is ready.
    #[must_use]
    pub fn position_at(&self, time_ns: i64) -> Option<f64> {
        if !self.is_ready() {
            return None;
        }
        let fit = self.fit?;
        let (p0, t0) = self.origin?;
        let (_, y) = relative((p0, t0), p0, time_ns);
        #[allow(clippy::cast_precision_loss)]
        let base = p0 as f64;
        Some(base + fit.x_mean + (y - fit.y_mean) / fit.ns_per_frame)
    }

    /// Estimated device rate in frames per media-clock second: the fit,
    /// or the prior before it is ready.
    #[must_use]
    pub fn rate(&self) -> f64 {
        match self.fit {
            Some(fit) if fit.bins >= MIN_BINS => NANOS_PER_SECOND / fit.ns_per_frame,
            _ => self.prior_rate,
        }
    }

    /// Estimated drift of the device clock against the media clock, in
    /// parts per million (positive: the device runs fast).
    #[must_use]
    pub fn drift_ppm(&self) -> Option<f64> {
        self.is_ready()
            .then(|| (self.rate() / self.nominal_rate - 1.0) * 1e6)
    }

    /// Root mean square distance of the bin centroids from the fit, in
    /// nanoseconds.
    #[must_use]
    pub fn residual_rms_ns(&self) -> Option<f64> {
        self.fit
            .filter(|fit| fit.bins >= MIN_BINS)
            .map(|fit| fit.residual_rms_ns)
    }

    /// Bins in the current fit.
    #[must_use]
    pub fn bins(&self) -> usize {
        self.len
    }

    /// Marks used so far.
    #[must_use]
    pub fn marks(&self) -> u64 {
        self.marks
    }

    /// Marks left out as outliers.
    #[must_use]
    pub fn outliers(&self) -> u64 {
        self.outliers
    }

    /// Window restarts.
    #[must_use]
    pub fn restarts(&self) -> u64 {
        self.restarts
    }
}

/// `(position, time)` relative to `origin`, as `f64` frames and
/// nanoseconds.
fn relative(origin: (u64, i64), position: u64, time_ns: i64) -> (f64, f64) {
    let x = i128::from(position) - i128::from(origin.0);
    let y = i128::from(time_ns) - i128::from(origin.1);
    #[allow(clippy::cast_precision_loss)]
    (x as f64, y as f64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Rng;

    /// A simulated device: `rate` Hz nominal, `ppm` fast, 10 ms packets,
    /// timestamps jittered uniformly by up to `jitter_ns`.
    struct Device {
        rate: u32,
        ppm: f64,
        position: u64,
        packet: u64,
        rng: Rng,
        jitter_ns: i64,
        start_ns: i64,
    }

    impl Device {
        fn new(rate: u32, ppm: f64, jitter_ns: i64) -> Self {
            Self {
                rate,
                ppm,
                position: 0,
                packet: u64::from(rate / 100),
                rng: Rng::new(7),
                jitter_ns,
                start_ns: 1_000_000_000,
            }
        }

        fn true_time(&self, position: u64) -> f64 {
            #[allow(clippy::cast_precision_loss)]
            let seconds = position as f64 / (f64::from(self.rate) * (1.0 + self.ppm * 1e-6));
            #[allow(clippy::cast_precision_loss)]
            let start = self.start_ns as f64;
            start + seconds * 1e9
        }

        /// Feed `seconds` of packets.
        fn run(&mut self, estimator: &mut DriftEstimator, seconds: u64) {
            let end = self.position + seconds * u64::from(self.rate);
            while self.position < end {
                #[allow(clippy::cast_possible_truncation)]
                let time = self.true_time(self.position).round() as i64
                    + self.rng.symmetric(self.jitter_ns);
                estimator.observe(self.position, time, PacketFlags::NONE);
                self.position += self.packet;
            }
        }
    }

    #[test]
    fn an_exact_line_gives_the_exact_rate_and_mapping() {
        let mut estimator = DriftEstimator::new(44_100);
        let mut device = Device::new(44_100, 100.0, 0);
        device.run(&mut estimator, 1);
        assert!(!estimator.is_ready());
        assert_eq!(estimator.rate(), 44_100.0);
        device.run(&mut estimator, 2);
        assert!(estimator.is_ready());
        let ppm = estimator.drift_ppm().unwrap();
        assert!((ppm - 100.0).abs() < 0.01, "{ppm}");
        // Position captured 2.5 s after the start, against the truth.
        let truth = 2.5 * 44_100.0 * 1.0001;
        let mapped = estimator.position_at(3_500_000_000).unwrap();
        assert!((mapped - truth).abs() < 0.01, "{mapped} vs {truth}");
        assert!(estimator.residual_rms_ns().unwrap() < 1.0);
    }

    #[test]
    fn jittered_marks_converge_within_a_few_ppm() {
        for ppm in [-1000.0, -100.0, 0.0, 100.0, 1000.0] {
            let mut estimator = DriftEstimator::new(48_000);
            let mut device = Device::new(48_000, ppm, 500_000);
            device.run(&mut estimator, 10);
            let at_10 = estimator.drift_ppm().unwrap() - ppm;
            device.run(&mut estimator, 50);
            let at_60 = estimator.drift_ppm().unwrap() - ppm;
            assert!(at_10.abs() < 15.0, "{ppm} ppm: error {at_10} at 10 s");
            assert!(at_60.abs() < 3.0, "{ppm} ppm: error {at_60} at 60 s");
            assert_eq!(estimator.bins(), WINDOW_BINS);
            assert_eq!(estimator.outliers(), 0);
        }
    }

    #[test]
    fn timestamp_errors_are_ignored() {
        let mut estimator = DriftEstimator::new(48_000);
        let mut device = Device::new(48_000, 0.0, 0);
        device.run(&mut estimator, 2);
        let before = estimator.marks();
        estimator.observe(device.position, 0, PacketFlags::TIMESTAMP_ERROR);
        assert_eq!(estimator.marks(), before);
        assert_eq!(estimator.outliers(), 0);
    }

    #[test]
    fn a_stray_mark_is_left_out_and_a_moved_timeline_restarts_the_window() {
        let mut estimator = DriftEstimator::new(48_000);
        let mut device = Device::new(48_000, 250.0, 0);
        device.run(&mut estimator, 5);
        let rate = estimator.rate();
        // One mark 10 ms late: left out, and flagged until a good mark
        // arrives.
        #[allow(clippy::cast_possible_truncation)]
        let stray = device.true_time(device.position) as i64 + 10_000_000;
        estimator.observe(device.position, stray, PacketFlags::NONE);
        assert_eq!(estimator.outliers(), 1);
        assert!(estimator.in_outlier_streak());
        assert!(estimator.position_at(6_000_000_000).is_some());
        device.position += device.packet;
        device.run(&mut estimator, 1);
        assert!(!estimator.in_outlier_streak());
        assert_eq!(estimator.restarts(), 0);

        // The device stalls for 2 s and resumes at the same position: its
        // timeline moved by 2 s. The window restarts, keeping the rate.
        device.start_ns += 2_000_000_000;
        device.run(&mut estimator, 1);
        assert_eq!(estimator.restarts(), 1);
        assert!(!estimator.is_ready());
        assert!((estimator.rate() - rate).abs() < 1e-6);
        device.run(&mut estimator, 2);
        let ppm = estimator.drift_ppm().unwrap();
        assert!((ppm - 250.0).abs() < 0.01, "{ppm}");
    }

    #[test]
    fn a_position_jump_that_stays_on_the_line_keeps_the_window() {
        let mut estimator = DriftEstimator::new(48_000);
        let mut device = Device::new(48_000, -300.0, 200_000);
        device.run(&mut estimator, 20);
        // 2 s of packets lost; the device kept counting.
        device.position += 2 * 48_000;
        estimator.observe(
            device.position,
            #[allow(clippy::cast_possible_truncation)]
            {
                device.true_time(device.position) as i64
            },
            PacketFlags::DISCONTINUITY,
        );
        device.run(&mut estimator, 10);
        assert_eq!(estimator.restarts(), 0);
        assert_eq!(estimator.outliers(), 0);
        let ppm = estimator.drift_ppm().unwrap();
        assert!((ppm + 300.0).abs() < 5.0, "{ppm}");
    }

    #[test]
    fn the_window_follows_a_rate_change() {
        let mut estimator = DriftEstimator::new(48_000);
        let mut device = Device::new(48_000, 0.0, 0);
        device.run(&mut estimator, 40);
        // The crystal warms up: from 0 to +50 ppm, continuing from the
        // same point of the timeline.
        let now = device.true_time(device.position);
        device.ppm = 50.0;
        #[allow(clippy::cast_precision_loss)]
        let elapsed = device.position as f64 / (48_000.0 * 1.000_05) * 1e9;
        #[allow(clippy::cast_possible_truncation)]
        {
            device.start_ns = (now - elapsed).round() as i64;
        }
        device.run(&mut estimator, 40);
        let ppm = estimator.drift_ppm().unwrap();
        assert!((ppm - 50.0).abs() < 0.5, "{ppm}");
        assert_eq!(estimator.restarts(), 0);
    }

    #[test]
    fn an_implausible_rate_is_not_used() {
        let mut estimator = DriftEstimator::new(48_000);
        // Positions advance twice as fast as the nominal rate: the device
        // really runs at 96 kHz, or counts in the wrong unit.
        let mut device = Device::new(96_000, 0.0, 0);
        device.run(&mut estimator, 10);
        assert!(!estimator.is_ready());
        assert!(estimator.drift_ppm().is_none());
        assert!(estimator.position_at(5_000_000_000).is_none());
        assert_eq!(estimator.rate(), 48_000.0);
    }
}
