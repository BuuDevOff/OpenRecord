//! The user's preferences that outlive a session (`TASK.md` 3.4, 11.7e).
//!
//! The window's appearance, which the Appearance page of Settings edits,
//! whether Open Record looks for a newer version when it starts
//! (ADR-0036), which the Updates page edits, the folder chosen for
//! recordings and the pattern their files are named with, which the
//! Recording page edits, the virtual camera's
//! name (ADR-0033), which the Virtual camera page edits, and the canvas
//! set (ADR-0130), which the Video page edits. The output choices of the
//! Recording page are kept here too (ADR-0149): the container recordings
//! are written in (ADR-0123), the replay buffer's length and memory cap
//! (ADR-0121) and the automatic remux (ADR-0122). So is the mode the
//! audio routing is edited in, Simple or Advanced (ADR-0153). The types are
//! plain data, so that the storage adapter can validate and version them
//! without knowing the UI's theme types.

use std::path::{Path, PathBuf};

use openrecord_domain::canvas::CanvasSet;
use openrecord_domain::naming::FileNameTemplate;

use crate::errors::ApplicationError;
use crate::ports::muxing::Container;
use crate::ports::recorder::RecordingContainer;
use crate::ports::virtual_camera::CameraName;
use crate::services::remux::AutoRemux;
use crate::services::replay_buffer::ReplaySettings;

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

/// The replay buffer's length and memory cap as the user set them
/// (ADR-0121, ADR-0149): whole seconds, and whole MiB. Valid within the
/// bounds of [`ReplaySettings`]: 1 to 1200 seconds, 1 to 4096 MiB. An
/// adapter refuses to store or return anything else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ReplayPreferences {
    /// How many seconds a replay save holds.
    pub seconds: u32,
    /// The memory the buffer may take, in MiB.
    pub max_mib: u32,
}

impl ReplayPreferences {
    /// The longest replay, in seconds.
    pub const MAX_SECONDS: u32 = ReplaySettings::MAX_SECONDS;
    /// The smallest memory cap, in MiB: [`ReplaySettings::MIN_BYTES`].
    pub const MIN_MIB: u32 = 1;
    /// The largest memory cap, in MiB: [`ReplaySettings::MAX_BYTES`].
    pub const MAX_MIB: u32 = 4096;
    /// The defaults of [`ReplaySettings`]: 15 seconds in 64 MiB.
    pub const DEFAULT: Self = Self {
        seconds: ReplaySettings::DEFAULT_SECONDS,
        max_mib: 64,
    };

    /// Whether the length and the cap are within their bounds.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        (1..=Self::MAX_SECONDS).contains(&self.seconds)
            && (Self::MIN_MIB..=Self::MAX_MIB).contains(&self.max_mib)
    }

    /// The replay buffer's settings, or `None` when these are not
    /// [valid](Self::is_valid).
    #[must_use]
    pub fn settings(&self) -> Option<ReplaySettings> {
        ReplaySettings::new(self.seconds, u64::from(self.max_mib) * MIB).ok()
    }
}

impl Default for ReplayPreferences {
    fn default() -> Self {
        Self::DEFAULT
    }
}

const MIB: u64 = 1024 * 1024;

/// The containers an automatic remux may target: classic MP4 alone, the
/// only target of the remuxer (ADR-0122).
pub const AUTO_REMUX_TARGETS: [Container; 1] = [Container::Mp4];

/// Whether `policy` may be kept: off, or a remux to one of
/// [`AUTO_REMUX_TARGETS`].
#[must_use]
pub fn is_valid_auto_remux(policy: AutoRemux) -> bool {
    match policy {
        AutoRemux::Off => true,
        AutoRemux::To(target) => AUTO_REMUX_TARGETS.contains(&target),
    }
}

/// How the audio routing is edited (TASK.md 6.1z, ADR-0153). Both modes
/// edit the same routing document; the mode only chooses the view, so
/// switching it never changes the routing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AudioRoutingMode {
    /// A short list of the microphones, the desktop audio and the
    /// applications, each with its volume, its mute and the tracks it
    /// reaches.
    Simple,
    /// The routing matrix and the patchbay. The mode shown while the
    /// user has chosen none, so the Audio page looks as it did before
    /// the modes existed.
    #[default]
    Advanced,
}

