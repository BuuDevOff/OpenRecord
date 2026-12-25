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

/// The choices of Settings > Recording about clips.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipPreferences {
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
}

impl ClipPreferences {
    /// The longest of the shorter clips, in seconds: the longest buffer.
    pub const MAX_SECONDS: u32 = ReplaySettings::MAX_SECONDS;

    /// How many seconds `length` asks for, `None` for all the buffer holds.
    #[must_use]
    pub fn seconds(&self, length: ClipLength) -> Option<u32> {
        match length {
            ClipLength::Whole => None,
            ClipLength::Short(place) => self.lengths.get(place).copied(),
        }
    }

    /// Whether these can be kept: valid tracks, and every length between
    /// one second and [`Self::MAX_SECONDS`].
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.tracks.is_valid()
            && self
                .lengths
                .iter()
                .all(|seconds| (1..=Self::MAX_SECONDS).contains(seconds))
    }
}

impl Default for ClipPreferences {
    fn default() -> Self {
        Self {
            tracks: RecordedTracks::All,
            lengths: [15, 30, 60],
            game: true,
            notice: true,
            sound: true,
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
        assert!(!with(0).is_valid());
        assert!(!with(ClipPreferences::MAX_SECONDS + 1).is_valid());
    }
}
