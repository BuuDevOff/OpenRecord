//! The recording library (ADR-0063, ADR-0228, `TASK.md` 8.7): what a
//! recordings folder holds, each recording with its size, duration,
//! tracks and state (finished, interrupted, repaired copy, being
//! recorded).
//!
//! [`RecordingLibrary::list`] reads the folder and its subfolders. The
//! adapter probes each container with the workspace's own readers (box
//! and cluster headers, never a decode) and never writes to the folder.
//! The folders are the truth: what a list read of the finished recordings
//! may be kept for the next one through
//! [`LibraryIndex`](super::library_index::LibraryIndex) (ADR-0322), and
//! every list is a refresh of it, so the port has no `refresh` of its own
//! (ADR-0228).
//!
//! The port is synchronous and reads the disk: call it from a background
//! thread. Paths reach the user's screen, never the logs.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use thiserror::Error;

use crate::ports::muxing::Container;
use crate::ports::recovery::UnrecoverableReason;

/// Where a file of the library stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryState {
    /// Finished and whole.
    Complete,
    /// Not finished cleanly (a crash, a power cut): a repair can copy
    /// what it holds to a new file.
    Interrupted,
    /// Nothing in it can be read.
    Unreadable(UnrecoverableReason),
    /// Being recorded right now; not read.
    Recording,
    /// Its journal was written by a newer version of Open Record; left
    /// alone.
    NewerVersion,
    /// A copy a repair made of another recording.
    RepairedCopy,
}

/// One file of the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryEntry {
    /// The file. For the user's screen, never for the logs.
    pub path: PathBuf,
    /// Its name, as shown.
    pub name: String,
    /// The container, from the file's extension and, for MP4, whether
    /// the scan found fragments; `None` for an extension Open Record
    /// does not write.
    pub container: Option<Container>,
    /// Length in bytes, when the file could be opened.
    pub bytes: Option<u64>,
    /// Last modification time, when the file could be opened and the
    /// system reports one.
    pub modified: Option<SystemTime>,
    /// Media time it holds: its longest track, less any gap a damaged
    /// fragment left. `None` when its samples were not read.
    pub duration: Option<Duration>,
    /// Video tracks found.
    pub video_tracks: usize,
    /// Audio tracks found.
    pub audio_tracks: usize,
    /// Codec labels of its tracks, in file order (`av01`, `Opus`…).
    pub codecs: Vec<String>,
    /// Where it stands.
    pub state: LibraryState,
    /// For a repaired copy, the recording it was made from.
    pub copy_of: Option<PathBuf>,
    /// Whether Open Record made it: the file or its journal says so. A
    /// video another program put in the folder is listed with `false`.
    pub made_here: bool,
    /// For a video another program made that is kept with the clips, where
    /// it was put (ADR-0428); `None` for every other file.
    pub brought: Option<BroughtClip>,
    /// Width and height of a screenshot, in pixels; `None` for a video.
    pub pixels: Option<(u32, u32)>,
}

/// A video another program made, kept in the folder of the clips: one the
/// user brought there. Open Record did not record it, so
/// [`LibraryEntry::made_here`] stays `false`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BroughtClip {
    /// The folder it is in, below the one of the clips: its game.
    pub game: Option<String>,
}

/// What Open Record made a file for (ADR-0354).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LibraryKind {
    /// A recording, its repaired copy or its conversion.
    Recording,
    /// A replay, or what the viewers of a delayed stream did not see.
    Replay,
    /// A picture of the program.
    Screenshot,
}

impl LibraryEntry {
    /// What it was made for. Recordings and replays are the same files
    /// inside: the name a replay is given ([`REPLAY_PREFIXES`] and its
    /// time) tells them apart, so a replay the user renames is listed with
    /// the recordings. A clip brought from another program is a clip under
    /// any name.
    #[must_use]
    pub fn kind(&self) -> LibraryKind {
        if self.pixels.is_some() {
            LibraryKind::Screenshot
        } else if self.brought.is_some()
            || REPLAY_PREFIXES
                .iter()
                .any(|prefix| named_at_a_time(&self.name, prefix).is_some())
        {
            LibraryKind::Replay
        } else {
            LibraryKind::Recording
        }
    }

