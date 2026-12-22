//! What each media playlist plays (ADR-0274).
//!
//! The inputs that play a playlist, in the preview and on the program
//! canvas, write here which position of its play order shows; the views
//! read it to name the file playing and to cue Next and Previous from
//! it. It is what plays now, never saved: an entry goes when no input
//! plays the playlist.
//!
//! Each set of inputs writes with a pen of its own
//! ([`PlaylistBoard::pen`]), so one that stops playing a playlist leaves
//! what another writes; the views read the entry of the oldest pen, so
//! the line they show does not jump between the preview and a program
//! canvas that started later.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use openrecord_domain::ids::SourceId;

/// The file a playlist shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NowPlaying {
    /// The position of the play order it plays.
    pub position: u64,
    /// The index of its file in the playlist's list.
    pub item: usize,
}

/// What each writer says each playlist plays, by source then by writer.
type Entries = HashMap<SourceId, BTreeMap<u64, NowPlaying>>;

/// What the playlists play, by source.
#[derive(Debug, Default)]
pub struct PlaylistBoard {
    playing: Mutex<Entries>,
    /// The last pen handed out; 0 is [`PlaylistBoard::set`]'s own.
    pens: AtomicU64,
}

/// One writer of a [`PlaylistBoard`]: the inputs of the preview, or of a
/// program canvas.
#[derive(Debug, Clone)]
pub struct PlaylistPen {
    board: Arc<PlaylistBoard>,
    writer: u64,
}

impl PlaylistPen {
    /// `source` plays `playing` now, or nothing, for this writer.
    pub fn set(&self, source: SourceId, playing: Option<NowPlaying>) {
        self.board.write(self.writer, source, playing);
    }
}

impl PlaylistBoard {
    /// A new writer of `board`.
    #[must_use]
    pub fn pen(board: Arc<Self>) -> PlaylistPen {
        let writer = board.pens.fetch_add(1, Ordering::Relaxed) + 1;
        PlaylistPen { board, writer }
    }

    /// What `source` plays, as the oldest writer that plays it says.
    pub fn now_playing(&self, source: SourceId) -> Option<NowPlaying> {
        self.lock()
            .get(&source)
            .and_then(|writers| writers.values().next().copied())
    }

    /// `source` plays `playing` now, or nothing, as written outside any
    /// pen; this entry is read before every pen's.
    pub fn set(&self, source: SourceId, playing: Option<NowPlaying>) {
        self.write(0, source, playing);
    }

    fn write(&self, writer: u64, source: SourceId, playing: Option<NowPlaying>) {
        let mut board = self.lock();
        match playing {
            Some(playing) => {
                board.entry(source).or_default().insert(writer, playing);
            }
            None => {
                if let Some(writers) = board.get_mut(&source) {
                    writers.remove(&writer);
                    if writers.is_empty() {
                        board.remove(&source);
                    }
                }
            }
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Entries> {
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

    #[test]
    fn one_writer_stopping_leaves_the_other_and_the_oldest_is_read() {
        let board = Arc::new(PlaylistBoard::default());
        let preview = PlaylistBoard::pen(Arc::clone(&board));
        let program = PlaylistBoard::pen(Arc::clone(&board));
        let source = SourceId::from_raw(3);
        let at = |position| NowPlaying { position, item: 0 };
        program.set(source, Some(at(1)));
        assert_eq!(board.now_playing(source), Some(at(1)));
        preview.set(source, Some(at(7)));
        program.set(source, Some(at(2)));
        assert_eq!(board.now_playing(source), Some(at(7)), "the oldest pen");
        preview.set(source, None);
        assert_eq!(board.now_playing(source), Some(at(2)), "the other stays");
        program.set(source, None);
        assert_eq!(board.now_playing(source), None);
    }
}
