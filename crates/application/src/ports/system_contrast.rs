//! Whether the user asked the system for high contrast, or for less
//! transparency (ADR-0157).
//!
//! The interface follows it by drawing the high-contrast variant of its
//! theme: opaque surfaces and stronger text, outlines and focus ring; and
//! less transparency by drawing the opaque form of its glass. Both are
//! states of the system, never saved with the preferences.

use std::sync::atomic::{AtomicBool, Ordering};

/// The system's high-contrast and transparency settings.
pub trait SystemContrast: Send + Sync {
    /// Whether high contrast is on. `false` when the system has no such
    /// setting or cannot be asked. Reading it is quick and never waits on
    /// a device or the network, so the UI thread may call it.
    fn high_contrast(&self) -> bool;

    /// Whether the user turned the system's transparency effects off.
    /// `false` when the system has no such setting or cannot be asked. As
    /// quick to read as [`SystemContrast::high_contrast`].
    fn reduces_transparency(&self) -> bool {
        false
    }
}

/// A setting that changes only when told: off for a build that cannot ask
/// the system, or switched by a test.
#[derive(Debug, Default)]
pub struct FixedContrast {
    high: AtomicBool,
    opaque: AtomicBool,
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
            opaque: AtomicBool::new(false),
        }
    }

    /// Turn high contrast on or off, as the user would in the system.
    pub fn set_high(&self, high: bool) {
        self.high.store(high, Ordering::Relaxed);
    }

    /// Turn the transparency effects off or on, as the user would in the
    /// system.
    pub fn set_reduces_transparency(&self, reduces: bool) {
        self.opaque.store(reduces, Ordering::Relaxed);
    }
}

impl SystemContrast for FixedContrast {
    fn high_contrast(&self) -> bool {
        self.high.load(Ordering::Relaxed)
    }

    fn reduces_transparency(&self) -> bool {
        self.opaque.load(Ordering::Relaxed)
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

    #[test]
    fn a_fixed_setting_reduces_transparency_only_when_told() {
        let fixed = FixedContrast::high();
        let port: &dyn SystemContrast = &fixed;
        assert!(!port.reduces_transparency());
        fixed.set_reduces_transparency(true);
        assert!(port.reduces_transparency());
        fixed.set_reduces_transparency(false);
        assert!(!port.reduces_transparency());
    }

    #[test]
    fn a_system_that_cannot_say_keeps_its_transparency() {
        struct ContrastOnly;
        impl SystemContrast for ContrastOnly {
            fn high_contrast(&self) -> bool {
                true
            }
        }
        assert!(!ContrastOnly.reduces_transparency());
    }
}
