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
//! audio routing is edited in, Simple or Advanced (ADR-0153), and the
//! keyboard shortcuts the user changed on the Hotkeys page (ADR-0160),
//! and the canvases and audio tracks recordings record (ADR-0191),
//! where the main window was (ADR-0206), and the Instant Delay settings
//! (`delay.rs`, ADR-0225), the interface language and what the startup
//! recovery is told (`startup.rs`, ADR-0249). The types are
//! plain data, so that the storage adapter can validate and version them
//! without knowing the UI's theme types.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use openrecord_domain::canvas::CanvasSet;
use openrecord_domain::naming::FileNameTemplate;

use crate::errors::ApplicationError;
use crate::ports::muxing::Container;
use crate::ports::recorder::{RecordingCodec, RecordingContainer, RecordingSelection};
use crate::ports::virtual_camera::CameraName;
use crate::services::encoder_settings::output::OutputVideoSettings;
use crate::services::recording::SplitLimits;
use crate::services::remux::AutoRemux;
use crate::services::replay_buffer::ReplaySettings;

mod clips;
mod delay;
mod delay_effects;
mod delay_live;
mod delay_plan;
mod delay_policy;
mod plugin_hotkeys;
mod processing;
mod startup;
mod upkeep;

pub use clips::{ClipCanvases, ClipLength, ClipPreferences, CLIP_LENGTHS};
pub use startup::{is_valid_language_tag, RecoveryPreferences, MAX_LANGUAGE_TAG};

pub use upkeep::{
    default_reserve_mib, is_valid_keep_days, is_valid_reserve_mib, reserve_bytes_of,
    DEFAULT_KEEP_DAYS, MAX_KEEP_DAYS, MAX_RESERVE_MIB, MIN_KEEP_DAYS, MIN_RESERVE_MIB,
};

pub use delay_effects::{
    DelayEffectsPreferences, DelayFiller, MAX_CATCH_UP, MAX_REPLAYS, MAX_SLOW_MOTION, MIN_CATCH_UP,
    MIN_SLOW_MOTION,
};

pub use delay_plan::{DelayPlanPreferences, DestinationDelaySetting, MAX_DESTINATION_DELAYS};

pub use delay_live::{DelayLivePreferences, WarnedInput, MAX_KEPT_LIVE};

pub use delay_policy::{
    DelayFailure, DelayPolicyPreferences, DelayProfile, DelayStorageMode, MAX_DELAY_DISK_GIB,
    MAX_DELAY_MEMORY_MIB, MIN_DELAY_MEMORY_MIB,
};

pub use plugin_hotkeys::{PluginHotkeys, MAX_PLUGIN_HOTKEYS};

pub use processing::{thread_choices, ProcessingPreferences, MAX_SOFTWARE_THREADS};

pub use delay::{
    check_preset_name, is_large_drop, DelayPreferences, PresetError, UserDelayPreset,
    LARGE_DROP_MIN_SECONDS, LARGE_DROP_SECONDS, MAX_DELAY_PRESETS, MAX_PRESET_NAME_CHARS,
};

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
/// minute of writing) are not settings; the size of the reserve is another
/// one ([`PreferencesStore::emergency_reserve_mib`]).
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

    /// These with clips of `seconds`. The memory cap grows with the length
    /// at the rate of the defaults (about 30 Mbit/s), up to the largest
    /// cap. It only bounds what the buffer takes, so a larger one stays.
    #[must_use]
    pub fn with_length(self, seconds: u32) -> Self {
        let usual = Self::DEFAULT;
        let needed = seconds
            .saturating_mul(usual.max_mib)
            .div_ceil(usual.seconds)
            .min(Self::MAX_MIB);
        Self {
            seconds,
            max_mib: if seconds == self.seconds {
                self.max_mib
            } else {
                self.max_mib.max(needed)
            },
        }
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

/// When recordings move on to a new file (TASK.md 8.1f, ADR-0176): after
/// so many minutes recorded, after so many MiB written, or whichever comes
/// first. Splitting is off when no value is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FileSplitting {
    /// Minutes recorded into a file, pauses excluded, before the next one
    /// starts.
    pub minutes: Option<u32>,
    /// Encoded audio and video, in MiB, a file holds before the next one
    /// starts.
    pub max_mib: Option<u32>,
}

impl FileSplitting {
    /// The longest file, in minutes: a day.
    pub const MAX_MINUTES: u32 = 24 * 60;
    /// The smallest file, in MiB, so that a slip of the keyboard cannot
    /// cut a recording into a file per second.
    pub const MIN_MIB: u32 = 100;
    /// The largest file, in MiB: 1 TiB.
    pub const MAX_MIB: u32 = 1024 * 1024;

    /// Whether at least one limit is set and each one set is within its
    /// bounds.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        (self.minutes.is_some() || self.max_mib.is_some())
            && self
                .minutes
                .is_none_or(|minutes| (1..=Self::MAX_MINUTES).contains(&minutes))
            && self
                .max_mib
                .is_none_or(|mib| (Self::MIN_MIB..=Self::MAX_MIB).contains(&mib))
    }

    /// The limits a split recording follows, or `None` when these are not
    /// [valid](Self::is_valid).
    #[must_use]
    pub fn limits(&self) -> Option<SplitLimits> {
        self.is_valid().then(|| SplitLimits {
            max_bytes: self.max_mib.map(|mib| u64::from(mib) * MIB),
            max_duration: self
                .minutes
                .map(|minutes| std::time::Duration::from_mins(u64::from(minutes))),
        })
    }
}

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

