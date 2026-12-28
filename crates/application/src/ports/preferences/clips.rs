//! How clips are saved and what tells the user about them (`TASK.md` 18,
//! ADR-0364), beside the switch that keeps them ready
//! ([`super::PreferencesStore::clipping`]) and the buffer's own length
//! ([`super::ReplayPreferences`]).

use crate::ports::recorder::RecordedTracks;
use crate::services::replay_buffer::ReplaySettings;

/// How many shorter clips have a shortcut of their own, besides the one
/// that saves the whole buffer.
pub const CLIP_LENGTHS: usize = 3;

/// Which clip a save writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ClipLength {
    /// Everything the buffer holds.
    #[default]
    Whole,
    /// The shorter clip at this place of [`ClipPreferences::lengths`].
    Short(usize),
}

/// The canvases clips are kept of (ADR-0392).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum ClipCanvases {
    /// The program's: the PC canvas, unless it is off.
    #[default]
    Program,
    /// The Mobile canvas.
    Mobile,
    /// Both, each in a file of its own.
    Both,
}

/// The choices of Settings > Recording about clips.
#[allow(clippy::struct_excessive_bools)] // One switch each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipPreferences {
    /// The canvases clips are kept of.
    pub canvases: ClipCanvases,
    /// The recorded audio tracks a clip holds. Applied as the clip is
    /// saved: the buffer holds every recorded track until then.
    pub tracks: RecordedTracks,
    /// The lengths of the shorter clips, in whole seconds, in the order of
    /// their shortcuts.
    pub lengths: [u32; CLIP_LENGTHS],
    /// Show the full-screen game in front instead of the scene, while
    /// nothing is recorded or streamed.
    pub game: bool,
    /// Show a small notice over the game when a clip is saved or could not
    /// be.
    pub notice: bool,
    /// Play a short sound then, unless a recording or a stream runs.
    pub sound: bool,
    /// Keep clips ready while a game is open, and only then. Off by
    /// default: it captures without a press.
    pub with_games: bool,
    /// Save the clips of a game in a folder named after it.
    pub game_folders: bool,
    /// Keep clipping once the main window is closed: it hides, and the icon
    /// in the notification area brings it back (ADR-0391). Off by default.
    pub in_background: bool,
    /// Keep the content of clips in a file on the disk rather than in
    /// memory, for long lengths (ADR-0404). Off by default: the disk is
    /// written all the while.
    pub on_disk: bool,
    /// The most space the clips that are no favourites take, in GiB:
    /// past it the oldest go to the recycle bin, after a warning. `None`
    /// removes none.
    pub max_gib: Option<u32>,
}

impl ClipPreferences {
    /// The longest of the shorter clips, in seconds: the longest buffer.
    pub const MAX_SECONDS: u32 = ReplaySettings::MAX_SECONDS;

    /// The largest limit on the space of clips, in GiB.
    pub const MAX_GIB: u32 = 100_000;

    /// How many seconds `length` asks for, `None` for all the buffer holds.
    #[must_use]
    pub fn seconds(&self, length: ClipLength) -> Option<u32> {
        match length {
            ClipLength::Whole => None,
            ClipLength::Short(place) => self.lengths.get(place).copied(),
        }
    }

    /// Whether these can be kept: valid tracks, and every length between
    /// one second and [`Self::MAX_SECONDS`], and a limit up to
    /// [`Self::MAX_GIB`].
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.tracks.is_valid()
            && self
                .lengths
                .iter()
                .all(|seconds| (1..=Self::MAX_SECONDS).contains(seconds))
            && self
                .max_gib
                .is_none_or(|gib| (1..=Self::MAX_GIB).contains(&gib))
    }
}

impl Default for ClipPreferences {
    fn default() -> Self {
        Self {
            canvases: ClipCanvases::Program,
            tracks: RecordedTracks::All,
            lengths: [15, 30, 60],
            game: true,
            notice: true,
            sound: true,
            with_games: false,
            game_folders: false,
            in_background: false,
            on_disk: false,
            max_gib: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_length_is_between_a_second_and_the_longest_buffer() {
        let with = |seconds| ClipPreferences {
            lengths: [15, seconds, 60],
            ..ClipPreferences::default()
        };
        assert!(ClipPreferences::default().is_valid());
        assert!(with(1).is_valid());
        assert!(with(ClipPreferences::MAX_SECONDS).is_valid());
        for (gib, valid) in [(0, false), (1, true), (100_000, true), (100_001, false)] {
            let limited = ClipPreferences {
                max_gib: Some(gib),
                ..ClipPreferences::default()
            };
            assert_eq!(limited.is_valid(), valid, "{gib} GiB");
        }
        assert!(!with(0).is_valid());
        assert!(!with(ClipPreferences::MAX_SECONDS + 1).is_valid());
    }
}
