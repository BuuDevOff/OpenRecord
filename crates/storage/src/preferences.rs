//! The user's preferences in a JSON file, normally
//! [`crate::paths::PREFERENCES_FILE`] in [`crate::paths::config_dir`].
//!
//! The rules of the destination list apply (ADR-0014):
//!
//! - **Writes** are atomic (temporary file, sync, rename) and happen under
//!   one lock. A change reaches memory only after it reached the disk.
//! - **Opening** creates nothing: a missing file means nothing is saved,
//!   and the file and its directory are created by the first write.
//! - **A corrupt file** is moved aside to `preferences.json.corrupt-<unix
//!   seconds>` (with `-1`, `-2`... if that name is taken) and nothing is
//!   saved; the caller is told where the file went. If it cannot be moved,
//!   opening fails, so it is never overwritten.
//! - **A newer format** makes opening fail and leaves the file untouched.
//! - **An older format** is read; the first save over it keeps the file as
//!   `preferences.json.last-v<version>` (`crate::original`), which the
//!   version of Open Record before an update still reads.
//!
//! The composition root opens the file once; two stores over one file are
//! not coordinated and the last writer wins. Every write syncs the disk, so
//! call the port from a background executor, never from the UI thread.
//!
//! Format, version 33:
//!
//! ```json
//! {
//!   "format": "openrecord.preferences",
//!   "version": 33,
//!   "check_for_updates": true,
//!   "appearance": {
//!     "theme": "dark",
//!     "window_opacity": 70,
//!     "blur": 60,
//!     "material": "acrylic",
//!     "glow": 20,
//!     "light": 50,
//!     "opaque": false,
//!     "opaque_canvases": true,
//!     "pointer_sheen": false
//!   },
//!   "recordings_folder": "D:\\Recordings",
//!   "file_name_template": "Take {counter}",
//!   "virtual_camera": {
//!     "name": "Open Record"
//!   },
//!   "disk_space": {
//!     "warn_below_gib": 4,
//!     "stop_below_gib": 1
//!   },
//!   "canvases": {
//!     "next_id": 3,
//!     "canvases": [
//!       {
//!         "id": 1,
//!         "name": "PC",
//!         "mode": "pc",
//!         "width": 1920,
//!         "height": 1080,
//!         "frame_rate": { "num": 60, "den": 1 },
//!         "color": {
//!           "primaries": "bt709",
//!           "transfer": "bt709",
//!           "matrix": "bt709",
//!           "range": "limited"
//!         },
//!         "enabled": true
//!       }
//!     ]
//!   },
//!   "audio_routing_mode": "simple",
//!   "recording_container": "matroska",
//!   "replay_buffer": {
//!     "seconds": 15,
//!     "max_mib": 64
//!   },
//!   "auto_remux": "classic_mp4",
//!   "display": {
//!     "ui_scale": 125,
//!     "motion": "system",
//!     "preview": "balanced"
//!   },
//!   "hotkeys": {
//!     "production::ToggleRecord": "ctrl-alt-r"
//!   },
//!   "file_splitting": {
//!     "minutes": 60,
//!     "max_mib": null
//!   },
//!   "recording_selection": {
//!     "canvases": "both",
//!     "tracks": [3, 5]
//!   },
//!   "window": {
//!     "x": -1920,
//!     "y": 40,
//!     "width": 1440,
//!     "height": 900,
//!     "maximized": false,
//!     "display": "6f1c2a4e-0b7d-4c1e-9a52-3d8e7f6a1b20"
//!   },
//!   "adaptive_policy": {
//!     "enabled": true,
//!     "may_lower_recording": false,
//!     "stream_floor_percent": 50
//!   },
//!   "instant_delay": {
//!     "seconds": 90,
//!     "unit": "minutes_seconds",
//!     "confirm_large_drop": true,
//!     "presets": [
//!       { "name": "Ranked", "seconds": 120, "keys": "ctrl-alt-1" }
//!     ]
//!   },
//!   "delay_folder": "E:\\Delay",
//!   "language": "fr",
//!   "recovery": { "scan_at_start": false },
//!   "background_hotkeys": ["production::ToggleRecord"],
//!   "plugin_hotkeys": { "org.example.timer:start": "ctrl-alt-1" },
//!   "system_notifications": false,
//!   "multitrack": true,
//!   "output_video": {
//!     "rate_control": "cbr",
//!     "bitrate_kbps": 6000,
//!     "peak_kbps": 6000,
//!     "quality": 23,
//!     "keyframe_seconds": 2,
//!     "b_frames": 0,
//!     "low_latency": true,
//!     "preset": "balanced"
//!   },
//!   "delay_plan": {
//!     "per_destination": true,
//!     "minimum_seconds": 120,
//!     "destinations": [
//!       { "id": 3, "seconds": 300, "below_minimum_allowed": false, "protected": null }
//!     ]
//!   },
//!   "delay_policy": {
//!     "profile": "balanced",
//!     "storage": "hybrid",
//!     "memory_mib": 256,
//!     "disk_gib": 4,
//!     "gradual": false,
//!     "save_skipped": false,
//!     "failure": "fill",
//!     "performance": true
//!   },
//!   "delay_effects": {
//!     "filler": { "kind": "scene", "id": 5, "collection": "stream" },
//!     "smart_replays": true,
//!     "broadcast_only": true,
//!     "max_replays": 2,
//!     "replay_sign": true,
//!     "slow_motion_percent": 50,
//!     "catch_up_percent": 125,
//!     "skip_marked": true
//!   },
//!   "delay_live": {
//!     "kept": [{ "input": 2 }, { "bus": 5 }],
//!     "channels": null,
//!     "warned": [{ "input": 2, "name": "Headset" }]
//!   },
//!   "upkeep": {
//!     "repaired_copies_folder": "E:\\Repaired",
//!     "emergency_reserve_mib": 512,
//!     "keep_days": 30
//!   },
//!   "processing": {
//!     "graphics_card": { "vendor_id": 4318, "device_id": 9860, "copy": 0 },
//!     "software_threads": 4
//!   },
//!   "recording_codec": "vp9",
//!   "clipping": false,
//!   "clips": { "canvases": "program", "tracks": [1, 3], "lengths": [15, 30, 60], "game": true,
//!     "notice": true, "sound": false, "with_games": false, "game_folders": true,
//!     "in_background": false, "max_gib": 50 }
//! }
//! ```
//!
//! `clips` holds the choices about saved clips (ADR-0364): the recorded
//! tracks they keep by identifier, increasing (`null` for every one), the
//! three shorter lengths in seconds, 1 to 1200, whether the full-screen
//! game is shown, whether a notice shows and a sound plays, whether clips are
//! kept while a game is open, whether each game has its folder, and the most
//! space they take in GiB, 1 to 100000 (`null` for no limit; ADR-0389). It is `null` while nothing was changed. Version 34 is
//! the same without the last three, and version 33 without `clips`.
//!
//! `clipping` says whether the last moments are kept ready for a clip with
//! no recording and no stream (ADR-0364); `false` until the user turns it
//! on. Version 32 is the same without it, which then reads as `false`.
//!
//! `recording_codec` is the video codec chosen for recordings alone
//! (ADR-0343): `"av1"`, `"vp9"`, `"usual"` for the one of the encoder Record
//! and Go Live share, or `null` for AV1 where it costs the least (ADR-0435).
//! It is kept whatever `recording_container` is, and applies
//! where that container takes it. Another name makes the file corrupt.
//! Version 36 is the same without `"usual"`, for which `null` stood,
//! version 31 without `"av1"` (ADR-0360), and version 30
//! without the field, which then reads as `null`.
//!
//! `processing` holds the choices of Settings > Advanced about the outputs
//! (ADR-0345): the graphics card that composes and encodes, by its PCI
//! numbers and its place among the cards of its model, 0 to 15, never by
//! its name (`null` for the automatic choice), and how many threads a
//! software encoder may use, 1 to 64 (`null` for as many as it chooses). It
//! is `null` while both are automatic. A number out of bounds makes the
//! file corrupt. Version 29 is the same without it, which then reads as
//! `null`.
//!
//! `upkeep` holds what the user chose about the files Open Record writes
//! for itself (ADR-0344): the folder of repaired copies, an absolute path
//! (`null` for next to each recording), the size of the emergency reserve
//! in MiB, 64 to 4096 (`null` for 256), and how many days working files
//! are kept, 1 to 365 (`null` when none is removed by age). It is `null`
//! while nothing was chosen. A relative folder or a number out of bounds
//! makes the file corrupt. Version 28 is the same without it, which then
//! reads as `null`.
//!
//! `delay_live` holds the sources kept live past Instant Delay (ADR-0243,
//! ADR-0302): the inputs and buses, the channels that hear them (`null` for
//! every delayed one) and the inputs of the privacy warning the user
//! answered, by identifier and name. It is `null` until the user chooses:
//! none. A list with an entry twice or more than 64 makes the file corrupt.
//! In `delay_policy`, `gradual` and `save_skipped` say how a lower delay is
//! reached and `failure` what a channel does when its delayed content
//! cannot be used (`"fill"` or `"stop"`). Version 27 is the same without
//! `delay_live` and these three, which then read as `null`, `false`,
//! `false` and `"fill"`.
//!
//! `delay_effects` says what plays beside the delayed content (ADR-0301):
//! the filler while a delay builds (`"replay"`, `"media"` with the full
//! path of its `file`, or `"scene"` with its `id` and the key of its
//! `collection`, without which it does not play while a collection of the
//! library is open), whether the moments replayed are chosen, whether only
//! what the viewers saw is replayed, how often a moment is (0 to 10), the
//! REPLAY sign, the speed of replays (25 to 90, `null` for their own) and
//! of a gradual catch-up (105 to 200, `null` to drop packets), and whether
//! marked spans are jumped over. It is `null`
//! until the user changes it. An unknown kind, a value out of bounds or a
//! relative path makes the file corrupt. Version 26 is the same without
//! it, which then reads as `null`.
//!
//! `delay_policy` says how the delayed content is kept (ADR-0302): the
//! profile (`"competitive"`, `"balanced"` or `"cinematic"`), where the
//! content waits (`"disk"`, `"hybrid"` or `"memory"`), the most memory it
//! may take in MiB (16 to 4096) and the largest ring file in GiB (1 to
//! 64, `null` for no limit but the free space). It is `null` until the
//! user changes it: Competitive, on the disk. An unknown name or a budget
//! out of bounds makes the file corrupt. Version 24 is the same without
//! it, which then reads as `null`, and without the `keys` of a preset of
//! `instant_delay`, which then reads as `null`: no shortcut.
//! `performance` says whether the ring file goes around the system cache
//! (ADR-0414); version 35 is the same without it, which then reads as `true`.
//!
//! `delay_plan` says which delay each destination plays (ADR-0282):
//! one delay for all (the `instant_delay` target) or one each, the
//! Competitive Protection minimum for public destinations in whole
//! seconds (0 when off), and per destination by id its own delay, whether
//! it may play below the minimum and whether Competitive Protection covers
//! it (`null` as its platform says, ADR-0314). Version 25 is the same
//! without `protected`, which then reads as `null`. It is `null` until the user
//! changes it: one delay for all, no minimum. A delay outside 0 to 1200
//! seconds or a destination listed twice makes the file corrupt. Version
//! 23 is the same without it, which then reads as `null`.
//!
//! `output_video` holds the video encoder settings of Settings > Output
//! (ADR-0245, ADR-0263): the rate control (`"cbr"`, `"vbr"`, `"cq"` or
//! `"cqp"`), the bitrate and the peak of a variable bitrate in kbit/s,
//! the constant quality or QP, the keyframe interval in seconds, the
//! B-frames, the low-latency switch and the preset (`"ultra_fast"`,
//! `"fast"`, `"balanced"`, `"high_quality"` or `"placebo"`). It is `null`
//! until the user saves them: the encoder's own defaults. An unknown name
//! or settings that are not valid (`OutputVideoSettings::is_valid`) make
//! the file corrupt. Version 22 is the same without it, which then reads
//! as `null`.
//!
//! `system_notifications` says whether background events are told to the
//! system too while the window is not in front (ADR-0247); `true` until
//! the user turns them off. Version 21 is the same without it, which then
//! reads as `true`.
//!
//! `multitrack` says whether the controls of several audio tracks are
//! shown (ADR-0471); `false` until the user turns them on. Version 38 is
//! the same without it, which then reads as `false`.
//!
//! `plugin_hotkeys` holds the shortcuts the user gave the actions of
//! plugins (ADR-0462), as `hotkeys` holds the others. Version 37 is the same
//! without it, which then reads as `{}`. More than 256, or an action or keys
//! that are not valid, make the file corrupt.
//!
//! `background_hotkeys` lists the shortcuts the user lets work while Open
//! Record is in the background (ADR-0248), by the identifier of their
//! action, in order; it is `[]` while none is. More than 64, or an
//! identifier that is not valid (`is_valid_hotkey_action`), make the file
//! corrupt. Version 20 is the same without it, which then reads as `[]`.
//!
//! `language` is the language chosen for the interface (ADR-0249), a
//! primary BCP 47 language subtag of 2 to 8 lowercase letters; it is
//! `null` while the interface follows the computer's display languages.
//! A tag that is not one makes the file corrupt; a valid tag of a
//! language the interface does not have is kept as it is. `recovery` is
//! what the startup recovery is told (ADR-0249): whether the recordings
//! folder is scanned at start; it is `null` while the user has not
//! changed it, which scans. Version 19 is the same without either,
//! which then read as `null`.
//!
//! `delay_folder` is the folder chosen for the Instant Delay ring file
//! (ADR-0242), an absolute path stored as text; it is `null` while the
//! ring goes to the default folder in the per-user cache. A relative
//! folder makes the file corrupt. Version 18 is the same without it,
//! which then reads as `null`.
//!
//! `instant_delay` holds the Instant Delay settings (ADR-0225): the
//! target delay in whole seconds, 0 to 1200, the unit delays are shown
//! in (`"seconds"` or `"minutes_seconds"`), whether a large drop in
//! protection asks first, and the user's presets in the order they were
//! added, each a name, whole seconds and the shortcut that applies it, in
//! GPUI syntax (`null` for none); it is `null` while the user has
//! not changed them (no delay, in seconds, asking first, no preset). A
//! delay above 1200, negative or with a fraction, an unknown unit, more
//! than 16 presets, a preset name that is empty, longer than 32
//! characters, with spaces around it or a control character, a name
//! twice ignoring case, or a shortcut that is not one or given twice (`DelayPreferences::is_valid`) make the file
//! corrupt. Version 17 is the same without `instant_delay` either, which
//! then reads as `null`.
//! `adaptive_policy` is the opt-in adaptive resource policy (ADR-0220):
//! whether it acts, whether it may lower a recording that shares the
//! stream's encoder, and the lowest share of the stream's bitrate it may
//! go down to, 25 to 100; it is `null` while the user has not changed it
//! (off). A floor out of bounds makes the file corrupt. Version 16 is the
//! same without it, which then reads as `null`.
//! `window` is where the main window was when it last moved or changed
//! size (ADR-0206): its restored bounds in logical pixels in the
//! desktop's coordinates, whether it was maximized and the identifier of
//! its display, `null` when the system gave none; it is `null` until the
//! window first moves. A side outside 1 to 32768, a corner farther than
//! 32768 from the origin or a display identifier that is not 1 to 64
//! ASCII letters, digits or `-` (`WindowPlacement::is_valid`) make the
//! file corrupt. Version 15 is the same without it, which then reads as
//! `null`.
//! `recording_selection` says what recordings record (ADR-0191): the
//! canvases (`"pc"`, `"mobile"` or `"both"`, two files from one start)
//! and the audio tracks, by routing track identifier in increasing order,
//! or `null` for every track the routing records; it is `null` while the
//! user has not chosen (the PC canvas, every track). Version 14 is the
//! same without it, which then reads as `null`.
//! `file_splitting` says when recordings move on to a new file (ADR-0176):
//! after so many minutes, after so many MiB, or whichever comes first; it
//! is `null` while recordings are not split. Version 13 is the same
//! without it, which then reads as `null`.
//! `hotkeys` holds the shortcuts the user changed on the Hotkeys page
//! (ADR-0160): each changed action's identifier with the keystroke chosen
//! in place of its default, in GPUI syntax; an action the user did not
//! change is absent. Version 12 is also without `hotkeys`, which then
//! reads as `{}`: every action keeps its default.
//! Version 11 is also without `display` (ADR-0161), which then reads
//! as `null`: the interface at 100 %, motion as the system says and the
//! preview at full detail. Version 10 is the same without the output
//! choices (ADR-0149):
//! `recording_container` and `replay_buffer` then read as `null`, the
//! defaults (fragmented MP4; 15 seconds in 64 MiB), and `auto_remux` as
//! `null`, off. Version 9 also lacks `audio_routing_mode` (ADR-0153), which
//! then reads as `null`: no mode chosen. Version 8 also lacks `canvases`
//! (ADR-0130), which then reads as `null`: the standard set. Version 7 also lacks `disk_space`
//! (ADR-0084), which then reads as `null`. Version 6 also lacks `file_name_template` (`TASK.md` 8.1f),
//! which then reads as `null`. Version 5 also lacks `virtual_camera`
//! (ADR-0033), which then reads as `null`. Version 4 also lacks `recordings_folder`, which then
//! reads as `null`. Version 3 also lacks `pointer_sheen`, which then reads
//! as `false`, its default. Version 2 also lacks `check_for_updates` and
//! version 1 also `opaque_canvases`, which both read as `true`. Older
//! versions are read and rewritten as version 31. Every field is read
//! whenever it is present, so the version 3 files of builds that wrote
//! `recordings_folder` or `virtual_camera` early keep them too.
//!
//! `appearance`, `virtual_camera`, `disk_space`, `canvases` and
//! `audio_routing_mode` (`"simple"` or `"advanced"`) are `null` until the
//! user changes them, `recordings_folder` while recordings go to the default folder,
//! and `file_name_template` while recordings get the default names; a
//! folder is an absolute path, stored as text. A camera name or a file
//! name pattern that is not valid (`CameraName::parse`,
//! `FileNameTemplate::parse`), disk space levels that are not valid
//! (`DiskSpaceLimits::is_valid`) or canvases that do not make a valid set
//! (`CanvasSet::from_stored`: a size, rate, color or shape outside the
//! limits, a name or identifier twice, no canvas enabled, more than four,
//! an unknown mode or color name), an unknown audio routing mode, an
//! unknown recording container (`"fragmented_mp4"`, `"classic_mp4"`,
//! `"mov"`, `"matroska"` or `"webm"`; a build older than the first two
//! sets such a file aside), a replay buffer outside its bounds
//! (`ReplayPreferences::is_valid`: 1 to 1200 seconds, 1 to 4096 MiB) or
//! an automatic remux to anything but `"classic_mp4"`, or display
//! settings with a scale that is not one of `UI_SCALE_STEPS` or an
//! unknown motion (`"system"`, `"full"`, `"reduced"`) or preview
//! (`"full"`, `"balanced"`, `"low"`), or shortcuts that are not a valid
//! `HotkeyOverrides` (more than 64, an identifier or keystroke that is
//! not plain ASCII within its length, or one keystroke for two actions),
//! or file splitting that is not valid (`FileSplitting::is_valid`: no
//! limit, 0 or more than 1440 minutes, under 100 or over 1048576 MiB),
//! or a recording selection with an unknown canvas choice or tracks that
//! are not valid (`RecordedTracks::is_valid`: more than 32, out of order
//! or twice) make the file corrupt, like a percentage
//! above 100 or a relative folder. Unknown fields are ignored
//! when reading and lost when the file is written again: a change that
//! adds a field must therefore raise `version`. Every write holds every
//! field, so saving one preference keeps the others.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::muxing::Container;
use openrecord_application::ports::preferences::{
    is_valid_auto_remux, is_valid_keep_days, is_valid_language_tag, is_valid_recordings_folder,
    is_valid_reserve_mib, AdaptivePolicyPreferences, AppearancePreferences, AppearanceTheme,
    AudioRoutingMode, BackdropMaterial, BackgroundHotkeys, ClipPreferences,
    DelayEffectsPreferences, DelayLivePreferences, DelayPlanPreferences, DelayPolicyPreferences,
    DelayPreferences, DiskSpaceLimits, DisplaySettings, FileSplitting, HotkeyOverrides,
    MotionChoice, PluginHotkeys, PreferencesStore, PreviewDetail, ProcessingPreferences,
    RecoveryPreferences, ReplayPreferences, UserDelayPreset, WindowPlacement,
};
use openrecord_application::ports::recorder::{
    RecordedCanvases, RecordedTracks, RecordingCodec, RecordingContainer, RecordingSelection,
};
use openrecord_application::ports::virtual_camera::CameraName;
use openrecord_application::services::encoder_settings::output::OutputVideoSettings;
use openrecord_application::services::remux::AutoRemux;
use openrecord_domain::canvas::{CanvasMode, CanvasSet, CanvasSettings, ConfiguredCanvas, Size};
use openrecord_domain::ids::{AudioTrackId, CanvasId};
use openrecord_domain::naming::FileNameTemplate;
use openrecord_domain::stream::delay::{DelayUnit, StreamDelay};
use openrecord_media_core::{
    ColorPrimaries, ColorRange, ColorSpace, FrameRate, MatrixCoefficients, TransferFunction,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::atomic::{create_private_dir_all, parent_dir, write_atomic};
use crate::claim::{set_aside, unix_seconds};
use crate::original::Original;

mod clips;
mod delay_effects;
mod delay_live;
mod delay_plan;
mod delay_policy;
mod output_video;
mod processing;
mod recording_codec;
mod upkeep;

use clips::{decode_clips, encode_clips, StoredClips};
use delay_effects::{decode_delay_effects, encode_delay_effects, StoredDelayEffects};
use delay_live::{decode_delay_live, encode_delay_live, StoredDelayLive};
use delay_plan::{decode_delay_plan, encode_delay_plan, StoredDelayPlan};
use delay_policy::{decode_delay_policy, encode_delay_policy, StoredDelayPolicy};
use output_video::{decode_output_video, encode_output_video, StoredOutputVideo};
use processing::{decode_processing, encode_processing, StoredProcessing};
use recording_codec::{decode_recording_codec, encode_recording_codec};
use upkeep::{decode_upkeep, encode_upkeep, StoredUpkeep, Upkeep};

/// Value of the `format` field.
const FORMAT: &str = "openrecord.preferences";
/// The version this build writes, and the newest it reads.
const VERSION: u64 = 39;
/// The oldest version this build reads.
const OLDEST_VERSION: u64 = 1;
/// The largest file read, in bytes: far above what the settings fill, so
/// a larger file is not one this build wrote and reads as corrupt rather
/// than being held in memory whole.
const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;

/// The file's bytes, `None` when it is larger than [`MAX_FILE_BYTES`].
fn read_capped(path: &Path) -> io::Result<Option<Vec<u8>>> {
    use std::io::Read;
    let file = fs::File::open(path)?;
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes)?;
    Ok((u64::try_from(bytes.len()).unwrap_or(u64::MAX) <= MAX_FILE_BYTES).then_some(bytes))
}

