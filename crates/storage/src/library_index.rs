//! The index of the recordings library in a JSON file, normally
//! [`LIBRARY_INDEX_FILE`] in [`crate::paths::data_dir`] (ADR-0063,
//! ADR-0322).
//!
//! The file is a cache of what the last list of each recordings folder
//! read, and follows the shared rules of ADR-0063:
//!
//! - **Building the index** reads nothing and creates nothing; the file is
//!   read at the first list and written, atomically, after a list that
//!   changed what it holds.
//! - **A corrupt file** is set aside as `<file>.corrupt-<unix seconds>`
//!   and the index starts empty.
//! - **A newer version, or a file over [`MAX_BYTES`]**, is left byte for
//!   byte as it is: the index is then kept in memory for the run and never
//!   written.
//! - **Entries read by another version of Open Record** are not used: what
//!   a version reads in a recording may differ, and reading it again costs
//!   only time.
//!
//! Only finished recordings and repaired copies are kept, those whose
//! length and modification time are known. File names are kept relative to
//! their folder, for the [`MAX_FOLDERS`] folders listed last. Errors and
//! logs never carry a path.
//!
//! Format, version 1:
//!
//! ```json
//! {
//!   "format": "openrecord.library",
//!   "version": 1,
//!   "reader": "0.1.0",
//!   "roots": [{
//!     "path": "D:\\Videos",
//!     "recordings": [{
//!       "file": "2026/clip.mp4",
//!       "seen": { "bytes": 1048576, "modified": [1766400000, 0] },
//!       "journal": { "bytes": 512, "modified": [1766400000, 0] },
//!       "container": "fmp4",
//!       "duration_ns": 1500000000,
//!       "video_tracks": 1,
//!       "audio_tracks": 2,
//!       "codecs": ["av01", "mp4a", "mp4a"],
//!       "made_here": true
//!     }]
//!   }]
//! }
//! ```
//!
//! A repaired copy also has `copy_of`, the recording it was made from. A
//! recording without `made_here`, kept before the library said who made a
//! file, is read again.

use std::fmt;
use std::fs;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use openrecord_application::ports::library_index::{IndexedRecording, LibraryIndex};
use openrecord_application::ports::muxing::Container;
use openrecord_application::ports::recording_library::{LibraryEntry, LibraryState};
use openrecord_application::ports::recovery::{display_name, FileFingerprint};
use serde::{Deserialize, Serialize};
use tracing::{error, warn};

use crate::atomic::{create_private_dir_all, parent_dir, write_atomic};
use crate::claim::{set_aside, unix_seconds};

/// The index's file name in the per-user data directory.
pub const LIBRARY_INDEX_FILE: &str = "library.json";

/// The largest index read or written: 16 MiB.
pub const MAX_BYTES: u64 = 16 * 1024 * 1024;

/// Folders kept, those listed last.
pub const MAX_FOLDERS: usize = 8;

/// Value of the `format` field.
const FORMAT: &str = "openrecord.library";
/// The version this build writes, and the newest it reads.
const VERSION: u64 = 1;
/// The version of Open Record that reads the recordings.
const READER: &str = env!("CARGO_PKG_VERSION");

/// What an index file held.
#[derive(Debug, PartialEq, Eq)]
enum FileRead {
    /// Its folders; none when another version of Open Record wrote it.
    Roots(Vec<Root>),
    /// Not an index, or a damaged one.
    Corrupt,
    /// Written by a newer version of the format.
    Newer,
}

/// The index of this run.
#[derive(Debug, Default)]
struct Held {
    /// The folder listed last first.
    roots: Vec<Root>,
    /// Whether the file may be written.
    writable: bool,
}

/// The library index, kept in a JSON file.
pub struct FsLibraryIndex {
    path: PathBuf,
    max_bytes: u64,
    /// `None` until the first list.
    held: Mutex<Option<Held>>,
}

impl fmt::Debug for FsLibraryIndex {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FsLibraryIndex").finish_non_exhaustive()
    }
}

