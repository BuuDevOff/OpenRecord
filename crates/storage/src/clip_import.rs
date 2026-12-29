//! The clips of Medal on this computer, and their copies (ADR-0428).
//!
//! The originals are opened for reading and nothing else. The folder is
//! walked without following a link or a junction, and each clip is looked
//! at again before it is opened. A copy is written under a name of its
//! own, which the library does not list, and takes its final name once it
//! is whole: one that fails or is cancelled is removed.

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use openrecord_application::cancellation::CancellationToken;
use openrecord_application::ports::clip_import::{
    ClipImportError, OtherClip, OtherClips, OtherProgramClips,
};
use tracing::warn;

use crate::atomic::{sibling, sync_dir_best_effort};

/// The videos the library lists.
const EXTENSIONS: [&str; 4] = ["mp4", "mov", "mkv", "webm"];
/// The folder Medal keeps its clips in, inside its own.
const CLIPS: &str = "Clips";
/// Folders entered below the one of the clips.
const MAX_DEPTH: u32 = 4;
/// Most clips of one import.
const MAX_CLIPS: usize = 20_000;
/// Most entries looked at in one import.
const MAX_ENTRIES: usize = 200_000;
/// What a copy has after its name while it is written.
const COPYING: &str = ".copying";
/// Names tried for one copy.
const MAX_NUMBER: u32 = 10_000;
/// Numbers missing in a row after which no copy is looked for.
const MAX_GAP: u32 = 10;
const CHUNK: usize = 1024 * 1024;

/// The clips of Medal, on the disk.
#[derive(Debug, Clone, Default)]
pub struct FsOtherProgramClips {
    places: Vec<PathBuf>,
}

impl FsOtherProgramClips {
    /// Looks for Medal's folder where it usually is. Its help page names
    /// a folder such as `C:\Medal`, which the user can change.
    #[must_use]
    pub fn new() -> Self {
        let mut places = Vec::new();
        if cfg!(windows) {
            let drive = std::env::var_os("SystemDrive").unwrap_or_else(|| "C:".into());
            let mut root = PathBuf::from(drive);
            root.push(r"\Medal");
            places.push(root);
            places.extend(dirs::video_dir().map(|videos| videos.join("Medal")));
            places.extend(dirs::home_dir().map(|home| home.join("Videos").join("Medal")));
        }
        Self::in_places(places)
    }

    /// Looks for Medal's folder in `places` only, the first one first.
    #[must_use]
    pub fn in_places(places: Vec<PathBuf>) -> Self {
        Self { places }
    }
}

/// Whether `path` is a folder and not a link to one.
fn is_real_folder(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_dir())
}

/// The clips found so far.
struct Walk {
    found: OtherClips,
    entries: usize,
}

impl Walk {
    /// The clips of `folder`, `depth` levels below the first one. `game`
    /// is the folder of that first one they are in.
    fn folder(&mut self, folder: &Path, game: Option<&str>, depth: u32) -> io::Result<()> {
        let mut folders = Vec::new();
        for entry in fs::read_dir(folder)? {
            if self.found.clips.len() >= MAX_CLIPS || self.entries >= MAX_ENTRIES {
                self.found.more = true;
                return Ok(());
            }
            self.entries += 1;
            // One entry that cannot be read does not end the walk. Neither
            // kind below is a link.
            let Ok(entry) = entry else { continue };
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let name = entry.file_name();
            if kind.is_dir() {
                // Folders such as `.thumbnails` hold no clip.
                if depth < MAX_DEPTH && !name.to_string_lossy().starts_with('.') {
                    folders.push(name);
                }
            } else if kind.is_file() && is_video(Path::new(&name)) {
                let bytes = entry.metadata().map_or(0, |metadata| metadata.len());
                if bytes > 0 {
                    self.found.clips.push(OtherClip {
                        path: entry.path(),
                        game: game.map(str::to_owned),
                        bytes,
                    });
                }
            }
        }
        folders.sort();
        for name in folders {
            let path = folder.join(&name);
            // It may have become a link since it was listed.
            if !is_real_folder(&path) {
                continue;
            }
            let own = name.to_str();
            // A folder that cannot be read hides its clips only.
            if self.folder(&path, game.or(own), depth + 1).is_err() {
                warn!("a folder of clips could not be read");
            }
        }
        Ok(())
    }
}

fn is_video(name: &Path) -> bool {
    name.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            EXTENSIONS
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}

/// The name of the file at `path`, numbered from the second one on:
/// `clip.mp4`, `clip (2).mp4`.
fn numbered(path: &Path, number: u32) -> Option<OsString> {
    if number == 1 {
        return path.file_name().map(ToOwned::to_owned);
    }
    let mut name = path.file_stem()?.to_owned();
    name.push(format!(" ({number})"));
    if let Some(extension) = path.extension() {
        name.push(".");
        name.push(extension);
    }
    Some(name)
}

/// Removes the file it names unless told to keep it, and the folder made
/// for it when nothing else is in it.
struct Unfinished {
    file: PathBuf,
    folder: Option<PathBuf>,
    keep: bool,
}

