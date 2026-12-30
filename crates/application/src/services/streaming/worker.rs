//! The thread of one destination: connect, send, reconnect, stop.
//!
//! The worker drives the domain state machine
//! ([`DestinationState::apply`]) and is the only writer of its lane's
//! link status. It never holds a lane lock while it talks to the network.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use openrecord_domain::stream::{DestinationCommand, DestinationState, ReconnectPolicy};
use tracing::{debug, info, warn};

use super::jitter::JitterSource;
use super::lane::{Lane, Next, StatusHub};
use crate::ports::streaming::{
    AbortSignal, LinkStatus, PublishConnection, PublishError, PublishTransport, StreamFailure,
    StreamLayout, StreamPacket, Track,
};
use crate::services::destinations::PublishTarget;

/// Timing of every worker of a session.
#[derive(Debug, Clone, Copy)]
pub(crate) struct WorkerSettings {
    pub reconnect: ReconnectPolicy,
    pub stable_after: Duration,
    pub idle_interval: Duration,
    pub status_interval: Duration,
}

/// Everything one worker owns.
pub(crate) struct Worker {
    pub lane: Arc<Lane>,
    pub hub: Arc<StatusHub>,
    pub transport: Arc<dyn PublishTransport>,
    pub target: PublishTarget,
    pub layout: Arc<StreamLayout>,
    pub abort: AbortSignal,
    pub settings: WorkerSettings,
    pub jitter: Arc<dyn JitterSource>,
    pub keyframe_wanted: Arc<AtomicBool>,
    /// Tells the session the worker ended, even by a panic.
    pub _done: DoneSignal,
}

/// Sends the worker's generation when dropped.
pub(crate) struct DoneSignal {
    pub sender: Sender<u64>,
    pub generation: u64,
}

impl Drop for DoneSignal {
    fn drop(&mut self) {
        let _ = self.sender.try_send(self.generation);
    }
}

/// Why a live connection ended.
enum Ended {
    /// The session is stopping.
    Stop,
    /// The connection failed.
    Lost(PublishError),
}

/// Whether a failure ends the destination for good. The transport's hint
/// is followed, except that the failures below are never retried, and
/// that a rejection is retried once the destination was live in this
/// session: a stale session on the server may still hold the stream
/// name. A rejection before that means a wrong key or app.
fn is_retryable(error: PublishError, ever_live: bool) -> bool {
    match error.failure {
        StreamFailure::NotConfigured
        | StreamFailure::UnsupportedProtocol
        | StreamFailure::UnsupportedCodec
        | StreamFailure::NoAacEncoder
        | StreamFailure::InvalidServerUrl
        | StreamFailure::Certificate
        | StreamFailure::PluginRefused
        | StreamFailure::Internal => false,
        StreamFailure::Rejected => ever_live,
        _ => error.is_retryable(),
    }
}

/// Bitrate over the last status interval of one connection.
struct Meter {
    since: Instant,
    bytes: u64,
}

impl Meter {
    fn new() -> Self {
        Self {
            since: Instant::now(),
            bytes: 0,
        }
    }

    fn due(&self, interval: Duration) -> bool {
        self.since.elapsed() >= interval
    }

    /// Kilobits per second since the last call, then start again.
    fn take(&mut self, bytes: u64) -> u32 {
        let micros = self.since.elapsed().as_micros().max(1);
        let delta = u128::from(bytes.saturating_sub(self.bytes));
        self.since = Instant::now();
        self.bytes = bytes;
        u32::try_from(delta * 8_000 / micros).unwrap_or(u32::MAX)
    }
}

impl Worker {
    /// Run until the destination stops or fails. The state starts at
    /// Connecting: the session set it before spawning, at the start of
    /// the stream or on a retry.
    pub(crate) fn run(self) {
        // A retried destination goes on counting from its last worker.
        let bytes_before = self.lane.bytes_sent();
        let mut run = Run {
            state: DestinationState::Connecting,
            ever_live: false,
            live: None,
            bytes_before,
            worker: self,
        };
        run.drive();
    }
}

/// The worker's mutable state.
struct Run {
    worker: Worker,
    state: DestinationState,
    /// Whether a connection reached Live in this session.
    ever_live: bool,
    /// The current or last live connection: when it went live and the
    /// attempt that made it (0 for the first connection).
    live: Option<(Instant, u32)>,
    /// Bytes sent by the connections that ended.
    bytes_before: u64,
}