    /// The game a clip is of, as its name says (ADR-0389), with what file
    /// systems refuse left out; for one brought from another program, as
    /// its folder says.
    #[must_use]
    pub fn game(&self) -> Option<&str> {
        if self.pixels.is_some() {
            return None;
        }
        if let Some(brought) = &self.brought {
            return brought.game.as_deref();
        }
        game_in_name(&self.name)
    }
}

/// What Open Record adds to the name of a file made from another one,
/// before its extension: a repaired copy, a cut, a tall version; and what
/// tells a clip of the Mobile canvas from the other of the same moment.
pub const MADE_FROM: [&str; 4] = [".recovered", ".cut", ".vertical", MOBILE_CLIP];

/// See [`MADE_FROM`].
pub const MOBILE_CLIP: &str = ".mobile";

/// The game in the name of a clip: what follows its time, and its number
/// when several have the same one, up to its extension, as in
/// `Replay 2026-12-22 14-03-05 Hades II.mp4`.
#[must_use]
pub fn game_in_name(name: &str) -> Option<&str> {
    let rest = named_at_a_time(name, REPLAY_PREFIXES[0])?;
    let rest = match rest.strip_prefix('-') {
        Some(numbered) => numbered.trim_start_matches(|digit: char| digit.is_ascii_digit()),
        None => rest,
    };
    let (mut game, _extension) = rest.strip_prefix(' ')?.rsplit_once('.')?;
    // `.cut-2` too: the number of a second one.
    while let Some((kept, tag)) = game.rsplit_once('.') {
        let tag = tag
            .trim_end_matches(|digit: char| digit.is_ascii_digit())
            .trim_end_matches('-');
        if !MADE_FROM.iter().any(|made| &made[1..] == tag) {
            break;
        }
        game = kept;
    }
    (!game.is_empty()).then_some(game)
}

/// What the names of replays start with, before their time: the replay
/// buffer's, and the unseen content of a delayed stream (ADR-0300).
pub const REPLAY_PREFIXES: [&str; 2] = ["Replay", "Delayed"];

/// What the names of screenshots start with, before their time.
pub const SCREENSHOT_PREFIX: &str = "Screenshot";

/// What follows `prefix` and a time in `name`, as Open Record names its
/// replays and screenshots: `Replay 2026-12-22 14-03-05`. `None` for any
/// other name.
#[must_use]
pub fn named_at_a_time<'a>(name: &'a str, prefix: &str) -> Option<&'a str> {
    const SHAPE: &[u8] = b" 0000-00-00 00-00-00";
    let rest = name.strip_prefix(prefix)?;
    let (time, after) = rest.split_at_checked(SHAPE.len())?;
    let shaped = time.bytes().zip(SHAPE).all(|(byte, &shape)| {
        if shape == b'0' {
            byte.is_ascii_digit()
        } else {
            byte == shape
        }
    });
    shaped.then_some(after)
}

/// The library of one folder.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Library {
    /// The folder listed.
    pub folder: PathBuf,
    /// Newest first; files without a modification time last, by name.
    pub entries: Vec<LibraryEntry>,
    /// Subfolders that could not be read.
    pub unreadable_folders: usize,
}

impl Library {
    /// Bytes of every file whose length is known.
    #[must_use]
    pub fn total_bytes(&self) -> u64 {
        self.entries
            .iter()
            .filter_map(|entry| entry.bytes)
            .fold(0, u64::saturating_add)
    }
}

/// Why the library could not be listed. The sentence is for the user's
/// screen; it may hold the folder's name, never for the logs.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LibraryError {
    /// The folder could not be read.
    #[error("The recordings could not be listed: {0}.")]
    Scan(String),
    /// Nothing is where the folder should be, though the place it goes in
    /// is there: it was not made yet (the default folder before the first
    /// recording), or it was moved, renamed or deleted.
    #[error(
        "The recordings folder is no longer there: it was moved, renamed or deleted. Choose it again in Settings, Recording; otherwise the next recording makes it again, empty."
    )]
    Missing,
    /// The folder's drive or network share cannot be reached.
    #[error(
        "The recordings folder cannot be reached. Plug in its drive or connect to its network, then press Refresh."
    )]
    Unreachable,
    /// The system does not let this user read the folder.
    #[error(
        "You do not have permission to read the recordings folder. Change its permissions, or choose another one in Settings, Recording."
    )]
    Denied,
}

