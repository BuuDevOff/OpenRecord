//! What Open Record remembers of the clips and of the games they come from
//! (ADR-0389): which clips it saved, those the user marked as favourites,
//! and the programs seen in full screen with the name the user gives them.
//!
//! It stays on the computer and out of an exported settings archive: the
//! programs someone runs are nobody else's business. Neither a path nor a
//! program's name goes into the logs.
//!
//! The recordings folder is the truth about which files there are. A clip
//! moved or renamed outside Open Record is simply no longer known here, so
//! that nothing is ever done to it without the user.
//!
//! The port is synchronous and may write the disk: call it from a
//! background thread.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::errors::ApplicationError;

/// The most programs remembered; the ones seen first are forgotten past it,
/// before any the user corrected.
pub const MAX_PROGRAMS: usize = 200;

/// The longest name of a game, in characters.
pub const MAX_NAME: usize = 60;

/// A program seen in full screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownProgram {
    /// The file name of its program, as `hades2.exe`: never its folder.
    /// Compared without regard to case.
    pub program: String,
    /// What the user calls it: the name its clips take.
    pub name: String,
    /// Whether it is a game.
    pub game: bool,
    /// Whether the user corrected it: it is then never guessed again.
    pub corrected: bool,
}

/// A clip remembered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownClip {
    /// The file. For the user's screen, never for the logs.
    pub path: PathBuf,
    /// Whether the user marked it as a favourite.
    pub favourite: bool,
    /// Its length and when it was saved, for a clip Open Record saved;
    /// `None` for an older one only marked as a favourite.
    pub saved: Option<SavedClip>,
}

/// A clip as it was saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavedClip {
    /// Its length in bytes.
    pub bytes: u64,
    /// When it was saved.
    pub at: SystemTime,
}

/// Remembers clips and programs.
pub trait ClipBook: Send + Sync {
    /// The programs, in the order they were seen.
    fn programs(&self) -> Vec<KnownProgram>;

    /// Remember `program`, in place of what was known of it.
    ///
    /// # Errors
    ///
    /// When it could not be kept.
    fn remember(&self, program: KnownProgram) -> Result<(), ApplicationError>;

    /// Forget the program named `program`: it is guessed again when it is
    /// next seen.
    ///
    /// # Errors
    ///
    /// When it could not be kept.
    fn forget_program(&self, program: &str) -> Result<(), ApplicationError>;

    /// The clips known, in no order.
    fn clips(&self) -> Vec<KnownClip>;

    /// The clip at `path` was saved, `clip` says how long and when.
    ///
    /// # Errors
    ///
    /// When it could not be kept.
    fn saved(&self, path: &Path, clip: SavedClip) -> Result<(), ApplicationError>;

    /// Mark the clip at `path` as a favourite, or no longer.
    ///
    /// # Errors
    ///
    /// When it could not be kept.
    fn set_favourite(&self, path: &Path, favourite: bool) -> Result<(), ApplicationError>;

    /// Forget the clips at `paths`, which are gone.
    ///
    /// # Errors
    ///
    /// When it could not be kept.
    fn forget_clips(&self, paths: &[PathBuf]) -> Result<(), ApplicationError>;

    /// The space limit, in GiB, the user was last warned about.
    fn warned_limit(&self) -> Option<u32>;

    /// The user was warned about the limit `gib`, or a warning is due again.
    ///
    /// # Errors
    ///
    /// When it could not be kept.
    fn set_warned_limit(&self, gib: Option<u32>) -> Result<(), ApplicationError>;
}

/// What is at the place of a clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipFile {
    /// A file of this many bytes.
    There(u64),
    /// Nothing, though its folder is there: it was moved, renamed or
    /// deleted.
    Gone,
    /// Nobody can tell: its drive is away, or the system refuses to say.
    Unknown,
}

/// Looks at the files of clips, without opening them.
pub trait ClipFiles: Send + Sync {
    /// What is at `path`.
    fn look(&self, path: &Path) -> ClipFile;
}

/// What tells a file from the others: its path, on Windows whatever the
/// case and the separators, as the folder of the settings may be typed
/// otherwise.
#[must_use]
pub fn file_key(path: &Path) -> String {
    let path = path.to_string_lossy();
    if cfg!(windows) {
        path.to_lowercase().replace('/', "\\")
    } else {
        path.into_owned()
    }
}

/// Whether `a` and `b` name the same file, by their [`file_key`].
#[must_use]
pub fn same_file(a: &Path, b: &Path) -> bool {
    a == b || file_key(a) == file_key(b)
}

/// What a [`ClipBook`] holds, with the rules every one follows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClipNotes {
    /// The programs, in the order they were seen.
    pub programs: Vec<KnownProgram>,
    /// The clips.
    pub clips: Vec<KnownClip>,
    /// The limit last warned about.
    pub warned_limit: Option<u32>,
}

