//! Signal activity on links: how lit a link is drawn from the level of
//! the node it leaves.

/// Below this level a link is drawn idle.
pub const ACTIVITY_FLOOR_DBFS: f32 = -60.0;

/// How a link shows the signal it carries.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Activity {
    /// No signal reaches the destination through it: no level, a level
    /// under [`ACTIVITY_FLOOR_DBFS`], a muted link or a gain of zero.
    Idle,
    /// Signal flows, at this strength from 0 (the floor) to 1 (0 dBFS or
    /// above).
    Active(f32),
}

/// The activity of a link with `gain` (linear) and `muted`, whose
/// source's peak is `level_dbfs` (`None` when the source has no meter
/// reading).
#[must_use]
pub fn link_activity(level_dbfs: Option<f32>, gain: f32, muted: bool) -> Activity {
    let Some(level) = level_dbfs.filter(|l| !l.is_nan()) else {
        return Activity::Idle;
    };
    if muted || gain.is_nan() || gain <= 0.0 {
        return Activity::Idle;
    }
    let carried = level + 20.0 * gain.log10();
    if carried < ACTIVITY_FLOOR_DBFS {
        Activity::Idle
    } else {
        Activity::Active(((carried - ACTIVITY_FLOOR_DBFS) / -ACTIVITY_FLOOR_DBFS).clamp(0.0, 1.0))
    }
}

#[cfg(test)]
// Positions on the grid and simple fractions are exact.
#[allow(clippy::float_cmp)]
mod tests {
    use super::*;

    #[test]
    fn levels_light_links_through_their_gain() {
        assert_eq!(link_activity(None, 1.0, false), Activity::Idle);
        assert_eq!(
            link_activity(Some(f32::NEG_INFINITY), 1.0, false),
            Activity::Idle
        );
        assert_eq!(link_activity(Some(-70.0), 1.0, false), Activity::Idle);
        assert_eq!(link_activity(Some(0.0), 1.0, false), Activity::Active(1.0));
        assert_eq!(
            link_activity(Some(-30.0), 1.0, false),
            Activity::Active(0.5)
        );
        assert_eq!(link_activity(Some(6.0), 1.0, false), Activity::Active(1.0));
        // -20 dB of link gain.
        let Activity::Active(through) = link_activity(Some(-10.0), 0.1, false) else {
            panic!("active");
        };
        assert!((through - 0.5).abs() < 1e-5);
        assert_eq!(link_activity(Some(-50.0), 0.1, false), Activity::Idle);
        assert_eq!(link_activity(Some(0.0), 1.0, true), Activity::Idle);
        assert_eq!(link_activity(Some(0.0), 0.0, false), Activity::Idle);
        assert_eq!(link_activity(Some(f32::NAN), 1.0, false), Activity::Idle);
    }
}