/// Lists the recordings of a folder.
pub trait RecordingLibrary: Send + Sync {
    /// The recordings of `folder` and of its subfolders, down to the
    /// adapter's depth limit, newest first. The files of `in_progress`
    /// are being recorded: listed as [`LibraryState::Recording`], not
    /// read. Never writes.
    ///
    /// # Errors
    ///
    /// When the folder cannot be read.
    fn list(&self, folder: &Path, in_progress: &[PathBuf]) -> Result<Library, LibraryError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str, pixels: Option<(u32, u32)>) -> LibraryEntry {
        LibraryEntry {
            path: PathBuf::from(name),
            name: name.to_owned(),
            container: None,
            bytes: None,
            modified: None,
            duration: None,
            video_tracks: 0,
            audio_tracks: 0,
            codecs: Vec::new(),
            state: LibraryState::Complete,
            copy_of: None,
            made_here: true,
            brought: None,
            pixels,
        }
    }

    #[test]
    fn a_replay_is_told_by_the_name_open_record_gives_it() {
        for name in [
            "Replay 2026-12-22 14-03-05.mp4",
            "Replay 2026-12-22 14-03-05-2.mkv",
            "Replay 2026-12-22 14-03-05.recovered.mp4",
            "Delayed 2026-12-22 14-03-05.mp4",
        ] {
            assert_eq!(named(name, None).kind(), LibraryKind::Replay, "{name}");
        }
        for name in [
            "Open Record 2026-12-22 14-03-05.mp4",
            "Replay.mp4",
            "Replay of the final.mp4",
            "Replay 2026-12-22 14.03.05.mp4",
            "Replays 2026-12-22 14-03-05.mp4",
            "Replay 2026-12-22 14-03-0é.mp4",
        ] {
            assert_eq!(named(name, None).kind(), LibraryKind::Recording, "{name}");
        }
        assert_eq!(
            named("holiday.png", Some((1920, 1080))).kind(),
            LibraryKind::Screenshot
        );
    }

    #[test]
    fn a_clip_says_its_game_in_its_name() {
        for (name, game) in [
            ("Replay 2026-12-22 14-03-05 Hades II.mp4", Some("Hades II")),
            (
                "Replay 2026-12-22 14-03-05-2 Portal-2.mkv",
                Some("Portal-2"),
            ),
            ("Replay 2026-12-22 14-03-05 Ori.cut-2.mp4", Some("Ori")),
            (
                "Replay 2026-12-22 14-03-05 Ori.cut.vertical.mp4",
                Some("Ori"),
            ),
            (
                "Replay 2026-12-22 14-03-05 F.E.A.R.recovered.mp4",
                Some("F.E.A.R"),
            ),
            ("Replay 2026-12-22 14-03-05 Ori.mobile.mp4", Some("Ori")),
            ("Replay 2026-12-22 14-03-05.mobile.mp4", None),
            ("Replay 2026-12-22 14-03-05.mp4", None),
            ("Replay 2026-12-22 14-03-05-2.mp4", None),
            ("Replay 2026-12-22 14-03-05.cut.mp4", None),
            ("Delayed 2026-12-22 14-03-05 Hades II.mp4", None),
            ("Open Record 2026-12-22 14-03-05 Hades II.mp4", None),
        ] {
            assert_eq!(named(name, None).game(), game, "{name}");
        }
        let screenshot = named("Replay 2026-12-22 14-03-05 Ori.png", Some((1, 1)));
        assert_eq!(screenshot.game(), None);
    }

    #[test]
    fn what_follows_the_time_is_given_back() {
        assert_eq!(
            named_at_a_time("Screenshot 2026-12-22 14-03-05-3.png", SCREENSHOT_PREFIX),
            Some("-3.png")
        );
        // As Windows names its own.
        assert_eq!(
            named_at_a_time("Screenshot 2026-12-22 140305.png", SCREENSHOT_PREFIX),
            None
        );
    }
}
