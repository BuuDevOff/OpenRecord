//! Whether the user asked the system for high contrast (ADR-0157).
//!
//! The interface follows it by drawing the high-contrast variant of its
//! theme: opaque surfaces and stronger text, outlines and focus ring. It
//! is a state of the system, never saved with the preferences.

use std::sync::atomic::{AtomicBool, Ordering};

/// The system's high-contrast setting.
pub trait SystemContrast: Send + Sync {
    /// Whether high contrast is on. `false` when the system has no such
    /// setting or cannot be asked. Reading it is quick and never waits on
    /// a device or the network, so the UI thread may call it.
    fn high_contrast(&self) -> bool;
}

/// A setting that changes only when told: off for a build that cannot ask
/// the system, or switched by a test.
#[derive(Debug, Default)]
pub struct FixedContrast {
    high: AtomicBool,
}

impl FixedContrast {
    /// High contrast off.
    #[must_use]
    pub fn standard() -> Self {
        Self::default()
    }

    /// High contrast on.
    #[must_use]
    pub fn high() -> Self {
        Self {
            high: AtomicBool::new(true),
        }
    }

    /// Turn high contrast on or off, as the user would in the system.
    pub fn set_high(&self, high: bool) {
        self.high.store(high, Ordering::Relaxed);
    }
}

impl SystemContrast for FixedContrast {
    fn high_contrast(&self) -> bool {
        self.high.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fixed_setting_answers_what_it_was_told() {
        assert!(!FixedContrast::standard().high_contrast());
        let fixed = FixedContrast::high();
        let port: &dyn SystemContrast = &fixed;
        assert!(port.high_contrast());
        fixed.set_high(false);
        assert!(!port.high_contrast());
    }
}