impl Run {
    fn drive(&mut self) {
        loop {
            if self.stop_requested() {
                return self.stopped();
            }
            let w = &self.worker;
            let (error, lost) = match w.transport.connect(&w.target, &w.layout, &w.abort) {
                Ok(connection) => match self.publish(connection) {
                    Ended::Stop => return self.stopped(),
                    Ended::Lost(error) => (error, self.live_connection_lost()),
                },
                Err(error) => (error, DestinationCommand::ConnectionLost),
            };
            // An abort surfaces as a failure of whatever was running.
            if self.stop_requested() {
                return self.stopped();
            }
            self.worker.lane.go_offline();
            if !is_retryable(error, self.ever_live) {
                return self.fail(error.failure);
            }
            if !self.apply(lost) {
                return self.fail(StreamFailure::Internal);
            }
            let DestinationState::Reconnecting { attempt } = self.state else {
                // The attempts ran out.
                return self.fail(error.failure);
            };
            let unit = self
                .worker
                .jitter
                .unit(self.worker.lane.destination(), attempt);
            let next_delay = self
                .worker
                .settings
                .reconnect
                .jittered_delay_before(attempt, unit)
                .unwrap_or_default();
            self.set_status(LinkStatus::Reconnecting {
                attempt,
                next_delay,
                reason: error.failure,
            });
            if self.worker.lane.wait_closed(next_delay) || self.worker.abort.is_aborted() {
                return self.stopped();
            }
        }
    }

    /// The command for the loss of the live connection: the count starts
    /// again only when it stayed live for the configured time.
    fn live_connection_lost(&self) -> DestinationCommand {
        match self.live {
            Some((since, after_attempt)) if since.elapsed() < self.worker.settings.stable_after => {
                DestinationCommand::ConnectionLostEarly { after_attempt }
            }
            _ => DestinationCommand::ConnectionLost,
        }
    }

    fn stop_requested(&self) -> bool {
        self.worker.lane.is_closed() || self.worker.abort.is_aborted()
    }

    /// Apply `command`; `false` when the state machine refuses it.
    fn apply(&mut self, command: DestinationCommand) -> bool {
        match self.state.apply(command, &self.worker.settings.reconnect) {
            Ok(next) => {
                self.state = next;
                true
            }
            Err(error) => {
                warn!(
                    destination = self.worker.lane.destination().get(),
                    %error,
                    "stream destination state machine refused a command"
                );
                false
            }
        }
    }

    fn set_status(&self, status: LinkStatus) {
        let destination = self.worker.lane.destination().get();
        match status {
            LinkStatus::Live { .. } => debug!(destination, ?status, "stream destination"),
            LinkStatus::Reconnecting { reason, .. } | LinkStatus::Failed { reason } => {
                warn!(destination, ?status, %reason, "stream destination");
            }
            _ => info!(destination, ?status, "stream destination"),
        }
        self.worker.lane.update(|info| info.set_status(status));
        self.worker.hub.broadcast(self.worker.lane.status());
    }

    /// Stopping, then Stopped.
    fn stopped(&mut self) {
        self.worker.lane.go_offline();
        if self.state != DestinationState::Stopping {
            if self.apply(DestinationCommand::Stop) {
                self.set_status(LinkStatus::Stopping);
            } else {
                return self.fail(StreamFailure::Internal);
            }
        }
        if self.apply(DestinationCommand::Closed) {
            self.set_status(LinkStatus::Stopped);
        } else {
            self.fail(StreamFailure::Internal);
        }
    }

    fn fail(&mut self, reason: StreamFailure) {
        self.worker.lane.go_offline();
        self.state = DestinationState::Failed;
        self.set_status(LinkStatus::Failed { reason });
    }

    /// Send from the queue until the connection fails or the session
    /// stops.
    fn publish(&mut self, mut connection: Box<dyn PublishConnection>) -> Ended {
        if !self.worker.lane.go_live() {
            // The session began stopping during the connection attempt.
            self.close(connection);
            return Ended::Stop;
        }
        let attempt = match self.state {
            DestinationState::Reconnecting { attempt } => attempt,
            _ => 0,
        };
        if !self.apply(DestinationCommand::Connected) {
            self.close(connection);
            return Ended::Lost(PublishError::fatal(StreamFailure::Internal));
        }
        self.live = Some((Instant::now(), attempt));
        if attempt > 0 {
            self.worker.lane.update(|info| info.reconnects += 1);
        }
        self.ever_live = true;
        if self.worker.lane.is_fed() {
            // A cursor feeds the lane: it seeks a stored keyframe, the
            // live encoder is not asked (TASK.md 17.4c).
            self.worker.lane.ask_seek();
        } else {
            self.worker.keyframe_wanted.store(true, Ordering::SeqCst);
        }
        self.set_live(0);

        let mut meter = Meter::new();
        let mut stopping = false;
        loop {
            let result = match self.worker.lane.next(self.worker.settings.idle_interval) {
                Next::Packet { packet, closing } => {
                    if closing && !stopping {
                        stopping = self.begin_stopping();
                    }
                    let result = connection.send(&packet);
                    if result.is_ok() {
                        self.count_sent(&packet, connection.bytes_sent());
                    }
                    result
                }
                Next::Idle => connection.service(),
                Next::Drained => {
                    if !stopping {
                        self.begin_stopping();
                    }
                    self.close(connection);
                    return Ended::Stop;
                }
            };
            if let Err(error) = result {
                self.end_connection(connection.as_ref());
                return if stopping || self.stop_requested() {
                    Ended::Stop
                } else {
                    debug!(
                        destination = self.worker.lane.destination().get(),
                        reason = %error,
                        "stream connection ended"
                    );
                    Ended::Lost(error)
                };
            }
            // A lane a cursor feeds is behind the live encoder: a keyframe
            // made now would not reach the receiver that asked.
            if connection.take_keyframe_request() && !self.worker.lane.is_fed() {
                self.worker.keyframe_wanted.store(true, Ordering::SeqCst);
            }
            if !stopping && meter.due(self.worker.settings.status_interval) {
                let kbps = meter.take(connection.bytes_sent());
                self.set_live(kbps);
            }
        }
    }

