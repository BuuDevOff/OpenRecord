//! What the videos and playlists of the inputs play, told to the engine
//! that plays their sound (ADR-0333).
//!
//! The helper thread of a video or of a playlist knows which file each
//! picture comes from and at which playing time that file started: it
//! writes one *pass* for each file it plays and for each loop
//! ([`Passes`]). The input knows when its playing time was 0 on the
//! clock, and whether it is paused. Together they are the
//! [`SoundCue`]s of the source, which [`Sounds`] writes on the scenes'
//! [`SoundBoard`] whenever they change, with the clock the pictures are
//! chosen by. Pause, seek, loop, Next and Previous need nothing of their
//! own: they move the passes or the clock's origin, and the sound with
//! them.
//!
//! A file that says its length has the pass after it announced from its
//! start ([`Passes::expect`]), so the engine opens and reads the next file
//! ahead, and a loop has no gap.
//!
//! [`SoundBoard`]: crate::services::scene::sounds::SoundBoard

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use openrecord_domain::ids::SourceId;

use crate::ports::audio_engine::SoundCue;
use crate::services::scene::sounds::SoundPen;

/// Passes kept: the one playing, and the ones the helper read ahead, which
/// its queue of pictures bounds.
const KEPT: usize = 8;

/// Grows with every change of any passes, so two of them never have the
/// same version.
static VERSION: AtomicU64 = AtomicU64::new(1);

/// One file played once.
#[derive(Clone, PartialEq, Eq)]
struct Pass {
    /// The file. Never logged.
    path: String,
    /// The playing time its start stands at.
    start_ns: u64,
    /// The playing time it plays from: later than its start for a video
    /// that goes on from where it was.
    from_ns: u64,
}

#[derive(Default)]
struct State {
    passes: Vec<Pass>,
    /// The pass that should follow the last one.
    expected: Option<Pass>,
    version: u64,
}

/// The files a helper plays, in playing time. Shared by one helper and its
/// input.
#[derive(Clone, Default)]
pub(super) struct Passes(Arc<Mutex<State>>);

impl Passes {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self, change: impl FnOnce(&mut State)) {
        let mut state = self.state();
        change(&mut state);
        state.version = VERSION.fetch_add(1, Ordering::Relaxed);
    }

    /// The file at `path` plays from playing time `from_ns` on, its start
    /// at `start_ns`.
    pub(super) fn begin(&self, path: &str, start_ns: u64, from_ns: u64) {
        let path = path.to_owned();
        self.change(|state| {
            state.expected = None;
            let kept = state.passes.len().saturating_sub(KEPT - 1);
            state.passes.drain(..kept);
            state.passes.push(Pass {
                path,
                start_ns,
                from_ns,
            });
        });
    }

    /// The file at `path` should play next, from playing time `start_ns`.
    pub(super) fn expect(&self, path: &str, start_ns: u64) {
        let path = path.to_owned();
        self.change(|state| {
            state.expected = Some(Pass {
                path,
                start_ns,
                from_ns: start_ns,
            });
        });
    }

    /// Nothing follows the last pass after all.
    pub(super) fn expect_nothing(&self) {
        if self.state().expected.is_some() {
            self.change(|state| state.expected = None);
        }
    }

    /// Nothing plays from playing time `end_ns` on: the passes read ahead
    /// are not heard.
    pub(super) fn end_at(&self, end_ns: u64) {
        self.change(|state| {
            state.passes.retain(|pass| pass.start_ns < end_ns);
            state.expected = None;
        });
    }

    /// Nothing plays: the file could not be read.
    pub(super) fn clear(&self) {
        self.change(|state| {
            state.passes.clear();
            state.expected = None;
        });
    }

    /// Whether no file played yet.
    pub(super) fn is_empty(&self) -> bool {
        self.state().passes.is_empty()
    }

    /// The cues of the passes when playing time 0 is `origin_ns` on the
    /// clock.
    fn cues(&self, origin_ns: i128) -> Vec<SoundCue> {
        let at = |played_ns: u64| {
            let at = origin_ns + i128::from(played_ns);
            i64::try_from(at).unwrap_or(if at < 0 { i64::MIN } else { i64::MAX })
        };
        let state = self.state();
        state
            .passes
            .iter()
            .chain(&state.expected)
            .map(|pass| SoundCue {
                path: pass.path.clone(),
                origin_ns: at(pass.start_ns),
                from_ns: at(pass.from_ns),
            })
            .collect()
    }
}

/// What an input plays now.
#[derive(Clone, Copy)]
pub(super) struct Playing<'a> {
    pub(super) passes: &'a Passes,
    /// Clock time at which the playing time was 0; `None` while paused.
    pub(super) origin_ns: Option<i128>,
}

/// What was last told of a source.
struct Told {
    version: u64,
    origin_ns: Option<i128>,
    /// The round of [`Sounds::tell`] it was last playing in.
    round: u64,
}

/// Writes what the inputs play on the sound board.
pub(super) struct Sounds {
    pen: SoundPen,
    told: HashMap<SourceId, Told>,
    round: u64,
}

impl Sounds {
    pub(super) fn new(pen: SoundPen) -> Self {
        Self {
            pen,
            told: HashMap::new(),
            round: 0,
        }
    }

    /// Exactly `playing` plays now. Cheap when nothing changed: it is
    /// called for every picture drawn.
    pub(super) fn tell<'a>(&mut self, playing: impl Iterator<Item = (SourceId, Playing<'a>)>) {
        self.round += 1;
        let round = self.round;
        for (source, Playing { passes, origin_ns }) in playing {
            let version = passes.state().version;
            if let Some(told) = self.told.get_mut(&source) {
                told.round = round;
                if (told.version, told.origin_ns) == (version, origin_ns) {
                    continue;
                }
            }
            let cues = origin_ns.map_or_else(Vec::new, |origin| passes.cues(origin));
            self.pen.play(source, cues);
            let told = Told {
                version,
                origin_ns,
                round,
            };
            self.told.insert(source, told);
        }
        let pen = &self.pen;
        self.told.retain(|source, told| {
            let plays = told.round == round;
            if !plays {
                pen.stop(*source);
            }
            plays
        });
    }
}

#[cfg(test)]
#[path = "sounds_tests.rs"]
mod tests;
