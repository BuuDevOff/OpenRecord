//! The recordings of sources (ADR-0465), in a JSON file, normally
//! [`SOURCE_RECORDINGS_FILE`] in [`crate::paths::config_dir`].
//!
//! It is handled like the studio state file (ADR-0273): writes are atomic,
//! under one lock; a missing file is no recording; a corrupt file, or one of
//! a version this build does not read, is left as it was until the next save,
//! which first keeps a copy of it beside it (`crate::original`). Errors never
//! carry a path or a name.
//!
//! Format, version 1:
//!
//! ```json
//! {
//!   "format": "openrecord.source-recordings",
//!   "version": 1,
//!   "recordings": [
//!     {
//!       "id": 1,
//!       "name": "Camera",
//!       "collection": "collection-000001",
//!       "target": { "kind": "filtered-source", "scene": 3, "item": 12 },
//!       "video": {
//!         "width": 1920, "height": 1080, "fps_num": 60, "fps_den": 1,
//!         "codec": "h264", "encoder": "automatic", "kbps": 20000
//!       },
//!       "container": "mkv",
//!       "tracks": [1, 2],
//!       "folder": "D:/Cameras",
//!       "file_name": "Camera {date} {time}",
//!       "shortcut": "ctrl-alt-1",
//!       "with_main": true
//!     }
//!   ],
//!   "past_folders": ["E:/Old"]
//! }
//! ```
//!
//! A target's `kind` is `canvas`, `scene`, `group`, `source` or
//! `filtered-source`. No `kbps` is the quality recordings have, no `tracks`
//! every track and no `folder` the recordings folder. Unknown fields are
//! ignored when reading and lost when the file is written again: a change
//! that adds a field must therefore raise `version`.

use std::fmt;
use std::fs;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::recorder::{RecordedTracks, RecordingContainer};
use openrecord_application::ports::scenes::CollectionKey;
use openrecord_application::ports::source_recordings::{
    SavedSourceRecordings, SourceRecording, SourceRecordingStore,
};
use openrecord_domain::canvas::Size;
use openrecord_domain::ids::{AudioTrackId, CanvasId, SceneId, SceneItemId, SourceId};
use openrecord_domain::naming::FileNameTemplate;
use openrecord_domain::source_recording::{
    EncoderPlace, SourceRate, SourceRecordingId, SourceTarget, SourceVideo,
};
use openrecord_domain::stream::profile::StreamCodec;
use openrecord_media_core::FrameRate;
use serde::{Deserialize, Serialize};

use crate::atomic::{create_private_dir_all, parent_dir, write_atomic};
use crate::original::Original;

#[cfg(test)]
mod tests;

/// The file's name in the per-user config directory.
pub const SOURCE_RECORDINGS_FILE: &str = "source-recordings.json";

/// Value of the `format` field.
const FORMAT: &str = "openrecord.source-recordings";
/// The version this build writes and reads.
const VERSION: u64 = 1;
/// The largest file read.
const MAX_BYTES: u64 = 256 * 1024;

/// Why an existing file was not read. There is then no recording, and the
/// file stays as it was until the next save.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unread {
    /// The file could not be read from the disk.
    Inaccessible,
    /// Not such a file, or one that does not validate.
    Corrupt,
    /// A file of a version this build does not read.
    OtherVersion(u64),
}

impl fmt::Display for Unread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Inaccessible => f.write_str("the file could not be read"),
            Self::Corrupt => f.write_str("the file is not valid"),
            Self::OtherVersion(found) => write!(
                f,
                "the file is in format version {found}; this build reads version {VERSION}"
            ),
        }
    }
}

/// Result of [`JsonSourceRecordings::open`].
#[derive(Debug)]
pub struct OpenedSourceRecordings {
    /// The store.
    pub store: JsonSourceRecordings,
    /// Why an existing file was not read; `None` when it was, or when there
    /// was none.
    pub unread: Option<Unread>,
}

/// The recordings of sources kept in a JSON file.
pub struct JsonSourceRecordings {
    path: PathBuf,
    original: Original,
    saved: Mutex<SavedSourceRecordings>,
}

impl fmt::Debug for JsonSourceRecordings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JsonSourceRecordings")
            .finish_non_exhaustive()
    }
}

impl JsonSourceRecordings {
    /// Open the file at `path`, creating nothing.
    ///
    /// # Errors
    ///
    /// When the path cannot be made absolute.
    pub fn open(path: impl AsRef<Path>) -> io::Result<OpenedSourceRecordings> {
        let path = std::path::absolute(path.as_ref())?;
        let (original, saved, unread) = match read_capped(&path) {
            Ok(bytes) => match decode(&bytes) {
                Ok(saved) => (Original::read(&bytes), saved, None),
                Err(unread) => {
                    let version = match unread {
                        Unread::OtherVersion(version) => Some(version),
                        Unread::Inaccessible | Unread::Corrupt => None,
                    };
                    (
                        Original::unread(version),
                        SavedSourceRecordings::default(),
                        Some(unread),
                    )
                }
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                (Original::none(), SavedSourceRecordings::default(), None)
            }
            Err(_) => (
                Original::unread(None),
                SavedSourceRecordings::default(),
                Some(Unread::Inaccessible),
            ),
        };
        Ok(OpenedSourceRecordings {
            store: Self {
                path,
                original,
                saved: Mutex::new(saved),
            },
            unread,
        })
    }