impl FsLibraryIndex {
    /// The index in the file `path`, which is not read yet.
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            max_bytes: MAX_BYTES,
            held: Mutex::new(None),
        }
    }

    /// Read the file as the module documentation says.
    fn read(&self) -> Held {
        let kept_in_memory = Held::default();
        let bytes = match read_capped(&self.path, self.max_bytes) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => {
                warn!("the library index is too large; it is left as it is");
                return kept_in_memory;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Held {
                    roots: Vec::new(),
                    writable: true,
                }
            }
            Err(error) => {
                warn!(kind = ?error.kind(), "the library index could not be read");
                return kept_in_memory;
            }
        };
        match decode(&bytes, READER) {
            FileRead::Roots(roots) => Held {
                roots,
                writable: true,
            },
            FileRead::Newer => {
                warn!("the library index is of a newer version; it is left as it is");
                kept_in_memory
            }
            FileRead::Corrupt => match set_aside(&self.path, unix_seconds()) {
                Ok(_) => {
                    error!("the library index was damaged and was set aside");
                    Held {
                        roots: Vec::new(),
                        writable: true,
                    }
                }
                Err(error) => {
                    warn!(kind = ?error.kind(), "the damaged library index could not be set aside");
                    kept_in_memory
                }
            },
        }
    }

    /// Write `roots`, unless the file would be larger than one that is
    /// read.
    fn write(&self, roots: &[Root]) {
        let written = encode(roots, READER)
            .map_err(io::Error::other)
            .and_then(|bytes| {
                if bytes.len() as u64 > self.max_bytes {
                    return Err(io::ErrorKind::FileTooLarge.into());
                }
                create_private_dir_all(parent_dir(&self.path))?;
                write_atomic(&self.path, &bytes)
            });
        if let Err(error) = written {
            warn!(kind = ?error.kind(), "the library index was not written");
        }
    }
}

impl LibraryIndex for FsLibraryIndex {
    fn recordings(&self, folder: &Path) -> Vec<IndexedRecording> {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        let held = held.get_or_insert_with(|| self.read());
        folder
            .to_str()
            .and_then(|path| held.roots.iter().find(|root| root.path == path))
            .map_or_else(Vec::new, |root| {
                root.recordings
                    .iter()
                    .filter_map(|recording| recording.restore(folder))
                    .collect()
            })
    }

    fn replace(&self, folder: &Path, recordings: Vec<IndexedRecording>) {
        let Some(path) = folder.to_str() else {
            return;
        };
        let mut recordings: Vec<Recording> = recordings
            .iter()
            .filter_map(|recording| Recording::of(folder, recording))
            .collect();
        recordings.sort_by(|a, b| a.file.cmp(&b.file));
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        let held = held.get_or_insert_with(|| self.read());
        let before = held
            .roots
            .iter()
            .position(|root| root.path == path)
            .map(|index| held.roots.remove(index));
        let changed = before
            .as_ref()
            .map_or(!recordings.is_empty(), |root| root.recordings != recordings);
        if !recordings.is_empty() {
            held.roots.insert(
                0,
                Root {
                    path: path.to_owned(),
                    recordings,
                },
            );
            held.roots.truncate(MAX_FOLDERS);
        }
        if changed && held.writable {
            self.write(&held.roots);
        }
    }
}

/// The bytes of the file, or `None` when there are more than `max`.
fn read_capped(path: &Path, max: u64) -> io::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(max.saturating_add(1))
        .read_to_end(&mut bytes)?;
    Ok((bytes.len() as u64 <= max).then_some(bytes))
}

/// The fields read first, to decide whether to read the rest.
#[derive(Deserialize)]
struct Envelope {
    format: String,
    version: u64,
    #[serde(default)]
    reader: String,
}

#[derive(Serialize)]
struct Written<'a> {
    format: &'a str,
    version: u64,
    reader: &'a str,
    roots: &'a [Root],
}

#[derive(Deserialize)]
struct Roots {
    roots: Vec<Root>,
}

/// A recordings folder and what was read of its recordings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Root {
    path: String,
    recordings: Vec<Recording>,
}

/// A file as it was read: its length, and the seconds and nanoseconds
/// since 1970 of its last change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Seen {
    bytes: u64,
    modified: (u64, u32),
}

impl Seen {
    /// `None` when the system named no time of change, or one before
    /// 1970: a later change could then not be told.
    fn of(file: FileFingerprint) -> Option<Self> {
        let since = file.modified?.duration_since(UNIX_EPOCH).ok()?;
        Some(Self {
            bytes: file.len,
            modified: (since.as_secs(), since.subsec_nanos()),
        })
    }

    /// `None` when the time is out of the system's range.
    fn modified(self) -> Option<SystemTime> {
        let (seconds, nanos) = self.modified;
        let since = Duration::from_secs(seconds).checked_add(Duration::from_nanos(nanos.into()))?;
        UNIX_EPOCH.checked_add(since)
    }
}

/// The container's name in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum KeptContainer {
    Fmp4,
    Mp4,
    Mkv,
    Webm,
    Mov,
}

impl From<Container> for KeptContainer {
    fn from(container: Container) -> Self {
        match container {
            Container::FMp4 => Self::Fmp4,
            Container::Mp4 => Self::Mp4,
            Container::Mkv => Self::Mkv,
            Container::WebM => Self::Webm,
            Container::Mov => Self::Mov,
        }
    }
}

impl From<KeptContainer> for Container {
    fn from(container: KeptContainer) -> Self {
        match container {
            KeptContainer::Fmp4 => Self::FMp4,
            KeptContainer::Mp4 => Self::Mp4,
            KeptContainer::Mkv => Self::Mkv,
            KeptContainer::Webm => Self::WebM,
            KeptContainer::Mov => Self::Mov,
        }
    }
}