impl AudioRoutingMode {
    /// Both modes, in the order the switch shows them.
    pub const ALL: [Self; 2] = [Self::Simple, Self::Advanced];
}

/// How much the interface moves, as the user chose it (`TASK.md` 11.8,
/// ADR-0161).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MotionChoice {
    /// As the system says: reduced while the user has turned the system's
    /// animations off, full otherwise or when the system cannot be asked.
    #[default]
    System,
    /// Transitions and entrances play, whatever the system says.
    Full,
    /// Changes show at once, whatever the system says.
    Reduced,
}

impl MotionChoice {
    /// Every choice, in the order the Display section shows them.
    pub const ALL: [Self; 3] = [Self::System, Self::Full, Self::Reduced];

    /// Whether the interface reduces its motion under this choice, while
    /// the system says `system_reduces` (`None` when it cannot be asked).
    #[must_use]
    pub fn reduces(self, system_reduces: Option<bool>) -> bool {
        match self {
            Self::System => system_reduces.unwrap_or(false),
            Self::Full => false,
            Self::Reduced => true,
        }
    }
}

/// How finely the preview stage draws the program (ADR-0095): a share of
/// the stage's physical pixels on each side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PreviewDetail {
    /// Every physical pixel of the stage.
    #[default]
    Full,
    /// Three quarters of the stage's size on each side.
    Balanced,
    /// Half of the stage's size on each side.
    Low,
}

/// The interface scales the user may pick, in percent of the design
/// sizes, smallest first (ADR-0161).
pub const UI_SCALE_STEPS: [u16; 6] = [80, 90, 100, 110, 125, 150];

/// The display settings of Settings > Appearance > Display (`TASK.md`
/// 11.8, ADR-0161): the interface scale, the motion and the preview
/// detail. The layout of the Production tab is kept with the workspace
/// instead (ADR-0041).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DisplaySettings {
    /// The interface scale, in percent: one of [`UI_SCALE_STEPS`].
    pub ui_scale: u16,
    /// How much the interface moves.
    pub motion: MotionChoice,
    /// How finely the preview stage draws the program.
    pub preview: PreviewDetail,
}

impl DisplaySettings {
    /// The interface at its design size, motion as the system says, the
    /// preview at full detail.
    pub const DEFAULT: Self = Self {
        ui_scale: 100,
        motion: MotionChoice::System,
        preview: PreviewDetail::Full,
    };

    /// Whether the scale is one of [`UI_SCALE_STEPS`].
    #[must_use]
    pub fn is_valid(&self) -> bool {
        UI_SCALE_STEPS.contains(&self.ui_scale)
    }
}

impl Default for DisplaySettings {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// The sentence of a store that cannot keep an output choice.
const NOT_KEPT: &str = "this preferences store does not keep the output choices";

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

    /// The container recordings are written in (ADR-0123), or `None` when
    /// the user kept the default, fragmented MP4.
    ///
    /// Added after the other preferences: a store that does not keep it
    /// reads as `None`.
    fn recording_container(&self) -> Result<Option<RecordingContainer>, ApplicationError> {
        Ok(None)
    }

    /// Keep `container` for the next recordings, or go back to the
    /// default with `None`. A store that does not keep it refuses,
    /// changing nothing.
    fn save_recording_container(
        &self,
        container: Option<RecordingContainer>,
    ) -> Result<(), ApplicationError> {
        let _ = container;
        Err(ApplicationError::NotImplemented(NOT_KEPT))
    }

    /// The replay buffer's length and memory cap (ADR-0121), or `None`
    /// when the user kept the defaults. Never an invalid value: an
    /// adapter refuses to store or return one. A store that does not keep
    /// them reads as `None`.
    fn replay_preferences(&self) -> Result<Option<ReplayPreferences>, ApplicationError> {
        Ok(None)
    }