/// The opt-in adaptive resource policy (`TASK.md` 13, ADR-0220): whether
/// Open Record may lower what it costs while the machine is loaded, and
/// how far. Off until the user turns it on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AdaptivePolicyPreferences {
    /// Whether the policy acts at all.
    pub enabled: bool,
    /// Whether the policy may lower the stream's bitrate while a recording
    /// shares the stream's encoder (ADR-0090), which lowers the
    /// recording's bitrate too. Off by default: without it the policy
    /// never changes a recording.
    pub may_lower_recording: bool,
    /// The lowest share of the stream's configured bitrate the policy may
    /// go down to, in percent.
    pub stream_floor_percent: u8,
}

impl AdaptivePolicyPreferences {
    /// The lowest floor the user may choose, in percent.
    pub const MIN_STREAM_FLOOR_PERCENT: u8 = 25;
    /// Off, never the recording, and at most half the stream's bitrate
    /// taken away when turned on.
    pub const DEFAULT: Self = Self {
        enabled: false,
        may_lower_recording: false,
        stream_floor_percent: 50,
    };

    /// Whether the floor is from [`Self::MIN_STREAM_FLOOR_PERCENT`] to
    /// 100.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        (Self::MIN_STREAM_FLOOR_PERCENT..=100).contains(&self.stream_floor_percent)
    }
}

impl Default for AdaptivePolicyPreferences {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// The largest window side and the farthest window corner from the
/// desktop's origin kept, in logical pixels, either way.
pub const MAX_WINDOW_EXTENT: i32 = 32_768;
/// The longest display identifier kept, in bytes.
pub const MAX_DISPLAY_ID_LEN: usize = 64;

/// Where the main window was, how big and whether it was maximized, kept
/// across restarts (`TASK.md` 3.3, ADR-0206). The bounds are the window's
/// restored bounds, in logical pixels in the desktop's coordinates, also
/// while it is maximized; `display` names the display it was on by the
/// identifier the system keeps for it across restarts, when it gave one.
/// Whether the window fits a display of this start is decided when it
/// opens, from the displays there are then.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WindowPlacement {
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width, at least 1.
    pub width: i32,
    /// Height, at least 1.
    pub height: i32,
    /// Whether the window was maximized.
    pub maximized: bool,
    /// The display it was on: 1 to [`MAX_DISPLAY_ID_LEN`] ASCII letters,
    /// digits or `-`.
    pub display: Option<String>,
}

impl WindowPlacement {
    /// Whether the sides are 1 to [`MAX_WINDOW_EXTENT`], the corner within
    /// [`MAX_WINDOW_EXTENT`] of the origin either way, and the display
    /// identifier, if any, of the allowed characters and length.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let extent = -MAX_WINDOW_EXTENT..=MAX_WINDOW_EXTENT;
        let side = 1..=MAX_WINDOW_EXTENT;
        extent.contains(&self.x)
            && extent.contains(&self.y)
            && side.contains(&self.width)
            && side.contains(&self.height)
            && self.display.as_deref().is_none_or(|id| {
                !id.is_empty()
                    && id.len() <= MAX_DISPLAY_ID_LEN
                    && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
    }
}

/// The most shortcuts the user may change; more cannot be kept.
pub const MAX_HOTKEY_OVERRIDES: usize = 64;
/// The longest identifier of an action whose shortcut is kept, in bytes.
pub const MAX_HOTKEY_ACTION_LEN: usize = 96;
/// The longest keystroke kept, in bytes.
pub const MAX_HOTKEY_KEYS_LEN: usize = 48;

/// Whether `action` may name an action whose shortcut is kept: 1 to
/// [`MAX_HOTKEY_ACTION_LEN`] ASCII letters, digits, `:`, `_` or `.`, such
/// as `production::ToggleRecord`.
#[must_use]
pub fn is_valid_hotkey_action(action: &str) -> bool {
    (1..=MAX_HOTKEY_ACTION_LEN).contains(&action.len())
        && action
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.'))
}

/// Whether `keys` may be kept as a shortcut: one keystroke of 1 to
/// [`MAX_HOTKEY_KEYS_LEN`] visible ASCII characters, such as
/// `ctrl-alt-r`. Whether the interface can bind it is its own check.
#[must_use]
pub fn is_valid_hotkey_keys(keys: &str) -> bool {
    (1..=MAX_HOTKEY_KEYS_LEN).contains(&keys.len())
        && keys.bytes().all(|byte| byte.is_ascii_graphic())
}

/// The keyboard shortcuts the user changed (`TASK.md` 11.7, ADR-0160):
/// for each changed action, by its stable identifier, the keystroke
/// chosen in place of its default, in GPUI syntax (`ctrl-alt-r`). An
/// action the user did not change, or reset, is absent. Plain text, so
/// that the storage adapter needs no interface type; the interface
/// decides which keys it binds and refuses conflicts.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HotkeyOverrides {
    keys: BTreeMap<String, String>,
}

impl HotkeyOverrides {
    /// No shortcut changed.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The keys chosen for `action`, or `None` when it keeps its default.
    #[must_use]
    pub fn get(&self, action: &str) -> Option<&str> {
        self.keys.get(action).map(String::as_str)
    }

    /// Choose `keys` for `action`. Returns `false`, changing nothing,
    /// when either is not valid ([`is_valid_hotkey_action`],
    /// [`is_valid_hotkey_keys`]) or when [`MAX_HOTKEY_OVERRIDES`] actions
    /// are changed already and `action` is not one of them.
    pub fn set(&mut self, action: &str, keys: &str) -> bool {
        if !is_valid_hotkey_action(action) || !is_valid_hotkey_keys(keys) {
            return false;
        }
        if !self.keys.contains_key(action) && self.keys.len() >= MAX_HOTKEY_OVERRIDES {
            return false;
        }
        self.keys.insert(action.to_owned(), keys.to_owned());
        true
    }

