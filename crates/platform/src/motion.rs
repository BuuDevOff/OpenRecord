//! Whether the user turned the system's animations off (ADR-0161).
//!
//! On Windows, [`SystemAnimations`] reads `SPI_GETCLIENTAREAANIMATION`,
//! the switch of Settings > Accessibility > Visual effects > Animation
//! effects. macOS ("Reduce motion",
//! `NSWorkspace.accessibilityDisplayShouldReduceMotion`) and Linux (the
//! desktop's animation setting) are not read yet: there it answers that
//! it cannot tell, and motion stays full under the System choice.

use openrecord_application::ports::system_motion::SystemMotion;

#[cfg(windows)]
mod win32;

/// The system's animation setting.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemAnimations;

impl SystemMotion for SystemAnimations {
    fn reduces_motion(&self) -> Option<bool> {
        #[cfg(windows)]
        {
            win32::animations_on().map(|on| !on)
        }
        #[cfg(not(windows))]
        {
            None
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
        let port: &dyn SystemMotion = &SystemAnimations;
        assert_eq!(port.reduces_motion(), port.reduces_motion());
        #[cfg(windows)]
        assert!(port.reduces_motion().is_some(), "Windows always answers");
        #[cfg(not(windows))]
        assert_eq!(port.reduces_motion(), None, "not read outside Windows");
    }
}
