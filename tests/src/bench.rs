//! Summary statistics of the benchmark harness (ADR-0221): the
//! percentiles, mean and variance of a set of measurements.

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
}
