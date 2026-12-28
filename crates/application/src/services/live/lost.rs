//! A stream whose pipeline ended on its own is ended, as the recorder
//! ends such a recording: nobody watches a picture that no longer comes,
//! and the control must not say it is live. So is a stream whose every
//! channel failed for good and stayed so: it encodes for nobody.

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use tracing::{error, warn};

use super::{lock, LiveService, State};
use crate::ports::streaming::{LinkStatus, StreamStatusPort};
use crate::services::program_output::{OutputError, StreamLife};

/// The thread that ends such a stream.
const END_THREAD: &str = "openrecord-live-end";

/// Why the stream ended on its own.
pub const STREAM_LOST: &str = "The stream stopped because the capture or the encoder failed.";

/// Why the stream ended after every channel failed.
pub const EVERY_CHANNEL_FAILED: &str = "The stream ended because every channel had failed.";

/// How long every channel may read failed before the stream ends: long
/// enough to read why and connect one again, which a new stream would
/// make the user set up from the start.
pub const ALL_FAILED_GRACE: Duration = Duration::from_secs(60);

impl LiveService {
    /// End the stream, once every channel of every canvas has read failed
    /// for the grace time. The reconnections are over by then: a channel
    /// reads failed only when no attempt is left or none can help. One
    /// channel in any other state, stopped by the user included, starts
    /// the time again.
    pub(super) fn end_unheard(&self, state: &mut State) {
        let State::Live {
            all_failed_since, ..
        } = state
        else {
            return;
        };
        let mut channels = self.streaming.statuses();
        if let Some(canvases) = &self.canvases {
            channels.extend(canvases.statuses());
        }
        let all_failed = !channels.is_empty()
            && channels
                .iter()
                .all(|channel| matches!(channel.status, LinkStatus::Failed { .. }));
        if !all_failed {
            *all_failed_since = None;
            return;
        }
        let since = *all_failed_since.get_or_insert_with(Instant::now);
        if since.elapsed() < self.all_failed_grace {
            return;
        }
        warn!(
            channels = channels.len(),
            "every channel failed: the stream ends"
        );
        match self.end_whole(EVERY_CHANNEL_FAILED) {
            Ok(()) => *state = State::Stopping,
            Err(error) => warn!(%error, "no thread to end the stream nobody receives"),
        }
    }

    /// End every canvas's stream on a thread of its own, since it waits
    /// for the channels, then read ready with `problem`.
    fn end_whole(&self, problem: &'static str) -> std::io::Result<()> {
        let outputs = Arc::clone(&self.outputs);
        let canvases = self.canvases.clone();
        let delay = self.delay.clone();
        let shared = Arc::clone(&self.state);
        thread::Builder::new()
            .name(END_THREAD.to_owned())
            .spawn(move || {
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
                    problem: Some(problem.to_owned()),
                };
            })
            .map(drop)
    }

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
        error!(whole, "a pipeline ended on its own under the stream");
        if whole {
            match self.end_whole(STREAM_LOST) {
                Ok(()) => *state = State::Stopping,
                Err(error) => warn!(%error, "no thread to end the stream that was lost"),
            }
            return;
        }
        let outputs = Arc::clone(&self.outputs);
        let canvases = self.canvases.clone();
        let spawned = thread::Builder::new()
            .name(END_THREAD.to_owned())
            .spawn(move || {
                if outputs.stream_life() == StreamLife::Ended {
                    if let Err(error) = outputs.fail_stream() {
                        warn!(%error, "the program's stream did not stop cleanly");
                    }
                }
                if let Some(canvases) = &canvases {
                    canvases.fail_ended();
                }
            });
        if let Err(error) = spawned {
            warn!(%error, "no thread to end the canvas streams that were lost");
        }
    }
}
