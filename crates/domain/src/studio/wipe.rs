//! The direction of a wipe (TASK.md 5.7b, ADR-0291).

/// Where the edge of a wipe travels across the canvas, revealing the new
/// Program behind it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WipeDirection {
    /// From the right side to the left: the new Program appears on the
    /// right first. What a wipe did before it had a direction.
    #[default]
    Left,
    /// From the left side to the right.
    Right,
    /// From the bottom to the top.
    Up,
    /// From the top to the bottom.
    Down,
}

impl WipeDirection {
    /// Every direction, in the order the app offers them.
    pub const ALL: [Self; 4] = [Self::Left, Self::Right, Self::Up, Self::Down];
}

#[cfg(test)]
mod tests {
    use super::super::{Transition, TransitionKind};
    use super::*;

    #[test]
    fn only_a_wipe_has_a_direction_and_it_goes_left_unless_told() {
        assert_eq!(
            Transition::wipe(400).unwrap().wipe_direction(),
            Some(WipeDirection::Left)
        );
        for direction in WipeDirection::ALL {
            let wipe = Transition::wipe_toward(direction, 400).unwrap();
            assert_eq!(wipe.kind(), TransitionKind::Wipe);
            assert_eq!(wipe.duration_ms(), 400);
            assert_eq!(wipe.wipe_direction(), Some(direction));
        }
        assert_ne!(
            Transition::wipe_toward(WipeDirection::Up, 400),
            Transition::wipe(400)
        );
        for other in [
            Transition::CUT,
            Transition::fade(400).unwrap(),
            Transition::stinger(400, 200).unwrap(),
        ] {
            assert_eq!(other.wipe_direction(), None);
        }
        assert!(Transition::wipe_toward(WipeDirection::Up, 10).is_err());
    }
}
