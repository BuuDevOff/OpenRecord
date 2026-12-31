//! Studio mode kept between runs (TASK.md 5.7a, ADR-0273), in a JSON
//! file, normally [`STUDIO_STATE_FILE`] in [`crate::paths::config_dir`].
//!
//! The file is small and handled like the upload settings file
//! (ADR-0179):
//!
//! - **Writes** are atomic (temporary file, sync, rename) under one lock.
//! - **Opening** reads the file once and creates nothing: a missing file
//!   is no saved state.
//! - **A corrupt file or a format version this build does not read** is
//!   not read: there is no saved state, and the file stays as it was
//!   until the next save, which first keeps a copy of it beside the file
//!   (`crate::original`). The caller is told why.
//!
//! The file holds scene identifiers and the key of their collection,
//! never a scene's name, the folder of each stinger, and errors never
//! carry a path.
//!
//! Format, version 3:
//!
//! ```json
//! {
//!   "format": "openrecord.studio",
//!   "version": 3,
//!   "collection": "main",
//!   "enabled": true,
//!   "pc": {
//!     "program": 3,
//!     "preview": 4,
//!     "transition": { "kind": "wipe", "duration_ms": 300, "direction": "up" }
//!   },
//!   "mobile": {
//!     "program": 3,
//!     "preview": null,
//!     "transition": { "kind": "stinger", "duration_ms": 1200, "cut_ms": 600 },
//!     "stinger": {
//!       "folder": "D:/Stingers/Swoosh",
//!       "fps_num": 30,
//!       "fps_den": 1,
//!       "cut_ms": 600
//!     },
//!     "preview_on": false
//!   },
//!   "pairs": [
//!     { "collection": "main", "mobile": false, "from": 3, "to": 4,
//!       "transition": { "kind": "fade", "duration_ms": 900 } }
//!   ]
//! }
//! ```
//!
//! `collection`, `program`, `preview` and `stinger` may be missing or
//! `null`; `cut_ms` is read for a stinger and `direction` for a wipe only.
//! A missing `direction` is `left` and a missing `preview_on` is `true`:
//! that is a file in version 1, which had neither them nor `stinger`, and
//! is read as such (ADR-0291). Version 2 had no `motion` transition, whose
//! fields are in [`motion`], and no `pairs`: it reads as none (ADR-0463). Unknown fields are ignored when
//! reading and lost when the file is written again: a change that adds a
//! field must therefore raise `version`.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::scenes::CollectionKey;
use openrecord_application::services::studio::saved::{SavedCanvas, SavedStudio, StudioStateStore};
use openrecord_domain::ids::SceneId;
use openrecord_domain::studio::{
    CanvasStingers, CanvasTarget, StingerSettings, StudioCanvas, Transition, TransitionKind,
    WipeDirection,
};
use openrecord_media_core::FrameRate;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use self::motion::{pairs_of, stored_motion, stored_pairs, StoredMotion, StoredPair};
use crate::atomic::{create_private_dir_all, parent_dir, write_atomic};
use crate::original::Original;

/// The studio state file's name in the per-user config directory.
pub const STUDIO_STATE_FILE: &str = "studio.json";

/// Value of the `format` field.
const FORMAT: &str = "openrecord.studio";
/// The version this build writes, and the newest it reads.
const VERSION: u64 = 3;
/// The oldest version read.
const OLDEST: u64 = 1;
/// The largest file read; a studio state is a few hundred bytes, two
/// folders, and up to about 400 bytes for each pair of scenes.
const MAX_BYTES: u64 = 4 * 1024 * 1024;

/// Why the studio state file could not be opened.
#[derive(Debug, Error)]
pub enum StudioStateFileError {
    /// The path could not be made absolute.
    #[error("cannot resolve the studio state file's path: {0}")]
    Path(#[source] io::Error),
}

/// Why an existing file was not read. There is then no saved state and
/// the file is left as it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unread {
    /// The file could not be read from the disk.
    Inaccessible,
    /// Not a studio state file, or one that does not validate.
    Corrupt,
    /// A studio state file of a format version this build does not read.
    OtherVersion(u64),
}

impl Unread {
    /// The file's version, when that is why it was not read.
    const fn version(self) -> Option<u64> {
        match self {
            Self::OtherVersion(version) => Some(version),
            Self::Inaccessible | Self::Corrupt => None,
        }
    }
}

impl fmt::Display for Unread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Inaccessible => f.write_str("the file could not be read"),
            Self::Corrupt => f.write_str("the file is not a valid studio state file"),
            Self::OtherVersion(found) => write!(
                f,
                "the file is in format version {found}; this build reads versions {OLDEST} to \
                 {VERSION}"
            ),
        }
    }
}

