//! Tone mapping from HDR to a display of lower peak: the EETF of ITU-R
//! BT.2390 (section 5.4.1), a Hermite spline roll-off in the PQ domain
//! (ADR-0105).
//!
//! Below the knee the curve is the identity, so mid-tones keep their
//! absolute luminance; from the knee to the source peak it bends smoothly
//! to reach the target peak exactly. Black stays at zero (no black lift:
//! both blacks are assumed to be zero).

use super::transfer::{pq_eotf, pq_inverse_eotf};

/// The BT.2390 EETF from a source of `source_peak_nits` to a display of
/// `target_peak_nits`, both blacks at zero.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bt2390 {
    source_peak_nits: f64,
    target_peak_nits: f64,
    /// PQ signal of the source peak: the normalization of the PQ domain.
    source_peak_pq: f64,
    /// Target peak in the normalized PQ domain.
    max_lum: f64,
    /// Knee start in the normalized PQ domain, `1.5 · max_lum − 0.5`,
    /// clamped to zero for targets below a third of the source's PQ range.
    knee: f64,
}

impl Bt2390 {
    /// The EETF from `source_peak_nits` to `target_peak_nits`. Peaks are
    /// clamped to `1..=10000` nits. When the target is at least as bright
    /// as the source the curve is the identity.
    #[must_use]
    pub fn new(source_peak_nits: f64, target_peak_nits: f64) -> Self {
        let source_peak_nits = source_peak_nits.clamp(1.0, 10_000.0);
        let target_peak_nits = target_peak_nits.clamp(1.0, 10_000.0);
        let source_peak_pq = pq_inverse_eotf(source_peak_nits);
        let max_lum = (pq_inverse_eotf(target_peak_nits) / source_peak_pq).min(1.0);
        Self {
            source_peak_nits,
            target_peak_nits,
            source_peak_pq,
            max_lum,
            knee: (1.5 * max_lum - 0.5).max(0.0),
        }
    }

    /// Source peak, in nits.
    #[must_use]
    pub fn source_peak_nits(&self) -> f64 {
        self.source_peak_nits
    }

    /// Target peak, in nits.
    #[must_use]
    pub fn target_peak_nits(&self) -> f64 {
        self.target_peak_nits
    }

    /// PQ signal of the source peak.
    #[must_use]
    pub fn source_peak_pq(&self) -> f64 {
        self.source_peak_pq
    }

    /// Target peak in the normalized PQ domain.
    #[must_use]
    pub fn max_lum(&self) -> f64 {
        self.max_lum
    }

    /// Knee start in the normalized PQ domain.
    #[must_use]
    pub fn knee(&self) -> f64 {
        self.knee
    }

    /// Whether the curve changes anything: the target is darker than the
    /// source.
    #[must_use]
    pub fn is_identity(&self) -> bool {
        self.max_lum >= 1.0
    }

    /// The curve in the normalized PQ domain: `e` is a PQ signal over the
    /// source peak's PQ signal, clamped to `0..=1`.
    #[must_use]
    pub fn map_normalized(&self, e: f64) -> f64 {
        let e = e.clamp(0.0, 1.0);
        if self.is_identity() || e < self.knee {
            return e;
        }
        let t = (e - self.knee) / (1.0 - self.knee);
        let (t2, t3) = (t * t, t * t * t);
        (2.0 * t3 - 3.0 * t2 + 1.0) * self.knee
            + (t3 - 2.0 * t2 + t) * (1.0 - self.knee)
            + (-2.0 * t3 + 3.0 * t2) * self.max_lum
    }

    /// Display light `nits` mapped onto the target. Light above the source
    /// peak is treated as the source peak.
    #[must_use]
    pub fn map_nits(&self, nits: f64) -> f64 {
        if self.is_identity() {
            return nits.clamp(0.0, self.source_peak_nits);
        }
        let e = pq_inverse_eotf(nits) / self.source_peak_pq;
        pq_eotf(self.map_normalized(e) * self.source_peak_pq)
    }

    /// Linear display light `rgb` (nits) mapped onto the target, keeping
    /// the ratios of the channels: the curve is applied to the largest
    /// channel and every channel is scaled by the same factor, so hues and
    /// saturation stay as they were.
    #[must_use]
    pub fn map_rgb(&self, rgb: [f64; 3]) -> [f64; 3] {
        let peak = rgb[0].max(rgb[1]).max(rgb[2]);
        if peak <= 0.0 {
            return [0.0; 3];
        }
        let gain = self.map_nits(peak) / peak;
        rgb.map(|channel| channel.max(0.0) * gain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_curve_is_the_identity_below_the_knee() {
        let curve = Bt2390::new(1000.0, 203.0);
        assert!(curve.knee() > 0.5 && curve.knee() < curve.max_lum());
        for step in 0..100 {
            let e = curve.knee() * f64::from(step) / 100.0;
            assert_eq!(curve.map_normalized(e), e);
        }
        // Dark tones keep their absolute luminance.
        assert!((curve.map_nits(10.0) - 10.0).abs() < 1e-9);
    }

    #[test]
    fn the_source_peak_lands_on_the_target_peak() {
        for (source, target) in [(1000.0, 203.0), (4000.0, 100.0), (10_000.0, 1000.0)] {
            let curve = Bt2390::new(source, target);
            assert!((curve.map_normalized(1.0) - curve.max_lum()).abs() < 1e-12);
            assert!(
                (curve.map_nits(source) - target).abs() < target * 1e-9,
                "{source} -> {target}: {}",
                curve.map_nits(source)
            );
        }
    }

    #[test]
    fn the_curve_is_monotonic_continuous_and_never_above_the_target() {
        let curve = Bt2390::new(1000.0, 203.0);
        let mut previous = 0.0;
        for step in 0..=10_000 {
            let e = f64::from(step) / 10_000.0;
            let mapped = curve.map_normalized(e);
            assert!(mapped >= previous - 1e-15, "not monotonic at {e}");
            assert!(mapped - previous < 2e-4, "jump at {e}");
            assert!(mapped <= curve.max_lum() + 1e-12);
            previous = mapped;
        }
        // At the knee both pieces agree, and so do their slopes (1).
        let knee = curve.knee();
        let left = curve.map_normalized(knee - 1e-9);
        let right = curve.map_normalized(knee + 1e-9);
        assert!((right - left - 2e-9).abs() < 1e-12);
    }

    #[test]
    fn a_brighter_target_changes_nothing() {
        let curve = Bt2390::new(203.0, 203.0);
        assert!(curve.is_identity());
        assert!((curve.map_nits(150.0) - 150.0).abs() < 1e-12);
        assert_eq!(curve.map_nits(300.0), 203.0);
    }

    #[test]
    fn colour_ratios_survive_the_mapping() {
        let curve = Bt2390::new(1000.0, 203.0);
        let mapped = curve.map_rgb([800.0, 400.0, 100.0]);
        assert!((mapped[0] / mapped[1] - 2.0).abs() < 1e-12);
        assert!((mapped[0] / mapped[2] - 8.0).abs() < 1e-12);
        assert!(mapped[0] < 203.0);
        assert_eq!(curve.map_rgb([0.0; 3]), [0.0; 3]);
    }
}