impl Drop for Unfinished {
    fn drop(&mut self) {
        if self.keep {
            return;
        }
        match fs::remove_file(&self.file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                warn!(kind = ?error.kind(), "an unfinished copy of a clip could not be removed");
            }
            _ => {}
        }
        if let Some(folder) = &self.folder {
            // Refused when it holds something, which is what is wanted.
            let _ = fs::remove_dir(folder);
        }
    }
}

/// Why a copy could not be written.
fn not_written(error: &io::Error) -> ClipImportError {
    match error.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => ClipImportError::NoSpace,
        kind => {
            warn!(?kind, "a copy of a clip could not be written");
            ClipImportError::NotWritten
        }
    }
}

/// Give the finished file `from` the first free name of `clip` in `into`.
fn name_it(from: &Path, clip: &Path, into: &Path) -> io::Result<PathBuf> {
    for number in 1..=MAX_NUMBER {
        let Some(name) = numbered(clip, number) else {
            break;
        };
        let path = into.join(name);
        // A rename replaces what has the name: it is taken first, by a
        // file that fails to be made when anything is there.
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
        return match fs::rename(from, &path) {
            Ok(()) => Ok(path),
            Err(error) => {
                let _ = fs::remove_file(&path);
                Err(error)
            }
        };
    }
    Err(io::Error::from(io::ErrorKind::AlreadyExists))
}

impl OtherProgramClips for FsOtherProgramClips {
    fn found(&self) -> Option<PathBuf> {
        self.places
            .iter()
            .find(|place| is_real_folder(place))
            .cloned()
    }

    fn list(&self, folder: &Path) -> Result<OtherClips, ClipImportError> {
        // Beside its clips, Medal's folder holds its own files and the
        // videos being edited.
        let clips = folder.join(CLIPS);
        let folder = if is_real_folder(&clips) {
            &clips
        } else {
            folder
        };
        let mut walk = Walk {
            found: OtherClips::default(),
            entries: 0,
        };
        walk.folder(folder, None, 0)
            .map_err(|_| ClipImportError::Unreadable)?;
        walk.found.clips.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(walk.found)
    }

    fn overlap(&self, one: &Path, other: &Path) -> bool {
        // One that is not there holds nothing.
        let (Ok(one), Ok(other)) = (fs::canonicalize(one), fs::canonicalize(other)) else {
            return false;
        };
        one.starts_with(&other) || other.starts_with(&one)
    }

    fn copy_of(&self, clip: &OtherClip, into: &Path, taken: &HashSet<PathBuf>) -> Option<PathBuf> {
        let mut missing = 0;
        for number in 1..=MAX_NUMBER {
            let path = into.join(numbered(&clip.path, number)?);
            match fs::symlink_metadata(&path) {
                Ok(metadata) => {
                    missing = 0;
                    let same = metadata.is_file() && metadata.len() == clip.bytes;
                    if same && !taken.contains(&path) {
                        return Some(path);
                    }
                }
                Err(_) => missing += 1,
            }
            if missing >= MAX_GAP {
                break;
            }
        }
        None
    }

    fn copy(
        &self,
        clip: &OtherClip,
        into: &Path,
        progress: &mut dyn FnMut(u64),
        cancel: &CancellationToken,
    ) -> Result<PathBuf, ClipImportError> {
        let unreadable = |_| ClipImportError::ClipUnreadable;
        // It may have changed, or become a link, since it was listed.
        let before = fs::symlink_metadata(&clip.path).map_err(unreadable)?;
        if !before.file_type().is_file() || before.len() != clip.bytes {
            return Err(ClipImportError::ClipUnreadable);
        }
        let mut from = File::open(&clip.path).map_err(unreadable)?;

        let made = (!into.exists()).then(|| into.to_path_buf());
        fs::create_dir_all(into).map_err(|error| not_written(&error))?;
        let name = clip
            .path
            .file_name()
            .ok_or(ClipImportError::ClipUnreadable)?;
        let mut unfinished = Unfinished {
            file: sibling(&into.join(name), COPYING),
            folder: made,
            keep: false,
        };
        // Left by a power cut: this name is nobody else's.
        let _ = fs::remove_file(&unfinished.file);
        // Closed before the guard above removes it, on every way out.
        let mut to = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&unfinished.file)
            .map_err(|error| not_written(&error))?;

        let mut chunk = vec![0; CHUNK];
        let mut written = 0_u64;
        loop {
            if cancel.is_cancelled() {
                return Err(ClipImportError::Cancelled);
            }
            let read = match from.read(&mut chunk) {
                Ok(0) => break,
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => return Err(ClipImportError::ClipUnreadable),
            };
            to.write_all(&chunk[..read])
                .map_err(|error| not_written(&error))?;
            written += read as u64;
            progress(read as u64);
        }
        if written != clip.bytes {
            return Err(ClipImportError::ClipUnreadable);
        }
        // The library sorts by this time: a clip stays at its own date.
        if let Ok(modified) = before.modified() {
            let _ = to.set_modified(modified);
        }
        let synced = to.sync_all();
        drop(to);
        let copy = synced
            .and_then(|()| name_it(&unfinished.file, &clip.path, into))
            .map_err(|error| not_written(&error))?;
        unfinished.keep = true;
        sync_dir_best_effort(into);
        Ok(copy)
    }
}

#[cfg(test)]
#[path = "clip_import_tests.rs"]
mod tests;