    /// Keep `replay`, or go back to the defaults with `None`. Fails
    /// without changing anything when it is not
    /// [valid](ReplayPreferences::is_valid), or when the store does not
    /// keep it.
    fn save_replay_preferences(
        &self,
        replay: Option<ReplayPreferences>,
    ) -> Result<(), ApplicationError> {
        let _ = replay;
        Err(ApplicationError::NotImplemented(NOT_KEPT))
    }

    /// Whether finished recordings are remuxed on their own (ADR-0122):
    /// off until the user turns it on, and for a store that does not keep
    /// it. Never a target outside [`AUTO_REMUX_TARGETS`].
    fn auto_remux(&self) -> Result<AutoRemux, ApplicationError> {
        Ok(AutoRemux::Off)
    }

    /// Keep `policy`. Fails without changing anything when it is not
    /// [valid](is_valid_auto_remux), or when the store does not keep it.
    fn save_auto_remux(&self, policy: AutoRemux) -> Result<(), ApplicationError> {
        let _ = policy;
        Err(ApplicationError::NotImplemented(NOT_KEPT))
    }

    /// The mode the audio routing is edited in (ADR-0153), or `None` when
    /// the user has not chosen one. A store that does not keep it reads
    /// as `None`.
    fn audio_routing_mode(&self) -> Result<Option<AudioRoutingMode>, ApplicationError> {
        Ok(None)
    }

    /// Keep `mode`. A store that does not keep it refuses, changing
    /// nothing.
    fn save_audio_routing_mode(&self, mode: AudioRoutingMode) -> Result<(), ApplicationError> {
        let _ = mode;
        Err(ApplicationError::NotImplemented(
            "this preferences store does not keep the audio routing mode",
        ))
    }

    /// The display settings (ADR-0161), or `None` when the user has not
    /// changed them. Never an invalid value: an adapter refuses to store
    /// or return one. A store that does not keep them reads as `None`.
    fn display_settings(&self) -> Result<Option<DisplaySettings>, ApplicationError> {
        Ok(None)
    }

