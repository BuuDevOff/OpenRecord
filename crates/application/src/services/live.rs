//! The Go Live use case (ADR-0072).
//!
//! [`LiveService`] goes live on every enabled destination: it resolves
//! them through the [`DestinationService`], starts the program pipeline
//! or joins the one a recording runs ([`ProgramOutputs`]), and starts the
//! [`StreamingService`] over the pipeline's encoded video, which it fans
//! out to every destination. The video is encoded once, whatever the
//! number of destinations.
//!
//! # Codecs per destination
//!
//! The platform catalog documents H.264 for the platforms that name a
//! codec and no other codec for any platform (ADR-0014). So H.264 goes
//! to every destination; another codec (the software path's AV1) goes
//! only to a custom server, whose owner decides what it takes, over the
//! transport's Enhanced RTMP. Every other destination then starts as
//! [`LinkStatus::Failed`] with [`StreamFailure::UnsupportedCodec`],
//! without any network I/O.
//!
//! # Audio
//!
//! The stream carries the audio tracks of the program pipeline, if it
//! has any (ADR-0075): the streaming mix, and with
//! [`ProgramAudio::routed`] a mix per destination and the VOD track
//! (ADR-0136, ADR-0152). Each destination publishes the tracks the
//! pipeline selects for it, its own mix first
//! ([`StreamingService::start_routed`]); each mix is encoded once, and
//! the destinations that publish one share its packets.
//!
//! [`ProgramAudio::routed`]: crate::services::program_output::ProgramAudio::routed
//!
//! [`LinkStatus::Failed`]: crate::ports::streaming::LinkStatus::Failed

use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::{self, PlatformId, PlatformInfo};
use tracing::{info, warn};

use crate::ports::encoding::VideoCodec;
use crate::ports::live::{GoLive, LiveError, LiveHealth, LiveStatus};
use crate::ports::streaming::{StreamFailure, StreamLayout};
use crate::services::destinations::{DestinationService, PublishTarget, ResolvedTarget};
use crate::services::program_output::{OutputError, ProgramOutputs, StreamHealth};
use crate::services::streaming::{RetryError, StreamingError, StreamingService};

/// Why the destinations could not be read. Shown after "Could not go
/// live: ".
pub const DESTINATIONS_UNREADABLE: &str = "The channels could not be read.";

/// Why the stream could not start, when nothing more precise applies.
pub const STREAM_FAILED: &str = "The stream could not start.";

/// Why Go Live is refused while the recording is paused: the stream
/// would share the encoder the pause holds back (ADR-0090).
pub const RESUME_FIRST: &str = "Resume the recording before going live.";

/// Why a channel could not be connected again.
pub const RETRY_FAILED: &str = "The channel could not be connected again.";

/// Whether `platform` takes video in `codec`, as the catalog documents
/// it: H.264 everywhere, any codec the transport carries on a custom
/// server, nothing else (see the module documentation).
#[must_use]
pub fn platform_takes(platform: &PlatformId, codec: VideoCodec) -> bool {
    codec == VideoCodec::H264 || platform::find(platform).is_some_and(PlatformInfo::is_custom)
}

/// The gate of [`StreamingService::start_gated`] for [`platform_takes`].
///
/// # Errors
///
/// [`StreamFailure::UnsupportedCodec`] when the platform does not take
/// the layout's video codec.
pub fn platform_gate(target: &PublishTarget, layout: &StreamLayout) -> Result<(), StreamFailure> {
    if platform_takes(&target.platform, layout.video.codec) {
        Ok(())
    } else {
        Err(StreamFailure::UnsupportedCodec)
    }
}

/// The lowest video bitrate limit the catalog documents for the
/// platforms of `resolved`, or `None` when none documents one.
#[must_use]
pub fn bitrate_cap(resolved: &[ResolvedTarget]) -> Option<u32> {
    resolved
        .iter()
        .filter_map(|(_, target)| target.as_ref().ok())
        .filter_map(|target| platform::find(&target.platform)?.limits)
        .map(|limits| limits.max_video_kbps)
        .min()
}

enum State {
    Idle { problem: Option<String> },
    Starting,
    Live { destinations: usize },
    Stopping,
}

/// The Go Live control's use case; see the module documentation.
pub struct LiveService {
    outputs: Arc<ProgramOutputs>,
    streaming: Arc<StreamingService>,
    destinations: Arc<DestinationService>,
    setup: OnceLock<Result<String, String>>,
    state: Mutex<State>,
}

impl std::fmt::Debug for LiveService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LiveService")
            .field("setup", &self.setup.get())
            .finish_non_exhaustive()
    }
}

impl LiveService {
    /// Go live on `destinations` through `streaming`, over the program
    /// pipeline of `outputs`. Nothing is probed until the first status,
    /// start or stop.
    #[must_use]
    pub fn new(
        outputs: Arc<ProgramOutputs>,
        streaming: Arc<StreamingService>,
        destinations: Arc<DestinationService>,
    ) -> Self {
        Self {
            outputs,
            streaming,
            destinations,
            setup: OnceLock::new(),
            state: Mutex::new(State::Idle { problem: None }),
        }
    }

