//! Stream output: fan-out to every destination, congestion handling,
//! reconnects and live status (TASK.md section 9, ADR-0023).
//!
//! [`StreamingService::start`] opens a [`StreamSession`] over the
//! destinations [`DestinationService::resolve_enabled`] returned. Each
//! destination gets its own queue and its own worker thread, which drives
//! a [`PublishConnection`] of the [`PublishTransport`] and the domain
//! state machine ([`DestinationState`]).
//!
//! # Isolation
//!
//! [`StreamSink::push`] never waits: it locks each destination's queue
//! briefly, applies the congestion policy and returns. A stalled,
//! reconnecting or failed destination therefore never slows the encoder,
//! the recording or another destination; it drops its own packets
//! instead ([`CongestionPolicy`]) and resumes at a keyframe.
//!
//! # Reconnects
//!
//! A failed connection is retried with the [`ReconnectPolicy`]'s capped
//! exponential backoff and equal jitter. The attempt count starts again
//! only after a connection stayed live for
//! [`StreamingConfig::stable_after`]; a connection lost sooner counts as
//! one more attempt, so a server that accepts and then drops is not
//! retried forever. A failure is not retried when it says retrying
//! cannot help: certificate errors, unsupported protocols or codecs,
//! invalid URLs, missing keys, internal errors, and a rejection on a
//! destination that was never live in the session (a wrong key or app).
//! A rejection after the destination was live is retried, because a stale
//! session on the server can still hold the stream name.
//!
//! # Status
//!
//! The service implements [`StreamStatusPort`]: a snapshot that never
//! waits on a worker, and a bounded subscription fed on every state
//! change and every [`StreamingConfig::status_interval`] while live. The
//! snapshot reads the queue counters when it is taken; a worker blocked
//! by a stalled network publishes its next event only when the write
//! fails (after the transport's stall timeout). The last stream's final
//! statuses stay visible until the next start.
//!
//! # Threads
//!
//! One worker thread per destination that can connect, joined by
//! [`StreamSession::stop`], [`StreamSession::abort`] or the session's
//! `Drop`; no thread is ever detached. A worker blocked in name
//! resolution, which has no timeout in the standard library, delays the
//! join until the resolver returns (ADR-0023).
//!
//! [`DestinationService::resolve_enabled`]: crate::services::destinations::DestinationService::resolve_enabled
//! [`DestinationState`]: openrecord_domain::stream::DestinationState

mod jitter;
mod lane;
mod queue;
mod worker;

#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{bounded, Receiver};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::ReconnectPolicy;
use thiserror::Error;
use tracing::{info, warn};

pub use jitter::{FixedJitter, JitterSource, RandomJitter};
pub use queue::CongestionPolicy;

use lane::{Lane, StatusHub};
use queue::{PacketQueue, Pushed};
use worker::{DoneSignal, Worker, WorkerSettings};

use crate::ports::streaming::{
    AbortSignal, DestinationStatus, LayoutProblem, LinkStatus, PublishTransport, StreamFailure,
    StreamLayout, StreamPacket, StreamStatusPort,
};
use crate::services::destinations::{DestinationError, PublishTarget, ResolvedTarget};

#[cfg(doc)]
use crate::ports::streaming::PublishConnection;

/// Settings of a [`StreamingService`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamingConfig {
    /// Backoff between reconnection attempts and how many are made.
    pub reconnect: ReconnectPolicy,
    /// How long a connection must stay live before its loss starts the
    /// attempt count again. A connection lost sooner counts as one more
    /// failed attempt, so a server that accepts and then drops ends in
    /// [`LinkStatus::Failed`] once the attempts run out. Zero restores
    /// the count after every live connection.
    pub stable_after: Duration,
    /// When a destination's queue starts dropping.
    pub congestion: CongestionPolicy,
    /// How long [`StreamSession::stop`] lets live destinations send what
    /// is queued and unpublish before it interrupts them.
    pub stop_drain: Duration,
    /// How often a live destination publishes its bitrate.
    pub status_interval: Duration,
    /// How long a live destination waits for a packet before it handles
    /// what the server sent ([`PublishConnection::service`]).
    pub idle_interval: Duration,
}

impl StreamingConfig {
    /// Reconnect 1 s doubling to 30 s, 10 attempts, counted again once
    /// a connection stayed live for 60 s; drop thresholds 700 and 900 ms
    /// and 32 MiB; 2 s to drain; status every second; server messages
    /// handled every 100 ms when idle.
    pub const DEFAULT: Self = Self {
        reconnect: ReconnectPolicy::DEFAULT,
        stable_after: Duration::from_secs(60),
        congestion: CongestionPolicy::DEFAULT,
        stop_drain: Duration::from_secs(2),
        status_interval: Duration::from_secs(1),
        idle_interval: Duration::from_millis(100),
    };
}