/// A recording of the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Recording {
    /// Its name below the folder, its parts joined by `/`.
    file: String,
    seen: Seen,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    journal: Option<Seen>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    container: Option<KeptContainer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    duration_ns: Option<u64>,
    video_tracks: usize,
    audio_tracks: usize,
    codecs: Vec<String>,
    /// The recording a repaired copy was made from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    copy_of: Option<String>,
    /// Whether Open Record made it (ADR-0354). A file written before the
    /// library asked does not say, and its recording is read again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    made_here: Option<bool>,
}

impl Recording {
    /// What the file keeps of `recording`, or `None` when it cannot: one
    /// that is not finished, whose length or time is not known, or that
    /// is not below `folder`.
    fn of(folder: &Path, recording: &IndexedRecording) -> Option<Self> {
        let entry = &recording.entry;
        match (entry.state, &entry.copy_of) {
            (LibraryState::Complete, None) | (LibraryState::RepairedCopy, Some(_)) => {}
            _ => return None,
        }
        let journal = match recording.journal {
            Some(journal) => Some(Seen::of(journal)?),
            None => None,
        };
        let duration_ns = match entry.duration {
            Some(duration) => Some(u64::try_from(duration.as_nanos()).ok()?),
            None => None,
        };
        let copy_of = match &entry.copy_of {
            Some(source) => Some(below(folder, source)?),
            None => None,
        };
        Some(Self {
            file: below(folder, &entry.path)?,
            seen: Seen::of(FileFingerprint {
                len: entry.bytes?,
                modified: entry.modified,
            })?,
            journal,
            container: entry.container.map(Into::into),
            duration_ns,
            video_tracks: entry.video_tracks,
            audio_tracks: entry.audio_tracks,
            codecs: entry.codecs.clone(),
            copy_of,
            made_here: Some(entry.made_here),
        })
    }

    /// The recording in `folder` this describes.
    fn restore(&self, folder: &Path) -> Option<IndexedRecording> {
        let path = join(folder, &self.file)?;
        let copy_of = match &self.copy_of {
            Some(source) => Some(join(folder, source)?),
            None => None,
        };
        let journal = match self.journal {
            Some(seen) => Some(FileFingerprint {
                len: seen.bytes,
                modified: Some(seen.modified()?),
            }),
            None => None,
        };
        Some(IndexedRecording {
            entry: LibraryEntry {
                name: display_name(&path),
                path,
                container: self.container.map(Into::into),
                bytes: Some(self.seen.bytes),
                modified: Some(self.seen.modified()?),
                duration: self.duration_ns.map(Duration::from_nanos),
                video_tracks: self.video_tracks,
                audio_tracks: self.audio_tracks,
                codecs: self.codecs.clone(),
                state: if copy_of.is_some() {
                    LibraryState::RepairedCopy
                } else {
                    LibraryState::Complete
                },
                copy_of,
                made_here: self.made_here?,
                brought: None,
                pixels: None,
            },
            journal,
        })
    }
}

/// The name of `path` below `folder`, its parts joined by `/`; `None`
/// when it is not below it or not Unicode.
fn below(folder: &Path, path: &Path) -> Option<String> {
    let mut name = String::new();
    for part in path.strip_prefix(folder).ok()?.components() {
        let Component::Normal(part) = part else {
            return None;
        };
        if !name.is_empty() {
            name.push('/');
        }
        name.push_str(part.to_str()?);
    }
    (!name.is_empty()).then_some(name)
}

/// The file `name` below `folder`; `None` when the name would lead
/// anywhere else.
fn join(folder: &Path, name: &str) -> Option<PathBuf> {
    let mut path = folder.to_path_buf();
    for part in name.split('/') {
        let mut parts = Path::new(part).components();
        match (parts.next(), parts.next()) {
            (Some(Component::Normal(only)), None) => path.push(only),
            _ => return None,
        }
    }
    Some(path)
}

fn decode(bytes: &[u8], reader: &str) -> FileRead {
    let Ok(envelope) = serde_json::from_slice::<Envelope>(bytes) else {
        return FileRead::Corrupt;
    };
    if envelope.format != FORMAT || envelope.version == 0 {
        return FileRead::Corrupt;
    }
    if envelope.version > VERSION {
        return FileRead::Newer;
    }
    if envelope.reader != reader {
        return FileRead::Roots(Vec::new());
    }
    serde_json::from_slice::<Roots>(bytes)
        .map_or(FileRead::Corrupt, |file| FileRead::Roots(file.roots))
}

fn encode(roots: &[Root], reader: &str) -> serde_json::Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec(&Written {
        format: FORMAT,
        version: VERSION,
        reader,
        roots,
    })?;
    bytes.push(b'\n');
    Ok(bytes)
}

#[cfg(test)]
#[path = "library_index_tests.rs"]
mod tests;
