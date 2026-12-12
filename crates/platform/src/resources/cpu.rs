//! Counter arithmetic shared by every backend: deltas between two
//! readings, percentages, and the previous-reading tracker that makes the
//! first sample report `None`.
//!
//! Nothing here touches the OS, so it is unit-tested on every platform.

/// What comparing two readings gave.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Step<R> {
    /// A value. The current reading becomes the new baseline.
    Value(R),
    /// No time passed between the readings (zero denominator). The old
    /// baseline is kept, so the next sample covers the whole window.
    Wait,
    /// A counter went backwards (reset, wrap or bogus reading). The
    /// current reading becomes the baseline and no value is reported.
    Restart,
}

/// The previous reading of a set of counters.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Previous<T> {
    last: Option<T>,
}

impl<T> Default for Previous<T> {
    fn default() -> Self {
        Self { last: None }
    }
}

impl<T: Copy> Previous<T> {
    /// Compare `current` with the previous reading. The first reading only
    /// sets the baseline and gives `None`.
    pub(crate) fn update<R>(
        &mut self,
        current: T,
        compare: impl FnOnce(T, T) -> Step<R>,
    ) -> Option<R> {
        let Some(last) = self.last else {
            self.last = Some(current);
            return None;
        };
        match compare(last, current) {
            Step::Value(value) => {
                self.last = Some(current);
                Some(value)
            }
            Step::Wait => None,
            Step::Restart => {
                self.last = Some(current);
                None
            }
        }
    }
}

/// `part / whole` as a percentage from two deltas.
///
/// A missing delta (a counter went backwards) restarts; a zero `whole`
/// waits for more time to pass.
pub(crate) fn ratio_step(part: Option<u64>, whole: Option<u64>) -> Step<f32> {
    let (Some(part), Some(whole)) = (part, whole) else {
        return Step::Restart;
    };
    match percent_of(part, whole) {
        Some(percent) => Step::Value(percent),
        None => Step::Wait,
    }
}

/// CPU time used by a process as a share of every logical processor over
/// the elapsed wall-clock time: `cpu / (elapsed × processors) × 100`.
///
/// `cpu` and `elapsed` must use the same unit. 2 s of CPU over 1 s on 4
/// logical processors is 50 %.
#[cfg(any(windows, target_os = "macos", test))]
pub(crate) fn process_share(cpu: Option<u64>, elapsed: u64, logical_processors: u32) -> Step<f32> {
    ratio_step(cpu, elapsed.checked_mul(u64::from(logical_processors)))
}

/// Ticks elapsed on a 32-bit counter that wraps around, such as Mach's
/// `natural_t` CPU tick counters.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn wrapping_delta_u32(previous: u32, current: u32) -> u64 {
    u64::from(current.wrapping_sub(previous))
}

/// `part / whole × 100`, clamped to 0..=100. `None` when `whole` is zero.
pub(crate) fn percent_of(part: u64, whole: u64) -> Option<f32> {
    if whole == 0 {
        return None;
    }
    clamp_percent(to_f64(part) / to_f64(whole) * 100.0)
}

/// A percentage as `f32`, clamped to 0..=100. `None` for NaN.
#[allow(clippy::cast_possible_truncation)] // clamped to 0..=100 first, which f32 represents
pub(crate) fn clamp_percent(value: f64) -> Option<f32> {
    if value.is_nan() {
        return None;
    }
    Some(value.clamp(0.0, 100.0) as f32)
}

/// A counter delta as `f64`.
#[allow(clippy::cast_precision_loss)] // exact below 2^53, far above any per-sample delta
fn to_f64(value: u64) -> f64 {
    value as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(actual: Option<f32>, expected: f32) -> bool {
        actual.is_some_and(|value| (value - expected).abs() < 1e-4)
    }

    #[test]
    fn first_reading_only_sets_the_baseline() {
        let mut previous = Previous::default();
        assert_eq!(
            previous.update(10_u64, |a, b| ratio_step(b.checked_sub(a), Some(10))),
            None
        );
        let second = previous.update(15_u64, |a, b| ratio_step(b.checked_sub(a), Some(10)));
        assert!(close(second, 50.0), "{second:?}");
    }

    #[test]
    fn a_zero_denominator_waits_and_keeps_the_baseline() {
        let mut previous = Previous::default();
        // Readings are (cpu, elapsed).
        let compare =
            |a: (u64, u64), b: (u64, u64)| ratio_step(b.0.checked_sub(a.0), b.1.checked_sub(a.1));
        assert_eq!(previous.update((0, 0), compare), None);
        // No time passed: no value, baseline stays at (0, 0).
        assert_eq!(previous.update((5, 0), compare), None);
        // Measured from (0, 0), not from (5, 0).
        let value = previous.update((10, 40), compare);
        assert!(close(value, 25.0), "{value:?}");
    }

    #[test]
    fn a_counter_going_backwards_restarts() {
        let mut previous = Previous::default();
        let compare = |a: u64, b: u64| ratio_step(b.checked_sub(a), Some(100));
        assert_eq!(previous.update(500, compare), None);
        assert_eq!(previous.update(100, compare), None);
        // Measured from the restart reading, 100.
        let value = previous.update(130, compare);
        assert!(close(value, 30.0), "{value:?}");
    }

    #[test]
    fn process_share_normalizes_over_logical_processors() {
        // 2 s of CPU over 1 s on 4 logical processors.
        assert_eq!(process_share(Some(2_000), 1_000, 4), Step::Value(50.0));
        // One full core of 16.
        let Step::Value(one_core) = process_share(Some(1_000), 1_000, 16) else {
            panic!("expected a value");
        };
        assert!((one_core - 6.25).abs() < 1e-4);
        assert_eq!(process_share(Some(1), 0, 4), Step::Wait);
        assert_eq!(process_share(Some(1), 10, 0), Step::Wait);
        assert_eq!(process_share(None, 10, 4), Step::Restart);
    }

    #[test]
    fn busy_share_from_idle_and_total() {
        // 1000 ticks, 750 of them idle.
        assert_eq!(ratio_step(Some(1000 - 750), Some(1000)), Step::Value(25.0));
        assert_eq!(ratio_step(Some(0), Some(0)), Step::Wait);
        assert_eq!(ratio_step(Some(1), None), Step::Restart);
    }

    #[test]
    fn wrapping_delta_crosses_u32_max() {
        assert_eq!(wrapping_delta_u32(10, 25), 15);
        assert_eq!(wrapping_delta_u32(u32::MAX - 4, 5), 10);
        assert_eq!(wrapping_delta_u32(u32::MAX, 0), 1);
        assert_eq!(wrapping_delta_u32(7, 7), 0);
    }

    #[test]
    fn percentages_are_clamped() {
        assert_eq!(percent_of(150, 100), Some(100.0));
        assert_eq!(percent_of(0, 100), Some(0.0));
        assert_eq!(percent_of(1, 0), None);
        assert_eq!(clamp_percent(-3.0), Some(0.0));
        assert_eq!(clamp_percent(f64::INFINITY), Some(100.0));
        assert_eq!(clamp_percent(f64::NAN), None);
        assert!(close(clamp_percent(42.5), 42.5));
    }
}
