//! The user's preferences that outlive a session (`TASK.md` 3.4, 11.7e).
//!
//! The window's appearance, which the Appearance page of Settings edits,
//! and whether Open Record looks for a newer version when it starts
//! (ADR-0036), which the Updates page edits. The types are plain data, so
//! that the storage adapter can validate and version them without knowing
//! the UI's theme types.

use crate::errors::ApplicationError;

/// The two glass themes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AppearanceTheme {
    /// Dark glass.
    Dark,
    /// Light glass.
    Light,
}

/// What the operating system blurs the window's backdrop with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BackdropMaterial {
    /// The content behind the window, blurred.
    Acrylic,
    /// Windows 11 Mica: tinted by the wallpaper only.
    Mica,
}

/// The window's appearance as the user set it. Every percentage is within
/// `0..=100`: an adapter refuses to store or return anything else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AppearancePreferences {
    /// Active theme.
    pub theme: AppearanceTheme,
    /// Opacity of the window background tint, in percent.
    pub window_opacity: u8,
    /// Background blur, in percent.
    pub blur: u8,
    /// What the backdrop is blurred with.
    pub material: BackdropMaterial,
    /// Strength of the glow around active controls, in percent.
    pub glow: u8,
    /// Strength of the lights behind the glass, in percent.
    pub light: u8,
    /// Opaque surfaces instead of glass.
    pub opaque: bool,
    /// Preview canvases drawn opaque, so the desktop never shows through
    /// them, whatever the window opacity.
    pub opaque_canvases: bool,
    /// Glass panels catch a light from where the pointer is, besides their
    /// fixed sheen.
    pub pointer_sheen: bool,
}

impl AppearancePreferences {
    /// Whether every percentage is within `0..=100`.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        [self.window_opacity, self.blur, self.glow, self.light]
            .iter()
            .all(|percent| *percent <= 100)
    }
}

/// Where preferences are kept.
///
/// The `save_` methods may sync the disk: call them from a background
/// executor, never from the UI thread.
pub trait PreferencesStore: Send + Sync {
    /// The saved appearance, or `None` when none was saved.
    fn appearance(&self) -> Result<Option<AppearancePreferences>, ApplicationError>;

    /// Save `appearance`, replacing the saved one. Fails without changing
    /// anything when a percentage is above 100.
    fn save_appearance(&self, appearance: AppearancePreferences) -> Result<(), ApplicationError>;

    /// Whether Open Record looks for a newer version when it starts. On
    /// until the user turns it off.
    fn checks_for_updates(&self) -> Result<bool, ApplicationError>;

    /// Turn the look for a newer version at startup on or off.
    fn save_checks_for_updates(&self, on: bool) -> Result<(), ApplicationError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_percentage_above_one_hundred_is_invalid() {
        let valid = AppearancePreferences {
            theme: AppearanceTheme::Dark,
            window_opacity: 100,
            blur: 0,
            material: BackdropMaterial::Mica,
            glow: 20,
            light: 50,
            opaque: false,
            opaque_canvases: true,
            pointer_sheen: false,
        };
        assert!(valid.is_valid());
        for invalid in [
            AppearancePreferences {
                window_opacity: 101,
                ..valid
            },
            AppearancePreferences { blur: 255, ..valid },
            AppearancePreferences { glow: 101, ..valid },
            AppearancePreferences {
                light: 101,
                ..valid
            },
        ] {
            assert!(!invalid.is_valid(), "{invalid:?}");
        }
    }
}
