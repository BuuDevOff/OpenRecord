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
//! # Audio per destination
//!
//! [`StreamingService::start_routed`] lets each destination publish its
//! own selection of the layout's audio tracks ([`AudioSelection`]): its
//! own mix first, then the VOD track (TASK.md 6.1j, ADR-0136). Its
//! connection opens with the video and those tracks only, renumbered from
//! 0, and packets of the other tracks never enter its queue.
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
//! # One destination stopped alone
//!
//! [`StreamSession::stop_destination`] stops one destination while the
//! others stay live, and [`StreamSession::start_destination`] connects it
//! again later, as a retry connects a failed one (ADR-0234).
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

mod audio;
mod control;
mod cursor_lane;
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

use crossbeam_channel::{unbounded, Receiver, Sender};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::ReconnectPolicy;
use thiserror::Error;
use tracing::{info, warn};

pub use audio::{AudioSelection, SelectionProblem};
pub use cursor_lane::{CursorLane, DelayLanes, LiveLane};
pub use jitter::{FixedJitter, JitterSource, RandomJitter};
pub use queue::CongestionPolicy;

use audio::LaneAudio;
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
    /// An audio selection names a track the layout lacks, or one twice.
    #[error("an audio selection names audio track {} the stream lacks or twice", .0.track)]
    InvalidAudioSelection(SelectionProblem),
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

    /// Show no destination until the next start: the stream that starts
    /// now does not go through this service. Does nothing while a session
    /// runs.
    pub fn forget_statuses(&self) {
        if !self.is_streaming() {
            self.hub.replace(Vec::new());
        }
    }

    /// Start streaming `layout` to `resolved`, in its order.
    ///
    /// Each destination that resolved, whose protocol the transport
    /// implements and whose codecs it carries, gets a worker that starts
    /// connecting at once. The others start as
    /// [`LinkStatus::Failed`] without any network I/O: `InvalidServerUrl`
    /// when its server URL was refused, `NotConfigured` when it did not
    /// resolve for another reason, `UnsupportedProtocol` or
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
        self.start_routed(resolved, layout, &AudioSelection::all(), gate)
    }

    /// [`Self::start_gated`], where each destination publishes the audio
    /// tracks `audio` selects for it, in that order, as a stream of its
    /// own: the transport's and the gate's checks and the connection see
    /// the video and those tracks only.
    ///
    /// # Errors
    ///
    /// As [`Self::start_gated`], and
    /// [`StreamingError::InvalidAudioSelection`] before anything starts
    /// when a selection names a track the layout lacks, or one twice.
    pub fn start_routed(
        &self,
        resolved: Vec<ResolvedTarget>,
        layout: StreamLayout,
        audio: &AudioSelection,
        gate: &TargetGate<'_>,
    ) -> Result<StreamSession, StreamingError> {
        self.start_handing(resolved, layout, audio, gate, &[])
            .map(|(session, _)| session)
    }

    /// [`Self::start_routed`], with the lanes of `fed` handed over to
    /// cursors of the packet store before any worker starts
    /// ([`cursor_lane`]).
    fn start_handing(
        &self,
        resolved: Vec<ResolvedTarget>,
        layout: StreamLayout,
        audio: &AudioSelection,
        gate: &TargetGate<'_>,
        fed: &[DestinationId],
    ) -> Result<(StreamSession, DelayLanes), StreamingError> {
        layout.validate().map_err(StreamingError::InvalidLayout)?;
        audio
            .check(&layout)
            .map_err(StreamingError::InvalidAudioSelection)?;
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
        let mut layouts = Vec::with_capacity(resolved.len());
        let mut pending = Vec::new();
        for (destination, result) in resolved {
            let own = LaneAudio::new(&layout, audio.of(destination));
            let (lane, target) = self.lane(destination, result, &own, gate);
            if let Some(target) = target {
                pending.push((lanes.len(), target));
            }
            lanes.push(lane);
            layouts.push(own.layout);
        }
        // Before any worker can go live and ask the encoder.
        let handed = cursor_lane::hand_over(&lanes, fed);
        self.hub.replace(lanes.clone());
        for lane in &lanes {
            self.hub.broadcast(lane.status());
        }
        info!(
            destinations = lanes.len(),
            connecting = pending.len(),
            fed = handed.fed.len(),
            "stream starting"
        );

        let (done_sender, done) = unbounded();
        let mut session = StreamSession {
            sink: StreamSink {
                shared: Arc::new(SinkShared {
                    lanes,
                    keyframe_wanted: Arc::new(AtomicBool::new(false)),
                }),
            },
            spawner: Spawner {
                transport: Arc::clone(&self.transport),
                hub: Arc::clone(&self.hub),
                jitter: Arc::clone(&self.jitter),
                layouts,
                settings: WorkerSettings {
                    reconnect: self.config.reconnect,
                    stable_after: self.config.stable_after,
                    idle_interval: self.config.idle_interval,
                    status_interval: self.config.status_interval,
                },
                done: done_sender,
            },
            workers: Vec::with_capacity(pending.len()),
            next_generation: 0,
            done,
            busy: Arc::clone(&self.busy),
            stop_drain: self.config.stop_drain,
            ended: false,
        };
        for (index, target) in pending {
            if let Err(error) = session.spawn(index, target) {
                // Stops and joins the workers already started, and
                // frees the service for another start.
                session.abort_now();
                return Err(StreamingError::Spawn(error));
            }
        }
        Ok((session, handed))
    }
}

