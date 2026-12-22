//! The user's preferences that outlive a session (`TASK.md` 3.4, 11.7e).
//!
//! The window's appearance, which the Appearance page of Settings edits,
//! whether Open Record looks for a newer version when it starts
//! (ADR-0036), which the Updates page edits, the folder chosen for
//! recordings and the pattern their files are named with, which the
//! Recording page edits, the virtual camera's
//! name (ADR-0033), which the Virtual camera page edits, and the canvas
//! set (ADR-0130), which the Video page edits. The types are
//! plain data, so that the storage adapter can validate and version them
//! without knowing the UI's theme types.

use std::path::{Path, PathBuf};

use openrecord_domain::canvas::CanvasSet;
use openrecord_domain::naming::FileNameTemplate;

use crate::errors::ApplicationError;
use crate::ports::virtual_camera::CameraName;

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

/// The free-space levels of Record (ADR-0084), in whole GiB: a note under
/// Record below `warn_below_gib`, and a stop before the disk is full below
/// `stop_below_gib`. The time terms of the thresholds (ten minutes and one
/// minute of writing) and the 256 MiB reserve are not settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DiskSpaceLimits {
    /// Record says space is low below this many GiB.
    pub warn_below_gib: u16,
    /// Record stops below this many GiB, before the disk is full.
    pub stop_below_gib: u16,
}

impl DiskSpaceLimits {
    /// The largest level, in GiB.
    pub const MAX_GIB: u16 = 1024;

    /// The levels of `SpaceThresholds::DEFAULT`: 4 GiB and 1 GiB.
    pub const DEFAULT: Self = Self {
        warn_below_gib: 4,
        stop_below_gib: 1,
    };

    /// Whether `1 <= stop < warn <= MAX_GIB`: Record stops at 1 GiB at
    /// least, and warns before it stops.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        1 <= self.stop_below_gib
            && self.stop_below_gib < self.warn_below_gib
            && self.warn_below_gib <= Self::MAX_GIB
    }

    /// The thresholds of these levels, with the default time terms.
    #[must_use]
    pub fn thresholds(&self) -> crate::ports::volume_space::SpaceThresholds {
        const GIB: u64 = 1024 * 1024 * 1024;
        let defaults = crate::ports::volume_space::SpaceThresholds::DEFAULT;
        crate::ports::volume_space::SpaceThresholds {
            low_floor: u64::from(self.warn_below_gib) * GIB,
            low_seconds: defaults.low_seconds,
            critical_floor: u64::from(self.stop_below_gib) * GIB,
            critical_seconds: defaults.critical_seconds,
        }
    }
}

impl Default for DiskSpaceLimits {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Whether `folder` may be kept as the recordings folder: an absolute
/// path. A relative one would depend on the working directory of each
/// launch.
#[must_use]
pub fn is_valid_recordings_folder(folder: &Path) -> bool {
    folder.is_absolute()
}

/// Where preferences are kept.
///
/// The `save_*` methods may sync the disk: call them from a background
/// executor, never from the UI thread. Saving one preference keeps the
/// others as they are.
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
    /// The folder chosen for recordings, or `None` when none was chosen
    /// and recordings go to the default folder.
    fn recordings_folder(&self) -> Result<Option<PathBuf>, ApplicationError>;

    /// Keep `folder` as the recordings folder, or go back to the default
    /// with `None`. Fails without changing anything when the folder is not
    /// [valid](is_valid_recordings_folder) or cannot be stored.
    fn save_recordings_folder(&self, folder: Option<&Path>) -> Result<(), ApplicationError>;

    /// The pattern recordings are named with, or `None` when none was
    /// chosen and they get the default names.
    fn file_name_template(&self) -> Result<Option<FileNameTemplate>, ApplicationError>;

    /// Keep `template` as the pattern recordings are named with, or go
    /// back to the default names with `None`.
    fn save_file_name_template(
        &self,
        template: Option<&FileNameTemplate>,
    ) -> Result<(), ApplicationError>;

    /// The saved name of the virtual camera, or `None` when none was
    /// saved.
    fn camera_name(&self) -> Result<Option<CameraName>, ApplicationError>;

    /// Save the name of the virtual camera, replacing the saved one.
    fn save_camera_name(&self, name: &CameraName) -> Result<(), ApplicationError>;

    /// The free-space levels of Record, or `None` when the user kept the
    /// defaults. Never an invalid value: an adapter refuses to store or
    /// return one.
    fn disk_space_limits(&self) -> Result<Option<DiskSpaceLimits>, ApplicationError>;

    /// Keep `limits`, or go back to the defaults with `None`.
    fn save_disk_space_limits(
        &self,
        limits: Option<DiskSpaceLimits>,
    ) -> Result<(), ApplicationError>;