impl ClipNotes {
    /// See [`ClipBook::remember`].
    pub fn remember(&mut self, program: KnownProgram) {
        let known = self
            .programs
            .iter_mut()
            .find(|known| known.program.eq_ignore_ascii_case(&program.program));
        if let Some(known) = known {
            *known = program;
            return;
        }
        if self.programs.len() >= MAX_PROGRAMS {
            let oldest = self.programs.iter().position(|known| !known.corrected);
            self.programs.remove(oldest.unwrap_or(0));
        }
        self.programs.push(program);
    }

    /// See [`ClipBook::forget_program`].
    pub fn forget_program(&mut self, program: &str) {
        self.programs
            .retain(|known| !known.program.eq_ignore_ascii_case(program));
    }

    fn clip(&mut self, path: &Path) -> &mut KnownClip {
        let at = self
            .clips
            .iter()
            .position(|clip| same_file(&clip.path, path));
        let at = at.unwrap_or_else(|| {
            self.clips.push(KnownClip {
                path: path.to_path_buf(),
                favourite: false,
                saved: None,
            });
            self.clips.len() - 1
        });
        &mut self.clips[at]
    }

    /// See [`ClipBook::saved`]. A new file at a known place is not the
    /// favourite that was there.
    pub fn saved(&mut self, path: &Path, saved: SavedClip) {
        let clip = self.clip(path);
        clip.saved = Some(saved);
        clip.favourite = false;
    }

    /// See [`ClipBook::set_favourite`].
    pub fn set_favourite(&mut self, path: &Path, favourite: bool) {
        self.clip(path).favourite = favourite;
        self.clips
            .retain(|clip| clip.favourite || clip.saved.is_some());
    }

    /// See [`ClipBook::forget_clips`].
    pub fn forget_clips(&mut self, paths: &[PathBuf]) {
        self.clips
            .retain(|clip| !paths.iter().any(|path| same_file(&clip.path, path)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(name: &str, corrected: bool) -> KnownProgram {
        KnownProgram {
            program: format!("{name}.exe"),
            name: name.to_owned(),
            game: true,
            corrected,
        }
    }

    #[test]
    fn a_program_is_known_once_whatever_its_case() {
        let mut notes = ClipNotes::default();
        notes.remember(program("Hades2", false));
        notes.remember(KnownProgram {
            name: "Hades II".to_owned(),
            ..program("HADES2", true)
        });
        assert_eq!(notes.programs.len(), 1);
        assert_eq!(notes.programs[0].name, "Hades II");
        notes.forget_program("hades2.EXE");
        assert_eq!(notes.programs.len(), 0);
    }

    #[test]
    fn the_first_program_seen_goes_before_one_the_user_corrected() {
        let mut notes = ClipNotes::default();
        notes.remember(program("first", true));
        for at in 1..MAX_PROGRAMS {
            notes.remember(program(&format!("p{at}"), false));
        }
        notes.remember(program("last", false));
        assert_eq!(notes.programs.len(), MAX_PROGRAMS);
        assert_eq!(notes.programs[0].program, "first.exe");
        assert_eq!(notes.programs[1].program, "p2.exe");
    }

    #[test]
    fn a_favourite_is_forgotten_with_its_mark_unless_open_record_saved_it() {
        let mut notes = ClipNotes::default();
        let (old, new) = (Path::new("old.mp4"), Path::new("new.mp4"));
        let saved = SavedClip {
            bytes: 7,
            at: SystemTime::UNIX_EPOCH,
        };
        notes.saved(new, saved);
        notes.set_favourite(old, true);
        notes.set_favourite(new, true);
        assert!(notes.clips.iter().all(|clip| clip.favourite));
        notes.set_favourite(old, false);
        notes.set_favourite(new, false);
        assert_eq!(notes.clips.len(), 1);
        assert_eq!(notes.clips[0].saved, Some(saved));
        // Another clip saved where a favourite was is not one.
        notes.set_favourite(new, true);
        notes.saved(new, saved);
        assert!(!notes.clips[0].favourite);
        notes.forget_clips(&[new.to_path_buf()]);
        assert_eq!(notes.clips.len(), 0);
    }

    #[cfg(windows)]
    #[test]
    fn a_folder_typed_otherwise_is_the_same_on_windows() {
        assert!(same_file(
            Path::new("D:\\Videos\\Clip.mp4"),
            Path::new("d:/videos/clip.mp4")
        ));
        assert!(!same_file(
            Path::new("D:\\Videos\\Clip.mp4"),
            Path::new("D:\\Videos\\Clip-2.mp4")
        ));
    }
}