impl Default for StreamingConfig {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Refuses a resolved destination for a layout, with the reason its
/// status shows; see [`StreamingService::start_gated`].
pub type TargetGate<'a> = dyn Fn(&PublishTarget, &StreamLayout) -> Result<(), StreamFailure> + 'a;

/// Why a stream could not start. No variant carries a URL or a key.
#[derive(Debug, Error)]
pub enum StreamingError {
    /// The layout cannot be streamed.
    #[error("the stream layout is not valid: {0}")]
    InvalidLayout(LayoutProblem),
    /// A stream is already running on this service.
    #[error("a stream is already running")]
    AlreadyStreaming,
    /// The same destination appears twice.
    #[error("destination {} appears twice", .0.get())]
    DuplicateDestination(DestinationId),
    /// A worker thread could not be started.
    #[error("could not start a stream worker thread: {0}")]
    Spawn(#[source] std::io::Error),
}

/// Publishes one stream to many destinations; see the module
/// documentation.
pub struct StreamingService {
    transport: Arc<dyn PublishTransport>,
    config: StreamingConfig,
    jitter: Arc<dyn JitterSource>,
    hub: Arc<StatusHub>,
    /// Whether a session is running.
    busy: Arc<AtomicBool>,
}

impl fmt::Debug for StreamingService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StreamingService")
            .field("transport", &self.transport)
            .field("config", &self.config)
            .field("busy", &self.busy.load(Ordering::SeqCst))
            .finish_non_exhaustive()
    }
}