    /// Give `action` its default back. Returns the keys it had.
    pub fn remove(&mut self, action: &str) -> Option<String> {
        self.keys.remove(action)
    }

    /// Every changed action with its keys, by identifier.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.keys
            .iter()
            .map(|(action, keys)| (action.as_str(), keys.as_str()))
    }

    /// How many actions are changed.
    #[must_use]
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    /// Whether every action keeps its default.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// Whether the set may be kept: at most [`MAX_HOTKEY_OVERRIDES`]
    /// actions, each identifier and keystroke valid, and no keystroke
    /// given to two actions.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let mut seen = std::collections::BTreeSet::new();
        self.keys.len() <= MAX_HOTKEY_OVERRIDES
            && self.keys.iter().all(|(action, keys)| {
                is_valid_hotkey_action(action)
                    && is_valid_hotkey_keys(keys)
                    && seen.insert(keys.as_str())
            })
    }
}

/// The shortcuts the user lets work while Open Record is in the
/// background (ADR-0248): the identifiers of their actions, as
/// [`HotkeyOverrides`] names them (`production::ToggleRecord`). At most
/// [`MAX_HOTKEY_OVERRIDES`], each [valid](is_valid_hotkey_action). The
/// interface decides which actions may work in the background and on
/// which keys.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BackgroundHotkeys {
    actions: BTreeSet<String>,
}

impl BackgroundHotkeys {
    /// No shortcut works in the background.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether `action` works in the background.
    #[must_use]
    pub fn contains(&self, action: &str) -> bool {
        self.actions.contains(action)
    }

    /// Let `action` work in the background. Returns `false`, changing
    /// nothing, when the identifier is not valid or when
    /// [`MAX_HOTKEY_OVERRIDES`] actions are in the set already.
    pub fn insert(&mut self, action: &str) -> bool {
        if !is_valid_hotkey_action(action) {
            return false;
        }
        if !self.actions.contains(action) && self.actions.len() >= MAX_HOTKEY_OVERRIDES {
            return false;
        }
        self.actions.insert(action.to_owned());
        true
    }

    /// Keep `action` to the window again. Returns whether it was in the
    /// set.
    pub fn remove(&mut self, action: &str) -> bool {
        self.actions.remove(action)
    }

