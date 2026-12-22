//! A stream whose pipeline ended on its own is ended, as the recorder
//! ends such a recording: nobody watches a picture that no longer comes,
//! and the control must not say it is live.

use std::sync::Arc;
use std::thread;

use tracing::warn;

use super::{lock, LiveService, State};
use crate::services::program_output::{OutputError, StreamLife};

/// The thread that ends such a stream.
const END_THREAD: &str = "openrecord-live-end";

/// Why the stream ended on its own.
pub const STREAM_LOST: &str = "The stream stopped because the capture or the encoder failed.";

impl LiveService {
    /// End what no longer streams because its pipeline ended, on a thread
    /// of its own, since it waits for the channels: everything when no
    /// pipeline of the stream runs any more (`state` reads `Stopping`
    /// until it is done), the channels of the ended ones otherwise. When
    /// no thread can start, the next status tries again.
    pub(super) fn end_lost(&self, state: &mut State) {
        if !matches!(state, State::Live { .. }) {
            return;
        }
        let mut lives = vec![self.outputs.stream_life()];
        if let Some(canvases) = &self.canvases {
            lives.extend(canvases.lives());
        }
        if !lives.contains(&StreamLife::Ended) {
            return;
        }
        let whole = !lives.contains(&StreamLife::Running);
        warn!(whole, "a pipeline ended on its own under the stream");
        let outputs = Arc::clone(&self.outputs);
        let canvases = self.canvases.clone();
        let delay = self.delay.clone();
        let shared = Arc::clone(&self.state);
        let spawned = thread::Builder::new()
            .name(END_THREAD.to_owned())
            .spawn(move || {
                if whole {
                    match outputs.stop_stream() {
                        Ok(_) | Err(OutputError::NotStreaming) => {}
                        Err(error) => warn!(%error, "the stream did not stop cleanly"),
                    }
                    if let Some(canvases) = &canvases {
                        canvases.stop();
                    }
                    if let Some(delay) = &delay {
                        delay.end();
                    }
                    *lock(&shared) = State::Idle {
                        problem: Some(STREAM_LOST.to_owned()),
                    };
                    return;
                }
                if outputs.stream_life() == StreamLife::Ended {
                    if let Err(error) = outputs.fail_stream() {
                        warn!(%error, "the program's stream did not stop cleanly");
                    }
                }
                if let Some(canvases) = &canvases {
                    canvases.fail_ended();
                }
            });
        match spawned {
            Ok(_) if whole => *state = State::Stopping,
            Ok(_) => {}
            Err(error) => warn!(%error, "no thread to end the stream that was lost"),
        }
    }
}