/// Whether `resolved` can connect for `layout`: its target and the number
/// of audio tracks the transport carries, or why it cannot.
fn plan_target(
    transport: &dyn PublishTransport,
    resolved: Result<PublishTarget, DestinationError>,
    layout: &StreamLayout,
    gate: &TargetGate<'_>,
) -> Result<(PublishTarget, usize), StreamFailure> {
    let target = resolved.map_err(|error| match error {
        DestinationError::InvalidIngestUrl(_) => StreamFailure::InvalidServerUrl,
        _ => StreamFailure::NotConfigured,
    })?;
    let caps = transport
        .target_capabilities(&target)
        .ok_or(StreamFailure::UnsupportedProtocol)?;
    caps.check(layout)?;
    gate(&target, layout)?;
    let carried = caps.carried_audio_tracks(layout);
    Ok((target, carried))
}

impl StreamingService {
    /// The lane of one destination, publishing `audio`, and its target
    /// when it can connect.
    fn lane(
        &self,
        destination: DestinationId,
        resolved: Result<PublishTarget, DestinationError>,
        audio: &LaneAudio,
        gate: &TargetGate<'_>,
    ) -> (Arc<Lane>, Option<PublishTarget>) {
        let layout = audio.layout.as_ref();
        let plan = plan_target(self.transport.as_ref(), resolved, layout, gate);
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
        let lane = Lane::new(destination, queue, status).with_audio_map(audio.map.clone());
        (Arc::new(lane), target)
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
    /// Number of the worker in its session, sent when it ends.
    generation: u64,
    abort: AbortSignal,
    thread: Option<JoinHandle<()>>,
    /// Whether its end was received.
    ended: bool,
}

/// What a session needs to start a worker, at the start or on a retry.
struct Spawner {
    transport: Arc<dyn PublishTransport>,
    hub: Arc<StatusHub>,
    jitter: Arc<dyn JitterSource>,
    /// The layout each lane publishes, by lane index.
    layouts: Vec<Arc<StreamLayout>>,
    settings: WorkerSettings,
    /// Receives a worker's generation when it ends.
    done: Sender<u64>,
}

/// Why [`StreamSession::retry`] did not connect a destination again. No
/// variant carries a URL or a key.
#[derive(Debug, Error)]
pub enum RetryError {
    /// The stream is stopping or has ended.
    #[error("the stream has ended")]
    Ended,
    /// The destination is not part of this stream.
    #[error("destination {} is not part of the stream", .0.get())]
    UnknownDestination(DestinationId),
    /// The destination has not failed: it is connecting, live,
    /// reconnecting or stopping on its own. For
    /// [`StreamSession::start_destination`], it is neither stopped nor
    /// failed.
    #[error("the destination has not failed")]
    NotFailed,
    /// Its worker thread could not be started.
    #[error("could not start a stream worker thread: {0}")]
    Spawn(#[source] std::io::Error),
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
    spawner: Spawner,
    workers: Vec<WorkerHandle>,
    /// The generation of the next worker.
    next_generation: u64,
    /// Receives the generation of every worker that ended.
    done: Receiver<u64>,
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

    /// Connect `destination` again after it failed, without touching the
    /// other destinations: a new worker starts its connection from the
    /// beginning, as at the start of the stream, with `resolved` read
    /// again (a key or URL fixed meanwhile is used) and `gate` and the
    /// transport's checks applied again. A destination they refuse stays
    /// [`LinkStatus::Failed`] with the new reason, and the call succeeds.
    /// Its counters go on from where they were.
    ///
    /// # Errors
    ///
    /// [`RetryError::Ended`] once the session is stopping;
    /// [`RetryError::UnknownDestination`]; [`RetryError::NotFailed`] while
    /// it connects, is live, reconnects or stops, so a second retry
    /// started before the first one's worker fails never starts another;
    /// [`RetryError::Spawn`], after which the destination reads
    /// [`StreamFailure::Internal`].
    pub fn retry(
        &mut self,
        destination: DestinationId,
        resolved: Result<PublishTarget, DestinationError>,
        gate: &TargetGate<'_>,
    ) -> Result<(), RetryError> {
        self.connect_again(destination, resolved, gate, |status| {
            matches!(status, LinkStatus::Failed { .. })
        })
    }

    /// Start a new worker for `destination` when its status passes
    /// `startable`: the body of [`Self::retry`] and of
    /// [`Self::start_destination`].
    fn connect_again(
        &mut self,
        destination: DestinationId,
        resolved: Result<PublishTarget, DestinationError>,
        gate: &TargetGate<'_>,
        startable: fn(LinkStatus) -> bool,
    ) -> Result<(), RetryError> {
        if self.ended {
            return Err(RetryError::Ended);
        }
        let shared = Arc::clone(&self.sink.shared);
        let index = shared
            .lanes
            .iter()
            .position(|lane| lane.destination() == destination)
            .ok_or(RetryError::UnknownDestination(destination))?;
        let lane = &shared.lanes[index];
        if lane.is_closed() {
            return Err(RetryError::Ended);
        }
        self.reap();
        // A failed or stopped worker writes its status last, so nothing
        // else writes this lane until the worker started below.
        if !startable(lane.status().status) {
            return Err(RetryError::NotFailed);
        }
        let spawner = &self.spawner;
        let layout = &spawner.layouts[index];
        let plan = plan_target(spawner.transport.as_ref(), resolved, layout, gate);
        let (target, carried) = match plan {
            Ok(plan) => plan,
            Err(reason) => {
                warn!(
                    destination = destination.get(),
                    %reason,
                    "stream destination cannot start again"
                );
                lane.update(|info| info.set_status(LinkStatus::Failed { reason }));
                spawner.hub.broadcast(lane.status());
                return Ok(());
            }
        };
        lane.carry_audio(carried);
        lane.update(|info| info.set_status(LinkStatus::Connecting));
        spawner.hub.broadcast(lane.status());
        info!(
            destination = destination.get(),
            "stream destination connecting again"
        );
        self.spawn(index, target).map_err(|error| {
            lane.update(|info| {
                info.set_status(LinkStatus::Failed {
                    reason: StreamFailure::Internal,
                });
            });
            self.spawner.hub.broadcast(lane.status());
            RetryError::Spawn(error)
        })
    }

    /// Start the worker of lane `index`, connecting to `target`.
    fn spawn(&mut self, index: usize, target: PublishTarget) -> std::io::Result<()> {
        let lane = Arc::clone(&self.sink.shared.lanes[index]);
        let generation = self.next_generation;
        self.next_generation += 1;
        let abort = AbortSignal::new();
        let spawner = &self.spawner;
        let worker = Worker {
            lane: Arc::clone(&lane),
            hub: Arc::clone(&spawner.hub),
            transport: Arc::clone(&spawner.transport),
            target,
            layout: Arc::clone(&spawner.layouts[index]),
            abort: abort.clone(),
            settings: spawner.settings,
            jitter: Arc::clone(&spawner.jitter),
            keyframe_wanted: Arc::clone(&self.sink.shared.keyframe_wanted),
            _done: DoneSignal {
                sender: spawner.done.clone(),
                generation,
            },
        };
        let thread = std::thread::Builder::new()
            .name(format!("openrecord-stream-{}", lane.destination().get()))
            .spawn(move || worker.run())?;
        self.workers.push(WorkerHandle {
            lane: index,
            generation,
            abort,
            thread: Some(thread),
            ended: false,
        });
        Ok(())
    }

    /// Note the worker of `generation` as ended.
    fn mark_ended(&mut self, generation: u64) {
        if let Some(worker) = self
            .workers
            .iter_mut()
            .find(|worker| worker.generation == generation)
        {
            worker.ended = true;
        }
    }

    /// Join and forget the workers that ended, so retries never pile up
    /// handles.
    fn reap(&mut self) {
        while let Ok(generation) = self.done.try_recv() {
            self.mark_ended(generation);
        }
        let shared = Arc::clone(&self.sink.shared);
        self.workers.retain_mut(|worker| {
            if !worker.ended {
                return true;
            }
            if let Some(thread) = worker.thread.take() {
                join_worker(thread, &shared.lanes[worker.lane]);
            }
            false
        });
    }

    fn abort_now(&mut self) {
        self.shutdown(true);
    }

    fn shutdown(&mut self, abort_now: bool) -> StreamReport {
        if !self.ended {
            self.ended = true;
            let shared = Arc::clone(&self.sink.shared);
            let lanes = &shared.lanes;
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
                while let Ok(generation) = self.done.try_recv() {
                    self.mark_ended(generation);
                }
                while self.workers.iter().any(|worker| !worker.ended) {
                    let received = match deadline {
                        Some(deadline) => self.done.recv_deadline(deadline).ok(),
                        None => self.done.recv().ok(),
                    };
                    let Some(generation) = received else {
                        break;
                    };
                    self.mark_ended(generation);
                }
                for worker in &self.workers {
                    worker.abort.abort();
                }
            }
            for worker in &mut self.workers {
                if let Some(thread) = worker.thread.take() {
                    join_worker(thread, &lanes[worker.lane]);
                }
            }
            self.busy.store(false, Ordering::SeqCst);
            info!("stream ended");
            // Each destination by its number: its name and address stay
            // out of the log. The benchmark reads these lines (ADR-0326).
            for status in self.statuses() {
                let counters = status.counters;
                info!(
                    destination = status.destination.get(),
                    bytes_sent = counters.bytes_sent,
                    video_frames_sent = counters.video_frames_sent,
                    dropped_frames = counters.dropped_frames(),
                    dropped_audio = counters.dropped_audio,
                    discarded_offline = counters.discarded_offline,
                    congestion_events = counters.congestion_events,
                    reconnects = counters.reconnects,
                    "stream destination counts"
                );
            }
        }
        StreamReport {
            destinations: self.statuses(),
        }
    }
}

/// Join a worker's thread; a worker that panicked leaves its lane
/// [`LinkStatus::Failed`] with [`StreamFailure::Internal`].
fn join_worker(thread: JoinHandle<()>, lane: &Lane) {
    if thread.join().is_err() {
        warn!(
            destination = lane.destination().get(),
            "stream worker panicked"
        );
        lane.update(|info| {
            info.set_status(LinkStatus::Failed {
                reason: StreamFailure::Internal,
            });
        });
    }
}

impl Drop for StreamSession {
    fn drop(&mut self) {
        if !self.ended {
            self.shutdown(true);
        }
    }
}