    /// The canvases of the profile (ADR-0130), or `None` when the user
    /// kept the standard set ([`CanvasSet::standard`]). A set is valid by
    /// construction, so an adapter never returns an invalid one.
    ///
    /// Added after the other preferences: a store that does not keep
    /// canvases reads as `None`.
    fn canvas_set(&self) -> Result<Option<CanvasSet>, ApplicationError> {
        Ok(None)
    }

    /// Keep `set`, or go back to the standard set with `None`. Saving one
    /// preference keeps the others.
    ///
    /// A store that does not keep canvases refuses, changing nothing.
    fn save_canvas_set(&self, set: Option<&CanvasSet>) -> Result<(), ApplicationError> {
        let _ = set;
        Err(ApplicationError::NotImplemented(
            "this preferences store does not keep canvases",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_space_limits_warn_before_they_stop_at_one_gib_at_least() {
        assert!(DiskSpaceLimits::DEFAULT.is_valid());
        assert_eq!(
            DiskSpaceLimits::DEFAULT.thresholds(),
            crate::ports::volume_space::SpaceThresholds::DEFAULT
        );
        let limits = |warn, stop| DiskSpaceLimits {
            warn_below_gib: warn,
            stop_below_gib: stop,
        };
        assert!(limits(2, 1).is_valid());
        assert!(limits(1024, 1023).is_valid());
        for invalid in [limits(4, 0), limits(4, 4), limits(3, 4), limits(1025, 1)] {
            assert!(!invalid.is_valid(), "{invalid:?}");
        }
        let thresholds = limits(20, 5).thresholds();
        assert_eq!(thresholds.low_floor, 20 * 1024 * 1024 * 1024);
        assert_eq!(thresholds.critical_floor, 5 * 1024 * 1024 * 1024);
        assert!(thresholds.is_valid());
    }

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

    /// A store written before canvases were kept: only the required
    /// methods.
    struct Older;

    impl PreferencesStore for Older {
        fn appearance(&self) -> Result<Option<AppearancePreferences>, ApplicationError> {
            Ok(None)
        }
        fn save_appearance(&self, _: AppearancePreferences) -> Result<(), ApplicationError> {
            Ok(())
        }
        fn checks_for_updates(&self) -> Result<bool, ApplicationError> {
            Ok(true)
        }
        fn save_checks_for_updates(&self, _: bool) -> Result<(), ApplicationError> {
            Ok(())
        }
        fn recordings_folder(&self) -> Result<Option<PathBuf>, ApplicationError> {
            Ok(None)
        }
        fn save_recordings_folder(&self, _: Option<&Path>) -> Result<(), ApplicationError> {
            Ok(())
        }
        fn file_name_template(&self) -> Result<Option<FileNameTemplate>, ApplicationError> {
            Ok(None)
        }
        fn save_file_name_template(
            &self,
            _: Option<&FileNameTemplate>,
        ) -> Result<(), ApplicationError> {
            Ok(())
        }
        fn camera_name(&self) -> Result<Option<CameraName>, ApplicationError> {
            Ok(None)
        }
        fn save_camera_name(&self, _: &CameraName) -> Result<(), ApplicationError> {
            Ok(())
        }
        fn disk_space_limits(&self) -> Result<Option<DiskSpaceLimits>, ApplicationError> {
            Ok(None)
        }
        fn save_disk_space_limits(
            &self,
            _: Option<DiskSpaceLimits>,
        ) -> Result<(), ApplicationError> {
            Ok(())
        }
    }

    #[test]
    fn a_store_that_keeps_no_canvases_reads_the_standard_set_and_refuses_a_save() {
        assert_eq!(Older.canvas_set().unwrap(), None);
        let refused = Older.save_canvas_set(Some(&CanvasSet::standard()));
        assert!(
            matches!(refused, Err(ApplicationError::NotImplemented(_))),
            "{refused:?}"
        );
        assert_eq!(Older.canvas_set().unwrap(), None);
    }

    #[test]
    fn the_in_memory_store_keeps_a_canvas_set_until_reset() {
        use openrecord_domain::canvas::CanvasSetup;

        let store = crate::in_memory::InMemoryPreferencesStore::default();
        assert_eq!(store.canvas_set().unwrap(), None);
        let mut set = CanvasSet::standard();
        set.apply_setup(CanvasSetup::MobileOnly).unwrap();
        store.save_canvas_set(Some(&set)).unwrap();
        assert_eq!(store.canvas_set().unwrap(), Some(set));
        store.save_canvas_set(None).unwrap();
        assert_eq!(store.canvas_set().unwrap(), None);
    }
    #[test]
    fn only_an_absolute_recordings_folder_is_kept() {
        let absolute = if cfg!(windows) {
            Path::new(r"D:\Recordings")
        } else {
            Path::new("/media/recordings")
        };
        assert!(is_valid_recordings_folder(absolute));
        assert!(!is_valid_recordings_folder(Path::new("Recordings")));
        assert!(!is_valid_recordings_folder(Path::new("")));
    }
}
