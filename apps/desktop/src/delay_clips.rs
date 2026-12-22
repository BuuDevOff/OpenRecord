//! What the viewers of a delayed stream did not see, saved as a clip in
//! the recordings folder when the user asks (TASK.md 17.5c, 17.5e;
//! ADR-0300): what a skip jumped over, or what was left when the stream
//! stopped.
//!
//! The delay's scheduler hands each span over and goes on; a thread of its
//! own ([`CLIP_THREAD`]) writes it with the checks, the emergency reserve
//! and the recovery journal of a replay save
//! ([`ReplaySaver::save_delayed`]). The exit waits for it as for a replay
//! ([`crate::saves`]), and the window says how it ended.

use std::sync::Arc;

use openrecord_application::services::live::delay::clip::{ClipSaver, ClipSpan};
use tracing::warn;

use crate::recording::ReplaySaver;
use crate::saves::SavesInFlight;

/// Name of a save's thread.
pub const CLIP_THREAD: &str = "openrecord-delay-clip";

/// Told whether a clip was saved.
type Told = Box<dyn Fn(bool) + Send + Sync>;

/// Saves the spans of a delayed stream; see the module documentation.
pub struct DelayClips {
    saver: Arc<ReplaySaver>,
    in_flight: Arc<SavesInFlight>,
    told: Arc<Told>,
}

impl std::fmt::Debug for DelayClips {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DelayClips").finish_non_exhaustive()
    }
}

impl DelayClips {
    /// Clips written by `saver`, counted in `in_flight` while they are, each
    /// end said to `told`.
    #[must_use]
    pub fn new(saver: Arc<ReplaySaver>, in_flight: Arc<SavesInFlight>, told: Told) -> Self {
        Self {
            saver,
            in_flight,
            told: Arc::new(told),
        }
    }
}

impl ClipSaver for DelayClips {
    fn save(&self, clip: ClipSpan) {
        let (saver, told) = (Arc::clone(&self.saver), Arc::clone(&self.told));
        let held = self.in_flight.hold();
        let spawned = std::thread::Builder::new()
            .name(CLIP_THREAD.to_owned())
            .spawn(move || {
                let written = clip
                    .clip()
                    .map_err(|error| error.to_string())
                    .and_then(|clip| saver.save_delayed(clip).map_err(|error| error.to_string()));
                if let Err(reason) = &written {
                    // Never a path: the sentences hold none.
                    warn!(%reason, "the delayed content was not saved");
                }
                told(written.is_ok());
                drop(held);
            });
        if let Err(error) = spawned {
            warn!(%error, "no thread to save the delayed content");
            (self.told)(false);
        }
    }
}

#[cfg(test)]
#[path = "delay_clips_tests.rs"]
mod tests;
