//! The clip book in a JSON file, normally [`CLIP_BOOK_FILE`] in
//! [`crate::paths::data_dir`] (ADR-0389): the favourites, the clips saved
//! and the programs seen in full screen.
//!
//! It follows the shared rules of ADR-0063, as the library's index does:
//! nothing is read before the first question nor created before the first
//! change, a change is written atomically, a corrupt file is set aside and
//! the book starts empty, and a file of a newer version or over
//! [`MAX_BYTES`] is left byte for byte as it is. A book that cannot be
//! written keeps nothing: every change is then refused, so that no
//! favourite is thought kept when it is not.
//!
//! It is in the data directory, not among the settings: an exported
//! settings archive does not carry it. Errors and logs hold no path and no
//! program name.
//!
//! Format, version 1:
//!
//! ```json
//! {
//!   "format": "openrecord.clips",
//!   "version": 1,
//!   "programs": [
//!     { "program": "hades2.exe", "name": "Hades II", "game": true, "corrected": true }
//!   ],
//!   "clips": [
//!     { "path": "D:\\Videos\\Replay 2026-12-22 14-03-05 Hades II.mp4",
//!       "favourite": true, "bytes": 52428800, "saved": 1766412185 }
//!   ],
//!   "warned_limit": 50
//! }
//! ```
//!
//! `bytes` and `saved`, in seconds since 1970, are of a clip Open Record
//! saved; a clip without them is a favourite only.

use std::fmt;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::clip_book::{
    ClipBook, ClipFile, ClipFiles, ClipNotes, KnownClip, KnownProgram, SavedClip, MAX_PROGRAMS,
};
use serde::{Deserialize, Serialize};
use tracing::{error, warn};

use crate::atomic::{create_private_dir_all, parent_dir, write_atomic};
use crate::claim::{set_aside, unix_seconds};

/// The book's file name in the per-user data directory.
pub const CLIP_BOOK_FILE: &str = "clips.json";

/// The largest book read or written: 16 MiB.
pub const MAX_BYTES: u64 = 16 * 1024 * 1024;

const FORMAT: &str = "openrecord.clips";
const VERSION: u64 = 1;

/// The book of this run.
struct Held {
    notes: ClipNotes,
    /// Whether the file may be written.
    writable: bool,
}

/// The clip book, kept in a JSON file.
pub struct FsClipBook {
    path: PathBuf,
    /// `None` until the first question.
    held: Mutex<Option<Held>>,
}

impl fmt::Debug for FsClipBook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FsClipBook").finish_non_exhaustive()
    }
}

/// What the user reads when a change is refused.
fn not_kept(why: &str) -> ApplicationError {
    ApplicationError::Adapter(why.to_owned())
}

impl FsClipBook {
    /// The book in the file `path`, which is not read yet.
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            held: Mutex::new(None),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Option<Held>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn read(&self) -> Held {
        let held = |notes, writable| Held { notes, writable };
        let empty = ClipNotes::default;
        let mut bytes = Vec::new();
        let read = fs::File::open(&self.path)
            .and_then(|file| file.take(MAX_BYTES + 1).read_to_end(&mut bytes));
        match read {
            Ok(_) if bytes.len() as u64 > MAX_BYTES => {
                warn!("the clip book is too large; it is left as it is");
                return held(empty(), false);
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => return held(empty(), true),
            Err(error) => {
                warn!(kind = ?error.kind(), "the clip book could not be read");
                return held(empty(), false);
            }
        }
        match decode(&bytes) {
            Some(Decoded::Notes(notes)) => held(notes, true),
            Some(Decoded::Newer) => {
                warn!("the clip book is of a newer version; it is left as it is");
                held(empty(), false)
            }
            None => {
                let aside = set_aside(&self.path, unix_seconds());
                error!(
                    set_aside = aside.is_ok(),
                    "the clip book was damaged: the favourites start again"
                );
                held(empty(), aside.is_ok())
            }
        }
    }

    fn ask<T>(&self, question: impl FnOnce(&ClipNotes) -> T) -> T {
        let mut held = self.lock();
        question(&held.get_or_insert_with(|| self.read()).notes)
    }

    /// Make `change` and write it; what could not be written is not kept.
    fn change(&self, change: impl FnOnce(&mut ClipNotes)) -> Result<(), ApplicationError> {
        let mut held = self.lock();
        let held = held.get_or_insert_with(|| self.read());
        if !held.writable {
            return Err(not_kept("the list of clips cannot be changed"));
        }
        let mut notes = held.notes.clone();
        change(&mut notes);
        if notes == held.notes {
            return Ok(());
        }
        let written = encode(&notes).map_err(io::Error::other).and_then(|bytes| {
            if bytes.len() as u64 > MAX_BYTES {
                return Err(io::ErrorKind::FileTooLarge.into());
            }
            create_private_dir_all(parent_dir(&self.path))?;
            write_atomic(&self.path, &bytes)
        });
        if let Err(error) = written {
            warn!(kind = ?error.kind(), "the clip book was not written");
            return Err(not_kept("the list of clips could not be saved"));
        }
        held.notes = notes;
        Ok(())
    }
}

impl ClipBook for FsClipBook {
    fn programs(&self) -> Vec<KnownProgram> {
        self.ask(|notes| notes.programs.clone())
    }