/// Result of [`JsonStudioStateStore::open`].
#[derive(Debug)]
pub struct OpenedStudioState {
    /// The store.
    pub store: JsonStudioStateStore,
    /// Why an existing file was not read; `None` when it was read or did
    /// not exist.
    pub unread: Option<Unread>,
}

/// Studio mode kept in a JSON file.
pub struct JsonStudioStateStore {
    path: PathBuf,
    original: Original,
    saved: Mutex<Option<SavedStudio>>,
}

impl fmt::Debug for JsonStudioStateStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JsonStudioStateStore")
            .finish_non_exhaustive()
    }
}

impl JsonStudioStateStore {
    /// Open the file at `path`. See the module documentation for what
    /// happens to a missing, corrupt or other-version file.
    ///
    /// # Errors
    ///
    /// When the path cannot be made absolute.
    pub fn open(path: impl AsRef<Path>) -> Result<OpenedStudioState, StudioStateFileError> {
        let path = std::path::absolute(path.as_ref()).map_err(StudioStateFileError::Path)?;
        let mut original = Original::none();
        let (saved, unread) = match read_capped(&path) {
            Ok(bytes) => match decode(&bytes) {
                Ok(saved) => {
                    original = Original::read(&bytes);
                    (Some(saved), None)
                }
                Err(unread) => (None, Some(unread)),
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => (None, None),
            Err(_) => (None, Some(Unread::Inaccessible)),
        };
        if let Some(unread) = unread {
            original = Original::unread(unread.version());
        }
        Ok(OpenedStudioState {
            store: Self {
                path,
                original,
                saved: Mutex::new(saved),
            },
            unread,
        })
    }

    fn lock(&self) -> MutexGuard<'_, Option<SavedStudio>> {
        // Memory changes only after a successful write.
        self.saved.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl StudioStateStore for JsonStudioStateStore {
    fn load(&self) -> Result<Option<SavedStudio>, ApplicationError> {
        Ok(self.lock().clone())
    }

    fn save(&self, studio: &SavedStudio) -> Result<(), ApplicationError> {
        let mut current = self.lock();
        let failed = |error: io::Error| {
            ApplicationError::Adapter(format!("cannot write the studio state file: {error}"))
        };
        let bytes = encode(studio).map_err(|error| failed(io::Error::other(error)))?;
        create_private_dir_all(parent_dir(&self.path)).map_err(failed)?;
        self.original
            .keep_before(&self.path, &bytes)
            .map_err(failed)?;
        write_atomic(&self.path, &bytes).map_err(failed)?;
        *current = Some(studio.clone());
        Ok(())
    }
}

/// The file's bytes, refused past [`MAX_BYTES`].
fn read_capped(path: &Path) -> io::Result<Vec<u8>> {
    use std::io::Read;
    let file = fs::File::open(path)?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "too large"));
    }
    Ok(bytes)
}

/// The fields read first, to decide whether to read the rest.
#[derive(Deserialize)]
struct Envelope {
    format: String,
    version: u64,
}

#[derive(Serialize, Deserialize)]
struct File {
    format: String,
    version: u64,
    #[serde(default)]
    collection: Option<String>,
    enabled: bool,
    pc: StoredCanvas,
    mobile: StoredCanvas,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pairs: Vec<StoredPair>,
}

#[derive(Serialize, Deserialize)]
struct StoredCanvas {
    #[serde(default)]
    program: Option<u64>,
    #[serde(default)]
    preview: Option<u64>,
    transition: StoredTransition,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stinger: Option<StoredStinger>,
    #[serde(default = "on")]
    preview_on: bool,
}

/// A preview nothing was kept about is on.
const fn on() -> bool {
    true
}

#[derive(Serialize, Deserialize)]
struct StoredTransition {
    kind: String,
    #[serde(default)]
    duration_ms: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cut_ms: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    direction: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    motion: Option<StoredMotion>,
}

#[derive(Serialize, Deserialize)]
struct StoredStinger {
    folder: String,
    fps_num: u32,
    fps_den: u32,
    cut_ms: u32,
}

