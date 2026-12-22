//! Media playlist sources (ADR-0274): video files played one after the
//! other on the canvas.
//!
//! A playlist names its files in the user's order; the domain never opens
//! them. Which file plays at a *position* of the play order is a pure
//! function of the settings ([`MediaPlaylist::item_at`]): position 0 is
//! the first file played, and a looping playlist goes on with positions
//! past its last file, one pass of the list after the other. A shuffled
//! playlist plays each pass in an order drawn from its saved seed, so the
//! preview and the program canvas, which play the list each on their own,
//! play the same files in the same order.
//!
//! Next and Previous are settings too: they *cue* a position
//! ([`PlaylistCue`]), and a cue with a new serial makes every input of the
//! playlist jump there, the preview and the program canvas alike.

use crate::scene::limits::MAX_PLAYLIST_FILES;

use super::slideshow::shuffled;

/// The position Next or Previous asked a playlist to play.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct PlaylistCue {
    /// The position of the play order to play from its start.
    pub position: u64,
    /// Grows by one with every Next or Previous, so asking twice for the
    /// same position is still a change the inputs follow.
    pub serial: u32,
}

/// The order a playlist plays its files in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum PlaylistOrder {
    /// The user's order, every pass.
    #[default]
    InOrder,
    /// A shuffled order, a new one every pass, drawn from `seed`. The seed
    /// is saved, so every input of the playlist plays the same order; a
    /// new one is drawn each time the user switches Shuffle on.
    Shuffled {
        /// What the orders are drawn from.
        seed: u64,
    },
}

/// Settings of a media playlist source.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MediaPlaylist {
    /// UTF-8 paths of the video files, in the user's order, at most
    /// [`MAX_PLAYLIST_FILES`]. Empty until the user adds files.
    pub files: Vec<String>,
    /// Whether the list starts again after its last file instead of
    /// keeping the last picture.
    pub looping: bool,
    /// The order of each pass.
    pub order: PlaylistOrder,
    /// Whether the list starts from its first position each time its
    /// scene becomes active. Without it, it goes on from where it was.
    pub restart_on_activate: bool,
    /// Whether the playlist is paused: it keeps the picture it showed and
    /// goes on from there when played again.
    pub paused: bool,
    /// The position Next or Previous asked for last.
    pub cue: PlaylistCue,
}

impl Default for MediaPlaylist {
    /// No file yet; loops, in the user's order, starts again when shown,
    /// plays.
    fn default() -> Self {
        Self {
            files: Vec::new(),
            looping: true,
            order: PlaylistOrder::InOrder,
            restart_on_activate: true,
            paused: false,
            cue: PlaylistCue::default(),
        }
    }
}

/// How a playlist's settings differ from those an input plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaylistChange {
    /// Only the pause switch: the input pauses or plays on in place.
    Pause(bool),
    /// Only the cue (and perhaps the pause switch): the input jumps to the
    /// cued position.
    Cue(PlaylistCue),
    /// Anything else: the input starts again.
    Other,
}

impl MediaPlaylist {
    /// How many files the playlist lists.
    #[must_use]
    pub fn len(&self) -> usize {
        self.files.len()
    }

    /// Whether the playlist lists no file.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// The index in [`MediaPlaylist::files`] of the file played at
    /// `position` of the play order; `None` when the list is empty or a
    /// playlist that does not loop has played its last file by then.
    #[must_use]
    pub fn item_at(&self, position: u64) -> Option<usize> {
        let count = self.files.len();
        if count == 0 {
            return None;
        }
        let count_u64 = count as u64;
        if !self.looping && position >= count_u64 {
            return None;
        }
        let pass = position / count_u64;
        // Below `count`, so it fits.
        let index = usize::try_from(position % count_u64).unwrap_or(0);
        match self.order {
            PlaylistOrder::Shuffled { seed } if count > 1 => {
                Some(shuffled(seed, pass, count)[index])
            }
            _ => Some(index),
        }
    }