    fn setup(&self) -> &Result<String, String> {
        self.setup.get_or_init(|| self.outputs.setup())
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // Every transition leaves a valid state before anything that can
        // panic, so a poisoned lock still holds one.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn go_live(&self) -> Result<usize, LiveError> {
        let resolved = self.destinations.resolve_enabled().map_err(|error| {
            warn!(%error, "the enabled destinations could not be read");
            LiveError::Failed(DESTINATIONS_UNREADABLE.to_owned())
        })?;
        if resolved.is_empty() {
            return Err(LiveError::NoDestination);
        }
        let count = resolved.len();
        let max_kbps = bitrate_cap(&resolved);
        let streaming = &self.streaming;
        let video = self
            .outputs
            .start_stream_routed(max_kbps, move |layout, audio| {
                streaming.start_routed(resolved, layout, &audio, &platform_gate)
            })
            .map_err(|error| start_failure(&error))?;
        info!(
            destinations = count,
            codec = ?video.codec,
            bitrate_kbps = video.bitrate_kbps,
            "live"
        );
        Ok(count)
    }
}

/// The port's view of the program side of a stream.
#[must_use]
pub fn live_health(health: StreamHealth) -> LiveHealth {
    LiveHealth {
        frames_lost: health.frames_lost,
        packets_left_out: health.timestamps.rejected(),
        time_jumps: health.timestamps.gaps,
        drift_episodes: health.timestamps.drift_episodes,
    }
}

/// The sentence or error for an output that did not start.
fn start_failure(error: &OutputError) -> LiveError {
    match error {
        OutputError::Unavailable(reason) => LiveError::Unavailable(reason.clone()),
        // Sentences for the user already; a refused rate switch is one
        // (ADR-0090).
        OutputError::Launch(reason) | OutputError::RateSwitch(reason) => {
            LiveError::Failed(reason.clone())
        }
        OutputError::AlreadyStreaming
        | OutputError::Streaming(StreamingError::AlreadyStreaming) => LiveError::Busy,
        OutputError::Paused => LiveError::Failed(RESUME_FIRST.to_owned()),
        other => {
            warn!(error = %other, "the stream could not start");
            LiveError::Failed(STREAM_FAILED.to_owned())
        }
    }
}

impl GoLive for LiveService {
    fn status(&self) -> LiveStatus {
        // Probed before the lock, so a first, slow probe never holds it.
        let setup = self.setup();
        let state = self.lock();
        match &*state {
            State::Idle { problem } => match setup {
                Ok(_) => LiveStatus::Ready {
                    problem: problem.clone(),
                },
                Err(reason) => LiveStatus::Unavailable {
                    reason: reason.clone(),
                },
            },
            State::Starting => LiveStatus::Starting,
            State::Live { destinations } => LiveStatus::Live {
                destinations: *destinations,
            },
            State::Stopping => LiveStatus::Stopping,
        }
    }

    fn start(&self) -> Result<usize, LiveError> {
        if let Err(reason) = self.setup() {
            return Err(LiveError::Unavailable(reason.clone()));
        }
        {
            let mut state = self.lock();
            if !matches!(*state, State::Idle { .. }) {
                return Err(LiveError::Busy);
            }
            *state = State::Starting;
        }
        let started = self.go_live();
        let mut state = self.lock();
        match &started {
            Ok(destinations) => {
                *state = State::Live {
                    destinations: *destinations,
                };
            }
            Err(error) => {
                warn!(%error, "could not go live");
                *state = State::Idle {
                    problem: Some(format!("Could not go live: {error}")),
                };
            }
        }
        started
    }

    fn stop(&self) -> Result<(), LiveError> {
        {
            let mut state = self.lock();
            match &*state {
                State::Live { .. } => {}
                State::Idle { .. } => return Err(LiveError::NotLive),
                State::Starting | State::Stopping => return Err(LiveError::Busy),
            }
            *state = State::Stopping;
        }
        let stopped = self.outputs.stop_stream();
        let mut state = self.lock();
        *state = State::Idle { problem: None };
        match stopped {
            Ok(report) => {
                let sent: u64 = report
                    .destinations
                    .iter()
                    .map(|status| status.counters.video_frames_sent)
                    .sum();
                info!(
                    destinations = report.destinations.len(),
                    video_frames_sent = sent,
                    "stream ended"
                );
                Ok(())
            }
            Err(OutputError::NotStreaming) => Ok(()),
            Err(error) => {
                warn!(%error, "the stream did not stop cleanly");
                Err(LiveError::Failed(STREAM_FAILED.to_owned()))
            }
        }
    }

    fn retry(&self, destination: DestinationId) -> Result<(), LiveError> {
        if !matches!(*self.lock(), State::Live { .. }) {
            return Err(LiveError::NotLive);
        }
        // Read before the outputs' lock: it can wait on the credential
        // store.
        let resolved = self.destinations.resolve_publish_target(destination);
        self.outputs
            .retry_stream(destination, resolved, &platform_gate)
            .map_err(|error| match error {
                OutputError::NotStreaming | OutputError::Retry(RetryError::Ended) => {
                    LiveError::NotLive
                }
                OutputError::Retry(RetryError::NotFailed) => LiveError::NotFailed,
                other => {
                    warn!(error = %other, "a channel could not be retried");
                    LiveError::Failed(RETRY_FAILED.to_owned())
                }
            })
    }

    fn health(&self) -> Option<LiveHealth> {
        if !matches!(*self.lock(), State::Live { .. }) {
            return None;
        }
        self.outputs.stream_health().map(live_health)
    }
}

#[cfg(test)]
mod tests;