fn decode(bytes: &[u8]) -> Result<SavedStudio, Unread> {
    let envelope: Envelope = serde_json::from_slice(bytes).map_err(|_| Unread::Corrupt)?;
    if envelope.format != FORMAT {
        return Err(Unread::Corrupt);
    }
    if !(OLDEST..=VERSION).contains(&envelope.version) {
        return Err(Unread::OtherVersion(envelope.version));
    }
    let file: File = serde_json::from_slice(bytes).map_err(|_| Unread::Corrupt)?;
    let mut stingers = CanvasStingers::default();
    for (canvas, stored) in [
        (StudioCanvas::Pc, &file.pc),
        (StudioCanvas::Mobile, &file.mobile),
    ] {
        if let Some(stinger) = &stored.stinger {
            let stinger = stinger_of(stinger).ok_or(Unread::Corrupt)?;
            stingers.set(CanvasTarget::One(canvas), Some(&stinger));
        }
    }
    Ok(SavedStudio {
        collection: file.collection.map(CollectionKey::new),
        enabled: file.enabled,
        canvases: [canvas_of(&file.pc)?, canvas_of(&file.mobile)?],
        stingers,
        previews: [file.pc.preview_on, file.mobile.preview_on],
        pairs: pairs_of(&file.pairs).ok_or(Unread::Corrupt)?,
    })
}

fn stinger_of(stored: &StoredStinger) -> Option<StingerSettings> {
    let rate = FrameRate {
        num: stored.fps_num,
        den: stored.fps_den,
    };
    StingerSettings::new(stored.folder.as_str(), rate, stored.cut_ms).ok()
}

/// `None` for a folder JSON cannot hold (a name that is not Unicode): the
/// rest of the studio is kept without it.
fn stored_stinger(stinger: &StingerSettings) -> Option<StoredStinger> {
    Some(StoredStinger {
        folder: stinger.folder().to_str()?.to_owned(),
        fps_num: stinger.frame_rate().num,
        fps_den: stinger.frame_rate().den,
        cut_ms: stinger.cut_ms(),
    })
}

fn canvas_of(stored: &StoredCanvas) -> Result<SavedCanvas, Unread> {
    let scene = |raw: Option<u64>| raw.filter(|raw| *raw != 0).map(SceneId::from_raw);
    Ok(SavedCanvas {
        program: scene(stored.program),
        preview: scene(stored.preview),
        transition: transition_of(&stored.transition).ok_or(Unread::Corrupt)?,
    })
}

fn transition_of(stored: &StoredTransition) -> Option<Transition> {
    let kind = match stored.kind.as_str() {
        "cut" => TransitionKind::Cut,
        "fade" => TransitionKind::Fade,
        "wipe" => {
            let direction = match stored.direction.as_deref() {
                None => WipeDirection::default(),
                Some(name) => WipeDirection::ALL
                    .into_iter()
                    .find(|direction| direction_name(*direction) == name)?,
            };
            return Transition::wipe_toward(direction, stored.duration_ms).ok();
        }
        "stinger" => {
            let cut = stored.cut_ms.unwrap_or(stored.duration_ms / 2);
            return Transition::stinger(stored.duration_ms, cut).ok();
        }
        "motion" => return motion::transition_with(stored),
        _ => return None,
    };
    Transition::new(kind, stored.duration_ms).ok()
}

/// A direction as the file names it.
const fn direction_name(direction: WipeDirection) -> &'static str {
    match direction {
        WipeDirection::Left => "left",
        WipeDirection::Right => "right",
        WipeDirection::Up => "up",
        WipeDirection::Down => "down",
    }
}

fn stored_transition(transition: Transition) -> StoredTransition {
    StoredTransition {
        kind: transition.kind().to_string(),
        duration_ms: transition.duration_ms(),
        cut_ms: transition.cut_point_ms(),
        direction: transition
            .wipe_direction()
            .map(|direction| direction_name(direction).to_owned()),
        motion: transition.motion_settings().map(stored_motion),
    }
}

/// Serialise the state: pretty-printed, with a final newline.
fn encode(studio: &SavedStudio) -> serde_json::Result<Vec<u8>> {
    let canvas = |on: StudioCanvas, canvas: SavedCanvas, preview_on| StoredCanvas {
        program: canvas.program.map(SceneId::get),
        preview: canvas.preview.map(SceneId::get),
        transition: stored_transition(canvas.transition),
        stinger: studio.stingers.get(on).and_then(stored_stinger),
        preview_on,
    };
    let file = File {
        format: FORMAT.to_owned(),
        version: VERSION,
        collection: studio
            .collection
            .as_ref()
            .map(|key| key.as_str().to_owned()),
        enabled: studio.enabled,
        pc: canvas(StudioCanvas::Pc, studio.canvases[0], studio.previews[0]),
        mobile: canvas(StudioCanvas::Mobile, studio.canvases[1], studio.previews[1]),
        pairs: stored_pairs(&studio.pairs),
    };
    let mut bytes = serde_json::to_vec_pretty(&file)?;
    bytes.push(b'\n');
    Ok(bytes)
}

mod motion;
#[cfg(test)]
mod tests;