/// [`decode`], with a file too large to read as corrupt.
fn decode_capped(bytes: Option<&[u8]>) -> Result<Saved, DecodeError> {
    bytes.map_or(Err(DecodeError::Corrupt), decode)
}

/// Why a preferences file could not be opened or written. The message
/// names the file, not its folder; `path` holds the whole path.
#[derive(Debug, Error)]
pub enum PreferencesFileError {
    /// The file or its directory could not be read or written.
    #[error("cannot access {}: {source}", crate::paths::shown_name(path))]
    Io {
        /// The path involved.
        path: PathBuf,
        /// The underlying error.
        #[source]
        source: io::Error,
    },
    /// The file was written by a newer version of Open Record.
    #[error(
        "{} was written by a newer Open Record (format version {found}; this build reads version {supported})",
        crate::paths::shown_name(path)
    )]
    NewerSchema {
        /// The file.
        path: PathBuf,
        /// Format version found in the file.
        found: u64,
        /// Format version this build reads.
        supported: u64,
    },
    /// The file is not a valid preferences file and could not be moved
    /// aside.
    #[error(
        "{} is not a valid preferences file and could not be moved aside: {source}",
        crate::paths::shown_name(path)
    )]
    Corrupt {
        /// The file.
        path: PathBuf,
        /// Why it could not be moved.
        #[source]
        source: io::Error,
    },
}

/// Result of [`JsonPreferencesStore::open`].
#[derive(Debug)]
pub struct OpenedPreferences {
    /// The store.
    pub store: JsonPreferencesStore,
    /// Where a corrupt file was moved, if the file was corrupt. Nothing is
    /// saved then.
    pub set_aside: Option<PathBuf>,
}

/// The user's preferences, kept in a JSON file.
pub struct JsonPreferencesStore {
    path: PathBuf,
    original: Original,
    saved: Mutex<Saved>,
}

/// What the file holds, once read.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)] // Each is a setting of its own.
struct Saved {
    appearance: Option<AppearancePreferences>,
    checks_for_updates: bool,
    recordings_folder: Option<PathBuf>,
    file_name_template: Option<FileNameTemplate>,
    camera_name: Option<CameraName>,
    disk_space_limits: Option<DiskSpaceLimits>,
    canvas_set: Option<CanvasSet>,
    audio_routing_mode: Option<AudioRoutingMode>,
    recording_container: Option<RecordingContainer>,
    recording_codec: RecordingCodec,
    clipping: bool,
    clips: ClipPreferences,
    replay: Option<ReplayPreferences>,
    auto_remux: AutoRemux,
    display: Option<DisplaySettings>,
    hotkeys: HotkeyOverrides,
    file_splitting: Option<FileSplitting>,
    recording_selection: Option<RecordingSelection>,
    window: Option<WindowPlacement>,
    adaptive: Option<AdaptivePolicyPreferences>,
    delay: Option<DelayPreferences>,
    delay_folder: Option<PathBuf>,
    language: Option<String>,
    recovery: Option<RecoveryPreferences>,
    background_hotkeys: BackgroundHotkeys,
    plugin_hotkeys: PluginHotkeys,
    system_notifications: bool,
    multitrack: bool,
    output_video: Option<OutputVideoSettings>,
    delay_plan: Option<DelayPlanPreferences>,
    delay_policy: Option<DelayPolicyPreferences>,
    delay_effects: Option<DelayEffectsPreferences>,
    delay_live: Option<DelayLivePreferences>,
    upkeep: Upkeep,
    processing: ProcessingPreferences,
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            appearance: None,
            checks_for_updates: true,
            recordings_folder: None,
            file_name_template: None,
            camera_name: None,
            disk_space_limits: None,
            canvas_set: None,
            audio_routing_mode: None,
            recording_container: None,
            recording_codec: RecordingCodec::Automatic,
            clipping: false,
            clips: ClipPreferences::default(),
            replay: None,
            auto_remux: AutoRemux::Off,
            display: None,
            hotkeys: HotkeyOverrides::new(),
            file_splitting: None,
            recording_selection: None,
            window: None,
            adaptive: None,
            delay: None,
            delay_folder: None,
            language: None,
            recovery: None,
            background_hotkeys: BackgroundHotkeys::new(),
            plugin_hotkeys: PluginHotkeys::default(),
            system_notifications: true,
            multitrack: false,
            output_video: None,
            delay_plan: None,
            delay_policy: None,
            delay_effects: None,
            delay_live: None,
            upkeep: Upkeep::default(),
            processing: ProcessingPreferences::default(),
        }
    }
}

