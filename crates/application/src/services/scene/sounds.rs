//! What the videos and playlists of the scenes play, for their sound
//! (ADR-0304).
//!
//! The inputs that show a video, in the previews, on the virtual camera's
//! canvas and on the program canvas, each play it from the moment they
//! opened it. One of them is heard: the engine follows the
//! [`SoundTimeline`] of the source, which this board fills from the
//! writer that matters most ([`SoundRank`]), so a recording or a stream
//! has the sound of the picture it shows.
//!
//! It is what plays now, never saved. The times are the media clock's:
//! an input on another clock must not write here.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use openrecord_domain::ids::SourceId;

use crate::ports::audio_engine::{SoundCue, SoundTimeline};

/// How much what a writer shows matters: the highest is heard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SoundRank {
    /// The preview of the Mobile canvas: of a source both canvases show, the
    /// PC one's picture is heard (ADR-0419).
    MobilePreview,
    /// The preview of the scene being arranged.
    Preview,
    /// The view of the Mobile canvas's Program, in studio mode.
    MobileProgramView,
    /// The view of the Program beside it, in studio mode.
    ProgramView,
    /// The virtual camera's picture.
    Camera,
    /// A source, a group or a scene recorded alone (ADR-0465): the sound of
    /// the main recording and of the stream comes first.
    Alone,
    /// The canvas recorded or streamed.
    Program,
}

/// A writer, by what is heard first: the highest rank, then the oldest.
type Writer = (Reverse<SoundRank>, u64);

#[derive(Default)]
struct Entry {
    timeline: Arc<SoundTimeline>,
    writers: BTreeMap<Writer, Vec<SoundCue>>,
}

impl Entry {
    fn publish(&self) {
        let heard = self.writers.values().next().cloned().unwrap_or_default();
        self.timeline.show(!self.writers.is_empty());
        self.timeline.set(heard);
    }
}

/// What the sources of the scenes play, by source.
#[derive(Default)]
pub struct SoundBoard {
    entries: Mutex<HashMap<SourceId, Entry>>,
    /// The last writer's number.
    pens: AtomicU64,
}

impl fmt::Debug for SoundBoard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SoundBoard")
            .field("sources", &self.lock().len())
            .finish()
    }
}

/// One writer of a [`SoundBoard`]: the inputs of a preview or of a
/// canvas. What it wrote goes with it.
#[derive(Debug)]
pub struct SoundPen {
    board: Arc<SoundBoard>,
    writer: Writer,
}

impl SoundPen {
    /// `source` plays `cues` for this writer: none while it is paused.
    pub fn play(&self, source: SourceId, cues: Vec<SoundCue>) {
        let mut entries = self.board.lock();
        let entry = entries.entry(source).or_default();
        if entry.writers.get(&self.writer) != Some(&cues) {
            entry.writers.insert(self.writer, cues);
            entry.publish();
        }
    }

    /// This writer no longer shows `source`.
    pub fn stop(&self, source: SourceId) {
        if let Some(entry) = self.board.lock().get_mut(&source) {
            if entry.writers.remove(&self.writer).is_some() {
                entry.publish();
            }
        }
    }
}

impl Drop for SoundPen {
    fn drop(&mut self) {
        for entry in self.board.lock().values_mut() {
            if entry.writers.remove(&self.writer).is_some() {
                entry.publish();
            }
        }
    }
}

impl SoundBoard {
    /// A new writer of `board`, of rank `rank`.
    #[must_use]
    pub fn pen(board: Arc<Self>, rank: SoundRank) -> SoundPen {
        let number = board.pens.fetch_add(1, Ordering::Relaxed);
        SoundPen {
            board,
            writer: (Reverse(rank), number),
        }
    }

    /// What `source` plays as it is heard, the same one for as long as the
    /// board lives.
    #[must_use]
    pub fn timeline(&self, source: SourceId) -> Arc<SoundTimeline> {
        Arc::clone(&self.lock().entry(source).or_default().timeline)
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<SourceId, Entry>> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_view_of_the_pc_canvas_is_heard_rather_than_the_mobile_one_beside_it() {
        use SoundRank::{Camera, MobilePreview, MobileProgramView, Preview, Program, ProgramView};

        let mut ranks = [
            Program,
            MobileProgramView,
            Preview,
            Camera,
            MobilePreview,
            ProgramView,
        ];
        ranks.sort_unstable();
        let lowest_first = [
            MobilePreview,
            Preview,
            MobileProgramView,
            ProgramView,
            Camera,
            Program,
        ];
        assert_eq!(ranks, lowest_first);
    }

    fn cue(at: i64) -> Vec<SoundCue> {
        vec![SoundCue {
            path: "clip.mp4".to_owned(),
            origin_ns: at,
            from_ns: at,
        }]
    }

    #[test]
    fn what_is_recorded_is_heard_rather_than_what_is_previewed() {
        let board = Arc::new(SoundBoard::default());
        let source = SourceId::from_raw(3);
        let timeline = board.timeline(source);
        let pen = |rank| SoundBoard::pen(Arc::clone(&board), rank);
        let preview = pen(SoundRank::Preview);
        preview.play(source, cue(1));
        assert_eq!(timeline.cues()[0].origin_ns, 1);
        let (first, second) = (pen(SoundRank::Program), pen(SoundRank::Program));
        second.play(source, cue(3));
        first.play(source, cue(2));
        assert_eq!(timeline.cues()[0].origin_ns, 2, "the oldest of a rank");
        pen(SoundRank::ProgramView).play(source, cue(9));
        assert_eq!(timeline.cues()[0].origin_ns, 2);
        // Paused in the recording: not heard from the preview instead.
        first.play(source, Vec::new());
        assert!(timeline.cues().is_empty());
        assert!(timeline.is_shown(), "paused, not gone");
        first.stop(source);
        assert_eq!(timeline.cues()[0].origin_ns, 3);
        drop(second);
        assert_eq!(timeline.cues()[0].origin_ns, 1);
        preview.stop(source);
        assert!(timeline.cues().is_empty());
        assert!(!timeline.is_shown());
        assert!(Arc::ptr_eq(&timeline, &board.timeline(source)));
    }
}