    fn lock(&self) -> MutexGuard<'_, SavedSourceRecordings> {
        // Memory changes only after a successful write.
        self.saved.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl SourceRecordingStore for JsonSourceRecordings {
    fn load(&self) -> Result<SavedSourceRecordings, ApplicationError> {
        Ok(self.lock().clone())
    }

    fn save(&self, recordings: &SavedSourceRecordings) -> Result<(), ApplicationError> {
        let failed = |error: io::Error| {
            ApplicationError::Adapter(format!("cannot write the source recordings: {error}"))
        };
        if !recordings.is_valid() {
            return Err(failed(io::ErrorKind::InvalidInput.into()));
        }
        let mut current = self.lock();
        let bytes = encode(recordings).map_err(|error| failed(io::Error::other(error)))?;
        create_private_dir_all(parent_dir(&self.path)).map_err(failed)?;
        self.original
            .keep_before(&self.path, &bytes)
            .map_err(failed)?;
        write_atomic(&self.path, &bytes).map_err(failed)?;
        current.clone_from(recordings);
        Ok(())
    }
}

/// The file's bytes, refused past [`MAX_BYTES`].
fn read_capped(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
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
    recordings: Vec<Stored>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    past_folders: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct Stored {
    id: u64,
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    collection: Option<String>,
    target: StoredTarget,
    video: StoredVideo,
    container: StoredContainer,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tracks: Option<Vec<u64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    folder: Option<String>,
    file_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shortcut: Option<String>,
    #[serde(default)]
    with_main: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
enum StoredTarget {
    Canvas { canvas: u64 },
    Scene { scene: u64 },
    Group { scene: u64, item: u64 },
    Source { source: u64 },
    FilteredSource { scene: u64, item: u64 },
}

#[derive(Serialize, Deserialize)]
struct StoredVideo {
    width: u32,
    height: u32,
    fps_num: u32,
    fps_den: u32,
    codec: StoredCodec,
    encoder: StoredEncoder,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kbps: Option<u32>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum StoredCodec {
    H264,
    Hevc,
    Av1,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum StoredEncoder {
    Automatic,
    Processor,
}

#[derive(Serialize, Deserialize)]
enum StoredContainer {
    #[serde(rename = "mp4")]
    FragmentedMp4,
    #[serde(rename = "classic-mp4")]
    ClassicMp4,
    #[serde(rename = "mov")]
    Mov,
    #[serde(rename = "mkv")]
    Matroska,
    #[serde(rename = "webm")]
    WebM,
}

impl From<SourceTarget> for StoredTarget {
    fn from(target: SourceTarget) -> Self {
        match target {
            SourceTarget::Canvas(canvas) => Self::Canvas {
                canvas: canvas.get(),
            },
            SourceTarget::Scene(scene) => Self::Scene { scene: scene.get() },
            SourceTarget::Group { scene, item } => Self::Group {
                scene: scene.get(),
                item: item.get(),
            },
            SourceTarget::Source(source) => Self::Source {
                source: source.get(),
            },
            SourceTarget::FilteredSource { scene, item } => Self::FilteredSource {
                scene: scene.get(),
                item: item.get(),
            },
        }
    }
}

impl From<StoredTarget> for SourceTarget {
    fn from(target: StoredTarget) -> Self {
        let (scene, item) = (SceneId::from_raw, SceneItemId::from_raw);
        match target {
            StoredTarget::Canvas { canvas } => Self::Canvas(CanvasId::from_raw(canvas)),
            StoredTarget::Scene { scene: id } => Self::Scene(scene(id)),
            StoredTarget::Group {
                scene: id,
                item: at,
            } => Self::Group {
                scene: scene(id),
                item: item(at),
            },
            StoredTarget::Source { source } => Self::Source(SourceId::from_raw(source)),
            StoredTarget::FilteredSource {
                scene: id,
                item: at,
            } => Self::FilteredSource {
                scene: scene(id),
                item: item(at),
            },
        }
    }
}

impl From<SourceVideo> for StoredVideo {
    fn from(video: SourceVideo) -> Self {
        Self {
            width: video.size.width,
            height: video.size.height,
            fps_num: video.frame_rate.num,
            fps_den: video.frame_rate.den,
            codec: match video.codec {
                StreamCodec::H264 => StoredCodec::H264,
                StreamCodec::Hevc => StoredCodec::Hevc,
                StreamCodec::Av1 => StoredCodec::Av1,
            },
            encoder: match video.encoder {
                EncoderPlace::Automatic => StoredEncoder::Automatic,
                EncoderPlace::Processor => StoredEncoder::Processor,
            },
            kbps: match video.rate {
                SourceRate::Quality => None,
                SourceRate::Kbps(kbps) => Some(kbps),
            },
        }
    }
}

impl From<&StoredVideo> for SourceVideo {
    fn from(video: &StoredVideo) -> Self {
        Self {
            size: Size::new(video.width, video.height),
            frame_rate: FrameRate {
                num: video.fps_num,
                den: video.fps_den,
            },
            codec: match video.codec {
                StoredCodec::H264 => StreamCodec::H264,
                StoredCodec::Hevc => StreamCodec::Hevc,
                StoredCodec::Av1 => StreamCodec::Av1,
            },
            encoder: match video.encoder {
                StoredEncoder::Automatic => EncoderPlace::Automatic,
                StoredEncoder::Processor => EncoderPlace::Processor,
            },
            rate: video.kbps.map_or(SourceRate::Quality, SourceRate::Kbps),
        }
    }
}

impl From<RecordingContainer> for StoredContainer {
    fn from(container: RecordingContainer) -> Self {
        match container {
            RecordingContainer::FragmentedMp4 => Self::FragmentedMp4,
            RecordingContainer::ClassicMp4 => Self::ClassicMp4,
            RecordingContainer::Mov => Self::Mov,
            RecordingContainer::Matroska => Self::Matroska,
            RecordingContainer::WebM => Self::WebM,
        }
    }
}

impl From<&StoredContainer> for RecordingContainer {
    fn from(container: &StoredContainer) -> Self {
        match container {
            StoredContainer::FragmentedMp4 => Self::FragmentedMp4,
            StoredContainer::ClassicMp4 => Self::ClassicMp4,
            StoredContainer::Mov => Self::Mov,
            StoredContainer::Matroska => Self::Matroska,
            StoredContainer::WebM => Self::WebM,
        }
    }
}

fn decode(bytes: &[u8]) -> Result<SavedSourceRecordings, Unread> {
    let envelope: Envelope = serde_json::from_slice(bytes).map_err(|_| Unread::Corrupt)?;
    if envelope.format != FORMAT {
        return Err(Unread::Corrupt);
    }
    if envelope.version != VERSION {
        return Err(Unread::OtherVersion(envelope.version));
    }
    let file: File = serde_json::from_slice(bytes).map_err(|_| Unread::Corrupt)?;
    let recordings: Option<Vec<SourceRecording>> =
        file.recordings.into_iter().map(recording_of).collect();
    let saved = SavedSourceRecordings {
        recordings: recordings.ok_or(Unread::Corrupt)?,
        past_folders: file.past_folders.into_iter().map(PathBuf::from).collect(),
    };
    saved.is_valid().then_some(saved).ok_or(Unread::Corrupt)
}

fn recording_of(stored: Stored) -> Option<SourceRecording> {
    Some(SourceRecording {
        id: SourceRecordingId::from_raw(stored.id),
        name: stored.name,
        target: stored.target.into(),
        collection: stored.collection.map(CollectionKey::new),
        video: (&stored.video).into(),
        container: (&stored.container).into(),
        tracks: stored.tracks.map_or(RecordedTracks::All, |tracks| {
            RecordedTracks::only(tracks.into_iter().map(AudioTrackId::from_raw))
        }),
        folder: stored.folder.map(PathBuf::from),
        file_name: FileNameTemplate::parse(&stored.file_name).ok()?,
        shortcut: stored.shortcut,
        with_main: stored.with_main,
    })
}

/// `recording` as the file holds it. A folder JSON cannot hold (a name that
/// is not Unicode) is an error, so that it is never lost in silence.
fn stored(recording: &SourceRecording) -> serde_json::Result<Stored> {
    Ok(Stored {
        id: recording.id.get(),
        name: recording.name.clone(),
        collection: recording
            .collection
            .as_ref()
            .map(|key| key.as_str().to_owned()),
        target: recording.target.into(),
        video: recording.video.into(),
        container: recording.container.into(),
        tracks: match &recording.tracks {
            RecordedTracks::All => None,
            RecordedTracks::Only(ids) => Some(ids.iter().map(|id| id.get()).collect()),
        },
        folder: recording.folder.as_deref().map(text_of).transpose()?,
        file_name: recording.file_name.as_str().to_owned(),
        shortcut: recording.shortcut.clone(),
        with_main: recording.with_main,
    })
}

fn text_of(folder: &Path) -> serde_json::Result<String> {
    use serde::ser::Error as _;
    folder
        .to_str()
        .map(str::to_owned)
        .ok_or_else(|| serde_json::Error::custom("a folder's name is not Unicode"))
}

/// Pretty-printed, with a final newline.
fn encode(saved: &SavedSourceRecordings) -> serde_json::Result<Vec<u8>> {
    let recordings: serde_json::Result<Vec<Stored>> = saved.recordings.iter().map(stored).collect();
    let file = File {
        format: FORMAT.to_owned(),
        version: VERSION,
        recordings: recordings?,
        past_folders: saved
            .past_folders
            .iter()
            .filter_map(|folder| folder.to_str().map(str::to_owned))
            .collect(),
    };
    let mut bytes = serde_json::to_vec_pretty(&file)?;
    bytes.push(b'\n');
    Ok(bytes)
}
