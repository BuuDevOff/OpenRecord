//! Whether the user turned the system's animations off (ADR-0161).
//!
//! The interface follows it while the Motion choice of Settings >
//! Appearance > Display is System, the default: every animation then
//! draws its end state at once. It is a state of the system, never saved
//! with the preferences; the choice is.

use std::sync::atomic::{AtomicU8, Ordering};

/// The system's animation setting.
pub trait SystemMotion: Send + Sync {
    /// Whether the user asked the system for less motion: `Some(true)`
    /// when its animations are off, `Some(false)` when they are on, and
    /// `None` when the system has no such setting or cannot be asked.
    /// Reading it is quick and never waits on a device or the network,
    /// so the UI thread may call it.
    fn reduces_motion(&self) -> Option<bool>;
}

/// A setting that changes only when told: unknown for a build that
/// cannot ask the system, or switched by a test.
#[derive(Debug, Default)]
pub struct FixedMotion {
    /// 0: unknown, 1: animations on, 2: animations off.
    state: AtomicU8,
}

impl FixedMotion {
    const UNKNOWN: u8 = 0;
    const ON: u8 = 1;
    const OFF: u8 = 2;

    /// A system that cannot be asked.
    #[must_use]
    pub fn unknown() -> Self {
        Self::default()
    }

    /// A system whose animations are on, or off when `reduced`.
    #[must_use]
    pub fn new(reduced: bool) -> Self {
        let fixed = Self::unknown();
        fixed.set(Some(reduced));
        fixed
    }

    /// Change the answer, as the user would in the system.
    pub fn set(&self, reduced: Option<bool>) {
        let state = match reduced {
            None => Self::UNKNOWN,
            Some(false) => Self::ON,
            Some(true) => Self::OFF,
        };
        self.state.store(state, Ordering::Relaxed);
    }
}

impl SystemMotion for FixedMotion {
    fn reduces_motion(&self) -> Option<bool> {
        match self.state.load(Ordering::Relaxed) {
            Self::ON => Some(false),
            Self::OFF => Some(true),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fixed_setting_answers_what_it_was_told() {
        assert_eq!(FixedMotion::unknown().reduces_motion(), None);
        assert_eq!(FixedMotion::new(false).reduces_motion(), Some(false));
        let fixed = FixedMotion::new(true);
        let port: &dyn SystemMotion = &fixed;
        assert_eq!(port.reduces_motion(), Some(true));
        fixed.set(Some(false));
        assert_eq!(port.reduces_motion(), Some(false));
        fixed.set(None);
        assert_eq!(port.reduces_motion(), None);
    }
}