    /// Every action in the set, in order.
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.actions.iter().map(String::as_str)
    }

    /// How many actions are in the set.
    #[must_use]
    pub fn len(&self) -> usize {
        self.actions.len()
    }

    /// Whether no shortcut works in the background.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.actions.is_empty()
    }

    /// Whether the set may be kept: at most [`MAX_HOTKEY_OVERRIDES`]
    /// actions, each identifier valid.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.actions.len() <= MAX_HOTKEY_OVERRIDES
            && self
                .actions
                .iter()
                .all(|action| is_valid_hotkey_action(action))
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

    /// The video codec of the recordings (ADR-0343): the automatic
    /// choice (ADR-0435) until the user makes another, and for a store that does not keep it.
    fn recording_codec(&self) -> Result<RecordingCodec, ApplicationError> {
        Ok(RecordingCodec::default())
    }

    /// Keep `codec` for the next recordings. A store that does not keep it
    /// refuses, changing nothing.
    fn save_recording_codec(&self, codec: RecordingCodec) -> Result<(), ApplicationError> {
        let _ = codec;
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

    /// When recordings move on to a new file (ADR-0176), or `None` when
    /// they are not split, the default. Never an invalid value: an adapter
    /// refuses to store or return one. A store that does not keep it reads
    /// as `None`.
    fn file_splitting(&self) -> Result<Option<FileSplitting>, ApplicationError> {
        Ok(None)
    }

    /// Keep `splitting`, or stop splitting with `None`. Fails without
    /// changing anything when it is not [valid](FileSplitting::is_valid),
    /// or when the store does not keep it.
    fn save_file_splitting(
        &self,
        splitting: Option<FileSplitting>,
    ) -> Result<(), ApplicationError> {
        let _ = splitting;
        Err(ApplicationError::NotImplemented(NOT_KEPT))
    }

    /// The canvases and audio tracks recordings record (TASK.md 8.1f,
    /// ADR-0191), or `None` when the user has not chosen: the PC canvas
    /// and every track. Never an invalid value: an adapter refuses to
    /// store or return one. A store that does not keep it reads as
    /// `None`.
    fn recording_selection(&self) -> Result<Option<RecordingSelection>, ApplicationError> {
        Ok(None)
    }

    /// Keep `selection`, or go back to the default with `None`. Fails
    /// without changing anything when it is not
    /// [valid](RecordingSelection::is_valid), or when the store does not
    /// keep it.
    fn save_recording_selection(
        &self,
        selection: Option<&RecordingSelection>,
    ) -> Result<(), ApplicationError> {
        let _ = selection;
        Err(ApplicationError::NotImplemented(
            "this preferences store does not keep what recordings record",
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

    /// The keyboard shortcuts the user changed (ADR-0160), empty when
    /// every action keeps its default. Never an invalid set: an adapter
    /// refuses to store or return one. A store that does not keep them
    /// reads as empty.
    fn hotkey_overrides(&self) -> Result<HotkeyOverrides, ApplicationError> {
        Ok(HotkeyOverrides::new())
    }

    /// Keep `overrides` in place of the saved ones. Fails without
    /// changing anything when the set is not
    /// [valid](HotkeyOverrides::is_valid), or when the store does not
    /// keep shortcuts.
    fn save_hotkey_overrides(&self, overrides: &HotkeyOverrides) -> Result<(), ApplicationError> {
        let _ = overrides;
        Err(ApplicationError::NotImplemented(
            "this preferences store does not keep shortcuts",
        ))
    }

    /// Where the main window was when it last moved or changed size
    /// (ADR-0206), or `None` when it never did. Never an invalid value: an
    /// adapter refuses to store or return one. A store that does not keep
    /// it reads as `None`.
    fn window_placement(&self) -> Result<Option<WindowPlacement>, ApplicationError> {
        Ok(None)
    }

    /// Keep `placement`. Fails without changing anything when it is not
    /// [valid](WindowPlacement::is_valid), or when the store does not
    /// keep it.
    fn save_window_placement(&self, placement: &WindowPlacement) -> Result<(), ApplicationError> {
        let _ = placement;
        Err(ApplicationError::NotImplemented(
            "this preferences store does not keep where the window was",
        ))
    }

    /// The adaptive resource policy (ADR-0220), or `None` when the user
    /// has not changed it: off. Never an invalid value: an adapter refuses
    /// to store or return one. A store that does not keep it reads as
    /// `None`.
    fn adaptive_policy(&self) -> Result<Option<AdaptivePolicyPreferences>, ApplicationError> {
        Ok(None)
    }

    /// Keep `policy`. Fails without changing anything when it is not
    /// [valid](AdaptivePolicyPreferences::is_valid), or when the store
    /// does not keep it.
    fn save_adaptive_policy(
        &self,
        policy: AdaptivePolicyPreferences,
    ) -> Result<(), ApplicationError> {
        let _ = policy;
        Err(ApplicationError::NotImplemented(
            "this preferences store does not keep the adaptive policy",
        ))
    }

    /// The Instant Delay settings (ADR-0225), or `None` when the user has
    /// not changed them: [`DelayPreferences::DEFAULT`]. Never invalid
    /// settings: an adapter refuses to store or return them. A store that
    /// does not keep them reads as `None`.
    fn delay_preferences(&self) -> Result<Option<DelayPreferences>, ApplicationError> {
        Ok(None)
    }

    /// Keep `settings`. Fails without changing anything when they are not
    /// [valid](DelayPreferences::is_valid), or when the store does not
    /// keep them.
    fn save_delay_preferences(&self, settings: &DelayPreferences) -> Result<(), ApplicationError> {
        let _ = settings;
        Err(ApplicationError::NotImplemented(
            "this preferences store does not keep the Instant Delay settings",
        ))
    }

    /// Which delay each destination plays and the Competitive Protection
    /// minimum (ADR-0282), or `None` when the user has not changed them:
    /// [`DelayPlanPreferences::DEFAULT`]. Never an invalid plan: an
    /// adapter refuses to store or return one. A store that does not keep
    /// it reads as `None`.
    fn delay_plan(&self) -> Result<Option<DelayPlanPreferences>, ApplicationError> {
        Ok(None)
    }

    /// Keep `plan`. Fails without changing anything when it is not
    /// [valid](DelayPlanPreferences::is_valid), or when the store does
    /// not keep it.
    fn save_delay_plan(&self, plan: &DelayPlanPreferences) -> Result<(), ApplicationError> {
        let _ = plan;
        Err(ApplicationError::NotImplemented(
            "this preferences store does not keep the delay of each destination",
        ))
    }

    /// The Instant Delay profile, where the delayed content waits and the
    /// budgets (ADR-0302), or `None` when the user has not changed them:
    /// [`DelayPolicyPreferences::DEFAULT`]. Never an invalid policy: an
    /// adapter refuses to store or return one. A store that does not keep
    /// it reads as `None`.
    fn delay_policy(&self) -> Result<Option<DelayPolicyPreferences>, ApplicationError> {
        Ok(None)
    }

    /// Keep `policy`. Fails without changing anything when it is not
    /// [valid](DelayPolicyPreferences::is_valid), or when the store does
    /// not keep it.
    fn save_delay_policy(&self, policy: DelayPolicyPreferences) -> Result<(), ApplicationError> {
        let _ = policy;
        Err(ApplicationError::NotImplemented(
            "this preferences store does not keep how the delay is stored",
        ))
    }

    /// What Instant Delay plays while the delayed content does not, and how
    /// it moves inside that content (ADR-0301), or `None` when the user has
    /// not changed it: [`DelayEffectsPreferences::DEFAULT`]. Never invalid
    /// ones: an adapter refuses to store or return them. A store that does
    /// not keep them reads as `None`.
    fn delay_effects(&self) -> Result<Option<DelayEffectsPreferences>, ApplicationError> {
        Ok(None)
    }

    /// Keep `effects`. Fails without changing anything when they are not
    /// [valid](DelayEffectsPreferences::is_valid), or when the store does
    /// not keep them.
    fn save_delay_effects(
        &self,
        effects: &DelayEffectsPreferences,
    ) -> Result<(), ApplicationError> {
        let _ = effects;
        Err(ApplicationError::NotImplemented(
            "this preferences store does not keep what the delay plays",
        ))
    }

    /// The sources kept live past Instant Delay (ADR-0243), or `None` when
    /// the user has not chosen: none. Never an invalid choice: an adapter
    /// refuses to store or return one. A store that does not keep it reads
    /// as `None`.
    fn delay_live(&self) -> Result<Option<DelayLivePreferences>, ApplicationError> {
        Ok(None)
    }

    /// Keep `live`. Fails without changing anything when it is not
    /// [valid](DelayLivePreferences::is_valid), or when the store does not
    /// keep it.
    fn save_delay_live(&self, live: &DelayLivePreferences) -> Result<(), ApplicationError> {
        let _ = live;
        Err(ApplicationError::NotImplemented(
            "this preferences store does not keep the sources kept live",
        ))
    }

    /// The folder chosen for the Instant Delay ring file (ADR-0242), or
    /// `None` when none was chosen and the ring goes to the default folder
    /// in the per-user cache. Never a relative path: an adapter refuses
    /// to store or return one. A store that does not keep it reads as
    /// `None`.
    fn delay_folder(&self) -> Result<Option<PathBuf>, ApplicationError> {
        Ok(None)
    }

    /// Keep `folder` for the ring file, or go back to the default with
    /// `None`. Fails without changing anything when the folder is not
    /// [valid](is_valid_recordings_folder) (an absolute path), or when
    /// the store does not keep it.
    fn save_delay_folder(&self, folder: Option<&Path>) -> Result<(), ApplicationError> {
        let _ = folder;
        Err(ApplicationError::NotImplemented(
            "this preferences store does not keep the delay folder",
        ))
    }

    /// The folder chosen for repaired copies (ADR-0344), or `None` when
    /// none was chosen and a copy goes next to its recording. Never a
    /// relative path. A store that does not keep it reads as `None`.
    fn repaired_copies_folder(&self) -> Result<Option<PathBuf>, ApplicationError> {
        Ok(None)
    }

    /// Keep `folder` for repaired copies, or go back to next to each
    /// recording with `None`. Fails without changing anything when the
    /// folder is not [valid](is_valid_recordings_folder) (an absolute
    /// path), or when the store does not keep it.
    fn save_repaired_copies_folder(&self, folder: Option<&Path>) -> Result<(), ApplicationError> {
        let _ = folder;
        Err(ApplicationError::NotImplemented(
            "this preferences store does not keep the folder of repaired copies",
        ))
    }

    /// The size chosen for the emergency reserve, in MiB (ADR-0344), or
    /// `None` for the default. Always [valid](is_valid_reserve_mib). A
    /// store that does not keep it reads as `None`.
    fn emergency_reserve_mib(&self) -> Result<Option<u32>, ApplicationError> {
        Ok(None)
    }

    /// Keep `mib` as the size of the emergency reserve, or go back to the
    /// default with `None`. Fails without changing anything when it is not
    /// [valid](is_valid_reserve_mib), or when the store does not keep it.
    fn save_emergency_reserve_mib(&self, mib: Option<u32>) -> Result<(), ApplicationError> {
        let _ = mib;
        Err(ApplicationError::NotImplemented(
            "this preferences store does not keep the size of the emergency reserve",
        ))
    }

    /// How many days Open Record keeps the working files it made for
    /// itself (ADR-0344), or `None`, the default, when it removes none by
    /// age. Always [valid](is_valid_keep_days). A store that does not keep
    /// it reads as `None`.
    fn keep_days(&self) -> Result<Option<u32>, ApplicationError> {
        Ok(None)
    }

    /// Keep working files `days` days, or stop removing them by age with
    /// `None`. Fails without changing anything when it is not
    /// [valid](is_valid_keep_days), or when the store does not keep it.
    fn save_keep_days(&self, days: Option<u32>) -> Result<(), ApplicationError> {
        let _ = days;
        Err(ApplicationError::NotImplemented(
            "this preferences store does not keep how long working files are kept",
        ))
    }

    /// The language the user chose for the interface (ADR-0118,
    /// ADR-0249), as a primary language subtag such as `fr`, or `None`
    /// for System: follow the computer's display languages. Never an
    /// invalid tag: an adapter refuses to store or return one. A store
    /// that does not keep it reads as `None`.
    fn interface_language(&self) -> Result<Option<String>, ApplicationError> {
        Ok(None)
    }

    /// Keep `tag` as the interface language, or go back to System with
    /// `None`. Fails without changing anything when the tag is not
    /// [valid](is_valid_language_tag), or when the store does not keep
    /// it.
    fn save_interface_language(&self, tag: Option<&str>) -> Result<(), ApplicationError> {
        let _ = tag;
        Err(ApplicationError::NotImplemented(
            "this preferences store does not keep the interface language",
        ))
    }

    /// What the startup recovery is told (ADR-0249), or `None` when the
    /// user has not changed it: [`RecoveryPreferences::DEFAULT`]. A store
    /// that does not keep it reads as `None`.
    fn recovery_preferences(&self) -> Result<Option<RecoveryPreferences>, ApplicationError> {
        Ok(None)
    }

    /// Keep `recovery`. Fails without changing anything when the store
    /// does not keep it.
    fn save_recovery_preferences(
        &self,
        recovery: RecoveryPreferences,
    ) -> Result<(), ApplicationError> {
        let _ = recovery;
        Err(ApplicationError::NotImplemented(
            "this preferences store does not keep the recovery settings",
        ))
    }

    /// The video encoder settings of Settings > Output (ADR-0245), or
    /// `None` when the user has not changed them: the stream default of
    /// the encoder in use. Never invalid settings
    /// ([`OutputVideoSettings::is_valid`]): an adapter refuses to store or
    /// return them. A store that does not keep them reads as `None`.
    fn output_video(&self) -> Result<Option<OutputVideoSettings>, ApplicationError> {
        Ok(None)
    }

    /// Keep `settings`. Fails without changing anything when they are not
    /// [valid](OutputVideoSettings::is_valid), or when the store does not
    /// keep them.
    fn save_output_video(&self, settings: OutputVideoSettings) -> Result<(), ApplicationError> {
        let _ = settings;
        Err(ApplicationError::NotImplemented(
            "this preferences store does not keep the output encoder settings",
        ))
    }

    /// The graphics card and the threads chosen on the Advanced page
    /// (ADR-0345): both automatic until the user chooses, and for a store
    /// that does not keep them. Always
    /// [valid](ProcessingPreferences::is_valid).
    fn processing(&self) -> Result<ProcessingPreferences, ApplicationError> {
        Ok(ProcessingPreferences::default())
    }

    /// Keep `processing`. Fails without changing anything when it is not
    /// [valid](ProcessingPreferences::is_valid), or when the store does not
    /// keep it.
    fn save_processing(&self, processing: ProcessingPreferences) -> Result<(), ApplicationError> {
        let _ = processing;
        Err(ApplicationError::NotImplemented(
            "this preferences store does not keep the graphics card and the threads",
        ))
    }

    /// Whether background events (a replay saved, a remux finished, a
    /// channel that dropped, a recording stopped for low disk space) are
    /// told to the system too while the window is not in front
    /// (ADR-0247): on until the user turns it off, and for a store that
    /// does not keep it.
    fn system_notifications(&self) -> Result<bool, ApplicationError> {
        Ok(true)
    }

    /// Keep `on`. A store that does not keep it refuses, changing
    /// nothing.
    fn save_system_notifications(&self, on: bool) -> Result<(), ApplicationError> {
        let _ = on;
        Err(ApplicationError::NotImplemented(
            "this preferences store does not keep the system notifications switch",
        ))
    }

    /// Whether the controls of several audio tracks are shown (ADR-0471):
    /// off until the user turns it on, and for a store that does not keep
    /// it. Off, the interface speaks of one track while the routing holds
    /// one; a routing that holds several shows them whatever this says, so
    /// that nothing a user made is hidden.
    fn multitrack(&self) -> Result<bool, ApplicationError> {
        Ok(false)
    }

    /// Keep `on`. A store that does not keep it refuses, changing
    /// nothing.
    fn save_multitrack(&self, on: bool) -> Result<(), ApplicationError> {
        let _ = on;
        Err(ApplicationError::NotImplemented(
            "this preferences store does not keep the multitrack switch",
        ))
    }

    /// Whether the last moments are kept ready for a clip with no recording
    /// and no stream (ADR-0364): off until the user turns it on, and for a
    /// store that does not keep it, as it captures the scene and its sound.
    fn clipping(&self) -> Result<bool, ApplicationError> {
        Ok(false)
    }

    /// Keep `on`. A store that does not keep it refuses, changing
    /// nothing.
    fn save_clipping(&self, on: bool) -> Result<(), ApplicationError> {
        let _ = on;
        Err(ApplicationError::NotImplemented(
            "this preferences store does not keep the clips switch",
        ))
    }

    /// How clips are saved and what tells the user about them; the
    /// defaults for a store that does not keep it. Never invalid: an
    /// adapter refuses to store or return such a value.
    fn clip_preferences(&self) -> Result<ClipPreferences, ApplicationError> {
        Ok(ClipPreferences::default())
    }

    /// Keep `clips`. Fails without changing anything when it is not
    /// [valid](ClipPreferences::is_valid), or when the store does not keep
    /// it.
    fn save_clip_preferences(&self, clips: &ClipPreferences) -> Result<(), ApplicationError> {
        let _ = clips;
        Err(ApplicationError::NotImplemented(
            "this preferences store does not keep the choices about clips",
        ))
    }

    /// The shortcuts that work while Open Record is in the background
    /// (ADR-0248), empty until the user switches one on. Never an invalid
    /// set: an adapter refuses to store or return one. A store that does
    /// not keep them reads as empty.
    fn background_hotkeys(&self) -> Result<BackgroundHotkeys, ApplicationError> {
        Ok(BackgroundHotkeys::new())
    }

    /// Keep `hotkeys` in place of the saved set. Fails without changing
    /// anything when the set is not [valid](BackgroundHotkeys::is_valid),
    /// or when the store does not keep it.
    fn save_background_hotkeys(&self, hotkeys: &BackgroundHotkeys) -> Result<(), ApplicationError> {
        let _ = hotkeys;
        Err(ApplicationError::NotImplemented(
            "this preferences store does not keep the background shortcuts",
        ))
    }

    /// The shortcuts of the actions of plugins (ADR-0462), none at first. A
    /// store that does not keep them reads as none.
    fn plugin_hotkeys(&self) -> Result<PluginHotkeys, ApplicationError> {
        Ok(PluginHotkeys::default())
    }

    /// Keep `hotkeys` in place of the saved ones. Fails without changing
    /// anything when the store does not keep them.
    fn save_plugin_hotkeys(&self, hotkeys: &PluginHotkeys) -> Result<(), ApplicationError> {
        let _ = hotkeys;
        Err(ApplicationError::NotImplemented(
            "this preferences store does not keep the shortcuts of plugins",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_placement_is_kept_within_its_bounds() {
        let good = WindowPlacement {
            x: -1_920,
            y: 0,
            width: 1_440,
            height: 900,
            maximized: true,
            display: Some("6f1c2a4e-0b7d-4c1e-9a52-3d8e7f6a1b20".to_owned()),
        };
        assert!(good.is_valid());
        assert!(WindowPlacement {
            display: None,
            ..good.clone()
        }
        .is_valid());
        let edge = WindowPlacement {
            x: MAX_WINDOW_EXTENT,
            y: -MAX_WINDOW_EXTENT,
            width: MAX_WINDOW_EXTENT,
            height: 1,
            ..good.clone()
        };
        assert!(edge.is_valid());
        for bad in [
            WindowPlacement {
                width: 0,
                ..good.clone()
            },
            WindowPlacement {
                height: -5,
                ..good.clone()
            },
            WindowPlacement {
                width: MAX_WINDOW_EXTENT + 1,
                ..good.clone()
            },
            WindowPlacement {
                x: MAX_WINDOW_EXTENT + 1,
                ..good.clone()
            },
            WindowPlacement {
                y: i32::MIN,
                ..good.clone()
            },
            WindowPlacement {
                display: Some(String::new()),
                ..good.clone()
            },
            WindowPlacement {
                display: Some("a".repeat(MAX_DISPLAY_ID_LEN + 1)),
                ..good.clone()
            },
            WindowPlacement {
                display: Some("C:\\Users".to_owned()),
                ..good.clone()
            },
        ] {
            assert!(!bad.is_valid(), "{bad:?}");
        }
    }

    #[test]
    fn a_store_that_does_not_keep_the_window_placement_says_so() {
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
        assert_eq!(Bare.window_placement().unwrap(), None);
        let placement = WindowPlacement {
            x: 0,
            y: 0,
            width: 960,
            height: 600,
            maximized: false,
            display: None,
        };
        assert!(matches!(
            Bare.save_window_placement(&placement),
            Err(ApplicationError::NotImplemented(_))
        ));
        // Nor the Instant Delay settings: the defaults, and saves refused.
        assert_eq!(Bare.delay_preferences().unwrap(), None);
        assert!(matches!(
            Bare.save_delay_preferences(&DelayPreferences::DEFAULT),
            Err(ApplicationError::NotImplemented(_))
        ));
    }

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
    fn file_splitting_needs_a_limit_within_its_bounds() {
        let splitting = |minutes, max_mib| FileSplitting { minutes, max_mib };
        for valid in [
            splitting(Some(1), None),
            splitting(Some(FileSplitting::MAX_MINUTES), None),
            splitting(None, Some(FileSplitting::MIN_MIB)),
            splitting(None, Some(FileSplitting::MAX_MIB)),
            splitting(Some(60), Some(4_000)),
        ] {
            assert!(valid.is_valid(), "{valid:?}");
        }
        for invalid in [
            splitting(None, None),
            splitting(Some(0), None),
            splitting(Some(FileSplitting::MAX_MINUTES + 1), None),
            splitting(None, Some(FileSplitting::MIN_MIB - 1)),
            splitting(None, Some(FileSplitting::MAX_MIB + 1)),
            splitting(Some(0), Some(4_000)),
        ] {
            assert!(!invalid.is_valid(), "{invalid:?}");
            assert_eq!(invalid.limits(), None);
        }
        let limits = splitting(Some(30), Some(2_048)).limits().unwrap();
        assert_eq!(limits.max_bytes, Some(2_048 * MIB));
        assert_eq!(
            limits.max_duration,
            Some(std::time::Duration::from_mins(30))
        );
        let by_size = splitting(None, Some(100)).limits().unwrap();
        assert_eq!(by_size.max_duration, None);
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
    fn the_adaptive_policy_is_off_by_default_and_never_lowers_a_recording() {
        let policy = AdaptivePolicyPreferences::default();
        assert_eq!(policy, AdaptivePolicyPreferences::DEFAULT);
        assert!(!policy.enabled);
        assert!(!policy.may_lower_recording);
        assert!(policy.is_valid());
        for floor in [25, 50, 100] {
            let policy = AdaptivePolicyPreferences {
                stream_floor_percent: floor,
                ..AdaptivePolicyPreferences::DEFAULT
            };
            assert!(policy.is_valid(), "{floor}");
        }
        for floor in [0, 24, 101, 255] {
            let policy = AdaptivePolicyPreferences {
                stream_floor_percent: floor,
                ..AdaptivePolicyPreferences::DEFAULT
            };
            assert!(!policy.is_valid(), "{floor}");
        }
    }

    #[test]
    fn a_store_that_keeps_no_adaptive_policy_reads_it_off_and_refuses_a_save() {
        assert_eq!(Older.adaptive_policy().unwrap(), None);
        let refused = Older.save_adaptive_policy(AdaptivePolicyPreferences {
            enabled: true,
            ..AdaptivePolicyPreferences::DEFAULT
        });
        assert!(
            matches!(refused, Err(ApplicationError::NotImplemented(_))),
            "{refused:?}"
        );
    }

    #[test]
    fn the_in_memory_store_keeps_a_valid_adaptive_policy_only() {
        let store = crate::in_memory::InMemoryPreferencesStore::default();
        assert_eq!(store.adaptive_policy().unwrap(), None);
        let chosen = AdaptivePolicyPreferences {
            enabled: true,
            may_lower_recording: true,
            stream_floor_percent: 70,
        };
        store.save_adaptive_policy(chosen).unwrap();
        assert_eq!(store.adaptive_policy().unwrap(), Some(chosen));
        let refused = store.save_adaptive_policy(AdaptivePolicyPreferences {
            stream_floor_percent: 10,
            ..chosen
        });
        assert!(refused.is_err());
        assert_eq!(store.adaptive_policy().unwrap(), Some(chosen));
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

    #[test]
    fn hotkey_overrides_keep_valid_actions_and_keys_only() {
        let mut overrides = HotkeyOverrides::new();
        assert!(overrides.is_empty());
        assert!(overrides.set("production::ToggleRecord", "ctrl-alt-r"));
        assert_eq!(
            overrides.get("production::ToggleRecord"),
            Some("ctrl-alt-r")
        );
        assert!(!overrides.set("", "f5"), "an empty identifier");
        assert!(!overrides.set("production toggle", "f5"), "a space");
        assert!(
            !overrides.set("production::ToggleChat", "ctrl-a b"),
            "two keystrokes"
        );
        assert!(!overrides.set("production::ToggleChat", ""), "no keys");
        assert!(!overrides.set("production::ToggleChat", &"f".repeat(49)));
        assert!(!overrides.set(&"a".repeat(97), "f5"));
        assert_eq!(overrides.len(), 1);
        assert!(overrides.is_valid());
        assert_eq!(
            overrides.remove("production::ToggleRecord").as_deref(),
            Some("ctrl-alt-r")
        );
        assert!(overrides.is_empty());
    }

    #[test]
    fn background_hotkeys_keep_valid_actions_only_and_at_most_the_bound() {
        let mut set = BackgroundHotkeys::new();
        assert!(set.is_empty());
        assert!(set.insert("production::ToggleRecord"));
        assert!(set.insert("production::ToggleRecord"), "twice is once");
        assert_eq!(set.len(), 1);
        assert!(set.contains("production::ToggleRecord"));
        for bad in ["", "production ToggleRecord", "café", &"a".repeat(97)] {
            assert!(!set.insert(bad), "{bad:?}");
        }
        assert!(set.is_valid());
        for index in 1..MAX_HOTKEY_OVERRIDES {
            assert!(set.insert(&format!("production::Action{index}")));
        }
        assert_eq!(set.len(), MAX_HOTKEY_OVERRIDES);
        assert!(!set.insert("production::OneMore"), "past the bound");
        assert!(set.insert("production::ToggleRecord"), "already in");
        assert!(set.remove("production::ToggleRecord"));
        assert!(!set.remove("production::ToggleRecord"));
        assert_eq!(set.iter().count(), MAX_HOTKEY_OVERRIDES - 1);
        assert!(set.is_valid());
    }

    #[test]
    fn hotkey_overrides_never_give_one_keystroke_to_two_actions() {
        let mut overrides = HotkeyOverrides::new();
        assert!(overrides.set("production::ToggleRecord", "f9"));
        assert!(overrides.set("production::ToggleChat", "f9"));
        assert!(!overrides.is_valid());
        assert!(overrides.set("production::ToggleChat", "f10"));
        assert!(overrides.is_valid());
        let pairs: Vec<(&str, &str)> = overrides.iter().collect();
        assert_eq!(
            pairs,
            [
                ("production::ToggleChat", "f10"),
                ("production::ToggleRecord", "f9")
            ]
        );
    }

    #[test]
    fn at_most_sixty_four_shortcuts_are_changed() {
        let mut overrides = HotkeyOverrides::new();
        for index in 0..MAX_HOTKEY_OVERRIDES {
            assert!(overrides.set(&format!("action.{index}"), &format!("ctrl-f{index}")));
        }
        assert!(!overrides.set("action.extra", "ctrl-alt-x"));
        assert!(
            overrides.set("action.0", "ctrl-alt-x"),
            "a changed action may change again"
        );
        assert!(overrides.is_valid());
    }

    #[test]
    fn a_store_without_shortcuts_reads_none_and_refuses_to_save() {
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
        assert!(Bare.hotkey_overrides().unwrap().is_empty());
        let mut overrides = HotkeyOverrides::new();
        assert!(overrides.set("production::ToggleRecord", "f9"));
        assert!(matches!(
            Bare.save_hotkey_overrides(&overrides),
            Err(ApplicationError::NotImplemented(_))
        ));
        assert_eq!(Bare.output_video().unwrap(), None);
        assert!(Bare.background_hotkeys().unwrap().is_empty());
        let mut background = BackgroundHotkeys::new();
        assert!(background.insert("production::ToggleRecord"));
        assert!(matches!(
            Bare.save_background_hotkeys(&background),
            Err(ApplicationError::NotImplemented(_))
        ));
        assert!(!Bare.multitrack().unwrap(), "one track until asked");
        assert!(Bare.save_multitrack(true).is_err());
        assert!(Bare.system_notifications().unwrap(), "on by default");
        assert!(!Bare.clipping().unwrap(), "captures nothing by itself");
        assert!(Bare.save_clipping(true).is_err());
        let clips = ClipPreferences::default();
        assert_eq!(Bare.clip_preferences().unwrap(), clips);
        assert!(Bare.save_clip_preferences(&clips).is_err());
        assert!(matches!(
            Bare.save_system_notifications(false),
            Err(ApplicationError::NotImplemented(_))
        ));
        let settings = OutputVideoSettings {
            rate_control: crate::ports::encoding::RateControlModeKind::Cbr,
            bitrate_kbps: 6_000,
            peak_kbps: 6_000,
            quality: 23,
            keyframe_seconds: 2,
            b_frames: 0,
            low_latency: true,
            preset: crate::ports::encoding::QualityPreset::Balanced,
        };
        assert!(matches!(
            Bare.save_output_video(settings),
            Err(ApplicationError::NotImplemented(_))
        ));
    }
}