    /// Keep `display`. Fails without changing anything when it is not
    /// [valid](DisplaySettings::is_valid), or when the store does not
    /// keep it.
    fn save_display_settings(&self, display: DisplaySettings) -> Result<(), ApplicationError> {
        let _ = display;
        Err(ApplicationError::NotImplemented(
            "this preferences store does not keep the display settings",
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
    fn replay_preferences_follow_the_bounds_of_the_replay_buffer() {
        let defaults = ReplayPreferences::DEFAULT;
        assert!(defaults.is_valid());
        assert_eq!(defaults.settings(), Some(ReplaySettings::default()));
        // The same bounds as the buffer's, in its units.
        assert_eq!(
            u64::from(ReplayPreferences::MIN_MIB) * MIB,
            ReplaySettings::MIN_BYTES
        );
        assert_eq!(
            u64::from(ReplayPreferences::MAX_MIB) * MIB,
            ReplaySettings::MAX_BYTES
        );
        assert_eq!(ReplayPreferences::MAX_SECONDS, ReplaySettings::MAX_SECONDS);
        let replay = |seconds, max_mib| ReplayPreferences { seconds, max_mib };
        for valid in [replay(1, 1), replay(1200, 4096), replay(30, 256)] {
            assert!(valid.is_valid(), "{valid:?}");
            let settings = valid.settings().expect("settings");
            assert_eq!(settings.seconds(), valid.seconds);
            assert_eq!(settings.max_bytes(), u64::from(valid.max_mib) * MIB);
        }
        for invalid in [
            replay(0, 64),
            replay(1201, 64),
            replay(15, 0),
            replay(15, 4097),
        ] {
            assert!(!invalid.is_valid(), "{invalid:?}");
            assert_eq!(invalid.settings(), None, "{invalid:?}");
        }
    }

    #[test]
    fn an_automatic_remux_may_target_classic_mp4_only() {
        assert!(is_valid_auto_remux(AutoRemux::Off));
        assert!(is_valid_auto_remux(AutoRemux::To(Container::Mp4)));
        for refused in [
            Container::FMp4,
            Container::Mkv,
            Container::WebM,
            Container::Mov,
        ] {
            assert!(!is_valid_auto_remux(AutoRemux::To(refused)), "{refused}");
        }
    }

    #[test]
    fn a_store_without_the_output_choices_answers_the_defaults_and_refuses_saves() {
        struct Bare;
        impl PreferencesStore for Bare {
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
        let bare = Bare;
        assert_eq!(bare.recording_container().unwrap(), None);
        assert_eq!(bare.replay_preferences().unwrap(), None);
        assert_eq!(bare.auto_remux().unwrap(), AutoRemux::Off);
        assert!(bare
            .save_recording_container(Some(RecordingContainer::Matroska))
            .is_err());
        assert!(bare.save_replay_preferences(None).is_err());
        assert!(bare.save_auto_remux(AutoRemux::Off).is_err());
        assert_eq!(bare.audio_routing_mode().unwrap(), None);
        assert!(bare
            .save_audio_routing_mode(AudioRoutingMode::Simple)
            .is_err());
    }

    #[test]
    fn the_audio_routing_mode_is_advanced_until_the_user_chooses() {
        assert_eq!(AudioRoutingMode::default(), AudioRoutingMode::Advanced);
        assert_eq!(
            AudioRoutingMode::ALL,
            [AudioRoutingMode::Simple, AudioRoutingMode::Advanced]
        );
        let store = crate::in_memory::InMemoryPreferencesStore::default();
        assert_eq!(store.audio_routing_mode().unwrap(), None);
        store
            .save_audio_routing_mode(AudioRoutingMode::Simple)
            .unwrap();
        assert_eq!(
            store.audio_routing_mode().unwrap(),
            Some(AudioRoutingMode::Simple)
        );
    }

    #[test]
    fn the_motion_choice_follows_the_system_unless_overridden() {
        assert_eq!(MotionChoice::default(), MotionChoice::System);
        assert!(!MotionChoice::System.reduces(None));
        assert!(!MotionChoice::System.reduces(Some(false)));
        assert!(MotionChoice::System.reduces(Some(true)));
        for system in [None, Some(false), Some(true)] {
            assert!(!MotionChoice::Full.reduces(system), "{system:?}");
            assert!(MotionChoice::Reduced.reduces(system), "{system:?}");
        }
    }

    #[test]
    fn display_settings_scale_by_their_steps_from_80_to_150_percent() {
        assert_eq!(DisplaySettings::default(), DisplaySettings::DEFAULT);
        assert!(DisplaySettings::DEFAULT.is_valid());
        assert_eq!(UI_SCALE_STEPS.first(), Some(&80));
        assert_eq!(UI_SCALE_STEPS.last(), Some(&150));
        assert!(UI_SCALE_STEPS.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(UI_SCALE_STEPS.contains(&100));
        for ui_scale in UI_SCALE_STEPS {
            let settings = DisplaySettings {
                ui_scale,
                ..DisplaySettings::DEFAULT
            };
            assert!(settings.is_valid(), "{ui_scale}");
        }
        for ui_scale in [0, 79, 95, 151, 200] {
            let settings = DisplaySettings {
                ui_scale,
                ..DisplaySettings::DEFAULT
            };
            assert!(!settings.is_valid(), "{ui_scale}");
        }
    }

    #[test]
    fn the_in_memory_store_keeps_valid_display_settings_only() {
        let store = crate::in_memory::InMemoryPreferencesStore::default();
        assert_eq!(store.display_settings().unwrap(), None);
        let chosen = DisplaySettings {
            ui_scale: 125,
            motion: MotionChoice::Reduced,
            preview: PreviewDetail::Low,
        };
        store.save_display_settings(chosen).unwrap();
        assert_eq!(store.display_settings().unwrap(), Some(chosen));
        let refused = store.save_display_settings(DisplaySettings {
            ui_scale: 175,
            ..chosen
        });
        assert!(refused.is_err());
        assert_eq!(store.display_settings().unwrap(), Some(chosen));
        // A store that does not keep them reads none and refuses a save.
        assert_eq!(Older.display_settings().unwrap(), None);
        assert!(matches!(
            Older.save_display_settings(chosen),
            Err(ApplicationError::NotImplemented(_))
        ));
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
