//! What the computer plays, in whichever program: a song, a video
//! (ADR-0460).
//!
//! It tells what somebody listens to. It is watched only while a plugin
//! that was allowed to know runs, it is never kept, and it is never written
//! to a log: [`NowPlaying`] prints the length of its texts alone.

use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use thiserror::Error;

/// The largest picture of an album, in bytes; a larger one is left out.
pub const MAX_ART_BYTES: usize = 4 * 1024 * 1024;

/// The longest text kept of what plays, in characters.
pub const MAX_PLAYING_CHARS: usize = 512;

/// How far a position may be from where it was expected before it counts as
/// a jump.
const JUMP: Duration = Duration::from_millis(1_500);

/// What the computer plays.
#[derive(Clone, PartialEq, Eq)]
pub struct NowPlaying {
    /// The player's name; empty when it is not known, as the three below.
    pub player: String,
    /// The title.
    pub title: String,
    /// The artist.
    pub artist: String,
    /// The album.
    pub album: String,
    /// Whether it plays, rather than being paused.
    pub playing: bool,
    /// Where it was at `at`.
    pub position: Duration,
    /// How long it is; zero when it is not known.
    pub length: Duration,
    /// When `position` was true.
    pub at: Instant,
    /// The picture of the album, PNG or JPEG.
    pub art: Option<Arc<[u8]>>,
}

impl fmt::Debug for NowPlaying {
    /// No text of it: a log would tell what somebody listens to.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NowPlaying")
            .field("player", &self.player.len())
            .field("title", &self.title.len())
            .field("artist", &self.artist.len())
            .field("album", &self.album.len())
            .field("playing", &self.playing)
            .field("art", &self.art.as_ref().map(|art| art.len()))
            .finish_non_exhaustive()
    }
}

impl NowPlaying {
    /// Whether this is still what `before` told: the same piece in the same
    /// state, where the time since would have it.
    #[must_use]
    pub fn goes_on_from(&self, before: &Self) -> bool {
        let same = self.is_same_piece(before)
            && self.playing == before.playing
            && self.length == before.length
            && self.art == before.art;
        let since = self.at.saturating_duration_since(before.at);
        let expected = before.position
            + if before.playing {
                since
            } else {
                Duration::ZERO
            };
        same && self.position.abs_diff(expected) < JUMP
    }

    /// Whether this is the piece `other` is, whatever its state.
    #[must_use]
    pub fn is_same_piece(&self, other: &Self) -> bool {
        (&self.player, &self.title, &self.artist, &self.album)
            == (&other.player, &other.title, &other.artist, &other.album)
    }
}

/// `text` as [`NowPlaying`] keeps it: one line of at most
/// [`MAX_PLAYING_CHARS`] characters.
#[must_use]
pub fn playing_text(text: &str) -> String {
    let line = text.chars();
    let line: String = line.map(|c| if c.is_control() { ' ' } else { c }).collect();
    line.trim().chars().take(MAX_PLAYING_CHARS).collect()
}

/// `bytes` as the picture of an album, when they are a PNG or a JPEG that is
/// not too large.
#[must_use]
pub fn album_art(bytes: Vec<u8>) -> Option<Arc<[u8]>> {
    let kind = bytes.starts_with(b"\x89PNG\r\n\x1a\n") || bytes.starts_with(b"\xff\xd8\xff");
    (kind && bytes.len() <= MAX_ART_BYTES).then(|| bytes.into())
}

/// Why what plays cannot be known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum MediaSessionError {
    /// This system has no interface that tells it.
    #[error("this system does not tell what other programs play")]
    Unavailable,
    /// The system failed.
    #[error("what the computer plays could not be watched")]
    Failed,
}

/// Is given what plays each time it changes, and `None` when nothing does.
/// Called on a thread of the watch; returns at once.
pub type Tell = Box<dyn Fn(Option<NowPlaying>) + Send + Sync>;

/// A watch. Dropping it ends it at once; a word on its way may still come.
pub struct MediaWatch {
    _held: Box<dyn Send>,
}

impl MediaWatch {
    /// A watch that ends when `held` is dropped.
    #[must_use]
    pub fn new(held: impl Send + 'static) -> Self {
        Self {
            _held: Box::new(held),
        }
    }
}

impl fmt::Debug for MediaWatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MediaWatch")
    }
}

/// Knows what the programs of the computer play.
pub trait MediaSessions: Send + Sync + fmt::Debug {
    /// Hand what plays to `tell`, now and at each change, until the watch is
    /// dropped. Of several programs, the one that plays. Returns at once.
    ///
    /// # Errors
    ///
    /// [`MediaSessionError`] when this system cannot tell.
    fn watch(&self, tell: Tell) -> Result<MediaWatch, MediaSessionError>;
}

/// Nobody tells what plays: a system, or a test, without it.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoMediaSessions;

impl MediaSessions for NoMediaSessions {
    fn watch(&self, _tell: Tell) -> Result<MediaWatch, MediaSessionError> {
        Err(MediaSessionError::Unavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song() -> NowPlaying {
        NowPlaying {
            player: "Player".into(),
            title: "Secret title".into(),
            artist: "Artist".into(),
            album: String::new(),
            playing: true,
            position: Duration::from_secs(10),
            length: Duration::from_secs(200),
            at: Instant::now(),
            art: None,
        }
    }

    #[test]
    fn time_going_by_is_no_change_and_a_jump_is() {
        let before = song();
        let later = |position: u64, playing| NowPlaying {
            position: Duration::from_secs(position),
            at: before.at + Duration::from_secs(5),
            playing,
            ..before.clone()
        };
        assert!(later(15, true).goes_on_from(&before));
        assert!(later(16, true).goes_on_from(&before), "within the margin");
        assert!(!later(40, true).goes_on_from(&before));
        assert!(!later(10, true).goes_on_from(&before));
        assert!(!later(15, false).goes_on_from(&before), "paused");
        let paused = NowPlaying {
            playing: false,
            ..before.clone()
        };
        assert!(later(10, false).goes_on_from(&paused));
        let other = NowPlaying {
            title: "Another".into(),
            ..later(15, true)
        };
        assert!(!other.goes_on_from(&before) && !other.is_same_piece(&before));
        let art = NowPlaying {
            art: Some(vec![1].into()),
            ..later(15, true)
        };
        assert!(!art.goes_on_from(&before) && art.is_same_piece(&before));
    }

    #[test]
    fn what_plays_is_not_in_what_is_printed() {
        let printed = format!("{:?}", song());
        assert!(!printed.contains("Secret") && !printed.contains("Artist"));
        assert!(printed.contains("title: 12"), "{printed}");
    }

    #[test]
    fn texts_are_one_bounded_line_and_art_is_a_picture() {
        assert_eq!(playing_text(" a\nb\u{0} "), "a b");
        assert_eq!(playing_text(&"é".repeat(600)).chars().count(), 512);
        assert!(album_art(b"\xff\xd8\xff\xe0jpeg".to_vec()).is_some());
        assert!(album_art(b"GIF89a".to_vec()).is_none());
        let mut large = b"\x89PNG\r\n\x1a\n".to_vec();
        large.resize(MAX_ART_BYTES, 0);
        assert!(album_art(large.clone()).is_some());
        large.push(0);
        assert!(album_art(large).is_none());
    }
}
