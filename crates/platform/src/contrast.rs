//! Whether the user turned high contrast on in the system, or its
//! transparency effects off (ADR-0157).
//!
//! On Windows, [`SystemHighContrast`] reads the `HCF_HIGHCONTRASTON` flag
//! of `SPI_GETHIGHCONTRAST` (a contrast theme is active) and the switch
//! "Transparency effects" of Settings > Personalization > Colors, which
//! Windows keeps as `EnableTransparency` under the current user's
//! `Themes\Personalize` key; the value is read, never written. macOS
//! ("Increase contrast" and "Reduce transparency", `NSWorkspace`) and Linux
//! (the desktop's high-contrast theme) are not read yet: there it always
//! answers off, and the interface keeps its standard palette.

use openrecord_application::ports::system_contrast::SystemContrast;

#[cfg(windows)]
mod win32;

/// The system's high-contrast and transparency settings.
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

    fn reduces_transparency(&self) -> bool {
        #[cfg(windows)]
        {
            turned_off(win32::transparency_effects())
        }
        #[cfg(not(windows))]
        {
            false
        }
    }
}

/// Whether the stored switch says off. A value never written (the switch
/// was never touched) or that cannot be read is the system's default: on.
#[cfg(windows)]
fn turned_off(stored: Option<u32>) -> bool {
    stored == Some(0)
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
        assert_eq!(port.reduces_transparency(), port.reduces_transparency());
        #[cfg(not(windows))]
        assert!(!port.reduces_transparency(), "not read outside Windows");
    }

    #[cfg(windows)]
    #[test]
    fn only_a_switch_stored_as_off_reduces_transparency() {
        assert!(turned_off(Some(0)));
        assert!(!turned_off(Some(1)));
        assert!(!turned_off(None), "never written: the effects are on");
    }

    #[cfg(windows)]
    #[test]
    fn the_transparency_switch_is_read_as_windows_stores_it() {
        // Not known what this machine has set, only that a value which is
        // there is the switch's 0 or 1.
        assert!(win32::transparency_effects().is_none_or(|stored| stored <= 1));
    }
}