    fn remember(&self, program: KnownProgram) -> Result<(), ApplicationError> {
        self.change(|notes| notes.remember(program))
    }

    fn forget_program(&self, program: &str) -> Result<(), ApplicationError> {
        self.change(|notes| notes.forget_program(program))
    }

    fn clips(&self) -> Vec<KnownClip> {
        self.ask(|notes| notes.clips.clone())
    }

    fn saved(&self, path: &Path, clip: SavedClip) -> Result<(), ApplicationError> {
        if path.to_str().is_none() {
            return Err(not_kept("the clip's name cannot be kept"));
        }
        self.change(|notes| notes.saved(path, clip))
    }

    fn set_favourite(&self, path: &Path, favourite: bool) -> Result<(), ApplicationError> {
        if path.to_str().is_none() {
            return Err(not_kept("the clip's name cannot be kept"));
        }
        self.change(|notes| notes.set_favourite(path, favourite))
    }

    fn forget_clips(&self, paths: &[PathBuf]) -> Result<(), ApplicationError> {
        self.change(|notes| notes.forget_clips(paths))
    }

    fn warned_limit(&self) -> Option<u32> {
        self.ask(|notes| notes.warned_limit)
    }

    fn set_warned_limit(&self, gib: Option<u32>) -> Result<(), ApplicationError> {
        self.change(|notes| notes.warned_limit = gib)
    }
}

/// Looks at clips on the disk, by their length alone.
#[derive(Debug, Clone, Copy, Default)]
pub struct FsClipFiles;

impl ClipFiles for FsClipFiles {
    fn look(&self, path: &Path) -> ClipFile {
        match fs::symlink_metadata(path) {
            Ok(file) if file.is_file() => ClipFile::There(file.len()),
            Ok(_) => ClipFile::Gone,
            Err(error)
                if error.kind() == io::ErrorKind::NotFound
                    && path.parent().is_some_and(Path::is_dir) =>
            {
                ClipFile::Gone
            }
            Err(_) => ClipFile::Unknown,
        }
    }
}

#[derive(Deserialize)]
struct Envelope {
    format: String,
    version: u64,
}

#[derive(Serialize, Deserialize)]
struct File {
    format: String,
    version: u64,
    programs: Vec<StoredProgram>,
    clips: Vec<StoredClip>,
    #[serde(default)]
    warned_limit: Option<u32>,
}

#[derive(Serialize, Deserialize)]
struct StoredProgram {
    program: String,
    name: String,
    game: bool,
    corrected: bool,
}

#[derive(Serialize, Deserialize)]
struct StoredClip {
    path: String,
    favourite: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    saved: Option<u64>,
}

/// What a file of the book holds.
enum Decoded {
    /// Notes this version reads.
    Notes(ClipNotes),
    /// Those of a newer version.
    Newer,
}

/// What `bytes` hold; `None` when they are no clip book.
fn decode(bytes: &[u8]) -> Option<Decoded> {
    let envelope: Envelope = serde_json::from_slice(bytes).ok()?;
    if envelope.format != FORMAT || envelope.version == 0 {
        return None;
    }
    if envelope.version > VERSION {
        return Some(Decoded::Newer);
    }
    let file: File = serde_json::from_slice(bytes).ok()?;
    let programs = file.programs.into_iter().take(MAX_PROGRAMS);
    let programs = programs.map(|stored| KnownProgram {
        program: stored.program,
        name: stored.name,
        game: stored.game,
        corrected: stored.corrected,
    });
    let clips = file.clips.into_iter().map(|stored| KnownClip {
        path: PathBuf::from(stored.path),
        favourite: stored.favourite,
        saved: stored.bytes.zip(stored.saved).and_then(|(bytes, at)| {
            let at = UNIX_EPOCH.checked_add(Duration::from_secs(at))?;
            Some(SavedClip { bytes, at })
        }),
    });
    Some(Decoded::Notes(ClipNotes {
        programs: programs.collect(),
        clips: clips.collect(),
        warned_limit: file.warned_limit,
    }))
}

fn encode(notes: &ClipNotes) -> serde_json::Result<Vec<u8>> {
    let seconds = |at: SystemTime| at.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let mut bytes = serde_json::to_vec_pretty(&File {
        format: FORMAT.to_owned(),
        version: VERSION,
        programs: notes
            .programs
            .iter()
            .map(|known| StoredProgram {
                program: known.program.clone(),
                name: known.name.clone(),
                game: known.game,
                corrected: known.corrected,
            })
            .collect(),
        clips: notes
            .clips
            .iter()
            .filter_map(|clip| {
                Some(StoredClip {
                    path: clip.path.to_str()?.to_owned(),
                    favourite: clip.favourite,
                    bytes: clip.saved.map(|saved| saved.bytes),
                    saved: clip.saved.map(|saved| seconds(saved.at)),
                })
            })
            .collect(),
        warned_limit: notes.warned_limit,
    })?;
    bytes.push(b'\n');
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    fn program(name: &str) -> KnownProgram {
        KnownProgram {
            program: format!("{name}.exe"),
            name: name.to_owned(),
            game: true,
            corrected: false,
        }
    }

    #[test]
    fn what_is_kept_is_read_back_and_nothing_is_made_before_a_change() {
        let dir = TempDir::new("clip-book");
        let path = dir.path().join("data").join(CLIP_BOOK_FILE);
        let book = FsClipBook::new(path.clone());
        assert!(book.programs().is_empty() && book.clips().is_empty());
        assert!(!path.exists());

        let clip = dir.path().join("Replay 2026-12-22 14-03-05 Ori.mp4");
        let saved = SavedClip {
            bytes: 42,
            at: UNIX_EPOCH + Duration::from_secs(1_766_412_185),
        };
        book.remember(program("Ori")).unwrap();
        book.saved(&clip, saved).unwrap();
        book.set_favourite(&clip, true).unwrap();
        book.set_favourite(&dir.path().join("old.mp4"), true)
            .unwrap();
        book.set_warned_limit(Some(50)).unwrap();

        let again = FsClipBook::new(path);
        assert_eq!(again.programs(), [program("Ori")]);
        assert_eq!(again.clips(), book.clips());
        assert_eq!(again.clips()[0].saved, Some(saved));
        assert!(again.clips()[0].favourite && again.clips()[1].favourite);
        assert_eq!(again.warned_limit(), Some(50));
        again.forget_program("ORI.exe").unwrap();
        again.forget_clips(&[clip]).unwrap();
        assert_eq!(again.programs().len(), 0);
        assert_eq!(again.clips().len(), 1);
    }

    #[test]
    fn a_damaged_book_is_set_aside_and_a_newer_one_is_left_alone() {
        let dir = TempDir::new("clip-book-bad");
        let path = dir.path().join(CLIP_BOOK_FILE);
        fs::write(&path, b"not a book").unwrap();
        let book = FsClipBook::new(path.clone());
        assert_eq!(book.clips().len(), 0);
        assert!(!path.exists(), "moved aside");
        book.remember(program("Ori")).unwrap();
        assert!(path.exists());

        let newer = br#"{"format":"openrecord.clips","version":2}"#;
        fs::write(&path, newer).unwrap();
        let book = FsClipBook::new(path.clone());
        let refused = book.set_favourite(Path::new("a.mp4"), true).unwrap_err();
        assert!(!refused.to_string().contains("a.mp4"));
        assert_eq!(book.clips().len(), 0);
        assert_eq!(fs::read(&path).unwrap(), newer);
    }

    #[test]
    fn a_file_is_there_gone_or_out_of_reach() {
        let dir = TempDir::new("clip-files");
        let path = dir.path().join("a.mp4");
        fs::write(&path, b"12345").unwrap();
        assert_eq!(FsClipFiles.look(&path), ClipFile::There(5));
        assert_eq!(FsClipFiles.look(&dir.path().join("b.mp4")), ClipFile::Gone);
        let away = dir.path().join("no folder").join("a.mp4");
        assert_eq!(FsClipFiles.look(&away), ClipFile::Unknown);
    }
}
