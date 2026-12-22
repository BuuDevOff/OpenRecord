//! What each media playlist plays (ADR-0274).
//!
//! The inputs that play a playlist, in the preview and on the program
//! canvas, write here which position of its play order shows; the views
//! read it to name the file playing and to cue Next and Previous from
//! it. It is what plays now, never saved: an entry goes when no input
//! plays the playlist.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use openrecord_domain::ids::SourceId;

/// The file a playlist shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NowPlaying {
    /// The position of the play order it plays.
    pub position: u64,
    /// The index of its file in the playlist's list.
    pub item: usize,
}

/// What the playlists play, by source.
#[derive(Debug, Default)]
pub struct PlaylistBoard {
    playing: Mutex<HashMap<SourceId, NowPlaying>>,
}

impl PlaylistBoard {
    /// What `source` plays, if an input plays it.
    pub fn now_playing(&self, source: SourceId) -> Option<NowPlaying> {
        self.lock().get(&source).copied()
    }

    /// `source` plays `playing` now, or nothing. Written by the inputs
    /// that play it.
    pub fn set(&self, source: SourceId, playing: Option<NowPlaying>) {
        let mut board = self.lock();
        match playing {
            Some(playing) => board.insert(source, playing),
            None => board.remove(&source),
        };
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<SourceId, NowPlaying>> {
        self.playing.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_board_keeps_what_plays_until_nothing_does() {
        let board = PlaylistBoard::default();
        let source = SourceId::from_raw(3);
        assert_eq!(board.now_playing(source), None);
        let playing = NowPlaying {
            position: 4,
            item: 1,
        };
        board.set(source, Some(playing));
        assert_eq!(board.now_playing(source), Some(playing));
        assert_eq!(board.now_playing(SourceId::from_raw(4)), None);
        board.set(source, None);
        assert_eq!(board.now_playing(source), None);
    }
}