impl StreamingService {
    /// A service publishing through `transport`, with random jitter.
    #[must_use]
    pub fn new(transport: Arc<dyn PublishTransport>, config: StreamingConfig) -> Self {
        Self {
            transport,
            config,
            jitter: Arc::new(RandomJitter::new()),
            hub: Arc::new(StatusHub::default()),
            busy: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Use `jitter` for the reconnection delays.
    #[must_use]
    pub fn with_jitter(mut self, jitter: Arc<dyn JitterSource>) -> Self {
        self.jitter = jitter;
        self
    }

    /// The settings in use.
    #[must_use]
    pub fn config(&self) -> &StreamingConfig {
        &self.config
    }

    /// Whether a session is running.
    #[must_use]
    pub fn is_streaming(&self) -> bool {
        self.busy.load(Ordering::SeqCst)
    }

    /// Start streaming `layout` to `resolved`, in its order.
    ///
    /// Each destination that resolved, whose protocol the transport
    /// implements and whose codecs it carries, gets a worker that starts
    /// connecting at once. The others start as
    /// [`LinkStatus::Failed`] without any network I/O: `NotConfigured`
    /// when the destination did not resolve, `UnsupportedProtocol` or
    /// `UnsupportedCodec` otherwise. One failing destination never stops
    /// the others.
    ///
    /// Fails before anything starts when the layout is invalid, a
    /// destination appears twice, or a stream is already running.
    pub fn start(
        &self,
        resolved: Vec<ResolvedTarget>,
        layout: StreamLayout,
    ) -> Result<StreamSession, StreamingError> {
        self.start_gated(resolved, layout, &|_, _| Ok(()))
    }

    /// [`Self::start`], where `gate` may also refuse a resolved
    /// destination for this layout, such as a platform that does not take
    /// the video codec (ADR-0072). A refused destination starts as
    /// [`LinkStatus::Failed`] with the gate's reason, without any network
    /// I/O, after the transport's own checks.
    pub fn start_gated(
        &self,
        resolved: Vec<ResolvedTarget>,
        layout: StreamLayout,
        gate: &TargetGate<'_>,
    ) -> Result<StreamSession, StreamingError> {
        layout.validate().map_err(StreamingError::InvalidLayout)?;
        let mut seen = HashSet::new();
        if let Some((duplicate, _)) = resolved.iter().find(|(id, _)| !seen.insert(*id)) {
            return Err(StreamingError::DuplicateDestination(*duplicate));
        }
        if self
            .busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err(StreamingError::AlreadyStreaming);
        }
        let layout = Arc::new(layout);
        let mut lanes = Vec::with_capacity(resolved.len());
        let mut pending = Vec::new();
        for (destination, result) in resolved {
            let (lane, target) = self.lane(destination, result, &layout, gate);
            if let Some(target) = target {
                pending.push((lanes.len(), target));
            }
            lanes.push(lane);
        }
        self.hub.replace(lanes.clone());
        for lane in &lanes {
            self.hub.broadcast(lane.status());
        }
        info!(
            destinations = lanes.len(),
            connecting = pending.len(),
            "stream starting"
        );

        let (done_sender, done) = bounded(pending.len().max(1));
        let mut session = StreamSession {
            sink: StreamSink {
                shared: Arc::new(SinkShared {
                    lanes,
                    keyframe_wanted: Arc::new(AtomicBool::new(false)),
                }),
            },
            workers: Vec::with_capacity(pending.len()),
            done,
            busy: Arc::clone(&self.busy),
            stop_drain: self.config.stop_drain,
            ended: false,
        };
        let settings = WorkerSettings {
            reconnect: self.config.reconnect,
            stable_after: self.config.stable_after,
            idle_interval: self.config.idle_interval,
            status_interval: self.config.status_interval,
        };
        for (index, target) in pending {
            let lane = Arc::clone(&session.sink.shared.lanes[index]);
            let abort = AbortSignal::new();
            let worker = Worker {
                lane: Arc::clone(&lane),
                hub: Arc::clone(&self.hub),
                transport: Arc::clone(&self.transport),
                target,
                layout: Arc::clone(&layout),
                abort: abort.clone(),
                settings,
                jitter: Arc::clone(&self.jitter),
                keyframe_wanted: Arc::clone(&session.sink.shared.keyframe_wanted),
                _done: DoneSignal {
                    sender: done_sender.clone(),
                    index,
                },
            };
            let spawned = std::thread::Builder::new()
                .name(format!("openrecord-stream-{}", lane.destination().get()))
                .spawn(move || worker.run());
            match spawned {
                Ok(thread) => session.workers.push(WorkerHandle {
                    lane: index,
                    abort,
                    thread: Some(thread),
                }),
                Err(error) => {
                    // Stops and joins the workers already started, and
                    // frees the service for another start.
                    session.abort_now();
                    return Err(StreamingError::Spawn(error));
                }
            }
        }
        Ok(session)
    }
}

impl StreamingService {
    /// The lane of one destination, and its target when it can connect.
    fn lane(
        &self,
        destination: DestinationId,
        resolved: Result<PublishTarget, DestinationError>,
        layout: &StreamLayout,
        gate: &TargetGate<'_>,
    ) -> (Arc<Lane>, Option<PublishTarget>) {
        let plan = resolved
            .map_err(|_| StreamFailure::NotConfigured)
            .and_then(|target| {
                let caps = self
                    .transport
                    .capabilities(target.protocol)
                    .ok_or(StreamFailure::UnsupportedProtocol)?;
                caps.check(layout)?;
                gate(&target, layout)?;
                Ok((target, caps.carried_audio_tracks(layout)))
            });
        let (status, carried, target) = match plan {
            Ok((target, carried)) => (LinkStatus::Connecting, carried, Some(target)),
            Err(reason) => {
                let status = LinkStatus::Failed { reason };
                warn!(
                    destination = destination.get(),
                    ?status,
                    "stream destination cannot start"
                );
                (status, 0, None)
            }
        };
        let queue = PacketQueue::new(self.config.congestion, layout.audio.len(), carried);
        (Arc::new(Lane::new(destination, queue, status)), target)
    }
}

impl StreamStatusPort for StreamingService {
    fn statuses(&self) -> Vec<DestinationStatus> {
        self.hub.statuses()
    }

    fn subscribe(&self) -> Receiver<DestinationStatus> {
        self.hub.subscribe()
    }
}

struct SinkShared {
    lanes: Vec<Arc<Lane>>,
    keyframe_wanted: Arc<AtomicBool>,
}

/// Where producers push encoded packets. Cheap to clone and shared
/// between threads; pushing after the session ended does nothing.
#[derive(Clone)]
pub struct StreamSink {
    shared: Arc<SinkShared>,
}

impl fmt::Debug for StreamSink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StreamSink")
            .field("destinations", &self.shared.lanes.len())
            .finish()
    }
}

impl StreamSink {
    /// Offer `packet` to every destination. Never waits on the network
    /// or on a worker; each destination queues, drops or rejects it on
    /// its own and counts what it did.
    pub fn push(&self, packet: StreamPacket) {
        let Some((last, others)) = self.shared.lanes.split_last() else {
            return;
        };
        let mut resynced = false;
        for lane in others {
            resynced |= lane.push(packet.clone()) == Pushed::Resynced;
        }
        resynced |= last.push(packet) == Pushed::Resynced;
        if resynced {
            self.shared.keyframe_wanted.store(true, Ordering::SeqCst);
        }
    }

    /// Whether a destination went live or cleared its queue since the
    /// last call, so the video encoder should make the next frame a
    /// keyframe (`VideoEncoder::request_keyframe`). Reading clears it.
    pub fn wants_keyframe(&self) -> bool {
        self.shared.keyframe_wanted.swap(false, Ordering::SeqCst)
    }

