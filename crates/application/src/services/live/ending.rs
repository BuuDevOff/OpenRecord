//! A delayed stream that stops with content its viewers did not see yet
//! (TASK.md 17.5e, ADR-0300): it plays out first and ends on its own, or
//! what is left is saved and it ends now; one channel or the whole stream.

use std::sync::Arc;
use std::thread;

use openrecord_domain::ids::DestinationId;
use tracing::{info, warn};

use super::{lock, LiveService, State};
use crate::ports::instant_delay::DelayedStop;
use crate::ports::live::{GoLive, LiveError};
use crate::services::program_output::OutputError;
use crate::services::streaming::RetryError;

/// The thread that ends a stream, or closes a channel, that played out.
const PLAYED_OUT_THREAD: &str = "openrecord-live-played-out";

impl LiveService {
    /// Do `stop` on the running stream, or on `destination` alone.
    pub(super) fn stop_with_content(
        &self,
        stop: DelayedStop,
        destination: Option<DestinationId>,
    ) -> Result<(), LiveError> {
        if !matches!(*self.lock(), State::Live { .. }) {
            return Err(LiveError::NotLive);
        }
        let delayed = self
            .delay
            .as_ref()
            .is_some_and(|instant| instant.stop_lanes(stop, destination));
        match (stop, destination) {
            // Nothing waits to be played: as a plain stop.
            (_, None) if !delayed => self.stop(),
            (_, Some(destination)) if !delayed => self.stop_destination(destination),
            // The scheduler hands the clip over before it ends.
            (DelayedStop::SaveRemaining, None) => self.stop(),
            // Its output ends at the scheduler's next step, and
            // `end_played_out` closes the channel.
            (_, Some(_)) => Ok(()),
            (DelayedStop::Finish, None) => {
                info!("the stream plays out what it holds, then stops");
                self.stop_canvases();
                let live = self
                    .delay
                    .as_ref()
                    .map(|instant| instant.live_destinations())
                    .unwrap_or_default();
                for destination in live {
                    // The others go on whatever one channel answers.
                    if let Err(error) = self.stop_destination(destination) {
                        warn!(%error, "a channel that streams live could not be stopped");
                    }
                }
                Ok(())
            }
        }
    }

    /// Close the channels whose delayed content played out, on a thread of
    /// its own, since each sends what is queued first; the whole stream
    /// when it was to finish and nothing plays any more (`state` reads
    /// `Stopping` until it is done). When no thread can start, the next
    /// status tries again.
    pub(super) fn end_played_out(&self, state: &mut State) {
        if !matches!(state, State::Live { .. }) {
            return;
        }
        let Some(instant) = &self.delay else {
            return;
        };
        let Some(played) = instant.played_out() else {
            return;
        };
        let outputs = Arc::clone(&self.outputs);
        let canvases = self.canvases.clone();
        let delay = Arc::clone(instant);
        let shared = Arc::clone(&self.state);
        let ended = played.clone();
        let spawned =
            thread::Builder::new()
                .name(PLAYED_OUT_THREAD.to_owned())
                .spawn(move || {
                    if ended.whole {
                        match outputs.stop_stream() {
                            Ok(_) | Err(OutputError::NotStreaming) => {}
                            Err(error) => warn!(%error, "the stream did not stop cleanly"),
                        }
                        if let Some(canvases) = &canvases {
                            canvases.stop();
                        }
                        delay.end();
                        info!("the delayed stream played out and ended");
                        *lock(&shared) = State::Idle { problem: None };
                        return;
                    }
                    for destination in ended.destinations {
                        match outputs.stop_stream_destination(destination) {
                            Ok(())
                            | Err(
                                OutputError::NotStreaming | OutputError::Retry(RetryError::Ended),
                            ) => {}
                            Err(error) => warn!(%error, "a channel that played out did not close"),
                        }
                    }
                });
        match spawned {
            Ok(_) => {
                instant.closed(&played.destinations);
                if played.whole {
                    *state = State::Stopping;
                }
            }
            Err(error) => warn!(%error, "no thread to close what played out"),
        }
    }
}