    fn set_live(&self, bitrate_kbps: u32) {
        // The lane fills in the drop counters and the congestion flag.
        self.set_status(LinkStatus::Live {
            bitrate_kbps,
            dropped_frames: 0,
            congested: false,
        });
    }

    /// Enter Stopping; `true` when the state machine allowed it.
    fn begin_stopping(&mut self) -> bool {
        if self.apply(DestinationCommand::Stop) {
            self.set_status(LinkStatus::Stopping);
            true
        } else {
            false
        }
    }

    fn count_sent(&self, packet: &StreamPacket, connection_bytes: u64) {
        let bytes = self.bytes_before + connection_bytes;
        self.worker.lane.update(|info| {
            match packet.track {
                Track::Video => info.video_frames_sent += 1,
                Track::Audio(_) => info.audio_packets_sent += 1,
            }
            info.bytes_sent = bytes;
        });
    }

    /// Account for the bytes of a connection that ends.
    fn end_connection(&mut self, connection: &dyn PublishConnection) {
        self.bytes_before += connection.bytes_sent();
        let bytes = self.bytes_before;
        self.worker.lane.update(|info| info.bytes_sent = bytes);
    }

    /// Unpublish and close, unless the session was aborted: then the
    /// socket is already shut down and the connection is only dropped.
    fn close(&mut self, connection: Box<dyn PublishConnection>) {
        self.end_connection(connection.as_ref());
        if self.worker.abort.is_aborted() {
            return;
        }
        if let Err(error) = connection.finish() {
            debug!(
                destination = self.worker.lane.destination().get(),
                reason = %error,
                "stream connection did not close cleanly"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_rules_override_the_transport_where_they_must() {
        use StreamFailure as F;
        for failure in [
            F::NotConfigured,
            F::UnsupportedProtocol,
            F::UnsupportedCodec,
            F::InvalidServerUrl,
            F::Certificate,
            F::PluginRefused,
            F::Internal,
        ] {
            assert!(
                !is_retryable(PublishError::retryable(failure), true),
                "{failure:?}"
            );
        }
        assert!(!is_retryable(PublishError::fatal(F::Rejected), false));
        assert!(!is_retryable(PublishError::retryable(F::Rejected), false));
        assert!(is_retryable(PublishError::fatal(F::Rejected), true));
        for failure in [
            F::HostNotFound,
            F::ConnectionRefused,
            F::TimedOut,
            F::ConnectionLost,
            F::Stalled,
            F::Tls,
            F::Handshake,
            F::Protocol,
            F::PluginNotRunning,
            F::PluginBehind,
        ] {
            assert!(
                is_retryable(PublishError::retryable(failure), false),
                "{failure:?}"
            );
            assert!(
                !is_retryable(PublishError::fatal(failure), true),
                "{failure:?}"
            );
        }
    }

    #[test]
    fn the_meter_measures_kilobits_per_second() {
        let mut meter = Meter {
            since: Instant::now().checked_sub(Duration::from_secs(2)).unwrap(),
            bytes: 1_000,
        };
        assert!(meter.due(Duration::from_secs(1)));
        // 250 000 bytes in about 2 s: about 1000 kbit/s.
        let kbps = meter.take(251_000);
        assert!((990..=1_000).contains(&kbps), "{kbps}");
        assert!(!meter.due(Duration::from_secs(1)));
        assert_eq!(meter.bytes, 251_000);
        // A counter that went down never underflows.
        assert_eq!(meter.take(0), 0);
    }
}