    /// The position of the last file of a playlist that does not loop,
    /// where it stops; `None` for an empty or looping playlist.
    #[must_use]
    pub fn last_position(&self) -> Option<u64> {
        (!self.looping && !self.files.is_empty()).then(|| self.files.len() as u64 - 1)
    }

    /// The cue of Next while `playing` plays: the following position, or
    /// `None` when a playlist that does not loop plays its last file.
    #[must_use]
    pub fn next_cue(&self, playing: u64) -> Option<PlaylistCue> {
        if self.files.is_empty() {
            return None;
        }
        let next = playing.saturating_add(1);
        if self.last_position().is_some_and(|last| next > last) {
            return None;
        }
        Some(self.cue_at(next))
    }

    /// The cue of Previous while `playing` plays: the position before it.
    /// From the first position, a looping playlist goes to the last file
    /// of its first pass; one that does not loop has nothing before it.
    #[must_use]
    pub fn previous_cue(&self, playing: u64) -> Option<PlaylistCue> {
        if self.files.is_empty() {
            return None;
        }
        match playing.checked_sub(1) {
            Some(previous) => Some(self.cue_at(previous)),
            None if self.looping => Some(self.cue_at(self.files.len() as u64 - 1)),
            None => None,
        }
    }

    /// The cue that plays the file at `item` of the list, at its place in
    /// the pass `playing` belongs to; `None` when there is no such file.
    #[must_use]
    pub fn cue_item(&self, playing: u64, item: usize) -> Option<PlaylistCue> {
        let count = self.files.len() as u64;
        if item >= self.files.len() {
            return None;
        }
        let pass_start = playing - playing % count;
        (pass_start..pass_start + count)
            .find(|&position| self.item_at(position) == Some(item))
            .map(|position| self.cue_at(position))
    }

    /// A cue of `position` with the next serial.
    fn cue_at(&self, position: u64) -> PlaylistCue {
        PlaylistCue {
            position,
            serial: self.cue.serial.wrapping_add(1),
        }
    }

    /// How `new` differs from these settings, for an input playing them.
    #[must_use]
    pub fn change_to(&self, new: &Self) -> PlaylistChange {
        let same_list = self.files == new.files
            && self.looping == new.looping
            && self.order == new.order
            && self.restart_on_activate == new.restart_on_activate;
        if !same_list {
            PlaylistChange::Other
        } else if self.cue != new.cue {
            PlaylistChange::Cue(new.cue)
        } else {
            PlaylistChange::Pause(new.paused)
        }
    }

    /// These settings with `files` added at the end, as many as the limit
    /// leaves room for; `None` when none fits or none was given.
    #[must_use]
    pub fn with_files_added(&self, files: impl IntoIterator<Item = String>) -> Option<Self> {
        let room = MAX_PLAYLIST_FILES.saturating_sub(self.files.len());
        let mut edited = self.clone();
        edited.files.extend(files.into_iter().take(room));
        (edited.files.len() > self.files.len()).then_some(edited)
    }

    /// These settings without the file at `index`; `None` when there is
    /// no such file.
    #[must_use]
    pub fn without_file(&self, index: usize) -> Option<Self> {
        (index < self.files.len()).then(|| {
            let mut edited = self.clone();
            edited.files.remove(index);
            edited
        })
    }

