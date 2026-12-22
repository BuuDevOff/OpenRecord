//! Whether the user turned high contrast on in the system (ADR-0157).
//!
//! On Windows, [`SystemHighContrast`] reads the `HCF_HIGHCONTRASTON` flag
//! of `SPI_GETHIGHCONTRAST` (a contrast theme is active). macOS ("Increase
//! contrast", `NSWorkspace.accessibilityDisplayShouldIncreaseContrast`) and
//! Linux (the desktop's high-contrast theme) are not read yet: there it
//! always answers off, and the interface keeps its standard palette.

use openrecord_application::ports::system_contrast::SystemContrast;

#[cfg(windows)]
mod win32;

/// The system's high-contrast setting.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemHighContrast;

impl SystemContrast for SystemHighContrast {
    fn high_contrast(&self) -> bool {
        #[cfg(windows)]
        {
            win32::high_contrast_on()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setting_reads_without_failing_and_holds_still() {
        // What the machine running the test has set is not known; reading
        // it twice in a row gives the same answer.
        let port: &dyn SystemContrast = &SystemHighContrast;
        assert_eq!(port.high_contrast(), port.high_contrast());
        #[cfg(not(windows))]
        assert!(!port.high_contrast(), "not read outside Windows");
    }
}
