//! Whether the user turned the system's animations off (ADR-0161).
//!
//! On Windows, [`SystemAnimations`] reads `SPI_GETCLIENTAREAANIMATION`,
//! the switch of Settings > Accessibility > Visual effects > Animation
//! effects. On macOS it is "Reduce motion" of Accessibility > Display
//! (`NSWorkspace.accessibilityDisplayShouldReduceMotion`), and on Linux
//! what the desktop's Settings portal says (`desktop_settings.rs`,
//! ADR-0398). A desktop that says nothing keeps motion full under the
//! System choice.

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
        #[cfg(target_os = "linux")]
        {
            crate::desktop_settings::DesktopSettings::now().reduced_motion
        }
        #[cfg(target_os = "macos")]
        {
            let workspace = objc2_app_kit::NSWorkspace::sharedWorkspace();
            Some(workspace.accessibilityDisplayShouldReduceMotion())
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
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
        #[cfg(any(windows, target_os = "macos"))]
        assert!(port.reduces_motion().is_some(), "the system always answers");
    }
}