impl fmt::Debug for JsonPreferencesStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JsonPreferencesStore")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl JsonPreferencesStore {
    /// Open the preferences at `path`. See the module documentation for
    /// what happens to a missing, corrupt or newer file.
    pub fn open(path: impl AsRef<Path>) -> Result<OpenedPreferences, PreferencesFileError> {
        let path = path.as_ref();
        let path = std::path::absolute(path).map_err(|source| PreferencesFileError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let mut original = Original::none();
        let (saved, set_aside_to) = match read_capped(&path) {
            Ok(bytes) => match decode_capped(bytes.as_deref()) {
                Ok(saved) => {
                    original = Original::read(bytes.as_deref().unwrap_or_default());
                    (saved, None)
                }
                Err(DecodeError::Newer(found)) => {
                    return Err(PreferencesFileError::NewerSchema {
                        path,
                        found,
                        supported: VERSION,
                    })
                }
                Err(DecodeError::Corrupt) => match set_aside(&path, unix_seconds()) {
                    Ok(aside) => (Saved::default(), Some(aside)),
                    Err(source) => return Err(PreferencesFileError::Corrupt { path, source }),
                },
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => (Saved::default(), None),
            Err(source) => return Err(PreferencesFileError::Io { path, source }),
        };
        Ok(OpenedPreferences {
            store: Self {
                path,
                original,
                saved: Mutex::new(saved),
            },
            set_aside: set_aside_to,
        })
    }

    /// The file, as an absolute path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn lock(&self) -> MutexGuard<'_, Saved> {
        // Memory changes only after a successful write, so a panic while
        // the lock was held left memory consistent with the file.
        self.saved.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Write `next` in place of `current`, which changes only once the
    /// file is written.
    fn write(&self, current: &mut Saved, next: Saved) -> Result<(), ApplicationError> {
        let io_error = |source| PreferencesFileError::Io {
            path: self.path.clone(),
            source,
        };
        let adapter = |error: PreferencesFileError| ApplicationError::Adapter(error.to_string());
        let bytes = encode(&next).map_err(|error| adapter(io_error(io::Error::other(error))))?;
        create_private_dir_all(parent_dir(&self.path)).map_err(|e| adapter(io_error(e)))?;
        self.original
            .keep_before(&self.path, &bytes)
            .map_err(|e| adapter(io_error(e)))?;
        write_atomic(&self.path, &bytes).map_err(|e| adapter(io_error(e)))?;
        *current = next;
        Ok(())
    }

    /// Write the choices about Open Record's own files as `change` leaves
    /// them.
    fn save_upkeep(&self, change: impl FnOnce(&mut Upkeep)) -> Result<(), ApplicationError> {
        let mut current = self.lock();
        let mut next = current.clone();
        change(&mut next.upkeep);
        self.write(&mut current, next)
    }
}

impl PreferencesStore for JsonPreferencesStore {
    fn appearance(&self) -> Result<Option<AppearancePreferences>, ApplicationError> {
        Ok(self.lock().appearance)
    }

    fn save_appearance(&self, appearance: AppearancePreferences) -> Result<(), ApplicationError> {
        if !appearance.is_valid() {
            return Err(ApplicationError::Adapter(
                "an appearance percentage is above 100".to_owned(),
            ));
        }
        let mut current = self.lock();
        let next = Saved {
            appearance: Some(appearance),
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn checks_for_updates(&self) -> Result<bool, ApplicationError> {
        Ok(self.lock().checks_for_updates)
    }

    fn save_checks_for_updates(&self, on: bool) -> Result<(), ApplicationError> {
        let mut current = self.lock();
        let next = Saved {
            checks_for_updates: on,
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn recordings_folder(&self) -> Result<Option<PathBuf>, ApplicationError> {
        Ok(self.lock().recordings_folder.clone())
    }

    fn save_recordings_folder(&self, folder: Option<&Path>) -> Result<(), ApplicationError> {
        if let Some(folder) = folder {
            if !is_valid_recordings_folder(folder) {
                return Err(ApplicationError::Adapter(
                    "the recordings folder is not an absolute path".to_owned(),
                ));
            }
            if folder.to_str().is_none() {
                return Err(ApplicationError::Adapter(
                    "the recordings folder's name cannot be stored".to_owned(),
                ));
            }
        }
        let mut current = self.lock();
        let next = Saved {
            recordings_folder: folder.map(Path::to_path_buf),
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn file_name_template(&self) -> Result<Option<FileNameTemplate>, ApplicationError> {
        Ok(self.lock().file_name_template.clone())
    }

    fn save_file_name_template(
        &self,
        template: Option<&FileNameTemplate>,
    ) -> Result<(), ApplicationError> {
        let mut current = self.lock();
        let next = Saved {
            file_name_template: template.cloned(),
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn camera_name(&self) -> Result<Option<CameraName>, ApplicationError> {
        Ok(self.lock().camera_name.clone())
    }

    fn save_camera_name(&self, name: &CameraName) -> Result<(), ApplicationError> {
        let mut current = self.lock();
        let next = Saved {
            camera_name: Some(name.clone()),
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn disk_space_limits(&self) -> Result<Option<DiskSpaceLimits>, ApplicationError> {
        Ok(self.lock().disk_space_limits)
    }

    fn save_disk_space_limits(
        &self,
        limits: Option<DiskSpaceLimits>,
    ) -> Result<(), ApplicationError> {
        if limits.is_some_and(|limits| !limits.is_valid()) {
            return Err(ApplicationError::Adapter(
                "the disk space levels are not valid".to_owned(),
            ));
        }
        let mut current = self.lock();
        let next = Saved {
            disk_space_limits: limits,
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn canvas_set(&self) -> Result<Option<CanvasSet>, ApplicationError> {
        Ok(self.lock().canvas_set.clone())
    }

    fn save_canvas_set(&self, set: Option<&CanvasSet>) -> Result<(), ApplicationError> {
        let mut current = self.lock();
        let next = Saved {
            canvas_set: set.cloned(),
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn audio_routing_mode(&self) -> Result<Option<AudioRoutingMode>, ApplicationError> {
        Ok(self.lock().audio_routing_mode)
    }

    fn save_audio_routing_mode(&self, mode: AudioRoutingMode) -> Result<(), ApplicationError> {
        let mut current = self.lock();
        let next = Saved {
            audio_routing_mode: Some(mode),
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn recording_container(&self) -> Result<Option<RecordingContainer>, ApplicationError> {
        Ok(self.lock().recording_container)
    }

    fn save_recording_container(
        &self,
        container: Option<RecordingContainer>,
    ) -> Result<(), ApplicationError> {
        let mut current = self.lock();
        let next = Saved {
            recording_container: container,
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn recording_codec(&self) -> Result<RecordingCodec, ApplicationError> {
        Ok(self.lock().recording_codec)
    }

    fn save_recording_codec(&self, codec: RecordingCodec) -> Result<(), ApplicationError> {
        let mut current = self.lock();
        let next = Saved {
            recording_codec: codec,
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn replay_preferences(&self) -> Result<Option<ReplayPreferences>, ApplicationError> {
        Ok(self.lock().replay)
    }

    fn save_replay_preferences(
        &self,
        replay: Option<ReplayPreferences>,
    ) -> Result<(), ApplicationError> {
        if replay.is_some_and(|replay| !replay.is_valid()) {
            return Err(ApplicationError::Adapter(
                "the replay buffer settings are not valid".to_owned(),
            ));
        }
        let mut current = self.lock();
        let next = Saved {
            replay,
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn auto_remux(&self) -> Result<AutoRemux, ApplicationError> {
        Ok(self.lock().auto_remux)
    }

    fn save_auto_remux(&self, policy: AutoRemux) -> Result<(), ApplicationError> {
        if !is_valid_auto_remux(policy) {
            return Err(ApplicationError::Adapter(
                "an automatic remux to that format is not possible".to_owned(),
            ));
        }
        let mut current = self.lock();
        let next = Saved {
            auto_remux: policy,
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn display_settings(&self) -> Result<Option<DisplaySettings>, ApplicationError> {
        Ok(self.lock().display)
    }

    fn save_display_settings(&self, display: DisplaySettings) -> Result<(), ApplicationError> {
        if !display.is_valid() {
            return Err(ApplicationError::Adapter(
                "the interface scale is not one of its steps".to_owned(),
            ));
        }
        let mut current = self.lock();
        let next = Saved {
            display: Some(display),
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn hotkey_overrides(&self) -> Result<HotkeyOverrides, ApplicationError> {
        Ok(self.lock().hotkeys.clone())
    }

    fn save_hotkey_overrides(&self, overrides: &HotkeyOverrides) -> Result<(), ApplicationError> {
        if !overrides.is_valid() {
            return Err(ApplicationError::Adapter(
                "these shortcuts give one keystroke to two actions, or are not valid".to_owned(),
            ));
        }
        let mut current = self.lock();
        let next = Saved {
            hotkeys: overrides.clone(),
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn file_splitting(&self) -> Result<Option<FileSplitting>, ApplicationError> {
        Ok(self.lock().file_splitting)
    }

    fn save_file_splitting(
        &self,
        splitting: Option<FileSplitting>,
    ) -> Result<(), ApplicationError> {
        if splitting.is_some_and(|splitting| !splitting.is_valid()) {
            return Err(ApplicationError::Adapter(
                "the file splitting settings are not valid".to_owned(),
            ));
        }
        let mut current = self.lock();
        let next = Saved {
            file_splitting: splitting,
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn recording_selection(&self) -> Result<Option<RecordingSelection>, ApplicationError> {
        Ok(self.lock().recording_selection.clone())
    }

    fn save_recording_selection(
        &self,
        selection: Option<&RecordingSelection>,
    ) -> Result<(), ApplicationError> {
        if selection.is_some_and(|selection| !selection.is_valid()) {
            return Err(ApplicationError::Adapter(
                "the recorded canvases and tracks are not valid".to_owned(),
            ));
        }
        let mut current = self.lock();
        let next = Saved {
            recording_selection: selection.cloned(),
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn window_placement(&self) -> Result<Option<WindowPlacement>, ApplicationError> {
        Ok(self.lock().window.clone())
    }

    fn save_window_placement(&self, placement: &WindowPlacement) -> Result<(), ApplicationError> {
        if !placement.is_valid() {
            return Err(ApplicationError::Adapter(
                "the window's place or size is out of bounds".to_owned(),
            ));
        }
        let mut current = self.lock();
        if current.window.as_ref() == Some(placement) {
            // Unchanged: the disk is left alone.
            return Ok(());
        }
        let next = Saved {
            window: Some(placement.clone()),
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn adaptive_policy(&self) -> Result<Option<AdaptivePolicyPreferences>, ApplicationError> {
        Ok(self.lock().adaptive)
    }

    fn save_adaptive_policy(
        &self,
        policy: AdaptivePolicyPreferences,
    ) -> Result<(), ApplicationError> {
        if !policy.is_valid() {
            return Err(ApplicationError::Adapter(
                "the stream's lowest bitrate share is out of bounds".to_owned(),
            ));
        }
        let mut current = self.lock();
        let next = Saved {
            adaptive: Some(policy),
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn delay_preferences(&self) -> Result<Option<DelayPreferences>, ApplicationError> {
        Ok(self.lock().delay.clone())
    }

    fn save_delay_preferences(&self, settings: &DelayPreferences) -> Result<(), ApplicationError> {
        if !settings.is_valid() {
            return Err(ApplicationError::Adapter(
                "the Instant Delay presets are not valid".to_owned(),
            ));
        }
        let mut current = self.lock();
        let next = Saved {
            delay: Some(settings.clone()),
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn delay_plan(&self) -> Result<Option<DelayPlanPreferences>, ApplicationError> {
        Ok(self.lock().delay_plan.clone())
    }

    fn save_delay_plan(&self, plan: &DelayPlanPreferences) -> Result<(), ApplicationError> {
        if !plan.is_valid() {
            return Err(ApplicationError::Adapter(
                "the delay of each destination is not valid".to_owned(),
            ));
        }
        let mut current = self.lock();
        let next = Saved {
            delay_plan: Some(plan.clone()),
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn delay_policy(&self) -> Result<Option<DelayPolicyPreferences>, ApplicationError> {
        Ok(self.lock().delay_policy)
    }

    fn save_delay_policy(&self, policy: DelayPolicyPreferences) -> Result<(), ApplicationError> {
        if !policy.is_valid() {
            return Err(ApplicationError::Adapter(
                "how the delay is stored is not valid".to_owned(),
            ));
        }
        let mut current = self.lock();
        let next = Saved {
            delay_policy: Some(policy),
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn delay_effects(&self) -> Result<Option<DelayEffectsPreferences>, ApplicationError> {
        Ok(self.lock().delay_effects.clone())
    }

    fn save_delay_effects(
        &self,
        effects: &DelayEffectsPreferences,
    ) -> Result<(), ApplicationError> {
        if !effects.is_valid() || encode_delay_effects(effects).is_none() {
            return Err(ApplicationError::Adapter(
                "what the delay plays is not valid".to_owned(),
            ));
        }
        let mut current = self.lock();
        let next = Saved {
            delay_effects: Some(effects.clone()),
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn delay_live(&self) -> Result<Option<DelayLivePreferences>, ApplicationError> {
        Ok(self.lock().delay_live.clone())
    }

    fn save_delay_live(&self, live: &DelayLivePreferences) -> Result<(), ApplicationError> {
        if !live.is_valid() {
            return Err(ApplicationError::Adapter(
                "the sources kept live are not valid".to_owned(),
            ));
        }
        let mut current = self.lock();
        let next = Saved {
            delay_live: Some(live.clone()),
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn delay_folder(&self) -> Result<Option<PathBuf>, ApplicationError> {
        Ok(self.lock().delay_folder.clone())
    }

    fn save_delay_folder(&self, folder: Option<&Path>) -> Result<(), ApplicationError> {
        if let Some(folder) = folder {
            if !is_valid_recordings_folder(folder) {
                return Err(ApplicationError::Adapter(
                    "the delay folder is not an absolute path".to_owned(),
                ));
            }
            if folder.to_str().is_none() {
                return Err(ApplicationError::Adapter(
                    "the delay folder's name cannot be stored".to_owned(),
                ));
            }
        }
        let mut current = self.lock();
        let next = Saved {
            delay_folder: folder.map(Path::to_path_buf),
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn repaired_copies_folder(&self) -> Result<Option<PathBuf>, ApplicationError> {
        Ok(self.lock().upkeep.copies_folder.clone())
    }

    fn save_repaired_copies_folder(&self, folder: Option<&Path>) -> Result<(), ApplicationError> {
        if folder
            .is_some_and(|folder| !is_valid_recordings_folder(folder) || folder.to_str().is_none())
        {
            return Err(ApplicationError::Adapter(
                "the folder of repaired copies is not an absolute path that can be stored"
                    .to_owned(),
            ));
        }
        self.save_upkeep(|upkeep| upkeep.copies_folder = folder.map(Path::to_path_buf))
    }

    fn emergency_reserve_mib(&self) -> Result<Option<u32>, ApplicationError> {
        Ok(self.lock().upkeep.reserve_mib)
    }

    fn save_emergency_reserve_mib(&self, mib: Option<u32>) -> Result<(), ApplicationError> {
        if mib.is_some_and(|mib| !is_valid_reserve_mib(mib)) {
            return Err(ApplicationError::Adapter(
                "the size of the emergency reserve is out of bounds".to_owned(),
            ));
        }
        self.save_upkeep(|upkeep| upkeep.reserve_mib = mib)
    }

    fn keep_days(&self) -> Result<Option<u32>, ApplicationError> {
        Ok(self.lock().upkeep.keep_days)
    }

    fn save_keep_days(&self, days: Option<u32>) -> Result<(), ApplicationError> {
        if days.is_some_and(|days| !is_valid_keep_days(days)) {
            return Err(ApplicationError::Adapter(
                "how long working files are kept is out of bounds".to_owned(),
            ));
        }
        self.save_upkeep(|upkeep| upkeep.keep_days = days)
    }

    fn processing(&self) -> Result<ProcessingPreferences, ApplicationError> {
        Ok(self.lock().processing)
    }

    fn save_processing(&self, processing: ProcessingPreferences) -> Result<(), ApplicationError> {
        if !processing.is_valid() {
            return Err(ApplicationError::Adapter(
                "the graphics card or the threads are out of bounds".to_owned(),
            ));
        }
        let mut current = self.lock();
        let mut next = current.clone();
        next.processing = processing;
        self.write(&mut current, next)
    }

    fn interface_language(&self) -> Result<Option<String>, ApplicationError> {
        Ok(self.lock().language.clone())
    }

    fn save_interface_language(&self, tag: Option<&str>) -> Result<(), ApplicationError> {
        if tag.is_some_and(|tag| !is_valid_language_tag(tag)) {
            return Err(ApplicationError::Adapter(
                "the interface language is not a language subtag".to_owned(),
            ));
        }
        let mut current = self.lock();
        let next = Saved {
            language: tag.map(str::to_owned),
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn recovery_preferences(&self) -> Result<Option<RecoveryPreferences>, ApplicationError> {
        Ok(self.lock().recovery)
    }

    fn save_recovery_preferences(
        &self,
        recovery: RecoveryPreferences,
    ) -> Result<(), ApplicationError> {
        let mut current = self.lock();
        let next = Saved {
            recovery: Some(recovery),
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn plugin_hotkeys(&self) -> Result<PluginHotkeys, ApplicationError> {
        Ok(self.lock().plugin_hotkeys.clone())
    }

    fn save_plugin_hotkeys(&self, hotkeys: &PluginHotkeys) -> Result<(), ApplicationError> {
        let mut current = self.lock();
        let next = Saved {
            plugin_hotkeys: hotkeys.clone(),
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn background_hotkeys(&self) -> Result<BackgroundHotkeys, ApplicationError> {
        Ok(self.lock().background_hotkeys.clone())
    }

    fn save_background_hotkeys(&self, hotkeys: &BackgroundHotkeys) -> Result<(), ApplicationError> {
        if !hotkeys.is_valid() {
            return Err(ApplicationError::Adapter(
                "these background shortcuts are not valid".to_owned(),
            ));
        }
        let mut current = self.lock();
        let next = Saved {
            background_hotkeys: hotkeys.clone(),
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn clipping(&self) -> Result<bool, ApplicationError> {
        Ok(self.lock().clipping)
    }

    fn save_clipping(&self, on: bool) -> Result<(), ApplicationError> {
        let mut current = self.lock();
        let next = Saved {
            clipping: on,
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn clip_preferences(&self) -> Result<ClipPreferences, ApplicationError> {
        Ok(self.lock().clips.clone())
    }

    fn save_clip_preferences(&self, clips: &ClipPreferences) -> Result<(), ApplicationError> {
        if !clips.is_valid() {
            return Err(ApplicationError::Adapter(
                "the choices about clips are out of bounds".to_owned(),
            ));
        }
        let mut current = self.lock();
        let next = Saved {
            clips: clips.clone(),
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn multitrack(&self) -> Result<bool, ApplicationError> {
        Ok(self.lock().multitrack)
    }

    fn save_multitrack(&self, on: bool) -> Result<(), ApplicationError> {
        let mut current = self.lock();
        let next = Saved {
            multitrack: on,
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn system_notifications(&self) -> Result<bool, ApplicationError> {
        Ok(self.lock().system_notifications)
    }

    fn save_system_notifications(&self, on: bool) -> Result<(), ApplicationError> {
        let mut current = self.lock();
        let next = Saved {
            system_notifications: on,
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn output_video(&self) -> Result<Option<OutputVideoSettings>, ApplicationError> {
        Ok(self.lock().output_video)
    }

    fn save_output_video(&self, settings: OutputVideoSettings) -> Result<(), ApplicationError> {
        if !settings.is_valid() {
            return Err(ApplicationError::Adapter(
                "the output encoder settings are not valid".to_owned(),
            ));
        }
        let mut current = self.lock();
        let next = Saved {
            output_video: Some(settings),
            ..current.clone()
        };
        self.write(&mut current, next)
    }
}

/// Why a file could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DecodeError {
    /// Not a preferences file this build understands.
    Corrupt,
    /// Written by a newer build, in this format version.
    Newer(u64),
}

/// The fields read first, to decide how to read the rest.
#[derive(Deserialize)]
struct Envelope {
    format: String,
    version: u64,
}

/// Versions 1 to 15: version 1 has no `opaque_canvases`, versions 1 and 2
/// no `check_for_updates`, versions 1 to 3 no `pointer_sheen`, versions 1
/// to 4 no `recordings_folder`, versions 1 to 5 no `virtual_camera`,
/// versions 1 to 6 no `file_name_template`, versions 1 to 7 no
/// `disk_space`, versions 1 to 8 no `canvases`, versions 1 to 9 no
/// `audio_routing_mode`, versions 1 to 10 no `recording_container`,
/// `replay_buffer` or `auto_remux`, versions 1 to 11 no `display`,
/// versions 1 to 12 no `hotkeys`, versions 1 to 13 no
/// `file_splitting`, versions 1 to 14 no `recording_selection`,
/// versions 1 to 15 no `window`, versions 1 to 16 no
/// `adaptive_policy`, versions 1 to 17 no `instant_delay`, versions 1
/// to 18 no `delay_folder`, versions 1 to 19 no `language` or
/// `recovery`, versions 1 to 20 no `background_hotkeys`, versions 1 to 21
/// no `system_notifications`, versions 1 to 22 no `output_video` and
/// versions 1 to 23 no `delay_plan`, versions 1 to 24 no
/// `delay_policy`, versions 1 to 26 no `delay_effects`, versions 1 to
/// 27 no `delay_live`, versions 1 to 28 no `upkeep`,
/// versions 1 to 29 no `processing`, versions 1 to 30 no
/// `recording_codec`, versions 1 to 32 no `clipping`,
/// versions 1 to 33 no `clips`, version 34 none of its last three
/// fields, version 35 no `performance` in
/// `delay_policy`, versions 1 to 37 no `plugin_hotkeys`, and versions 1
/// to 38 no `multitrack`.
#[derive(Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)] // Each is a setting of its own.
struct File {
    format: String,
    version: u64,
    /// Missing before version 3.
    #[serde(default = "on")]
    check_for_updates: bool,
    #[serde(default)]
    appearance: Option<StoredAppearance>,
    /// Missing before version 5.
    #[serde(default)]
    recordings_folder: Option<String>,
    /// Missing before version 7.
    #[serde(default, rename = "file_name_template")]
    name_template: Option<String>,
    /// Missing before version 6.
    #[serde(default)]
    virtual_camera: Option<StoredCamera>,
    /// Missing before version 8.
    #[serde(default)]
    disk_space: Option<StoredSpace>,
    /// Missing before version 9.
    #[serde(default)]
    canvases: Option<StoredCanvases>,
    /// Missing before version 10.
    #[serde(default)]
    audio_routing_mode: Option<String>,
    /// Missing before version 11.
    #[serde(default)]
    recording_container: Option<String>,
    /// Missing before version 11.
    #[serde(default)]
    replay_buffer: Option<StoredReplay>,
    /// Missing before version 11: off.
    #[serde(default)]
    auto_remux: Option<String>,
    /// Missing before version 12.
    #[serde(default)]
    display: Option<StoredDisplay>,
    /// Missing before version 13: no shortcut changed.
    #[serde(default)]
    hotkeys: BTreeMap<String, String>,
    /// Missing before version 14: not split.
    #[serde(default, rename = "file_splitting")]
    splitting: Option<StoredSplitting>,
    /// Missing before version 15: nothing chosen.
    #[serde(default, rename = "recording_selection")]
    selection: Option<StoredSelection>,
    /// Missing before version 16: never moved.
    #[serde(default)]
    window: Option<StoredWindow>,
    /// Missing before version 17: off.
    #[serde(default)]
    adaptive_policy: Option<StoredAdaptive>,
    /// Missing before version 18: the defaults.
    #[serde(default)]
    instant_delay: Option<StoredDelay>,
    /// Missing before version 19: the default folder.
    #[serde(default)]
    delay_folder: Option<String>,
    /// Missing before version 20: the system's languages.
    #[serde(default)]
    language: Option<String>,
    /// Missing before version 20: a scan at start.
    #[serde(default)]
    recovery: Option<StoredRecovery>,
    /// Missing before version 21: none.
    #[serde(default)]
    background_hotkeys: Vec<String>,
    /// Missing before version 38: none.
    #[serde(default)]
    plugin_hotkeys: BTreeMap<String, String>,
    /// Missing before version 22: on.
    #[serde(default = "on")]
    system_notifications: bool,
    /// Missing before version 39: off.
    #[serde(default)]
    multitrack: bool,
    /// Missing before version 23: the encoder's defaults.
    #[serde(default)]
    output_video: Option<StoredOutputVideo>,
    /// Missing before version 24: one delay for all, no minimum.
    #[serde(default)]
    delay_plan: Option<StoredDelayPlan>,
    /// Missing before version 25: Competitive, on the disk.
    #[serde(default)]
    delay_policy: Option<StoredDelayPolicy>,
    /// Missing before version 27: the last moments, twice at most.
    #[serde(default)]
    delay_effects: Option<StoredDelayEffects>,
    /// Missing before version 28: no source kept live.
    #[serde(default)]
    delay_live: Option<StoredDelayLive>,
    /// Missing before version 29: nothing chosen.
    #[serde(default)]
    upkeep: Option<StoredUpkeep>,
    /// Missing before version 30: both automatic.
    #[serde(default)]
    processing: Option<StoredProcessing>,
    /// Missing before version 31: the usual codec.
    #[serde(default)]
    recording_codec: Option<String>,
    /// Missing before version 33.
    #[serde(default)]
    clipping: bool,
    /// Missing before version 34: the defaults.
    #[serde(default)]
    clips: Option<StoredClips>,
}

/// What the startup recovery is told (ADR-0249).
#[derive(Serialize, Deserialize)]
struct StoredRecovery {
    scan_at_start: bool,
}

/// The Instant Delay settings (ADR-0225).
#[derive(Serialize, Deserialize)]
struct StoredDelay {
    seconds: u32,
    unit: String,
    confirm_large_drop: bool,
    presets: Vec<StoredDelayPreset>,
}

/// One user preset of the Instant Delay.
#[derive(Serialize, Deserialize)]
struct StoredDelayPreset {
    name: String,
    seconds: u32,
    /// Missing before version 25: no shortcut.
    #[serde(default)]
    keys: Option<String>,
}

/// The adaptive resource policy (ADR-0220).
#[derive(Serialize, Deserialize)]
struct StoredAdaptive {
    enabled: bool,
    may_lower_recording: bool,
    stream_floor_percent: u8,
}

/// Where the main window was (ADR-0206).
#[derive(Serialize, Deserialize)]
struct StoredWindow {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    maximized: bool,
    display: Option<String>,
}

/// What recordings record (ADR-0191).
#[derive(Serialize, Deserialize)]
struct StoredSelection {
    canvases: String,
    /// `null`: every track.
    tracks: Option<Vec<u64>>,
}

/// When recordings move on to a new file (ADR-0176).
#[derive(Serialize, Deserialize)]
struct StoredSplitting {
    minutes: Option<u32>,
    max_mib: Option<u32>,
}

/// The display settings (ADR-0161).
#[derive(Serialize, Deserialize)]
struct StoredDisplay {
    ui_scale: u16,
    motion: String,
    preview: String,
}

/// The names the motion choices are stored as (ADR-0161).
const MOTIONS: [(MotionChoice, &str); 3] = [
    (MotionChoice::System, "system"),
    (MotionChoice::Full, "full"),
    (MotionChoice::Reduced, "reduced"),
];

/// The names the preview details are stored as (ADR-0095, ADR-0161).
const PREVIEW_DETAILS: [(PreviewDetail, &str); 3] = [
    (PreviewDetail::Full, "full"),
    (PreviewDetail::Balanced, "balanced"),
    (PreviewDetail::Low, "low"),
];

/// The replay buffer's length and memory cap (ADR-0121).
#[derive(Serialize, Deserialize)]
struct StoredReplay {
    seconds: u32,
    max_mib: u32,
}

/// The names the recording containers are stored as (ADR-0123).
const RECORDING_CONTAINERS: [(RecordingContainer, &str); 5] = [
    (RecordingContainer::FragmentedMp4, "fragmented_mp4"),
    (RecordingContainer::ClassicMp4, "classic_mp4"),
    (RecordingContainer::Mov, "mov"),
    (RecordingContainer::Matroska, "matroska"),
    (RecordingContainer::WebM, "webm"),
];

/// The names the targets of an automatic remux are stored as (ADR-0122).
const REMUX_TARGETS: [(Container, &str); 1] = [(Container::Mp4, "classic_mp4")];

/// The names the audio routing modes are stored as (ADR-0153).
const ROUTING_MODES: [(AudioRoutingMode, &str); 2] = [
    (AudioRoutingMode::Simple, "simple"),
    (AudioRoutingMode::Advanced, "advanced"),
];

/// The canvas set (ADR-0130): its canvases in order, and the identifier
/// the next added canvas gets.
#[derive(Serialize, Deserialize)]
struct StoredCanvases {
    next_id: u64,
    canvases: Vec<StoredCanvas>,
}

#[derive(Serialize, Deserialize)]
struct StoredCanvas {
    id: u64,
    name: String,
    mode: String,
    width: u32,
    height: u32,
    frame_rate: StoredRate,
    color: StoredColor,
    enabled: bool,
}

#[derive(Serialize, Deserialize)]
struct StoredRate {
    num: u32,
    den: u32,
}

#[derive(Serialize, Deserialize)]
struct StoredColor {
    primaries: String,
    transfer: String,
    matrix: String,
    range: String,
}

#[derive(Serialize, Deserialize)]
struct StoredSpace {
    warn_below_gib: u16,
    stop_below_gib: u16,
}

#[derive(Serialize, Deserialize)]
struct StoredCamera {
    name: String,
}

#[derive(Serialize, Deserialize)]
struct StoredAppearance {
    theme: String,
    window_opacity: u8,
    blur: u8,
    material: String,
    glow: u8,
    light: u8,
    opaque: bool,
    /// Missing in version 1.
    #[serde(default = "on")]
    opaque_canvases: bool,
    /// Missing before version 4: off.
    #[serde(default)]
    pointer_sheen: bool,
}

/// The default of the switches a version added: canvases are opaque, and
/// Open Record looks for updates, unless the user turned that off.
fn on() -> bool {
    true
}

fn decode(bytes: &[u8]) -> Result<Saved, DecodeError> {
    let envelope: Envelope = serde_json::from_slice(bytes).map_err(|_| DecodeError::Corrupt)?;
    if envelope.format != FORMAT {
        return Err(DecodeError::Corrupt);
    }
    match envelope.version {
        OLDEST_VERSION..=VERSION => {}
        newer if newer > VERSION => return Err(DecodeError::Newer(newer)),
        _ => return Err(DecodeError::Corrupt),
    }
    let file: File = serde_json::from_slice(bytes).map_err(|_| DecodeError::Corrupt)?;
    let recordings_folder = decode_folder(file.recordings_folder)?;
    let delay_folder = decode_folder(file.delay_folder)?;
    let language = decode_language(file.language)?;
    let file_name_template = match file.name_template {
        // As typed in the app, trimming included, like the camera name.
        Some(text) => match FileNameTemplate::parse(&text) {
            Ok(template) if template.as_str() == text => Some(template),
            _ => return Err(DecodeError::Corrupt),
        },
        None => None,
    };
    let camera_name = match file.virtual_camera {
        // The same rule as a name typed in the app, trimming included: a
        // name that reads back different from what is stored is corrupt.
        Some(camera) => match CameraName::parse(&camera.name) {
            Ok(name) if name.as_str() == camera.name => Some(name),
            _ => return Err(DecodeError::Corrupt),
        },
        None => None,
    };
    let disk_space_limits = match file.disk_space {
        Some(stored) => {
            let limits = DiskSpaceLimits {
                warn_below_gib: stored.warn_below_gib,
                stop_below_gib: stored.stop_below_gib,
            };
            if !limits.is_valid() {
                return Err(DecodeError::Corrupt);
            }
            Some(limits)
        }
        None => None,
    };
    let canvas_set = file.canvases.as_ref().map(decode_canvases).transpose()?;
    let audio_routing_mode = file
        .audio_routing_mode
        .as_deref()
        .map(|name| value_of(&ROUTING_MODES, name))
        .transpose()?;
    let recording_container = file
        .recording_container
        .as_deref()
        .map(|name| value_of(&RECORDING_CONTAINERS, name))
        .transpose()?;
    let replay = file.replay_buffer.as_ref().map(decode_replay).transpose()?;
    let auto_remux = match file.auto_remux.as_deref() {
        Some(name) => AutoRemux::To(value_of(&REMUX_TARGETS, name)?),
        None => AutoRemux::Off,
    };
    if !is_valid_auto_remux(auto_remux) {
        return Err(DecodeError::Corrupt);
    }
    Ok(Saved {
        adaptive: decode_adaptive(file.adaptive_policy.as_ref())?,
        delay: file.instant_delay.as_ref().map(decode_delay).transpose()?,
        delay_folder,
        language,
        recovery: file.recovery.as_ref().map(decode_recovery),
        background_hotkeys: decode_background_hotkeys(&file.background_hotkeys)?,
        plugin_hotkeys: decode_plugin_hotkeys(&file.plugin_hotkeys)?,
        system_notifications: file.system_notifications,
        multitrack: file.multitrack,
        output_video: decode_output_video(file.output_video.as_ref())?,
        delay_plan: decode_delay_plan(file.delay_plan.as_ref())?,
        delay_policy: decode_delay_policy(file.delay_policy.as_ref())?,
        delay_effects: decode_delay_effects(file.delay_effects.as_ref())?,
        delay_live: decode_delay_live(file.delay_live)?,
        upkeep: decode_upkeep(file.upkeep)?,
        processing: decode_processing(file.processing)?,
        recording_codec: decode_recording_codec(file.recording_codec.as_deref())?,
        clipping: file.clipping,
        clips: decode_clips(file.clips)?,
        window: file.window.map(decode_window).transpose()?,
        recording_selection: file.selection.as_ref().map(decode_selection).transpose()?,
        file_splitting: file.splitting.as_ref().map(decode_splitting).transpose()?,
        hotkeys: decode_hotkeys(&file.hotkeys)?,
        display: file.display.as_ref().map(decode_display).transpose()?,
        recording_container,
        replay,
        auto_remux,
        canvas_set,
        audio_routing_mode,
        disk_space_limits,
        appearance: file
            .appearance
            .as_ref()
            .map(decode_appearance)
            .transpose()?,
        checks_for_updates: file.check_for_updates,
        recordings_folder,
        file_name_template,
        camera_name,
    })
}

/// The names a canvas mode and the parts of its color are stored as.
const MODES: [(CanvasMode, &str); 4] = [
    (CanvasMode::Pc, "pc"),
    (CanvasMode::Mobile, "mobile"),
    (CanvasMode::Square, "square"),
    (CanvasMode::Custom, "custom"),
];
const PRIMARIES: [(ColorPrimaries, &str); 5] = [
    (ColorPrimaries::Bt709, "bt709"),
    (ColorPrimaries::Bt601Ntsc, "bt601_ntsc"),
    (ColorPrimaries::Bt601Pal, "bt601_pal"),
    (ColorPrimaries::Bt2020, "bt2020"),
    (ColorPrimaries::DisplayP3, "display_p3"),
];
const TRANSFERS: [(TransferFunction, &str); 5] = [
    (TransferFunction::Bt709, "bt709"),
    (TransferFunction::Srgb, "srgb"),
    (TransferFunction::SmpteSt2084, "pq"),
    (TransferFunction::HlgBt2100, "hlg"),
    (TransferFunction::Linear, "linear"),
];
const MATRICES: [(MatrixCoefficients, &str); 4] = [
    (MatrixCoefficients::Bt709, "bt709"),
    (MatrixCoefficients::Bt601, "bt601"),
    (MatrixCoefficients::Bt2020Ncl, "bt2020_ncl"),
    (MatrixCoefficients::Identity, "identity"),
];
const RANGES: [(ColorRange, &str); 2] =
    [(ColorRange::Limited, "limited"), (ColorRange::Full, "full")];

/// The replay buffer settings `stored` holds; settings that are not
/// valid make the file corrupt.
fn decode_replay(stored: &StoredReplay) -> Result<ReplayPreferences, DecodeError> {
    let replay = ReplayPreferences {
        seconds: stored.seconds,
        max_mib: stored.max_mib,
    };
    if replay.is_valid() {
        Ok(replay)
    } else {
        Err(DecodeError::Corrupt)
    }
}

/// The stored name of `value`.
fn name_of<T: PartialEq + Copy>(table: &[(T, &'static str)], value: T) -> &'static str {
    table
        .iter()
        .find(|(known, _)| *known == value)
        .map_or("", |(_, name)| name)
}

/// The value stored as `name`; an unknown name makes the file corrupt.
fn value_of<T: Copy>(table: &[(T, &'static str)], name: &str) -> Result<T, DecodeError> {
    table
        .iter()
        .find(|(_, known)| *known == name)
        .map(|(value, _)| *value)
        .ok_or(DecodeError::Corrupt)
}

fn decode_canvases(stored: &StoredCanvases) -> Result<CanvasSet, DecodeError> {
    let canvases = stored
        .canvases
        .iter()
        .map(|canvas| {
            let settings = CanvasSettings {
                mode: value_of(&MODES, &canvas.mode)?,
                size: Size::new(canvas.width, canvas.height),
                frame_rate: FrameRate {
                    num: canvas.frame_rate.num,
                    den: canvas.frame_rate.den,
                },
                color: ColorSpace {
                    primaries: value_of(&PRIMARIES, &canvas.color.primaries)?,
                    transfer: value_of(&TRANSFERS, &canvas.color.transfer)?,
                    matrix: value_of(&MATRICES, &canvas.color.matrix)?,
                    range: value_of(&RANGES, &canvas.color.range)?,
                },
            };
            Ok(ConfiguredCanvas::new(
                CanvasId::from_raw(canvas.id),
                canvas.name.clone(),
                settings,
                canvas.enabled,
            ))
        })
        .collect::<Result<Vec<_>, DecodeError>>()?;
    CanvasSet::from_stored(canvases, stored.next_id).map_err(|_| DecodeError::Corrupt)
}

fn encode_canvases(set: &CanvasSet) -> StoredCanvases {
    StoredCanvases {
        next_id: set.next_id(),
        canvases: set
            .canvases()
            .iter()
            .map(|canvas| {
                let settings = canvas.settings();
                StoredCanvas {
                    id: canvas.id().get(),
                    name: canvas.name().to_owned(),
                    mode: name_of(&MODES, settings.mode).to_owned(),
                    width: settings.size.width,
                    height: settings.size.height,
                    frame_rate: StoredRate {
                        num: settings.frame_rate.num,
                        den: settings.frame_rate.den,
                    },
                    color: StoredColor {
                        primaries: name_of(&PRIMARIES, settings.color.primaries).to_owned(),
                        transfer: name_of(&TRANSFERS, settings.color.transfer).to_owned(),
                        matrix: name_of(&MATRICES, settings.color.matrix).to_owned(),
                        range: name_of(&RANGES, settings.color.range).to_owned(),
                    },
                    enabled: canvas.enabled(),
                }
            })
            .collect(),
    }
}

/// When recordings move on to a new file (ADR-0176): valid, or the
/// file is corrupt.
fn decode_splitting(stored: &StoredSplitting) -> Result<FileSplitting, DecodeError> {
    let splitting = FileSplitting {
        minutes: stored.minutes,
        max_mib: stored.max_mib,
    };
    if splitting.is_valid() {
        Ok(splitting)
    } else {
        Err(DecodeError::Corrupt)
    }
}

/// What recordings record (ADR-0191): a known canvas choice and valid
/// tracks, kept as stored, or the file is corrupt.
fn decode_selection(stored: &StoredSelection) -> Result<RecordingSelection, DecodeError> {
    let canvases = RecordedCanvases::from_name(&stored.canvases).ok_or(DecodeError::Corrupt)?;
    let tracks = match &stored.tracks {
        Some(ids) => {
            RecordedTracks::Only(ids.iter().copied().map(AudioTrackId::from_raw).collect())
        }
        None => RecordedTracks::All,
    };
    let selection = RecordingSelection { canvases, tracks };
    if selection.is_valid() {
        Ok(selection)
    } else {
        Err(DecodeError::Corrupt)
    }
}

/// The shortcuts the user changed (ADR-0160): a valid set, or the file
/// is corrupt.
/// What the startup recovery is told, as stored.
fn decode_recovery(stored: &StoredRecovery) -> RecoveryPreferences {
    RecoveryPreferences {
        scan_at_start: stored.scan_at_start,
    }
}

/// The stored background shortcuts: valid identifiers, at most 64, or the
/// file is corrupt.
fn decode_background_hotkeys(stored: &[String]) -> Result<BackgroundHotkeys, DecodeError> {
    let mut hotkeys = BackgroundHotkeys::new();
    for action in stored {
        if !hotkeys.insert(action) {
            return Err(DecodeError::Corrupt);
        }
    }
    Ok(hotkeys)
}

fn encode_plugin_hotkeys(hotkeys: &PluginHotkeys) -> BTreeMap<String, String> {
    let owned = |(id, keys): (&str, &str)| (id.to_owned(), keys.to_owned());
    hotkeys.iter().map(owned).collect()
}

/// The stored shortcuts of plugins: valid, or the file is corrupt.
fn decode_plugin_hotkeys(stored: &BTreeMap<String, String>) -> Result<PluginHotkeys, DecodeError> {
    let mut hotkeys = PluginHotkeys::default();
    let mut kept = stored.iter().map(|(id, keys)| hotkeys.set(id, keys));
    if kept.all(|kept| kept) {
        Ok(hotkeys)
    } else {
        Err(DecodeError::Corrupt)
    }
}

fn decode_hotkeys(stored: &BTreeMap<String, String>) -> Result<HotkeyOverrides, DecodeError> {
    let mut hotkeys = HotkeyOverrides::new();
    for (action, keys) in stored {
        if !hotkeys.set(action, keys) {
            return Err(DecodeError::Corrupt);
        }
    }
    if hotkeys.is_valid() {
        Ok(hotkeys)
    } else {
        Err(DecodeError::Corrupt)
    }
}

/// The stored names of the delay units.
const DELAY_UNITS: [(DelayUnit, &str); 2] = [
    (DelayUnit::Seconds, "seconds"),
    (DelayUnit::MinutesSeconds, "minutes_seconds"),
];

/// The Instant Delay settings kept (ADR-0225): every delay within 0 to
/// 1200 s and presets that make a valid list.
fn decode_delay(stored: &StoredDelay) -> Result<DelayPreferences, DecodeError> {
    let delay = |seconds| StreamDelay::from_seconds(seconds).map_err(|_| DecodeError::Corrupt);
    let presets = stored
        .presets
        .iter()
        .map(|preset| {
            Ok(UserDelayPreset {
                name: preset.name.clone(),
                delay: delay(preset.seconds)?,
                keys: preset.keys.clone(),
            })
        })
        .collect::<Result<Vec<_>, DecodeError>>()?;
    let settings = DelayPreferences {
        target: delay(stored.seconds)?,
        unit: value_of(&DELAY_UNITS, &stored.unit)?,
        confirm_large_drop: stored.confirm_large_drop,
        presets,
    };
    if settings.is_valid() {
        Ok(settings)
    } else {
        Err(DecodeError::Corrupt)
    }
}

/// The adaptive policy as the file keeps it (ADR-0220).
fn encode_adaptive(policy: AdaptivePolicyPreferences) -> StoredAdaptive {
    StoredAdaptive {
        enabled: policy.enabled,
        may_lower_recording: policy.may_lower_recording,
        stream_floor_percent: policy.stream_floor_percent,
    }
}

/// The Instant Delay settings as the file keeps them (ADR-0225).
fn encode_delay(settings: &DelayPreferences) -> StoredDelay {
    StoredDelay {
        seconds: settings.target.seconds(),
        unit: name_of(&DELAY_UNITS, settings.unit).to_owned(),
        confirm_large_drop: settings.confirm_large_drop,
        presets: settings
            .presets
            .iter()
            .map(|preset| StoredDelayPreset {
                name: preset.name.clone(),
                seconds: preset.delay.seconds(),
                keys: preset.keys.clone(),
            })
            .collect(),
    }
}

/// The adaptive policy kept, if any (ADR-0220).
fn decode_adaptive(
    stored: Option<&StoredAdaptive>,
) -> Result<Option<AdaptivePolicyPreferences>, DecodeError> {
    let Some(stored) = stored else {
        return Ok(None);
    };
    let policy = AdaptivePolicyPreferences {
        enabled: stored.enabled,
        may_lower_recording: stored.may_lower_recording,
        stream_floor_percent: stored.stream_floor_percent,
    };
    if policy.is_valid() {
        Ok(Some(policy))
    } else {
        Err(DecodeError::Corrupt)
    }
}

fn decode_window(stored: StoredWindow) -> Result<WindowPlacement, DecodeError> {
    let window = WindowPlacement {
        x: stored.x,
        y: stored.y,
        width: stored.width,
        height: stored.height,
        maximized: stored.maximized,
        display: stored.display,
    };
    if window.is_valid() {
        Ok(window)
    } else {
        Err(DecodeError::Corrupt)
    }
}

fn decode_display(stored: &StoredDisplay) -> Result<DisplaySettings, DecodeError> {
    let display = DisplaySettings {
        ui_scale: stored.ui_scale,
        motion: value_of(&MOTIONS, &stored.motion)?,
        preview: value_of(&PREVIEW_DETAILS, &stored.preview)?,
    };
    if !display.is_valid() {
        return Err(DecodeError::Corrupt);
    }
    Ok(display)
}

fn decode_appearance(stored: &StoredAppearance) -> Result<AppearancePreferences, DecodeError> {
    let theme = match stored.theme.as_str() {
        "dark" => AppearanceTheme::Dark,
        "light" => AppearanceTheme::Light,
        _ => return Err(DecodeError::Corrupt),
    };
    let material = match stored.material.as_str() {
        "acrylic" => BackdropMaterial::Acrylic,
        "mica" => BackdropMaterial::Mica,
        _ => return Err(DecodeError::Corrupt),
    };
    let appearance = AppearancePreferences {
        theme,
        window_opacity: stored.window_opacity,
        blur: stored.blur,
        material,
        glow: stored.glow,
        light: stored.light,
        opaque: stored.opaque,
        opaque_canvases: stored.opaque_canvases,
        pointer_sheen: stored.pointer_sheen,
    };
    if !appearance.is_valid() {
        return Err(DecodeError::Corrupt);
    }
    Ok(appearance)
}

/// A stored interface language: a language subtag, or the file is
/// corrupt.
fn decode_language(tag: Option<String>) -> Result<Option<String>, DecodeError> {
    match tag {
        Some(tag) if !is_valid_language_tag(&tag) => Err(DecodeError::Corrupt),
        tag => Ok(tag),
    }
}

/// A stored folder: an absolute path, or the file is corrupt.
fn decode_folder(folder: Option<String>) -> Result<Option<PathBuf>, DecodeError> {
    match folder {
        Some(folder) if is_valid_recordings_folder(Path::new(&folder)) => {
            Ok(Some(PathBuf::from(folder)))
        }
        Some(_) => Err(DecodeError::Corrupt),
        None => Ok(None),
    }
}

/// A folder as stored: its name, which must be Unicode.
fn encode_folder(folder: Option<&PathBuf>) -> serde_json::Result<Option<String>> {
    folder
        .map(|folder| {
            folder
                .to_str()
                .map(str::to_owned)
                .ok_or_else(|| serde::ser::Error::custom("the folder's name is not Unicode"))
        })
        .transpose()
}

fn encode_replay(replay: ReplayPreferences) -> StoredReplay {
    StoredReplay {
        seconds: replay.seconds,
        max_mib: replay.max_mib,
    }
}

fn encode_window(window: &WindowPlacement) -> StoredWindow {
    StoredWindow {
        x: window.x,
        y: window.y,
        width: window.width,
        height: window.height,
        maximized: window.maximized,
        display: window.display.clone(),
    }
}

/// Serialise the preferences: pretty-printed, with a final newline. A
/// folder whose name is not Unicode is refused before it gets here.
fn encode(saved: &Saved) -> serde_json::Result<Vec<u8>> {
    let recordings_folder = encode_folder(saved.recordings_folder.as_ref())?;
    let file = File {
        format: FORMAT.to_owned(),
        version: VERSION,
        check_for_updates: saved.checks_for_updates,
        recordings_folder,
        name_template: saved
            .file_name_template
            .as_ref()
            .map(|template| template.as_str().to_owned()),
        virtual_camera: saved.camera_name.as_ref().map(|name| StoredCamera {
            name: name.as_str().to_owned(),
        }),
        canvases: saved.canvas_set.as_ref().map(encode_canvases),
        audio_routing_mode: saved
            .audio_routing_mode
            .map(|mode| name_of(&ROUTING_MODES, mode).to_owned()),
        recording_container: saved
            .recording_container
            .map(|container| name_of(&RECORDING_CONTAINERS, container).to_owned()),
        replay_buffer: saved.replay.map(encode_replay),
        auto_remux: match saved.auto_remux {
            AutoRemux::Off => None,
            AutoRemux::To(target) => Some(name_of(&REMUX_TARGETS, target).to_owned()),
        },
        hotkeys: saved
            .hotkeys
            .iter()
            .map(|(action, keys)| (action.to_owned(), keys.to_owned()))
            .collect(),
        splitting: saved.file_splitting.map(|splitting| StoredSplitting {
            minutes: splitting.minutes,
            max_mib: splitting.max_mib,
        }),
        selection: saved
            .recording_selection
            .as_ref()
            .map(|selection| StoredSelection {
                canvases: selection.canvases.as_str().to_owned(),
                tracks: match &selection.tracks {
                    RecordedTracks::All => None,
                    RecordedTracks::Only(ids) => Some(ids.iter().map(|id| id.get()).collect()),
                },
            }),
        window: saved.window.as_ref().map(encode_window),
        adaptive_policy: saved.adaptive.map(encode_adaptive),
        instant_delay: saved.delay.as_ref().map(encode_delay),
        delay_folder: encode_folder(saved.delay_folder.as_ref())?,
        language: saved.language.clone(),
        recovery: saved.recovery.map(|recovery| StoredRecovery {
            scan_at_start: recovery.scan_at_start,
        }),
        background_hotkeys: saved.background_hotkeys.iter().map(str::to_owned).collect(),
        plugin_hotkeys: encode_plugin_hotkeys(&saved.plugin_hotkeys),
        system_notifications: saved.system_notifications,
        multitrack: saved.multitrack,
        output_video: saved.output_video.as_ref().map(encode_output_video),
        delay_plan: saved.delay_plan.as_ref().map(encode_delay_plan),
        delay_policy: saved.delay_policy.map(encode_delay_policy),
        delay_effects: saved.delay_effects.as_ref().and_then(encode_delay_effects),
        delay_live: saved.delay_live.as_ref().map(encode_delay_live),
        upkeep: encode_upkeep(&saved.upkeep)?,
        processing: encode_processing(saved.processing),
        recording_codec: encode_recording_codec(saved.recording_codec),
        clipping: saved.clipping,
        clips: encode_clips(&saved.clips),
        display: saved.display.map(|display| StoredDisplay {
            ui_scale: display.ui_scale,
            motion: name_of(&MOTIONS, display.motion).to_owned(),
            preview: name_of(&PREVIEW_DETAILS, display.preview).to_owned(),
        }),
        disk_space: saved.disk_space_limits.map(|limits| StoredSpace {
            warn_below_gib: limits.warn_below_gib,
            stop_below_gib: limits.stop_below_gib,
        }),
        appearance: saved.appearance.map(|appearance| StoredAppearance {
            theme: match appearance.theme {
                AppearanceTheme::Dark => "dark",
                AppearanceTheme::Light => "light",
            }
            .to_owned(),
            window_opacity: appearance.window_opacity,
            blur: appearance.blur,
            material: match appearance.material {
                BackdropMaterial::Acrylic => "acrylic",
                BackdropMaterial::Mica => "mica",
            }
            .to_owned(),
            glow: appearance.glow,
            light: appearance.light,
            opaque: appearance.opaque,
            opaque_canvases: appearance.opaque_canvases,
            pointer_sheen: appearance.pointer_sheen,
        }),
    };
    let mut bytes = serde_json::to_vec_pretty(&file)?;
    bytes.push(b'\n');
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::PREFERENCES_FILE;
    use crate::test_support::TempDir;

    fn sample() -> AppearancePreferences {
        AppearancePreferences {
            theme: AppearanceTheme::Light,
            window_opacity: 85,
            blur: 0,
            material: BackdropMaterial::Mica,
            glow: 35,
            light: 100,
            opaque: true,
            opaque_canvases: false,
            pointer_sheen: true,
        }
    }

    /// How a file written by this build names its version.
    const CURRENT_VERSION: &str = "\"version\": 39";

    fn open(path: &Path) -> JsonPreferencesStore {
        let opened = JsonPreferencesStore::open(path).unwrap();
        assert_eq!(opened.set_aside, None);
        opened.store
    }

    #[test]
    fn a_missing_file_means_nothing_is_saved_and_opening_creates_nothing() {
        let dir = TempDir::new("prefs-missing");
        let path = dir.path().join("nested").join(PREFERENCES_FILE);
        let store = open(&path);
        assert_eq!(store.appearance().unwrap(), None);
        assert!(!path.exists());
        assert!(!path.parent().unwrap().exists());
    }

    #[test]
    fn a_saved_appearance_is_read_back_after_reopening() {
        let dir = TempDir::new("prefs-roundtrip");
        let path = dir.path().join("nested").join(PREFERENCES_FILE);
        let store = open(&path);
        store.save_appearance(sample()).unwrap();
        assert_eq!(store.appearance().unwrap(), Some(sample()));
        drop(store);
        assert_eq!(open(&path).appearance().unwrap(), Some(sample()));
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("\"format\": \"openrecord.preferences\""),
            "{text}"
        );
        assert!(text.contains("\"theme\": \"light\""), "{text}");
        assert!(text.ends_with('\n'));
    }

    #[test]
    fn a_version_1_file_reads_with_opaque_canvases_and_is_rewritten_as_version_15() {
        let dir = TempDir::new("prefs-v1");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":1,"appearance":{"theme":"dark","window_opacity":40,"blur":10,"material":"mica","glow":5,"light":60,"opaque":false}}"#,
        )
        .unwrap();
        let store = open(&path);
        let read = store.appearance().unwrap().expect("an appearance");
        assert!(read.opaque_canvases);
        assert!(!read.pointer_sheen);
        assert_eq!((read.window_opacity, read.light), (40, 60));
        assert!(store.checks_for_updates().unwrap());
        assert_eq!(store.recordings_folder().unwrap(), None);
        store.save_appearance(read).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(CURRENT_VERSION), "{text}");
        assert!(text.contains("\"opaque_canvases\": true"), "{text}");
        assert!(text.contains("\"check_for_updates\": true"), "{text}");
        assert!(text.contains("\"pointer_sheen\": false"), "{text}");
        assert!(text.contains("\"recordings_folder\": null"), "{text}");
        assert!(text.contains("\"virtual_camera\": null"), "{text}");
    }

    #[test]
    fn the_update_check_is_on_until_turned_off_and_is_kept_apart_from_the_appearance() {
        let dir = TempDir::new("prefs-updates");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":2,"appearance":null}"#,
        )
        .unwrap();
        let store = open(&path);
        assert!(store.checks_for_updates().unwrap());
        store.save_checks_for_updates(false).unwrap();
        store.save_appearance(sample()).unwrap();
        drop(store);
        let store = open(&path);
        assert!(!store.checks_for_updates().unwrap());
        assert_eq!(store.appearance().unwrap(), Some(sample()));
        store.save_checks_for_updates(true).unwrap();
        assert!(open(&path).checks_for_updates().unwrap());
    }

    #[test]
    fn a_version_3_file_reads_without_the_pointer_sheen_and_is_rewritten_as_version_15() {
        let dir = TempDir::new("prefs-v3");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":3,"check_for_updates":false,"appearance":{"theme":"light","window_opacity":40,"blur":10,"material":"acrylic","glow":5,"light":60,"opaque":false,"opaque_canvases":false}}"#,
        )
        .unwrap();
        let store = open(&path);
        let read = store.appearance().unwrap().expect("an appearance");
        assert!(!read.pointer_sheen);
        assert!(!read.opaque_canvases);
        assert!(!store.checks_for_updates().unwrap());
        store
            .save_appearance(AppearancePreferences {
                pointer_sheen: true,
                ..read
            })
            .unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(CURRENT_VERSION), "{text}");
        assert!(text.contains("\"pointer_sheen\": true"), "{text}");
        assert!(text.contains("\"check_for_updates\": false"), "{text}");
        drop(store);
        assert!(open(&path).appearance().unwrap().unwrap().pointer_sheen);
    }

    #[test]
    fn a_version_3_file_with_a_recordings_folder_keeps_it_and_is_rewritten_as_version_15() {
        // Builds of the recordings folder branch wrote the folder into
        // their version 3, before main's version 4 existed.
        let dir = TempDir::new("prefs-v3-folder");
        let path = dir.path().join(PREFERENCES_FILE);
        let folder = dir.path().join("Chosen");
        let quoted = serde_json::to_string(folder.to_str().unwrap()).unwrap();
        fs::write(
            &path,
            format!(
                r#"{{"format":"openrecord.preferences","version":3,"check_for_updates":false,"appearance":null,"recordings_folder":{quoted}}}"#
            ),
        )
        .unwrap();
        let store = open(&path);
        assert_eq!(store.recordings_folder().unwrap(), Some(folder.clone()));
        assert_eq!(store.appearance().unwrap(), None);
        assert!(!store.checks_for_updates().unwrap());
        store.save_appearance(sample()).unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(store.recordings_folder().unwrap(), Some(folder));
        assert_eq!(store.appearance().unwrap(), Some(sample()));
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(CURRENT_VERSION), "{text}");
        assert!(text.contains("\"check_for_updates\": false"), "{text}");
    }

    #[test]
    fn a_version_4_file_reads_with_the_default_folder_and_is_rewritten_as_version_15() {
        let dir = TempDir::new("prefs-v4");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":4,"check_for_updates":false,"appearance":{"theme":"light","window_opacity":85,"blur":0,"material":"mica","glow":35,"light":100,"opaque":true,"opaque_canvases":false,"pointer_sheen":true}}"#,
        )
        .unwrap();
        let store = open(&path);
        assert_eq!(store.appearance().unwrap(), Some(sample()));
        assert!(!store.checks_for_updates().unwrap());
        assert_eq!(store.recordings_folder().unwrap(), None);
        let folder = dir.path().join("Recordings");
        store.save_recordings_folder(Some(&folder)).unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(store.appearance().unwrap(), Some(sample()));
        assert!(!store.checks_for_updates().unwrap());
        assert_eq!(store.recordings_folder().unwrap(), Some(folder));
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(CURRENT_VERSION), "{text}");
        assert!(text.contains("\"check_for_updates\": false"), "{text}");
    }

    #[test]
    fn a_version_2_file_reads_with_the_default_folder_and_keeps_its_appearance() {
        let dir = TempDir::new("prefs-v2");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":2,"appearance":{"theme":"light","window_opacity":85,"blur":0,"material":"mica","glow":35,"light":100,"opaque":true,"opaque_canvases":false}}"#,
        )
        .unwrap();
        let stored = AppearancePreferences {
            pointer_sheen: false,
            ..sample()
        };
        let store = open(&path);
        assert_eq!(store.appearance().unwrap(), Some(stored));
        assert!(store.checks_for_updates().unwrap());
        assert_eq!(store.recordings_folder().unwrap(), None);
        let folder = dir.path().join("Recordings");
        store.save_recordings_folder(Some(&folder)).unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(store.appearance().unwrap(), Some(stored));
        assert_eq!(store.recordings_folder().unwrap(), Some(folder));
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(CURRENT_VERSION), "{text}");
    }

    #[test]
    fn the_recordings_folder_and_the_appearance_are_saved_without_erasing_each_other() {
        let dir = TempDir::new("prefs-folder");
        let path = dir.path().join("nested").join(PREFERENCES_FILE);
        let folder = dir.path().join("Récordings — D");
        let store = open(&path);
        store.save_recordings_folder(Some(&folder)).unwrap();
        store.save_appearance(sample()).unwrap();
        assert_eq!(store.recordings_folder().unwrap(), Some(folder.clone()));
        drop(store);

        let store = open(&path);
        assert_eq!(store.appearance().unwrap(), Some(sample()));
        assert_eq!(store.recordings_folder().unwrap(), Some(folder.clone()));
        // Going back to the default keeps no path, and the appearance.
        store.save_recordings_folder(None).unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(store.recordings_folder().unwrap(), None);
        assert_eq!(store.appearance().unwrap(), Some(sample()));
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("cordings —"), "{text}");
    }

    #[test]
    fn a_relative_folder_is_refused_and_changes_nothing() {
        let dir = TempDir::new("prefs-relative");
        let path = dir.path().join(PREFERENCES_FILE);
        let store = open(&path);
        let folder = dir.path().join("Recordings");
        store.save_recordings_folder(Some(&folder)).unwrap();
        let before = fs::read(&path).unwrap();
        for relative in ["Recordings", ""] {
            assert!(store
                .save_recordings_folder(Some(Path::new(relative)))
                .is_err());
        }
        assert_eq!(store.recordings_folder().unwrap(), Some(folder));
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    #[test]
    fn a_relative_or_empty_folder_in_the_file_makes_it_corrupt() {
        for (n, folder) in ["\"Recordings\"", "\"\"", "42"].into_iter().enumerate() {
            let dir = TempDir::new(&format!("prefs-bad-folder-{n}"));
            let path = dir.path().join(PREFERENCES_FILE);
            let bytes = format!(
                r#"{{"format":"openrecord.preferences","version":5,"appearance":null,"recordings_folder":{folder}}}"#
            );
            fs::write(&path, &bytes).unwrap();
            let opened = JsonPreferencesStore::open(&path).unwrap();
            let aside = opened.set_aside.expect("set aside");
            assert_eq!(fs::read(&aside).unwrap(), bytes.as_bytes(), "case {n}");
            assert_eq!(opened.store.recordings_folder().unwrap(), None, "case {n}");
        }
    }

    fn camera(name: &str) -> CameraName {
        CameraName::parse(name).unwrap()
    }

    #[test]
    fn a_version_5_file_reads_without_a_camera_name_and_is_rewritten_as_version_15() {
        let dir = TempDir::new("prefs-v5");
        let path = dir.path().join(PREFERENCES_FILE);
        let folder = dir.path().join("Recordings");
        let quoted = serde_json::to_string(folder.to_str().unwrap()).unwrap();
        fs::write(
            &path,
            format!(
                r#"{{"format":"openrecord.preferences","version":5,"check_for_updates":false,"appearance":{{"theme":"light","window_opacity":85,"blur":0,"material":"mica","glow":35,"light":100,"opaque":true,"opaque_canvases":false,"pointer_sheen":true}},"recordings_folder":{quoted}}}"#
            ),
        )
        .unwrap();
        let store = open(&path);
        assert_eq!(store.appearance().unwrap(), Some(sample()));
        assert!(!store.checks_for_updates().unwrap());
        assert_eq!(store.recordings_folder().unwrap(), Some(folder.clone()));
        assert_eq!(store.camera_name().unwrap(), None);
        store.save_camera_name(&camera("Studio cam")).unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(store.camera_name().unwrap(), Some(camera("Studio cam")));
        assert_eq!(store.appearance().unwrap(), Some(sample()));
        assert!(!store.checks_for_updates().unwrap());
        assert_eq!(store.recordings_folder().unwrap(), Some(folder));
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(CURRENT_VERSION), "{text}");
        assert!(text.contains("\"name\": \"Studio cam\""), "{text}");
    }

    #[test]
    fn a_version_3_file_with_a_camera_name_keeps_it_and_is_rewritten_as_version_15() {
        // Builds of the virtual camera self-install branch wrote the name
        // into their version 3, before main's versions 4 and 5 existed.
        let dir = TempDir::new("prefs-v3-camera");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":3,"appearance":{"theme":"light","window_opacity":85,"blur":0,"material":"mica","glow":35,"light":100,"opaque":true,"opaque_canvases":false},"virtual_camera":{"name":"Desk"}}"#,
        )
        .unwrap();
        let store = open(&path);
        assert_eq!(store.camera_name().unwrap(), Some(camera("Desk")));
        let stored = AppearancePreferences {
            pointer_sheen: false,
            ..sample()
        };
        assert_eq!(store.appearance().unwrap(), Some(stored));
        assert!(store.checks_for_updates().unwrap());
        assert_eq!(store.recordings_folder().unwrap(), None);
        store.save_checks_for_updates(false).unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(store.camera_name().unwrap(), Some(camera("Desk")));
        assert_eq!(store.appearance().unwrap(), Some(stored));
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(CURRENT_VERSION), "{text}");
    }

    #[test]
    fn the_camera_name_and_the_other_preferences_are_saved_together() {
        let dir = TempDir::new("prefs-camera");
        let path = dir.path().join(PREFERENCES_FILE);
        let folder = dir.path().join("Recordings");
        let store = open(&path);
        store.save_camera_name(&camera("Studio cam")).unwrap();
        // Saving one keeps the others, in memory and on disk.
        store.save_appearance(sample()).unwrap();
        store.save_recordings_folder(Some(&folder)).unwrap();
        store.save_checks_for_updates(false).unwrap();
        store.save_camera_name(&camera("Desk")).unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(store.appearance().unwrap(), Some(sample()));
        assert_eq!(store.camera_name().unwrap(), Some(camera("Desk")));
        assert_eq!(store.recordings_folder().unwrap(), Some(folder));
        assert!(!store.checks_for_updates().unwrap());
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"name\": \"Desk\""), "{text}");
    }

    fn pattern(text: &str) -> FileNameTemplate {
        FileNameTemplate::parse(text).unwrap()
    }

    #[test]
    fn a_version_6_file_reads_with_the_default_names_and_is_rewritten_as_version_15() {
        let dir = TempDir::new("prefs-v6");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":6,"check_for_updates":false,"appearance":null,"recordings_folder":null,"virtual_camera":{"name":"Desk"}}"#,
        )
        .unwrap();
        let store = open(&path);
        assert_eq!(store.file_name_template().unwrap(), None);
        assert_eq!(store.camera_name().unwrap(), Some(camera("Desk")));
        store
            .save_file_name_template(Some(&pattern("Take {counter}")))
            .unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(
            store.file_name_template().unwrap(),
            Some(pattern("Take {counter}"))
        );
        assert_eq!(store.camera_name().unwrap(), Some(camera("Desk")));
        assert!(!store.checks_for_updates().unwrap());
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(CURRENT_VERSION), "{text}");
        assert!(
            text.contains("\"file_name_template\": \"Take {counter}\""),
            "{text}"
        );
    }

    #[test]
    fn the_disk_space_levels_are_saved_with_the_rest_and_an_older_file_has_none() {
        let dir = TempDir::new("prefs-space");
        let path = dir.path().join(PREFERENCES_FILE);
        let store = open(&path);
        assert_eq!(store.disk_space_limits().unwrap(), None);
        let limits = DiskSpaceLimits {
            warn_below_gib: 20,
            stop_below_gib: 5,
        };
        store.save_camera_name(&camera("Desk")).unwrap();
        store.save_disk_space_limits(Some(limits)).unwrap();
        // Levels that are not valid are refused and change nothing.
        assert!(store
            .save_disk_space_limits(Some(DiskSpaceLimits {
                warn_below_gib: 5,
                stop_below_gib: 5,
            }))
            .is_err());
        drop(store);
        let store = open(&path);
        assert_eq!(store.disk_space_limits().unwrap(), Some(limits));
        assert_eq!(store.camera_name().unwrap(), Some(camera("Desk")));
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(CURRENT_VERSION), "{text}");
        assert!(text.contains("\"warn_below_gib\": 20"), "{text}");
        store.save_disk_space_limits(None).unwrap();
        drop(store);
        assert_eq!(open(&path).disk_space_limits().unwrap(), None);

        // A version 7 file has no levels and is read as it was.
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":7,"check_for_updates":false,"appearance":null,"file_name_template":"Take {counter}"}"#,
        )
        .unwrap();
        let store = open(&path);
        assert_eq!(store.disk_space_limits().unwrap(), None);
        assert!(!store.checks_for_updates().unwrap());
    }

    #[test]
    fn disk_space_levels_that_are_not_valid_make_the_file_corrupt() {
        for (n, levels) in ["[4,4]", "[3,4]", "[4,0]", "[2000,1]"]
            .into_iter()
            .enumerate()
        {
            let dir = TempDir::new(&format!("prefs-bad-space-{n}"));
            let path = dir.path().join(PREFERENCES_FILE);
            let (warn, stop) = levels.trim_matches(['[', ']']).split_once(',').unwrap();
            fs::write(
                &path,
                format!(
                    r#"{{"format":"openrecord.preferences","version":8,"appearance":null,"disk_space":{{"warn_below_gib":{warn},"stop_below_gib":{stop}}}}}"#
                ),
            )
            .unwrap();
            let opened = JsonPreferencesStore::open(&path).unwrap();
            assert!(opened.set_aside.is_some(), "{levels}");
            assert_eq!(opened.store.disk_space_limits().unwrap(), None);
        }
    }

    /// A set unlike the standard one: Mobile only at 30 fps and a custom
    /// size, a disabled HDR Square canvas, and a removed canvas whose
    /// identifier stays used.
    fn edited_canvases() -> CanvasSet {
        use openrecord_domain::canvas::{AspectPreset, CanvasSetup};

        let mut set = CanvasSet::standard();
        let mobile = set.canvases()[1].id();
        set.set_size(mobile, Size::new(1080, 2340)).unwrap();
        set.set_frame_rate(
            mobile,
            FrameRate {
                num: 30_000,
                den: 1_001,
            },
        )
        .unwrap();
        let gone = set
            .add(
                "Gone",
                CanvasSettings::preset(AspectPreset::Portrait, FrameRate::FPS_30),
                false,
            )
            .unwrap();
        set.remove(gone).unwrap();
        let square = set
            .add(
                "Square",
                CanvasSettings::preset(AspectPreset::Square, FrameRate::FPS_60),
                true,
            )
            .unwrap();
        set.set_color(square, ColorSpace::BT2020_HDR10).unwrap();
        set.apply_setup(CanvasSetup::MobileOnly).unwrap();
        set
    }

    /// A version 9 file whose one canvas has these fields.
    fn canvas_file(canvas: &str) -> String {
        format!(
            r#"{{"format":"openrecord.preferences","version":9,"appearance":null,"canvases":{{"next_id":2,"canvases":[{canvas}]}}}}"#
        )
    }

    const GOOD_CANVAS: &str = r#"{"id":1,"name":"PC","mode":"pc","width":1920,"height":1080,"frame_rate":{"num":60,"den":1},"color":{"primaries":"bt709","transfer":"bt709","matrix":"bt709","range":"limited"},"enabled":true}"#;

    #[test]
    fn the_canvas_set_is_saved_with_the_rest_and_read_back_whole() {
        let dir = TempDir::new("prefs-canvases");
        let path = dir.path().join(PREFERENCES_FILE);
        let store = open(&path);
        assert_eq!(store.canvas_set().unwrap(), None);
        let set = edited_canvases();
        store.save_camera_name(&camera("Desk")).unwrap();
        store.save_canvas_set(Some(&set)).unwrap();
        drop(store);

        let store = open(&path);
        let read = store.canvas_set().unwrap().expect("a canvas set");
        assert_eq!(read, set);
        assert_eq!(read.next_id(), set.next_id());
        assert_eq!(store.camera_name().unwrap(), Some(camera("Desk")));
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(CURRENT_VERSION), "{text}");
        assert!(text.contains("\"mode\": \"mobile\""), "{text}");
        assert!(text.contains("\"num\": 30000"), "{text}");
        assert!(text.contains("\"transfer\": \"pq\""), "{text}");
        assert!(text.contains("\"next_id\": 5"), "{text}");

        // Back to the standard set: nothing is kept.
        store.save_canvas_set(None).unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(store.canvas_set().unwrap(), None);
        assert_eq!(store.camera_name().unwrap(), Some(camera("Desk")));
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"canvases\": null"), "{text}");

        // A file of this version with one plain canvas reads as written.
        fs::write(&path, canvas_file(GOOD_CANVAS)).unwrap();
        let read = open(&path).canvas_set().unwrap().expect("a canvas set");
        assert_eq!(read.canvases().len(), 1);
        assert_eq!(read.canvases()[0].settings(), CanvasSettings::standard_pc());
    }

    #[test]
    fn a_version_8_file_reads_with_the_standard_canvases_and_is_rewritten_as_version_15() {
        let dir = TempDir::new("prefs-v8");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":8,"check_for_updates":false,"appearance":null,"disk_space":{"warn_below_gib":20,"stop_below_gib":5}}"#,
        )
        .unwrap();
        let store = open(&path);
        assert_eq!(store.canvas_set().unwrap(), None);
        assert!(!store.checks_for_updates().unwrap());
        store.save_checks_for_updates(true).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(CURRENT_VERSION), "{text}");
        assert!(text.contains("\"canvases\": null"), "{text}");
        assert!(text.contains("\"warn_below_gib\": 20"), "{text}");
    }

    #[test]
    fn canvases_that_make_no_valid_set_make_the_file_corrupt() {
        let with = |from: &str, to: &str| {
            assert!(GOOD_CANVAS.contains(from), "{from}");
            canvas_file(&GOOD_CANVAS.replacen(from, to, 1))
        };
        let five = [GOOD_CANVAS; 5].join(",");
        let twice = format!("{GOOD_CANVAS},{GOOD_CANVAS}");
        let cases = [
            // A size outside the limits, odd, or not the mode's shape.
            with("\"width\":1920", "\"width\":1921"),
            with("\"width\":1920", "\"width\":64"),
            with("\"width\":1920", "\"width\":9000"),
            with("\"width\":1920", "\"width\":1000"),
            // A frame rate outside the limits.
            with("\"num\":60", "\"num\":0"),
            with("\"num\":60", "\"num\":241"),
            with("\"den\":1}", "\"den\":2000}"),
            // An RGB output, or names this build does not know.
            with("\"matrix\":\"bt709\"", "\"matrix\":\"identity\""),
            with("\"mode\":\"pc\"", "\"mode\":\"tv\""),
            with("\"range\":\"limited\"", "\"range\":\"studio\""),
            with("\"primaries\":\"bt709\"", "\"primaries\":\"aces\""),
            // A name that cannot be one, nothing enabled.
            with("\"name\":\"PC\"", "\"name\":\"  \""),
            with("\"name\":\"PC\"", "\"name\":\"bell\\u0007\""),
            with("\"enabled\":true", "\"enabled\":false"),
            // No canvas, one twice, more than four.
            canvas_file(""),
            canvas_file(&twice),
            canvas_file(&five),
            // A missing field.
            with(",\"enabled\":true", ""),
        ];
        for (n, bytes) in cases.iter().enumerate() {
            let dir = TempDir::new(&format!("prefs-bad-canvases-{n}"));
            let path = dir.path().join(PREFERENCES_FILE);
            fs::write(&path, bytes).unwrap();
            let opened = JsonPreferencesStore::open(&path).unwrap();
            let aside = opened.set_aside.expect("set aside");
            assert_eq!(fs::read(&aside).unwrap(), bytes.as_bytes(), "case {n}");
            assert_eq!(opened.store.canvas_set().unwrap(), None, "case {n}");
        }
    }

    #[test]
    fn the_file_name_pattern_and_the_other_preferences_are_saved_together() {
        let dir = TempDir::new("prefs-pattern");
        let path = dir.path().join(PREFERENCES_FILE);
        let folder = dir.path().join("Recordings");
        let store = open(&path);
        store
            .save_file_name_template(Some(&pattern("{scene} {date}")))
            .unwrap();
        store.save_recordings_folder(Some(&folder)).unwrap();
        store.save_camera_name(&camera("Desk")).unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(
            store.file_name_template().unwrap(),
            Some(pattern("{scene} {date}"))
        );
        assert_eq!(store.recordings_folder().unwrap(), Some(folder));
        // Back to the default: nothing is kept.
        store.save_file_name_template(None).unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(store.file_name_template().unwrap(), None);
        assert_eq!(store.camera_name().unwrap(), Some(camera("Desk")));
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"file_name_template\": null"), "{text}");
    }

    #[test]
    fn an_invalid_file_name_pattern_makes_the_file_corrupt() {
        for (n, text) in ["", " padded ", "a/b", "{user}", "{date", "bell\\u0007"]
            .into_iter()
            .enumerate()
        {
            let dir = TempDir::new(&format!("prefs-bad-pattern-{n}"));
            let path = dir.path().join(PREFERENCES_FILE);
            let bytes = format!(
                r#"{{"format":"openrecord.preferences","version":7,"appearance":null,"file_name_template":"{text}"}}"#
            );
            fs::write(&path, &bytes).unwrap();
            let opened = JsonPreferencesStore::open(&path).unwrap();
            assert!(opened.set_aside.is_some(), "case {n}");
            assert_eq!(opened.store.file_name_template().unwrap(), None, "case {n}");
        }
    }

    #[test]
    fn an_invalid_camera_name_makes_the_file_corrupt() {
        let long = "a".repeat(CameraName::MAX_CHARS + 1);
        for (n, name) in [
            "",
            " padded ",
            "bell\\u0007",
            "evil\\u202egpj",
            long.as_str(),
        ]
        .into_iter()
        .enumerate()
        {
            let dir = TempDir::new(&format!("prefs-bad-camera-{n}"));
            let path = dir.path().join(PREFERENCES_FILE);
            let bytes = format!(
                r#"{{"format":"openrecord.preferences","version":6,"appearance":null,"virtual_camera":{{"name":"{name}"}}}}"#
            );
            fs::write(&path, &bytes).unwrap();
            let opened = JsonPreferencesStore::open(&path).unwrap();
            assert!(opened.set_aside.is_some(), "case {n}");
            assert_eq!(opened.store.camera_name().unwrap(), None, "case {n}");
        }
    }

    #[test]
    fn a_null_appearance_means_nothing_is_saved() {
        let dir = TempDir::new("prefs-null");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":1,"appearance":null}"#,
        )
        .unwrap();
        assert_eq!(open(&path).appearance().unwrap(), None);
    }

    #[test]
    fn a_corrupt_file_is_set_aside_and_nothing_is_saved() {
        let cases: [&[u8]; 6] = [
            b"not json",
            br#"{"format":"openrecord.destinations","version":1}"#,
            br#"{"format":"openrecord.preferences","version":0}"#,
            br#"{"format":"openrecord.preferences","version":1,"appearance":{"theme":"dark","window_opacity":101,"blur":0,"material":"mica","glow":0,"light":0,"opaque":false}}"#,
            br#"{"format":"openrecord.preferences","version":1,"appearance":{"theme":"sepia","window_opacity":1,"blur":0,"material":"mica","glow":0,"light":0,"opaque":false}}"#,
            br#"{"format":"openrecord.preferences","version":1,"appearance":{"theme":"dark","window_opacity":1,"blur":0,"material":"glass","glow":0,"light":0,"opaque":false}}"#,
        ];
        for (n, bytes) in cases.into_iter().enumerate() {
            let dir = TempDir::new(&format!("prefs-corrupt-{n}"));
            let path = dir.path().join(PREFERENCES_FILE);
            fs::write(&path, bytes).unwrap();
            let opened = JsonPreferencesStore::open(&path).unwrap();
            let aside = opened.set_aside.expect("set aside");
            assert_eq!(fs::read(&aside).unwrap(), bytes, "case {n}");
            assert!(!path.exists(), "case {n}");
            assert_eq!(opened.store.appearance().unwrap(), None, "case {n}");
        }
    }

    #[test]
    fn a_newer_file_is_refused_and_left_untouched() {
        let dir = TempDir::new("prefs-newer");
        let path = dir.path().join(PREFERENCES_FILE);
        let newer = VERSION + 1;
        let bytes =
            format!(r#"{{"format":"openrecord.preferences","version":{newer},"language":"fr"}}"#);
        fs::write(&path, &bytes).unwrap();
        match JsonPreferencesStore::open(&path) {
            Err(PreferencesFileError::NewerSchema {
                found, supported, ..
            }) => assert_eq!((found, supported), (newer, VERSION)),
            other => panic!("{other:?}"),
        }
        assert_eq!(fs::read(&path).unwrap(), bytes.as_bytes());
    }

    #[test]
    fn an_invalid_appearance_is_refused_and_changes_nothing() {
        let dir = TempDir::new("prefs-invalid");
        let path = dir.path().join(PREFERENCES_FILE);
        let store = open(&path);
        store.save_appearance(sample()).unwrap();
        let before = fs::read(&path).unwrap();
        let invalid = AppearancePreferences {
            blur: 101,
            ..sample()
        };
        assert!(store.save_appearance(invalid).is_err());
        assert_eq!(store.appearance().unwrap(), Some(sample()));
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    #[test]
    fn a_failed_write_changes_nothing_in_memory() {
        let dir = TempDir::new("prefs-unwritable");
        let path = dir.path().join(PREFERENCES_FILE);
        let store = open(&path);
        store.save_appearance(sample()).unwrap();

        // A directory in place of the file makes the rename over it fail on
        // every platform. (A file in place of the parent directory does
        // not: Unix reports it when the store is opened, not when written.)
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        let changed = AppearancePreferences {
            theme: AppearanceTheme::Dark,
            ..sample()
        };
        let error = store.save_appearance(changed).unwrap_err();
        assert!(error.to_string().contains("cannot access"), "{error}");
        // The file's name, never the folder: it names the user's account.
        assert!(error.to_string().contains(PREFERENCES_FILE), "{error}");
        let folder = dir.path().to_string_lossy().into_owned();
        assert!(!error.to_string().contains(&folder), "{error}");
        assert_eq!(store.appearance().unwrap(), Some(sample()));

        fs::remove_dir(&path).unwrap();
        let names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert!(names.is_empty(), "a temporary file was left: {names:?}");
    }

    #[test]
    fn a_version_9_file_reads_with_no_routing_mode_and_keeps_the_rest() {
        let dir = TempDir::new("prefs-v9");
        let path = dir.path().join(PREFERENCES_FILE);
        let canvas = canvas_file(GOOD_CANVAS);
        let with_rest = canvas.replace(
            r#""appearance":null"#,
            r#""appearance":null,"check_for_updates":false,"file_name_template":"Take {counter}","disk_space":{"warn_below_gib":20,"stop_below_gib":5}"#,
        );
        fs::write(&path, &with_rest).unwrap();
        let store = open(&path);
        assert_eq!(store.audio_routing_mode().unwrap(), None);
        let canvases = store.canvas_set().unwrap().expect("the canvases");
        assert!(!store.checks_for_updates().unwrap());
        assert_eq!(
            store.file_name_template().unwrap(),
            Some(pattern("Take {counter}"))
        );

        store
            .save_audio_routing_mode(AudioRoutingMode::Simple)
            .unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(CURRENT_VERSION), "{text}");
        assert!(
            text.contains("\"audio_routing_mode\": \"simple\""),
            "{text}"
        );
        let store = open(&path);
        assert_eq!(
            store.audio_routing_mode().unwrap(),
            Some(AudioRoutingMode::Simple)
        );
        assert_eq!(store.canvas_set().unwrap(), Some(canvases));
        assert!(!store.checks_for_updates().unwrap());
        assert_eq!(
            store.disk_space_limits().unwrap(),
            Some(DiskSpaceLimits {
                warn_below_gib: 20,
                stop_below_gib: 5,
            })
        );
    }

    #[test]
    fn the_routing_mode_is_saved_with_the_rest_and_read_back() {
        let dir = TempDir::new("prefs-routing-mode");
        let path = dir.path().join(PREFERENCES_FILE);
        let store = open(&path);
        store.save_appearance(sample()).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"audio_routing_mode\": null"), "{text}");
        for mode in AudioRoutingMode::ALL {
            store.save_audio_routing_mode(mode).unwrap();
            let reopened = open(&path);
            assert_eq!(reopened.audio_routing_mode().unwrap(), Some(mode));
            assert_eq!(reopened.appearance().unwrap(), Some(sample()));
        }
        // Another preference keeps the mode.
        store.save_checks_for_updates(false).unwrap();
        assert_eq!(
            open(&path).audio_routing_mode().unwrap(),
            Some(AudioRoutingMode::Advanced)
        );
    }

    #[test]
    fn an_unknown_routing_mode_makes_the_file_corrupt() {
        for (n, mode) in ["\"expert\"", "\"Simple\"", "\"\"", "1"]
            .into_iter()
            .enumerate()
        {
            let dir = TempDir::new(&format!("prefs-routing-mode-{n}"));
            let path = dir.path().join(PREFERENCES_FILE);
            let bytes = format!(
                r#"{{"format":"openrecord.preferences","version":10,"audio_routing_mode":{mode}}}"#
            );
            fs::write(&path, &bytes).unwrap();
            let opened = JsonPreferencesStore::open(&path).unwrap();
            assert!(opened.set_aside.is_some(), "{mode}");
            assert_eq!(opened.store.audio_routing_mode().unwrap(), None, "{mode}");
        }
    }

    #[test]
    fn a_version_10_file_reads_with_the_default_output_choices_and_keeps_the_rest() {
        let dir = TempDir::new("prefs-v10");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":10,"check_for_updates":false,"appearance":null,"disk_space":{"warn_below_gib":20,"stop_below_gib":5},"audio_routing_mode":"advanced"}"#,
        )
        .unwrap();
        let store = open(&path);
        assert_eq!(store.recording_container().unwrap(), None);
        assert_eq!(store.replay_preferences().unwrap(), None);
        assert_eq!(store.auto_remux().unwrap(), AutoRemux::Off);
        store
            .save_recording_container(Some(RecordingContainer::WebM))
            .unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(
            store.recording_container().unwrap(),
            Some(RecordingContainer::WebM)
        );
        assert!(!store.checks_for_updates().unwrap());
        assert_eq!(
            store.audio_routing_mode().unwrap(),
            Some(AudioRoutingMode::Advanced)
        );
        assert_eq!(
            store.disk_space_limits().unwrap(),
            Some(DiskSpaceLimits {
                warn_below_gib: 20,
                stop_below_gib: 5,
            })
        );
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(CURRENT_VERSION), "{text}");
        assert!(text.contains("\"recording_container\": \"webm\""), "{text}");
        assert!(text.contains("\"replay_buffer\": null"), "{text}");
        assert!(text.contains("\"auto_remux\": null"), "{text}");
    }

    #[test]
    fn the_output_choices_are_saved_with_the_rest_and_read_back() {
        let dir = TempDir::new("prefs-output");
        let path = dir.path().join("nested").join(PREFERENCES_FILE);
        let store = open(&path);
        store.save_appearance(sample()).unwrap();
        let replay = ReplayPreferences {
            seconds: 1200,
            max_mib: 4096,
        };
        for container in RecordingContainer::ALL {
            store.save_recording_container(Some(container)).unwrap();
            assert_eq!(open(&path).recording_container().unwrap(), Some(container));
        }
        store.save_replay_preferences(Some(replay)).unwrap();
        store
            .save_auto_remux(AutoRemux::To(Container::Mp4))
            .unwrap();
        // Values that are not valid are refused and change nothing.
        let before = fs::read(&path).unwrap();
        for invalid in [
            ReplayPreferences {
                seconds: 0,
                max_mib: 64,
            },
            ReplayPreferences {
                seconds: 1201,
                max_mib: 64,
            },
            ReplayPreferences {
                seconds: 15,
                max_mib: 4097,
            },
        ] {
            assert!(store.save_replay_preferences(Some(invalid)).is_err());
        }
        for target in [Container::FMp4, Container::Mkv, Container::Mov] {
            assert!(store.save_auto_remux(AutoRemux::To(target)).is_err());
        }
        assert_eq!(fs::read(&path).unwrap(), before);
        drop(store);

        let store = open(&path);
        assert_eq!(
            store.recording_container().unwrap(),
            Some(RecordingContainer::WebM)
        );
        assert_eq!(store.replay_preferences().unwrap(), Some(replay));
        assert_eq!(store.auto_remux().unwrap(), AutoRemux::To(Container::Mp4));
        assert_eq!(store.appearance().unwrap(), Some(sample()));
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"auto_remux\": \"classic_mp4\""), "{text}");
        assert!(text.contains("\"seconds\": 1200"), "{text}");
        assert!(text.contains("\"max_mib\": 4096"), "{text}");

        // Another preference keeps them; the defaults keep nothing.
        store.save_checks_for_updates(false).unwrap();
        store.save_recording_container(None).unwrap();
        store.save_replay_preferences(None).unwrap();
        store.save_auto_remux(AutoRemux::Off).unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(store.recording_container().unwrap(), None);
        assert_eq!(store.replay_preferences().unwrap(), None);
        assert_eq!(store.auto_remux().unwrap(), AutoRemux::Off);
        assert!(!store.checks_for_updates().unwrap());
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"recording_container\": null"), "{text}");
    }

    #[test]
    fn output_choices_that_are_not_valid_make_the_file_corrupt() {
        let cases = [
            r#""recording_container":"mp4""#,
            r#""recording_container":"quicktime""#,
            r#""recording_container":"Matroska""#,
            r#""recording_container":3"#,
            r#""replay_buffer":{"seconds":0,"max_mib":64}"#,
            r#""replay_buffer":{"seconds":1201,"max_mib":64}"#,
            r#""replay_buffer":{"seconds":15,"max_mib":0}"#,
            r#""replay_buffer":{"seconds":15,"max_mib":4097}"#,
            r#""replay_buffer":{"seconds":-1,"max_mib":64}"#,
            r#""replay_buffer":{"seconds":15}"#,
            r#""auto_remux":"mkv""#,
            r#""auto_remux":"fragmented_mp4""#,
            r#""auto_remux":"off""#,
            r#""auto_remux":true"#,
        ];
        for (n, field) in cases.into_iter().enumerate() {
            let dir = TempDir::new(&format!("prefs-bad-output-{n}"));
            let path = dir.path().join(PREFERENCES_FILE);
            let bytes = format!(r#"{{"format":"openrecord.preferences","version":11,{field}}}"#);
            fs::write(&path, &bytes).unwrap();
            let opened = JsonPreferencesStore::open(&path).unwrap();
            let aside = opened.set_aside.expect("set aside");
            assert_eq!(fs::read(&aside).unwrap(), bytes.as_bytes(), "{field}");
            assert_eq!(opened.store.recording_container().unwrap(), None, "{field}");
            assert_eq!(opened.store.replay_preferences().unwrap(), None, "{field}");
            assert_eq!(
                opened.store.auto_remux().unwrap(),
                AutoRemux::Off,
                "{field}"
            );
        }
    }

    #[test]
    fn a_version_11_file_reads_with_the_default_display_and_keeps_the_rest() {
        let dir = TempDir::new("prefs-v11");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":11,"check_for_updates":false,"recording_container":"webm","auto_remux":"classic_mp4"}"#,
        )
        .unwrap();
        let store = open(&path);
        assert_eq!(store.display_settings().unwrap(), None);
        let chosen = DisplaySettings {
            ui_scale: 90,
            motion: MotionChoice::Full,
            preview: PreviewDetail::Low,
        };
        store.save_display_settings(chosen).unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(store.display_settings().unwrap(), Some(chosen));
        assert!(!store.checks_for_updates().unwrap());
        assert_eq!(
            store.recording_container().unwrap(),
            Some(RecordingContainer::WebM)
        );
        assert_eq!(store.auto_remux().unwrap(), AutoRemux::To(Container::Mp4));
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(CURRENT_VERSION), "{text}");
        assert!(text.contains("\"ui_scale\": 90"), "{text}");
        assert!(text.contains("\"motion\": \"full\""), "{text}");
        assert!(text.contains("\"preview\": \"low\""), "{text}");
    }

    #[test]
    fn every_display_setting_is_saved_with_the_rest_and_read_back() {
        let dir = TempDir::new("prefs-display");
        let path = dir.path().join("nested").join(PREFERENCES_FILE);
        let store = open(&path);
        store.save_appearance(sample()).unwrap();
        for ui_scale in openrecord_application::ports::preferences::UI_SCALE_STEPS {
            for motion in MotionChoice::ALL {
                for preview in [
                    PreviewDetail::Full,
                    PreviewDetail::Balanced,
                    PreviewDetail::Low,
                ] {
                    let display = DisplaySettings {
                        ui_scale,
                        motion,
                        preview,
                    };
                    store.save_display_settings(display).unwrap();
                    assert_eq!(open(&path).display_settings().unwrap(), Some(display));
                }
            }
        }
        // A scale between the steps is refused and changes nothing.
        let before = fs::read(&path).unwrap();
        for ui_scale in [0, 79, 100 + 5, 151] {
            let refused = store.save_display_settings(DisplaySettings {
                ui_scale,
                ..DisplaySettings::DEFAULT
            });
            assert!(refused.is_err(), "{ui_scale}");
        }
        assert_eq!(fs::read(&path).unwrap(), before);
        // Another preference keeps them.
        store.save_checks_for_updates(false).unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(store.appearance().unwrap(), Some(sample()));
        assert_eq!(
            store.display_settings().unwrap(),
            Some(DisplaySettings {
                ui_scale: 150,
                motion: MotionChoice::Reduced,
                preview: PreviewDetail::Low,
            })
        );
    }

    #[test]
    fn display_settings_that_are_not_valid_make_the_file_corrupt() {
        let cases = [
            r#""display":{"ui_scale":105,"motion":"system","preview":"full"}"#,
            r#""display":{"ui_scale":200,"motion":"system","preview":"full"}"#,
            r#""display":{"ui_scale":-1,"motion":"system","preview":"full"}"#,
            r#""display":{"ui_scale":100,"motion":"none","preview":"full"}"#,
            r#""display":{"ui_scale":100,"motion":"System","preview":"full"}"#,
            r#""display":{"ui_scale":100,"motion":"system","preview":"high"}"#,
            r#""display":{"ui_scale":100,"motion":"system"}"#,
            r#""display":"large""#,
        ];
        for (n, field) in cases.into_iter().enumerate() {
            let dir = TempDir::new(&format!("prefs-bad-display-{n}"));
            let path = dir.path().join(PREFERENCES_FILE);
            let bytes = format!(r#"{{"format":"openrecord.preferences","version":12,{field}}}"#);
            fs::write(&path, &bytes).unwrap();
            let opened = JsonPreferencesStore::open(&path).unwrap();
            let aside = opened.set_aside.expect("set aside");
            assert_eq!(fs::read(&aside).unwrap(), bytes.as_bytes(), "{field}");
            assert_eq!(opened.store.display_settings().unwrap(), None, "{field}");
        }
    }

    #[test]
    fn a_version_12_file_reads_with_no_shortcut_changed_and_keeps_the_rest() {
        let dir = TempDir::new("prefs-v12");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":12,"check_for_updates":false,"display":{"ui_scale":125,"motion":"full","preview":"low"}}"#,
        )
        .unwrap();
        let store = open(&path);
        assert!(store.hotkey_overrides().unwrap().is_empty());
        let mut changed = HotkeyOverrides::new();
        assert!(changed.set("production::ToggleRecord", "ctrl-alt-r"));
        assert!(changed.set("production::ToggleChat", "f9"));
        store.save_hotkey_overrides(&changed).unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(store.hotkey_overrides().unwrap(), changed);
        assert!(!store.checks_for_updates().unwrap());
        assert_eq!(store.display_settings().unwrap().unwrap().ui_scale, 125);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(CURRENT_VERSION), "{text}");
        assert!(
            text.contains("\"production::ToggleRecord\": \"ctrl-alt-r\""),
            "{text}"
        );
    }

    #[test]
    fn shortcuts_given_back_their_defaults_leave_the_file() {
        let dir = TempDir::new("prefs-hotkeys-reset");
        let path = dir.path().join(PREFERENCES_FILE);
        let store = open(&path);
        let mut changed = HotkeyOverrides::new();
        assert!(changed.set("production::ToggleRecord", "f9"));
        store.save_hotkey_overrides(&changed).unwrap();
        store
            .save_hotkey_overrides(&HotkeyOverrides::new())
            .unwrap();
        drop(store);
        assert!(open(&path).hotkey_overrides().unwrap().is_empty());
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("ToggleRecord"), "{text}");
    }

    #[test]
    fn a_keystroke_given_twice_is_refused_and_changes_nothing() {
        let dir = TempDir::new("prefs-hotkeys-twice");
        let path = dir.path().join(PREFERENCES_FILE);
        let store = open(&path);
        let mut twice = HotkeyOverrides::new();
        assert!(twice.set("production::ToggleRecord", "f9"));
        assert!(twice.set("production::ToggleChat", "f9"));
        assert!(store.save_hotkey_overrides(&twice).is_err());
        assert!(store.hotkey_overrides().unwrap().is_empty());
        assert!(!path.exists(), "nothing was written");
    }

    #[test]
    fn shortcuts_that_are_not_valid_make_the_file_corrupt() {
        let cases = [
            r#""hotkeys":{"production::ToggleRecord":"f9","production::ToggleChat":"f9"}"#,
            r#""hotkeys":{"production::ToggleRecord":"ctrl-a b"}"#,
            r#""hotkeys":{"production::ToggleRecord":""}"#,
            r#""hotkeys":{"":"f9"}"#,
            r#""hotkeys":{"production::ToggleRecord":7}"#,
            r#""hotkeys":["f9"]"#,
        ];
        for (n, field) in cases.into_iter().enumerate() {
            let dir = TempDir::new(&format!("prefs-bad-hotkeys-{n}"));
            let path = dir.path().join(PREFERENCES_FILE);
            let bytes = format!(r#"{{"format":"openrecord.preferences","version":13,{field}}}"#);
            fs::write(&path, &bytes).unwrap();
            let opened = JsonPreferencesStore::open(&path).unwrap();
            let aside = opened.set_aside.expect("set aside");
            assert_eq!(fs::read(&aside).unwrap(), bytes.as_bytes(), "{field}");
            assert!(
                opened.store.hotkey_overrides().unwrap().is_empty(),
                "{field}"
            );
        }
    }

    #[test]
    fn a_version_13_file_reads_as_not_split_and_keeps_the_rest() {
        let dir = TempDir::new("prefs-v13");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":13,"check_for_updates":false,"hotkeys":{"production::ToggleRecord":"f9"}}"#,
        )
        .unwrap();
        let store = open(&path);
        assert_eq!(store.file_splitting().unwrap(), None);
        let splitting = FileSplitting {
            minutes: Some(60),
            max_mib: None,
        };
        store.save_file_splitting(Some(splitting)).unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(store.file_splitting().unwrap(), Some(splitting));
        assert!(!store.checks_for_updates().unwrap());
        assert_eq!(store.hotkey_overrides().unwrap().len(), 1);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(CURRENT_VERSION), "{text}");
        assert!(text.contains("\"minutes\": 60"), "{text}");

        // Not split any more: the field goes back to null.
        store.save_file_splitting(None).unwrap();
        drop(store);
        assert_eq!(open(&path).file_splitting().unwrap(), None);
    }

    #[test]
    fn splitting_that_is_not_valid_is_refused_and_changes_nothing() {
        let dir = TempDir::new("prefs-split-refused");
        let path = dir.path().join(PREFERENCES_FILE);
        let store = open(&path);
        for invalid in [
            FileSplitting {
                minutes: None,
                max_mib: None,
            },
            FileSplitting {
                minutes: None,
                max_mib: Some(FileSplitting::MIN_MIB - 1),
            },
        ] {
            assert!(store.save_file_splitting(Some(invalid)).is_err());
        }
        assert_eq!(store.file_splitting().unwrap(), None);
        assert!(!path.exists(), "nothing was written");
    }

    #[test]
    fn splitting_that_is_not_valid_makes_the_file_corrupt() {
        let cases = [
            r#""file_splitting":{"minutes":null,"max_mib":null}"#,
            r#""file_splitting":{"minutes":0,"max_mib":null}"#,
            r#""file_splitting":{"minutes":1441,"max_mib":null}"#,
            r#""file_splitting":{"minutes":null,"max_mib":99}"#,
            r#""file_splitting":{"minutes":"60","max_mib":null}"#,
            r#""file_splitting":60"#,
        ];
        for (n, field) in cases.into_iter().enumerate() {
            let dir = TempDir::new(&format!("prefs-bad-split-{n}"));
            let path = dir.path().join(PREFERENCES_FILE);
            let bytes = format!(r#"{{"format":"openrecord.preferences","version":14,{field}}}"#);
            fs::write(&path, &bytes).unwrap();
            let opened = JsonPreferencesStore::open(&path).unwrap();
            let aside = opened.set_aside.expect("set aside");
            assert_eq!(fs::read(&aside).unwrap(), bytes.as_bytes(), "{field}");
            assert_eq!(opened.store.file_splitting().unwrap(), None, "{field}");
        }
    }

    #[test]
    fn a_version_14_file_reads_with_nothing_chosen_and_keeps_the_rest() {
        let dir = TempDir::new("prefs-v14");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":14,"check_for_updates":false,"file_splitting":{"minutes":30,"max_mib":null}}"#,
        )
        .unwrap();
        let store = open(&path);
        assert_eq!(store.recording_selection().unwrap(), None);
        let selection = RecordingSelection {
            canvases: RecordedCanvases::Both,
            tracks: RecordedTracks::only([AudioTrackId::from_raw(5), AudioTrackId::from_raw(3)]),
        };
        store.save_recording_selection(Some(&selection)).unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(store.recording_selection().unwrap(), Some(selection));
        assert!(!store.checks_for_updates().unwrap());
        assert_eq!(
            store
                .file_splitting()
                .unwrap()
                .and_then(|split| split.minutes),
            Some(30)
        );
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(CURRENT_VERSION), "{text}");
        assert!(text.contains("\"canvases\": \"both\""), "{text}");

        // Every track is kept as null; nothing chosen as a null selection.
        let mobile = RecordingSelection {
            canvases: RecordedCanvases::Mobile,
            tracks: RecordedTracks::All,
        };
        store.save_recording_selection(Some(&mobile)).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"tracks\": null"), "{text}");
        drop(store);
        let store = open(&path);
        assert_eq!(store.recording_selection().unwrap(), Some(mobile));
        store.save_recording_selection(None).unwrap();
        drop(store);
        assert_eq!(open(&path).recording_selection().unwrap(), None);
    }

    #[test]
    fn a_selection_that_is_not_valid_is_refused_and_changes_nothing() {
        let dir = TempDir::new("prefs-selection-refused");
        let path = dir.path().join(PREFERENCES_FILE);
        let store = open(&path);
        let unsorted = RecordingSelection {
            canvases: RecordedCanvases::Pc,
            tracks: RecordedTracks::Only(vec![
                AudioTrackId::from_raw(4),
                AudioTrackId::from_raw(2),
            ]),
        };
        assert!(store.save_recording_selection(Some(&unsorted)).is_err());
        assert_eq!(store.recording_selection().unwrap(), None);
        assert!(!path.exists(), "nothing was written");
    }

    #[test]
    fn a_selection_that_is_not_valid_makes_the_file_corrupt() {
        let too_many: Vec<String> = (1..=33).map(|id| id.to_string()).collect();
        let too_many = format!(
            r#""recording_selection":{{"canvases":"pc","tracks":[{}]}}"#,
            too_many.join(",")
        );
        let cases = [
            r#""recording_selection":{"canvases":"square","tracks":null}"#.to_owned(),
            r#""recording_selection":{"canvases":"PC","tracks":null}"#.to_owned(),
            r#""recording_selection":{"canvases":"pc","tracks":[3,2]}"#.to_owned(),
            r#""recording_selection":{"canvases":"pc","tracks":[2,2]}"#.to_owned(),
            r#""recording_selection":{"canvases":"pc","tracks":["2"]}"#.to_owned(),
            r#""recording_selection":{"tracks":null}"#.to_owned(),
            r#""recording_selection":"both""#.to_owned(),
            too_many,
        ];
        for (n, field) in cases.iter().enumerate() {
            let dir = TempDir::new(&format!("prefs-bad-selection-{n}"));
            let path = dir.path().join(PREFERENCES_FILE);
            let bytes = format!(r#"{{"format":"openrecord.preferences","version":15,{field}}}"#);
            fs::write(&path, &bytes).unwrap();
            let opened = JsonPreferencesStore::open(&path).unwrap();
            let aside = opened.set_aside.expect("set aside");
            assert_eq!(fs::read(&aside).unwrap(), bytes.as_bytes(), "{field}");
            assert_eq!(opened.store.recording_selection().unwrap(), None, "{field}");
        }
        // No track at all is a valid choice: recordings without sound.
        let dir = TempDir::new("prefs-selection-silent");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":15,"recording_selection":{"canvases":"mobile","tracks":[]}}"#,
        )
        .unwrap();
        let opened = JsonPreferencesStore::open(&path).unwrap();
        assert!(opened.set_aside.is_none());
        assert_eq!(
            opened.store.recording_selection().unwrap(),
            Some(RecordingSelection {
                canvases: RecordedCanvases::Mobile,
                tracks: RecordedTracks::only([]),
            })
        );
    }

    fn placement() -> WindowPlacement {
        WindowPlacement {
            x: -1_920,
            y: 40,
            width: 1_440,
            height: 900,
            maximized: true,
            display: Some("6f1c2a4e-0b7d-4c1e-9a52-3d8e7f6a1b20".to_owned()),
        }
    }

    #[test]
    fn a_version_15_file_reads_with_no_window_and_keeps_the_rest() {
        let dir = TempDir::new("prefs-v15");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":15,"check_for_updates":false,"recording_selection":{"canvases":"mobile","tracks":null}}"#,
        )
        .unwrap();
        let store = open(&path);
        assert_eq!(store.window_placement().unwrap(), None);
        store.save_window_placement(&placement()).unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(store.window_placement().unwrap(), Some(placement()));
        assert!(!store.checks_for_updates().unwrap());
        assert_eq!(
            store.recording_selection().unwrap().map(|s| s.canvases),
            Some(RecordedCanvases::Mobile)
        );
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(CURRENT_VERSION), "{text}");
        assert!(text.contains("\"maximized\": true"), "{text}");

        // A display the system gave no identifier for is kept as null.
        let unnamed = WindowPlacement {
            display: None,
            ..placement()
        };
        store.save_window_placement(&unnamed).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"display\": null"), "{text}");
        drop(store);
        assert_eq!(open(&path).window_placement().unwrap(), Some(unnamed));
    }

    #[test]
    fn a_window_out_of_bounds_is_refused_and_changes_nothing() {
        let dir = TempDir::new("prefs-window-refused");
        let path = dir.path().join(PREFERENCES_FILE);
        let store = open(&path);
        store.save_window_placement(&placement()).unwrap();
        let before = fs::read(&path).unwrap();
        let bad = WindowPlacement {
            height: 0,
            ..placement()
        };
        assert!(store.save_window_placement(&bad).is_err());
        assert_eq!(store.window_placement().unwrap(), Some(placement()));
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    #[test]
    fn a_window_out_of_bounds_makes_the_file_corrupt() {
        let cases = [
            r#""window":{"x":0,"y":0,"width":0,"height":600,"maximized":false,"display":null}"#,
            r#""window":{"x":0,"y":0,"width":960,"height":40000,"maximized":false,"display":null}"#,
            r#""window":{"x":-40000,"y":0,"width":960,"height":600,"maximized":false,"display":null}"#,
            r#""window":{"x":0,"y":0,"width":960,"height":600,"maximized":false,"display":""}"#,
            r#""window":{"x":0,"y":0,"width":960,"height":600,"maximized":false,"display":"a/b"}"#,
            r#""window":{"x":0.5,"y":0,"width":960,"height":600,"maximized":false,"display":null}"#,
            r#""window":{"x":0,"y":0,"width":960,"height":600,"display":null}"#,
            r#""window":[0,0,960,600]"#,
        ];
        for (n, field) in cases.iter().enumerate() {
            let dir = TempDir::new(&format!("prefs-bad-window-{n}"));
            let path = dir.path().join(PREFERENCES_FILE);
            let bytes = format!(r#"{{"format":"openrecord.preferences","version":16,{field}}}"#);
            fs::write(&path, &bytes).unwrap();
            let opened = JsonPreferencesStore::open(&path).unwrap();
            let aside = opened.set_aside.expect("set aside");
            assert_eq!(fs::read(&aside).unwrap(), bytes.as_bytes(), "{field}");
            assert_eq!(opened.store.window_placement().unwrap(), None, "{field}");
        }
    }

    #[test]
    fn a_version_16_file_reads_with_the_adaptive_policy_off_and_keeps_the_rest() {
        let dir = TempDir::new("prefs-v16");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":16,"check_for_updates":false,"window":{"x":0,"y":0,"width":960,"height":600,"maximized":false,"display":null}}"#,
        )
        .unwrap();
        let store = open(&path);
        assert_eq!(store.adaptive_policy().unwrap(), None);
        let chosen = AdaptivePolicyPreferences {
            enabled: true,
            may_lower_recording: false,
            stream_floor_percent: 60,
        };
        store.save_adaptive_policy(chosen).unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(store.adaptive_policy().unwrap(), Some(chosen));
        assert!(!store.checks_for_updates().unwrap());
        assert_eq!(
            store.window_placement().unwrap().map(|w| w.width),
            Some(960)
        );
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(CURRENT_VERSION), "{text}");
        assert!(text.contains("\"may_lower_recording\": false"), "{text}");
        assert!(text.contains("\"stream_floor_percent\": 60"), "{text}");
    }

    #[test]
    fn an_adaptive_floor_out_of_bounds_is_refused_and_changes_nothing() {
        let dir = TempDir::new("prefs-adaptive-refused");
        let path = dir.path().join(PREFERENCES_FILE);
        let store = open(&path);
        let chosen = AdaptivePolicyPreferences {
            enabled: true,
            ..AdaptivePolicyPreferences::DEFAULT
        };
        store.save_adaptive_policy(chosen).unwrap();
        let before = fs::read(&path).unwrap();
        let bad = AdaptivePolicyPreferences {
            stream_floor_percent: 20,
            ..chosen
        };
        assert!(store.save_adaptive_policy(bad).is_err());
        assert_eq!(store.adaptive_policy().unwrap(), Some(chosen));
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    #[test]
    fn an_adaptive_policy_out_of_bounds_makes_the_file_corrupt() {
        let cases = [
            r#""adaptive_policy":{"enabled":true,"may_lower_recording":false,"stream_floor_percent":24}"#,
            r#""adaptive_policy":{"enabled":true,"may_lower_recording":false,"stream_floor_percent":101}"#,
            r#""adaptive_policy":{"enabled":true,"may_lower_recording":false,"stream_floor_percent":300}"#,
            r#""adaptive_policy":{"enabled":true,"stream_floor_percent":50}"#,
            r#""adaptive_policy":{"enabled":"yes","may_lower_recording":false,"stream_floor_percent":50}"#,
            r#""adaptive_policy":true"#,
        ];
        for (n, field) in cases.iter().enumerate() {
            let dir = TempDir::new(&format!("prefs-bad-adaptive-{n}"));
            let path = dir.path().join(PREFERENCES_FILE);
            let bytes = format!(r#"{{"format":"openrecord.preferences","version":17,{field}}}"#);
            fs::write(&path, &bytes).unwrap();
            let opened = JsonPreferencesStore::open(&path).unwrap();
            let aside = opened.set_aside.expect("set aside");
            assert_eq!(fs::read(&aside).unwrap(), bytes.as_bytes(), "{field}");
            assert_eq!(opened.store.adaptive_policy().unwrap(), None, "{field}");
        }
    }

    #[test]
    fn a_version_17_file_reads_without_a_delay_and_keeps_the_rest() {
        let dir = TempDir::new("prefs-v17");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":17,"check_for_updates":false,"adaptive_policy":{"enabled":true,"may_lower_recording":false,"stream_floor_percent":60}}"#,
        )
        .unwrap();
        let store = open(&path);
        assert_eq!(store.delay_preferences().unwrap(), None);
        let mut chosen = DelayPreferences {
            target: StreamDelay::from_seconds(90).unwrap(),
            unit: DelayUnit::MinutesSeconds,
            confirm_large_drop: false,
            presets: Vec::new(),
        };
        chosen.add_preset("Ranked", StreamDelay::MAX).unwrap();
        chosen.add_preset("Off air", StreamDelay::OFF).unwrap();
        store.save_delay_preferences(&chosen).unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(store.delay_preferences().unwrap(), Some(chosen));
        assert!(!store.checks_for_updates().unwrap());
        assert_eq!(
            store
                .adaptive_policy()
                .unwrap()
                .map(|policy| policy.stream_floor_percent),
            Some(60)
        );
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(CURRENT_VERSION), "{text}");
        assert!(text.contains("\"unit\": \"minutes_seconds\""), "{text}");
        assert!(text.contains("\"seconds\": 1200"), "{text}");
    }

    #[test]
    fn a_version_18_file_reads_without_a_delay_folder_and_keeps_it_once_chosen() {
        let dir = TempDir::new("prefs-v18");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":18,"check_for_updates":false,"instant_delay":{"seconds":90,"unit":"seconds","confirm_large_drop":false,"presets":[]}}"#,
        )
        .unwrap();
        let store = open(&path);
        assert_eq!(store.delay_folder().unwrap(), None);
        let folder = std::env::temp_dir().join("Delay");
        store.save_delay_folder(Some(&folder)).unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(store.delay_folder().unwrap(), Some(folder.clone()));
        assert_eq!(store.recordings_folder().unwrap(), None);
        assert!(!store.checks_for_updates().unwrap());
        assert_eq!(
            store.delay_preferences().unwrap().map(|delay| delay.target),
            Some(StreamDelay::from_seconds(90).unwrap())
        );
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(CURRENT_VERSION), "{text}");
        // A relative folder is refused and changes nothing.
        let before = fs::read(&path).unwrap();
        assert!(store.save_delay_folder(Some(Path::new("Delay"))).is_err());
        assert_eq!(store.delay_folder().unwrap(), Some(folder));
        assert_eq!(fs::read(&path).unwrap(), before);
        store.save_delay_folder(None).unwrap();
        assert_eq!(store.delay_folder().unwrap(), None);
        assert!(fs::read_to_string(&path)
            .unwrap()
            .contains("\"delay_folder\": null"));
    }

    #[test]
    fn a_version_19_file_reads_without_a_language_or_recovery_choice_and_keeps_them() {
        let dir = TempDir::new("prefs-v19");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":19,"check_for_updates":false,"instant_delay":{"seconds":90,"unit":"seconds","confirm_large_drop":false,"presets":[]}}"#,
        )
        .unwrap();
        let store = open(&path);
        assert_eq!(store.interface_language().unwrap(), None);
        assert_eq!(store.recovery_preferences().unwrap(), None);
        store.save_interface_language(Some("fr")).unwrap();
        let off = RecoveryPreferences {
            scan_at_start: false,
        };
        store.save_recovery_preferences(off).unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(store.interface_language().unwrap().as_deref(), Some("fr"));
        assert_eq!(store.recovery_preferences().unwrap(), Some(off));
        assert!(!store.checks_for_updates().unwrap());
        assert_eq!(
            store.delay_preferences().unwrap().map(|delay| delay.target),
            Some(StreamDelay::from_seconds(90).unwrap())
        );
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(CURRENT_VERSION), "{text}");
        assert!(text.contains("\"language\": \"fr\""), "{text}");
        assert!(text.contains("\"scan_at_start\": false"), "{text}");
        // A tag that is not one is refused and changes nothing.
        let before = fs::read(&path).unwrap();
        assert!(store.save_interface_language(Some("fr-FR")).is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
        // System is kept as nothing; a valid tag of another language is
        // kept as it is.
        store.save_interface_language(None).unwrap();
        assert!(fs::read_to_string(&path)
            .unwrap()
            .contains("\"language\": null"));
        store.save_interface_language(Some("de")).unwrap();
        drop(store);
        assert_eq!(
            open(&path).interface_language().unwrap().as_deref(),
            Some("de")
        );
    }

    #[test]
    fn a_version_32_file_keeps_no_clips_until_the_user_turns_them_on() {
        let dir = TempDir::new("prefs-v32");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":32,"check_for_updates":false}"#,
        )
        .unwrap();
        let store = open(&path);
        assert!(!store.clipping().unwrap(), "off until turned on");
        store.save_clipping(true).unwrap();
        assert!(open(&path).clipping().unwrap());
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(CURRENT_VERSION), "{text}");
        assert!(text.contains("\"clipping\": true"), "{text}");
        store.save_clipping(false).unwrap();
        assert!(!open(&path).clipping().unwrap());
    }

    #[test]
    fn a_version_21_file_reads_with_system_notifications_on_and_keeps_them_off() {
        let dir = TempDir::new("prefs-v21");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":21,"check_for_updates":false,"background_hotkeys":["production::ToggleRecord"]}"#,
        )
        .unwrap();
        let store = open(&path);
        assert!(store.system_notifications().unwrap(), "on until turned off");
        store.save_system_notifications(false).unwrap();
        drop(store);
        let store = open(&path);
        assert!(!store.system_notifications().unwrap());
        assert!(!store.checks_for_updates().unwrap());
        assert!(store
            .background_hotkeys()
            .unwrap()
            .contains("production::ToggleRecord"));
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(CURRENT_VERSION), "{text}");
        assert!(text.contains("\"system_notifications\": false"), "{text}");
        store.save_system_notifications(true).unwrap();
        drop(store);
        assert!(open(&path).system_notifications().unwrap());
    }

    #[test]
    fn a_version_38_file_reads_with_one_track_shown_and_keeps_the_multitrack_switch() {
        let dir = TempDir::new("prefs-v38");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":38,"check_for_updates":false,"audio_routing_mode":"advanced"}"#,
        )
        .unwrap();
        let store = open(&path);
        assert!(!store.multitrack().unwrap(), "off until turned on");
        // The routing mode is another choice and is not read as this one.
        assert_eq!(
            store.audio_routing_mode().unwrap(),
            Some(AudioRoutingMode::Advanced)
        );
        store.save_multitrack(true).unwrap();
        drop(store);
        let store = open(&path);
        assert!(store.multitrack().unwrap());
        assert!(!store.checks_for_updates().unwrap());
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(CURRENT_VERSION), "{text}");
        assert!(text.contains("\"multitrack\": true"), "{text}");
        store.save_multitrack(false).unwrap();
        drop(store);
        assert!(!open(&path).multitrack().unwrap());
    }

    #[test]
    fn a_version_22_file_reads_with_no_encoder_settings_and_keeps_them_once_saved() {
        use openrecord_application::ports::encoding::{QualityPreset, RateControlModeKind};

        let dir = TempDir::new("prefs-v22");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":22,"check_for_updates":false,"system_notifications":false}"#,
        )
        .unwrap();
        let store = open(&path);
        assert_eq!(
            store.output_video().unwrap(),
            None,
            "the encoder's defaults"
        );
        let settings = OutputVideoSettings {
            rate_control: RateControlModeKind::Vbr,
            bitrate_kbps: 4_500,
            peak_kbps: 9_000,
            quality: 23,
            keyframe_seconds: 4,
            b_frames: 2,
            low_latency: false,
            preset: QualityPreset::HighQuality,
        };
        store.save_output_video(settings).unwrap();
        let broken = OutputVideoSettings {
            keyframe_seconds: 0,
            ..settings
        };
        assert!(store.save_output_video(broken).is_err());
        assert_eq!(store.output_video().unwrap(), Some(settings), "unchanged");
        drop(store);
        let store = open(&path);
        assert_eq!(store.output_video().unwrap(), Some(settings));
        assert!(!store.system_notifications().unwrap());
        assert!(!store.checks_for_updates().unwrap());
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(CURRENT_VERSION), "{text}");
        assert!(text.contains("\"rate_control\": \"vbr\""), "{text}");
        assert!(text.contains("\"preset\": \"high_quality\""), "{text}");
    }

    #[test]
    fn encoder_settings_that_are_not_valid_make_the_file_corrupt() {
        let dir = TempDir::new("prefs-encoder-corrupt");
        let path = dir.path().join(PREFERENCES_FILE);
        for output_video in [
            r#"{"rate_control":"abr","bitrate_kbps":6000,"peak_kbps":6000,"quality":23,"keyframe_seconds":2,"b_frames":0,"low_latency":true,"preset":"balanced"}"#,
            r#"{"rate_control":"cbr","bitrate_kbps":0,"peak_kbps":6000,"quality":23,"keyframe_seconds":2,"b_frames":0,"low_latency":true,"preset":"balanced"}"#,
            r#"{"rate_control":"cbr","bitrate_kbps":6000,"peak_kbps":6000,"quality":23,"keyframe_seconds":2,"b_frames":0,"low_latency":true,"preset":"medium"}"#,
            "6000",
        ] {
            let text = format!(
                r#"{{"format":"openrecord.preferences","version":23,"output_video":{output_video}}}"#
            );
            assert_eq!(
                decode(text.as_bytes()),
                Err(DecodeError::Corrupt),
                "{output_video}"
            );
        }
        // A valid one reads.
        let valid = r#"{"format":"openrecord.preferences","version":23,"output_video":{"rate_control":"cqp","bitrate_kbps":6000,"peak_kbps":6000,"quality":30,"keyframe_seconds":2,"b_frames":0,"low_latency":true,"preset":"fast"}}"#;
        fs::write(&path, valid).unwrap();
        assert!(open(&path).output_video().unwrap().is_some());
    }

    #[test]
    fn a_version_20_file_reads_with_no_background_shortcut_and_keeps_them_once_on() {
        let dir = TempDir::new("prefs-v20");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":20,"check_for_updates":false,"language":"fr"}"#,
        )
        .unwrap();
        let store = open(&path);
        assert!(store.background_hotkeys().unwrap().is_empty());
        let mut on = BackgroundHotkeys::new();
        assert!(on.insert("production::ToggleRecord"));
        assert!(on.insert("production::StudioTransition"));
        store.save_background_hotkeys(&on).unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(store.background_hotkeys().unwrap(), on);
        assert!(!store.checks_for_updates().unwrap());
        assert_eq!(store.interface_language().unwrap().as_deref(), Some("fr"));
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(CURRENT_VERSION), "{text}");
        assert!(text.contains("\"production::ToggleRecord\""), "{text}");
        store
            .save_background_hotkeys(&BackgroundHotkeys::new())
            .unwrap();
        assert!(fs::read_to_string(&path)
            .unwrap()
            .contains("\"background_hotkeys\": []"));
    }

    #[test]
    fn the_shortcuts_of_plugins_are_kept_with_the_others_of_an_older_file() {
        let dir = TempDir::new("prefs-v37");
        let path = dir.path().join(PREFERENCES_FILE);
        let before = r#"{"format":"openrecord.preferences","version":37,"hotkeys":{"production::ToggleRecord":"f9"}}"#;
        fs::write(&path, before).unwrap();
        let store = open(&path);
        assert_eq!(store.plugin_hotkeys().unwrap(), PluginHotkeys::default());
        let mut keys = PluginHotkeys::default();
        assert!(keys.set("org.my-example.timer:start", "ctrl-alt-1"));
        store.save_plugin_hotkeys(&keys).unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(store.plugin_hotkeys().unwrap(), keys);
        let others = store.hotkey_overrides().unwrap();
        assert_eq!(others.get("production::ToggleRecord"), Some("f9"));
        assert!(fs::read_to_string(&path).unwrap().contains(CURRENT_VERSION));
        for bad in [r#"{"production::A":"f9"}"#, r#"{"a.b:c":""}"#, "[]"] {
            let text = format!(
                r#"{{"format":"openrecord.preferences","version":38,"plugin_hotkeys":{bad}}}"#
            );
            assert_eq!(decode(text.as_bytes()), Err(DecodeError::Corrupt), "{bad}");
        }
    }

    #[test]
    fn background_shortcuts_that_are_not_valid_make_the_file_corrupt() {
        let too_many: Vec<String> = (0..65)
            .map(|n| format!("\"production::Action{n}\""))
            .collect();
        for (n, list) in [
            "[\"production ToggleRecord\"]".to_owned(),
            "[\"\"]".to_owned(),
            "[7]".to_owned(),
            "\"production::ToggleRecord\"".to_owned(),
            format!("[{}]", too_many.join(",")),
        ]
        .into_iter()
        .enumerate()
        {
            let dir = TempDir::new(&format!("prefs-bad-background-{n}"));
            let path = dir.path().join(PREFERENCES_FILE);
            let bytes = format!(
                r#"{{"format":"openrecord.preferences","version":21,"background_hotkeys":{list}}}"#
            );
            fs::write(&path, &bytes).unwrap();
            let opened = JsonPreferencesStore::open(&path).unwrap();
            let aside = opened.set_aside.expect("set aside");
            assert_eq!(fs::read(&aside).unwrap(), bytes.as_bytes(), "{list}");
            assert!(opened.store.background_hotkeys().unwrap().is_empty());
        }
    }

    #[test]
    fn a_language_that_is_not_a_subtag_makes_the_file_corrupt() {
        for (n, tag) in ["\"fr-FR\"", "\"FR\"", "\"\"", "12", "\"français\""]
            .into_iter()
            .enumerate()
        {
            let dir = TempDir::new(&format!("prefs-bad-language-{n}"));
            let path = dir.path().join(PREFERENCES_FILE);
            let bytes =
                format!(r#"{{"format":"openrecord.preferences","version":20,"language":{tag}}}"#);
            fs::write(&path, &bytes).unwrap();
            let opened = JsonPreferencesStore::open(&path).unwrap();
            let aside = opened.set_aside.expect("set aside");
            assert_eq!(fs::read(&aside).unwrap(), bytes.as_bytes(), "{tag}");
            assert_eq!(opened.store.interface_language().unwrap(), None, "{tag}");
        }
        let dir = TempDir::new("prefs-bad-recovery");
        let path = dir.path().join(PREFERENCES_FILE);
        let bytes =
            r#"{"format":"openrecord.preferences","version":20,"recovery":{"scan_at_start":"no"}}"#;
        fs::write(&path, bytes).unwrap();
        let opened = JsonPreferencesStore::open(&path).unwrap();
        assert!(opened.set_aside.is_some());
        assert_eq!(opened.store.recovery_preferences().unwrap(), None);
    }

    #[test]
    fn a_relative_delay_folder_makes_the_file_corrupt() {
        let dir = TempDir::new("prefs-delay-folder-relative");
        let path = dir.path().join(PREFERENCES_FILE);
        let bytes = r#"{"format":"openrecord.preferences","version":19,"delay_folder":"Delay"}"#;
        fs::write(&path, bytes).unwrap();
        let opened = JsonPreferencesStore::open(&path).unwrap();
        let aside = opened.set_aside.expect("set aside");
        assert_eq!(fs::read(&aside).unwrap(), bytes.as_bytes());
        assert_eq!(opened.store.delay_folder().unwrap(), None);
    }

    #[test]
    fn delay_settings_that_are_not_valid_are_refused_and_change_nothing() {
        let dir = TempDir::new("prefs-delay-refused");
        let path = dir.path().join(PREFERENCES_FILE);
        let store = open(&path);
        let mut chosen = DelayPreferences::default();
        chosen.add_preset("Ranked", StreamDelay::MAX).unwrap();
        store.save_delay_preferences(&chosen).unwrap();
        let before = fs::read(&path).unwrap();
        let mut twice = chosen.clone();
        twice.presets.push(UserDelayPreset {
            name: "RANKED".to_owned(),
            delay: StreamDelay::OFF,
            keys: None,
        });
        assert!(store.save_delay_preferences(&twice).is_err());
        assert_eq!(store.delay_preferences().unwrap(), Some(chosen));
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    #[test]
    fn delay_settings_out_of_bounds_make_the_file_corrupt() {
        let preset =
            |name: &str, seconds: &str| format!(r#"{{"name":{name},"seconds":{seconds}}}"#);
        let delay = |seconds: &str, unit: &str, presets: &[String]| {
            format!(
                r#""instant_delay":{{"seconds":{seconds},"unit":{unit},"confirm_large_drop":true,"presets":[{}]}}"#,
                presets.join(",")
            )
        };
        let many: Vec<String> = (0..17).map(|n| preset(&format!("\"P{n}\""), "1")).collect();
        let cases = [
            delay("1201", r#""seconds""#, &[]),
            delay("-1", r#""seconds""#, &[]),
            delay("1.5", r#""seconds""#, &[]),
            delay("4294967296", r#""seconds""#, &[]),
            delay("90", r#""mm_ss""#, &[]),
            delay("90", r#""seconds""#, &[preset(r#""Ranked""#, "1201")]),
            delay("90", r#""seconds""#, &[preset(r#""""#, "30")]),
            delay("90", r#""seconds""#, &[preset(r#"" Ranked""#, "30")]),
            delay("90", r#""seconds""#, &[preset(r#""a\nb""#, "30")]),
            delay(
                "90",
                r#""seconds""#,
                &[preset(&format!("\"{}\"", "x".repeat(33)), "30")],
            ),
            delay(
                "90",
                r#""seconds""#,
                &[preset(r#""Ranked""#, "30"), preset(r#""ranked""#, "60")],
            ),
            delay("90", r#""seconds""#, &many),
            r#""instant_delay":{"seconds":90,"unit":"seconds","presets":[]}"#.to_owned(),
            r#""instant_delay":90"#.to_owned(),
        ];
        for (n, field) in cases.iter().enumerate() {
            let dir = TempDir::new(&format!("prefs-bad-delay-{n}"));
            let path = dir.path().join(PREFERENCES_FILE);
            let bytes = format!(r#"{{"format":"openrecord.preferences","version":18,{field}}}"#);
            fs::write(&path, &bytes).unwrap();
            let opened = JsonPreferencesStore::open(&path).unwrap();
            let aside = opened.set_aside.expect("set aside");
            assert_eq!(fs::read(&aside).unwrap(), bytes.as_bytes(), "{field}");
            assert_eq!(opened.store.delay_preferences().unwrap(), None, "{field}");
        }
        // The bounds themselves are kept.
        let dir = TempDir::new("prefs-delay-bounds");
        let path = dir.path().join(PREFERENCES_FILE);
        let longest = format!("\"{}\"", "é".repeat(32));
        let field = delay(
            "1200",
            r#""seconds""#,
            &[preset(&longest, "0"), preset(r#""Max""#, "1200")],
        );
        fs::write(
            &path,
            format!(r#"{{"format":"openrecord.preferences","version":18,{field}}}"#),
        )
        .unwrap();
        let settings = open(&path).delay_preferences().unwrap().expect("kept");
        assert_eq!(settings.target, StreamDelay::MAX);
        assert_eq!(settings.presets.len(), 2);
    }
}