    /// The destinations, in order.
    #[must_use]
    pub fn destinations(&self) -> Vec<DestinationId> {
        self.shared
            .lanes
            .iter()
            .map(|lane| lane.destination())
            .collect()
    }
}

struct WorkerHandle {
    /// Index of the worker's lane.
    lane: usize,
    abort: AbortSignal,
    thread: Option<JoinHandle<()>>,
}

/// The final status and counters of every destination of a stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamReport {
    /// One entry per destination, in order.
    pub destinations: Vec<DestinationStatus>,
}

/// A running stream. Stop it with [`Self::stop`] to let destinations
/// send what is queued and unpublish, or [`Self::abort`] to cut every
/// connection at once. Dropping it aborts.
pub struct StreamSession {
    sink: StreamSink,
    workers: Vec<WorkerHandle>,
    /// Receives a lane index from every worker that ended.
    done: Receiver<usize>,
    busy: Arc<AtomicBool>,
    stop_drain: Duration,
    ended: bool,
}

impl fmt::Debug for StreamSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StreamSession")
            .field("destinations", &self.sink.shared.lanes.len())
            .field("workers", &self.workers.len())
            .field("ended", &self.ended)
            .finish_non_exhaustive()
    }
}

impl StreamSession {
    /// Offer `packet` to every destination; see [`StreamSink::push`].
    pub fn push(&self, packet: StreamPacket) {
        self.sink.push(packet);
    }

    /// A handle for producer threads.
    #[must_use]
    pub fn sink(&self) -> StreamSink {
        self.sink.clone()
    }

    /// See [`StreamSink::wants_keyframe`].
    pub fn wants_keyframe(&self) -> bool {
        self.sink.wants_keyframe()
    }

    /// The destinations, in order.
    #[must_use]
    pub fn destinations(&self) -> Vec<DestinationId> {
        self.sink.destinations()
    }

    /// The current status of every destination.
    #[must_use]
    pub fn statuses(&self) -> Vec<DestinationStatus> {
        self.sink
            .shared
            .lanes
            .iter()
            .map(|lane| lane.status())
            .collect()
    }

    /// Stop gracefully: accept no more packets; live destinations send
    /// what is queued and unpublish, for up to
    /// [`StreamingConfig::stop_drain`]; destinations that are connecting
    /// or waiting to reconnect stop at once. What is left after the
    /// deadline is interrupted. Every worker is joined.
    pub fn stop(mut self) -> StreamReport {
        self.shutdown(false)
    }

    /// Stop at once: drop what is queued and interrupt every connection.
    /// Every worker is joined.
    pub fn abort(mut self) -> StreamReport {
        self.shutdown(true)
    }

    fn abort_now(&mut self) {
        self.shutdown(true);
    }

    fn shutdown(&mut self, abort_now: bool) -> StreamReport {
        if !self.ended {
            self.ended = true;
            let lanes = &self.sink.shared.lanes;
            if abort_now {
                // Before the lanes close: a worker that sees its lane
                // closed must also see the abort, or it would start to
                // unpublish.
                for worker in &self.workers {
                    worker.abort.abort();
                }
            }
            let mut live = vec![false; lanes.len()];
            for (index, lane) in lanes.iter().enumerate() {
                live[index] = lane.close(abort_now);
            }
            for worker in &self.workers {
                // Nothing to drain unless live: end the attempt or the
                // backoff now.
                if !live[worker.lane] {
                    worker.abort.abort();
                }
            }
            if !abort_now {
                // No deadline when the drain time is too large to add.
                let deadline = Instant::now().checked_add(self.stop_drain);
                let mut running = self.workers.len();
                while running > 0 {
                    let ended = match deadline {
                        Some(deadline) => self.done.recv_deadline(deadline).is_ok(),
                        None => self.done.recv().is_ok(),
                    };
                    if !ended {
                        break;
                    }
                    running -= 1;
                }
                for worker in &self.workers {
                    worker.abort.abort();
                }
            }
            for worker in &mut self.workers {
                let Some(thread) = worker.thread.take() else {
                    continue;
                };
                if thread.join().is_err() {
                    let lane = &lanes[worker.lane];
                    warn!(
                        destination = lane.destination().get(),
                        "stream worker panicked"
                    );
                    lane.update(|info| {
                        info.status = LinkStatus::Failed {
                            reason: StreamFailure::Internal,
                        };
                    });
                }
            }
            self.busy.store(false, Ordering::SeqCst);
            info!("stream ended");
        }
        StreamReport {
            destinations: self.statuses(),
        }
    }
}

impl Drop for StreamSession {
    fn drop(&mut self) {
        if !self.ended {
            self.shutdown(true);
        }
    }
}