    /// These settings with the file at `index` moved one place earlier
    /// (`earlier`) or later; `None` when it cannot move that way.
    #[must_use]
    pub fn with_file_moved(&self, index: usize, earlier: bool) -> Option<Self> {
        let other = if earlier {
            index.checked_sub(1)?
        } else {
            index.checked_add(1)?
        };
        if index >= self.files.len() || other >= self.files.len() {
            return None;
        }
        let mut edited = self.clone();
        edited.files.swap(index, other);
        Some(edited)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(count: usize) -> MediaPlaylist {
        MediaPlaylist {
            files: (0..count).map(|i| format!("clip{i}.mp4")).collect(),
            ..MediaPlaylist::default()
        }
    }

    #[test]
    fn a_new_playlist_is_empty_loops_in_order_restarts_and_plays() {
        let playlist = MediaPlaylist::default();
        assert!(playlist.is_empty());
        assert!(playlist.looping);
        assert_eq!(playlist.order, PlaylistOrder::InOrder);
        assert!(playlist.restart_on_activate);
        assert!(!playlist.paused);
        assert_eq!(playlist.cue, PlaylistCue::default());
        assert_eq!(playlist.item_at(0), None);
        assert_eq!(playlist.next_cue(0), None);
        assert_eq!(playlist.previous_cue(0), None);
    }

    #[test]
    fn a_looping_list_plays_its_files_in_order_pass_after_pass() {
        let playlist = list(3);
        let played: Vec<_> = (0..7).map(|p| playlist.item_at(p)).collect();
        assert_eq!(
            played,
            [0, 1, 2, 0, 1, 2, 0].map(Some).to_vec(),
            "positions past the last file go on with the next pass"
        );
        assert_eq!(playlist.last_position(), None);
    }

    #[test]
    fn a_list_that_does_not_loop_stops_after_its_last_file() {
        let playlist = MediaPlaylist {
            looping: false,
            ..list(3)
        };
        assert_eq!(playlist.item_at(2), Some(2));
        assert_eq!(playlist.item_at(3), None);
        assert_eq!(playlist.last_position(), Some(2));
        assert_eq!(playlist.next_cue(2), None, "nothing after the last file");
        assert_eq!(playlist.next_cue(1).map(|cue| cue.position), Some(2));
        assert_eq!(playlist.previous_cue(0), None, "nothing before the first");
    }

    #[test]
    fn a_shuffled_pass_plays_every_file_once_in_the_order_of_its_seed() {
        let playlist = MediaPlaylist {
            order: PlaylistOrder::Shuffled { seed: 42 },
            ..list(8)
        };
        for pass in 0..4_u64 {
            let mut order: Vec<usize> = (0..8)
                .map(|i| playlist.item_at(pass * 8 + i).unwrap())
                .collect();
            order.sort_unstable();
            assert_eq!(order, (0..8).collect::<Vec<_>>(), "pass {pass}");
        }
        // The same seed plays the same order, wherever it is computed.
        let again = playlist.clone();
        assert!((0..32).all(|p| playlist.item_at(p) == again.item_at(p)));
        let other = MediaPlaylist {
            order: PlaylistOrder::Shuffled { seed: 7 },
            ..playlist.clone()
        };
        assert!(
            (0..32).any(|p| playlist.item_at(p) != other.item_at(p)),
            "another seed plays another order"
        );
        let in_order: Vec<_> = (0..8).map(|p| playlist.item_at(p).unwrap()).collect();
        assert_ne!(in_order, (0..8).collect::<Vec<_>>());
    }

    #[test]
    fn next_and_previous_cue_the_positions_around_the_one_playing() {
        let playlist = list(3);
        let next = playlist.next_cue(4).unwrap();
        assert_eq!(next.position, 5);
        assert_eq!(next.serial, 1);
        assert_eq!(playlist.previous_cue(4).unwrap().position, 3);
        assert_eq!(
            playlist.previous_cue(0).unwrap().position,
            2,
            "a looping list goes from its first file to its last"
        );
        // Asking for the position already cued is still a new cue.
        let cued = MediaPlaylist {
            cue: next,
            ..list(3)
        };
        let again = cued.previous_cue(6).unwrap();
        assert_eq!(again.position, next.position);
        assert_ne!(again, next);
        let wrapped = MediaPlaylist {
            cue: PlaylistCue {
                position: 0,
                serial: u32::MAX,
            },
            ..list(3)
        };
        assert_eq!(wrapped.next_cue(0).unwrap().serial, 0);
    }

    #[test]
    fn a_file_is_cued_at_its_place_in_the_pass_playing() {
        let playlist = list(4);
        assert_eq!(playlist.cue_item(5, 2).map(|cue| cue.position), Some(6));
        assert_eq!(playlist.cue_item(5, 0).map(|cue| cue.position), Some(4));
        assert_eq!(playlist.cue_item(5, 4), None);
        let shuffled = MediaPlaylist {
            order: PlaylistOrder::Shuffled { seed: 3 },
            ..list(4)
        };
        for item in 0..4 {
            let cue = shuffled.cue_item(9, item).unwrap();
            assert!((8..12).contains(&cue.position));
            assert_eq!(shuffled.item_at(cue.position), Some(item));
        }
        assert_eq!(MediaPlaylist::default().cue_item(0, 0), None);
    }

    #[test]
    fn a_change_is_a_pause_a_cue_or_anything_else() {
        let playlist = list(3);
        let paused = MediaPlaylist {
            paused: true,
            ..playlist.clone()
        };
        assert_eq!(playlist.change_to(&paused), PlaylistChange::Pause(true));
        let cue = playlist.next_cue(0).unwrap();
        let cued = MediaPlaylist {
            cue,
            ..paused.clone()
        };
        assert_eq!(playlist.change_to(&cued), PlaylistChange::Cue(cue));
        for other in [
            MediaPlaylist {
                looping: false,
                ..playlist.clone()
            },
            MediaPlaylist {
                order: PlaylistOrder::Shuffled { seed: 9 },
                ..playlist.clone()
            },
            MediaPlaylist {
                restart_on_activate: false,
                ..playlist.clone()
            },
            list(2),
        ] {
            assert_eq!(playlist.change_to(&other), PlaylistChange::Other);
        }
    }

    #[test]
    fn the_list_and_every_path_are_checked() {
        use crate::scene::check::{source_kind, SourceProblem};
        use crate::scene::SceneError;
        use crate::source::SourceKind;

        let check = |playlist: MediaPlaylist| source_kind(&SourceKind::MediaPlaylist(playlist));
        let refused = |problem| Err(SceneError::InvalidSource(problem));
        assert_eq!(check(MediaPlaylist::default()), Ok(()));
        assert_eq!(check(list(MAX_PLAYLIST_FILES)), Ok(()));
        assert_eq!(
            check(list(MAX_PLAYLIST_FILES + 1)),
            refused(SourceProblem::PlaylistCount)
        );
        let with = |file: String| MediaPlaylist {
            files: vec!["a.mp4".into(), file],
            ..MediaPlaylist::default()
        };
        assert_eq!(
            check(with(String::new())),
            refused(SourceProblem::PathEmpty)
        );
        assert_eq!(
            check(with("v".repeat(4097))),
            refused(SourceProblem::PathTooLong)
        );
        assert_eq!(
            check(with("a\u{7}b.mp4".into())),
            refused(SourceProblem::PathControlCharacter)
        );
    }

    #[test]
    fn files_are_added_removed_and_moved_within_the_limit() {
        let playlist = list(2);
        let added = playlist.with_files_added(["new.mp4".to_owned()]).unwrap();
        assert_eq!(added.files, ["clip0.mp4", "clip1.mp4", "new.mp4"]);
        assert_eq!(playlist.with_files_added(Vec::new()), None);
        let full = list(MAX_PLAYLIST_FILES);
        assert_eq!(full.with_files_added(["one.mp4".to_owned()]), None);
        let almost = list(MAX_PLAYLIST_FILES - 1);
        let filled = almost
            .with_files_added(["a.mp4".to_owned(), "b.mp4".to_owned()])
            .unwrap();
        assert_eq!(filled.len(), MAX_PLAYLIST_FILES);

        assert_eq!(
            added.without_file(0).unwrap().files,
            ["clip1.mp4", "new.mp4"]
        );
        assert_eq!(added.without_file(3), None);

        let moved = added.with_file_moved(2, true).unwrap();
        assert_eq!(moved.files, ["clip0.mp4", "new.mp4", "clip1.mp4"]);
        let back = moved.with_file_moved(1, false).unwrap();
        assert_eq!(back.files, added.files);
        assert_eq!(added.with_file_moved(0, true), None);
        assert_eq!(added.with_file_moved(2, false), None);
        assert_eq!(added.with_file_moved(5, true), None);
    }
}
