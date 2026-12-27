//! What one destination shares between the producers, its worker and the
//! status readers, and the hub that publishes every destination's status.
//!
//! Lock rules: a [`Lane`] has two mutexes, the queue and the link
//! information, and no code path holds both, or a lane lock and a hub
//! lock, at the same time. Producers only take the queue lock; the worker
//! holds it only to pop or to wait on the condition variable, never while
//! it sends.

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crossbeam_channel::{bounded, Receiver, Sender, TrySendError};
use openrecord_domain::ids::DestinationId;

use super::audio::route;
use super::queue::{PacketQueue, Pushed};
use crate::ports::streaming::{DestinationStatus, LinkStatus, OutputCounters, StreamPacket};
use crate::services::delay_timeline::GivenBefore;

/// Capacity of each status subscription.
pub(crate) const SUBSCRIPTION_CAPACITY: usize = 64;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Every critical section leaves its data consistent before anything
    // in it can panic, so a poisoned lock is still usable.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The worker's side of a destination's status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LinkInfo {
    pub status: LinkStatus,
    pub bytes_sent: u64,
    pub video_frames_sent: u64,
    pub audio_packets_sent: u64,
    pub reconnects: u64,
    /// When the status last became [`LinkStatus::Live`].
    pub live_since: Option<Instant>,
    /// When the bitrate of the live status was measured.
    pub measured_at: Option<Instant>,
}

/// How old a measured bitrate may be and still be shown. The worker
/// measures between two sends, so a network that takes nothing more also
/// holds the measure back: past this, nothing leaves, and the bitrate
/// reads 0 instead of the last one until the connection is given up.
const BITRATE_HOLDS: Duration = Duration::from_secs(3);

impl LinkInfo {
    /// Show `status`, keeping when the destination went live.
    pub(crate) fn set_status(&mut self, status: LinkStatus) {
        if matches!(status, LinkStatus::Live { .. }) {
            let now = Instant::now();
            self.live_since.get_or_insert(now);
            self.measured_at = Some(now);
        } else {
            self.live_since = None;
            self.measured_at = None;
        }
        self.status = status;
    }
}

/// What the worker gets from [`Lane::next`].
#[derive(Debug)]
pub(crate) enum Next {
    /// A packet to send; `closing` once the session is stopping.
    Packet { packet: StreamPacket, closing: bool },
    /// Nothing arrived before the timeout.
    Idle,
    /// The session is stopping and the queue is empty.
    Drained,
}

/// One destination: its queue, its worker's status, and the condition
/// variable the worker waits on.
pub(crate) struct Lane {
    destination: DestinationId,
    /// Where each of the stream's audio tracks goes in this lane's layout
    /// (see [`route`]); empty when every track keeps its index.
    audio_map: Box<[Option<u8>]>,
    queue: Mutex<PacketQueue>,
    ready: Condvar,
    link: Mutex<LinkInfo>,
    /// Whether a cursor of the packet store feeds the lane instead of the
    /// producers (TASK.md 17.4c, ADR-0231): set before the lane's first
    /// worker starts, or while it streams when a delay is asked then
    /// (ADR-0300). Never cleared.
    fed: AtomicBool,
    /// Whether the lane went live or was resynced since its feed last
    /// looked, so the feed must seek a stored keyframe.
    seek: AtomicBool,
}

impl fmt::Debug for Lane {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Lane")
            .field("destination", &self.destination)
            .finish_non_exhaustive()
    }
}

impl Lane {
    pub(crate) fn new(destination: DestinationId, queue: PacketQueue, status: LinkStatus) -> Self {
        Self {
            destination,
            audio_map: Box::new([]),
            queue: Mutex::new(queue),
            ready: Condvar::new(),
            link: Mutex::new(LinkInfo {
                status,
                bytes_sent: 0,
                video_frames_sent: 0,
                audio_packets_sent: 0,
                reconnects: 0,
                live_since: None,
                measured_at: None,
            }),
            fed: AtomicBool::new(false),
            seek: AtomicBool::new(false),
        }
    }

    /// The lane, publishing the stream's audio track `i` as its own
    /// track `map[i]` and leaving out a track mapped to `None`.
    pub(crate) fn with_audio_map(mut self, map: Box<[Option<u8>]>) -> Self {
        self.audio_map = map;
        self
    }

    pub(crate) fn destination(&self) -> DestinationId {
        self.destination
    }

    /// Offer a producer's packet to the queue, renumbered for this lane's
    /// audio tracks. Never waits on the worker. Ignored once a cursor
    /// feeds the lane.
    pub(crate) fn push(&self, packet: StreamPacket) -> Pushed {
        self.offer(packet, false)
    }

    /// Offer a packet of the lane's cursor feed ([`Self::hand_to_cursor`]);
    /// ignored unless a cursor feeds the lane.
    pub(crate) fn push_fed(&self, packet: StreamPacket) -> Pushed {
        self.offer(packet, true)
    }

    fn offer(&self, packet: StreamPacket, fed: bool) -> Pushed {
        let Some(packet) = route(&self.audio_map, packet) else {
            return Pushed::Ignored;
        };
        // Read under the queue's lock, so nothing of the producers' joins
        // the queue once a cursor took the lane over.
        let mut queue = lock(&self.queue);
        if self.fed.load(Ordering::SeqCst) != fed {
            return Pushed::Ignored;
        }
        let outcome = queue.push(packet);
        drop(queue);
        if outcome == Pushed::Queued {
            self.ready.notify_one();
        }
        outcome
    }

    /// Let a cursor feed the lane: the producers' packets are ignored and
    /// going live asks the feed for a seek ([`Self::wants_seek`]) instead
    /// of asking the encoder for a keyframe. `None` when a cursor already
    /// feeds the lane, else what the producers gave it, by the stream's
    /// audio tracks: nothing before the lane's first worker starts.
    pub(crate) fn hand_to_cursor(&self) -> Option<GivenBefore> {
        let queue = lock(&self.queue);
        if self.fed.swap(true, Ordering::SeqCst) {
            return None;
        }
        let audio = if self.audio_map.is_empty() {
            (1..=queue.layout_audio())
                .map(|slot| queue.given(slot))
                .collect()
        } else {
            self.audio_map
                .iter()
                .map(|own| own.and_then(|own| queue.given(1 + usize::from(own))))
                .collect()
        };
        Some(GivenBefore {
            video: queue.given(0),
            audio,
        })
    }

    /// Whether a cursor feeds the lane.
    pub(crate) fn is_fed(&self) -> bool {
        self.fed.load(Ordering::SeqCst)
    }

    /// Ask the lane's feed to seek a stored keyframe.
    pub(crate) fn ask_seek(&self) {
        self.seek.store(true, Ordering::SeqCst);
    }

    /// Whether a seek was asked since the last call. Reading clears it.
    pub(crate) fn wants_seek(&self) -> bool {
        self.seek.swap(false, Ordering::SeqCst)
    }

    /// The next packet, waiting at most `timeout`.
    pub(crate) fn next(&self, timeout: Duration) -> Next {
        let deadline = Instant::now().checked_add(timeout);
        let mut queue = lock(&self.queue);
        loop {
            if let Some(packet) = queue.pop() {
                return Next::Packet {
                    packet,
                    closing: queue.is_closed(),
                };
            }
            if queue.is_closed() {
                return Next::Drained;
            }
            let now = Instant::now();
            let remaining = match deadline {
                Some(deadline) if now >= deadline => return Next::Idle,
                Some(deadline) => deadline - now,
                // A timeout too long to represent: wait in long steps.
                None => Duration::from_secs(3_600),
            };
            queue = self
                .ready
                .wait_timeout(queue, remaining)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Wait until the lane is closed or `timeout` passes; returns whether
    /// it is closed.
    pub(crate) fn wait_closed(&self, timeout: Duration) -> bool {
        let deadline = Instant::now().checked_add(timeout);
        let mut queue = lock(&self.queue);
        loop {
            if queue.is_closed() {
                return true;
            }
            let now = Instant::now();
            let remaining = match deadline {
                Some(deadline) if now >= deadline => return false,
                Some(deadline) => deadline - now,
                // A delay too long to represent: wait in long steps.
                None => Duration::from_secs(3_600),
            };
            queue = self
                .ready
                .wait_timeout(queue, remaining)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Accept nothing more and wake the worker. With `discard`, what is
    /// queued is dropped too. Returns whether the destination was live,
    /// checked atomically with the close.
    pub(crate) fn close(&self, discard: bool) -> bool {
        let live = {
            let mut queue = lock(&self.queue);
            let live = queue.is_live();
            queue.close();
            if discard {
                queue.go_offline();
            }
            live
        };
        self.ready.notify_all();
        live
    }

    /// Whether [`Self::close`] was called.
    pub(crate) fn is_closed(&self) -> bool {
        lock(&self.queue).is_closed()
    }

    /// Undo [`Self::close`] once the lane's worker ended: the lane takes
    /// packets again, offline until a new worker connects it.
    pub(crate) fn reopen(&self) {
        lock(&self.queue).reopen();
    }

    /// Open the queue for a new connection, unless the lane is closed;
    /// returns whether it opened.
    pub(crate) fn go_live(&self) -> bool {
        let mut queue = lock(&self.queue);
        if queue.is_closed() {
            return false;
        }
        queue.go_live();
        true
    }

    /// Discard what is queued and every packet until the next
    /// [`Self::go_live`].
    pub(crate) fn go_offline(&self) {
        lock(&self.queue).go_offline();
    }

    /// Carry `carried` audio tracks from now on. Only for a lane that is
    /// offline, before a new worker connects it.
    pub(crate) fn carry_audio(&self, carried: usize) {
        lock(&self.queue).carry_audio(carried);
    }

    /// Bytes sent so far, by every worker the lane had.
    pub(crate) fn bytes_sent(&self) -> u64 {
        lock(&self.link).bytes_sent
    }

    /// Change the worker's side of the status.
    pub(crate) fn update(&self, change: impl FnOnce(&mut LinkInfo)) {
        change(&mut lock(&self.link));
    }

    /// The current status, with the queue's counters read now.
    pub(crate) fn status(&self) -> DestinationStatus {
        self.status_at(Instant::now())
    }

    fn status_at(&self, now: Instant) -> DestinationStatus {
        let info = *lock(&self.link);
        let (queued, congested) = {
            let queue = lock(&self.queue);
            (queue.counters(), queue.congested())
        };
        let mut counters = OutputCounters {
            bytes_sent: info.bytes_sent,
            video_frames_sent: info.video_frames_sent,
            audio_packets_sent: info.audio_packets_sent,
            reconnects: info.reconnects,
            ..OutputCounters::default()
        };
        queued.apply(&mut counters);
        let (status, live_for) = match info.status {
            LinkStatus::Live { bitrate_kbps, .. } => (
                LinkStatus::Live {
                    bitrate_kbps: match info.measured_at {
                        Some(at) if now.saturating_duration_since(at) > BITRATE_HOLDS => 0,
                        _ => bitrate_kbps,
                    },
                    dropped_frames: counters.dropped_frames(),
                    congested,
                },
                Some(
                    info.live_since
                        .map_or(Duration::ZERO, |since| since.elapsed()),
                ),
            ),
            other => (other, None),
        };
        DestinationStatus {
            destination: self.destination,
            status,
            counters,
            live_for,
        }
    }
}

/// The status of every destination of the current or last stream, and
/// the subscribers to its changes.
#[derive(Default)]
pub(crate) struct StatusHub {
    lanes: Mutex<Vec<Arc<Lane>>>,
    subscribers: Mutex<Vec<Sender<DestinationStatus>>>,
}

impl fmt::Debug for StatusHub {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StatusHub")
            .field("destinations", &lock(&self.lanes).len())
            .field("subscribers", &lock(&self.subscribers).len())
            .finish()
    }
}

impl StatusHub {
    /// Show the destinations of a new stream from now on.
    pub(crate) fn replace(&self, lanes: Vec<Arc<Lane>>) {
        *lock(&self.lanes) = lanes;
    }

    /// The latest status of every destination, in order.
    pub(crate) fn statuses(&self) -> Vec<DestinationStatus> {
        let lanes = lock(&self.lanes).clone();
        lanes.iter().map(|lane| lane.status()).collect()
    }

    /// A new bounded subscription.
    pub(crate) fn subscribe(&self) -> Receiver<DestinationStatus> {
        let (sender, receiver) = bounded(SUBSCRIPTION_CAPACITY);
        lock(&self.subscribers).push(sender);
        receiver
    }

    /// Send `status` to every subscriber that has room; forget the ones
    /// that went away.
    pub(crate) fn broadcast(&self, status: DestinationStatus) {
        lock(&self.subscribers).retain(|subscriber| {
            !matches!(
                subscriber.try_send(status),
                Err(TrySendError::Disconnected(_))
            )
        });
    }
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;
    use openrecord_media_core::Timestamp;

    use super::super::queue::CongestionPolicy;
    use super::*;
    use crate::ports::encoding::{EncodedPacket, PacketFraming, VideoCodec};
    use crate::ports::streaming::StreamFailure;

    fn key(ms: i64) -> StreamPacket {
        StreamPacket::video(EncodedPacket {
            video_codec: Some(VideoCodec::H264),
            framing: PacketFraming::AnnexB,
            data: Bytes::from_static(&[0; 50]),
            pts: Timestamp::new(ms, 1_000),
            dts: Timestamp::new(ms, 1_000),
            is_keyframe: true,
        })
    }

    fn lane() -> Lane {
        Lane::new(
            DestinationId::from_raw(4),
            PacketQueue::new(CongestionPolicy::DEFAULT, 0, 0),
            LinkStatus::Connecting,
        )
    }

    #[test]
    fn a_waiting_worker_wakes_for_a_packet_and_for_the_close() {
        let lane = Arc::new(lane());
        assert!(lane.go_live());
        let (taken_tx, taken) = crossbeam_channel::bounded(1);
        let worker = {
            let lane = Arc::clone(&lane);
            std::thread::spawn(move || {
                // A timeout too long to add to an instant must not panic.
                let first = lane.next(Duration::MAX);
                let _ = taken_tx.send(());
                let second = lane.next(Duration::from_secs(10));
                (first, second)
            })
        };
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(lane.push(key(0)), Pushed::Queued);
        // The close comes once the worker has the packet: a fixed sleep
        // here failed on a loaded machine.
        taken
            .recv_timeout(Duration::from_secs(10))
            .expect("the worker takes the packet");
        assert!(lane.close(false), "the lane was live");
        let (first, second) = worker.join().unwrap();
        assert!(
            matches!(first, Next::Packet { closing: false, .. }),
            "{first:?}"
        );
        assert!(matches!(second, Next::Drained), "{second:?}");
        assert!(matches!(lane.next(Duration::ZERO), Next::Drained));
        assert!(!lane.go_live(), "a closed lane does not open again");
    }

    #[test]
    fn idle_waits_time_out_and_closing_ends_a_backoff() {
        let lane = Arc::new(lane());
        let started = Instant::now();
        assert!(matches!(lane.next(Duration::from_millis(30)), Next::Idle));
        assert!(started.elapsed() >= Duration::from_millis(30));
        assert!(!lane.wait_closed(Duration::from_millis(10)));

        let waiter = {
            let lane = Arc::clone(&lane);
            std::thread::spawn(move || {
                let started = Instant::now();
                (lane.wait_closed(Duration::MAX), started.elapsed())
            })
        };
        std::thread::sleep(Duration::from_millis(20));
        assert!(!lane.close(false), "the lane was never live");
        let (closed, elapsed) = waiter.join().unwrap();
        assert!(closed);
        assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");
        assert!(lane.is_closed());
    }

    #[test]
    fn a_closing_packet_is_flagged_and_a_discarding_close_drops_the_queue() {
        let lane = lane();
        assert!(lane.go_live());
        lane.push(key(0));
        lane.push(key(33));
        lane.close(false);
        assert!(matches!(
            lane.next(Duration::ZERO),
            Next::Packet { closing: true, .. }
        ));
        lane.close(true);
        assert!(matches!(lane.next(Duration::ZERO), Next::Drained));
        assert_eq!(lane.status().counters.discarded_offline, 1);
    }

    #[test]
    fn the_status_reads_the_queue_counters_now() {
        let lane = lane();
        lane.update(|info| {
            info.set_status(LinkStatus::Live {
                bitrate_kbps: 1_200,
                dropped_frames: 0,
                congested: false,
            });
            info.bytes_sent = 77;
            info.video_frames_sent = 3;
            info.reconnects = 1;
        });
        assert!(lane.go_live());
        lane.push(key(0));
        let status = lane.status();
        assert_eq!(status.destination, DestinationId::from_raw(4));
        assert_eq!(
            status.status,
            LinkStatus::Live {
                bitrate_kbps: 1_200,
                dropped_frames: 0,
                congested: false
            }
        );
        assert_eq!(status.counters.bytes_sent, 77);
        assert_eq!(status.counters.video_frames_sent, 3);
        assert_eq!(status.counters.reconnects, 1);
        assert_eq!(status.counters.queued_bytes, 50);
        assert!(status.live_for.is_some());
    }

    /// The network takes nothing: the worker is held in a send, and the
    /// bitrate it measured before is not what leaves now.
    #[test]
    fn a_bitrate_no_longer_measured_reads_zero() {
        let lane = lane();
        let kbps = |seconds| match lane
            .status_at(Instant::now() + Duration::from_secs(seconds))
            .status
        {
            LinkStatus::Live { bitrate_kbps, .. } => bitrate_kbps,
            other => panic!("{other:?}"),
        };
        let measured = LinkStatus::Live {
            bitrate_kbps: 6_000,
            dropped_frames: 0,
            congested: false,
        };
        lane.update(|info| info.set_status(measured));
        assert_eq!(kbps(0), 6_000);
        assert_eq!(kbps(5), 0);
        lane.update(|info| info.set_status(measured));
        assert_eq!(kbps(0), 6_000, "measured again");
    }

    #[test]
    fn the_time_live_counts_from_going_live_and_ends_with_it() {
        let lane = lane();
        assert_eq!(lane.status().live_for, None);
        let live = |kbps| LinkStatus::Live {
            bitrate_kbps: kbps,
            dropped_frames: 0,
            congested: false,
        };
        lane.update(|info| info.set_status(live(0)));
        std::thread::sleep(Duration::from_millis(50));
        // A bitrate update keeps the time the destination went live.
        lane.update(|info| info.set_status(live(900)));
        let first = lane.status().live_for.expect("live");
        assert!(first >= Duration::from_millis(50), "{first:?}");
        lane.update(|info| {
            info.set_status(LinkStatus::Reconnecting {
                attempt: 1,
                next_delay: Duration::from_secs(1),
                reason: StreamFailure::ConnectionLost,
            });
        });
        assert_eq!(lane.status().live_for, None);
        let back = Instant::now();
        lane.update(|info| info.set_status(live(0)));
        let again = lane.status().live_for.expect("live again");
        // However late this thread runs, the time counts from going live
        // again, not from the first time.
        assert!(
            again <= back.elapsed(),
            "{again:?} counts from the reconnection"
        );
    }

    #[test]
    fn the_hub_keeps_order_and_feeds_subscribers_without_waiting() {
        let hub = StatusHub::default();
        assert_eq!(hub.statuses(), []);
        let first = Arc::new(lane());
        let second = Arc::new(Lane::new(
            DestinationId::from_raw(9),
            PacketQueue::new(CongestionPolicy::DEFAULT, 0, 0),
            LinkStatus::Failed {
                reason: StreamFailure::NotConfigured,
            },
        ));
        hub.replace(vec![Arc::clone(&first), second]);
        let ids: Vec<u64> = hub
            .statuses()
            .iter()
            .map(|status| status.destination.get())
            .collect();
        assert_eq!(ids, [4, 9]);

        let receiver = hub.subscribe();
        let dropped = hub.subscribe();
        drop(dropped);
        // A full subscription loses updates; nothing blocks.
        for _ in 0..SUBSCRIPTION_CAPACITY + 10 {
            hub.broadcast(first.status());
        }
        assert_eq!(receiver.len(), SUBSCRIPTION_CAPACITY);
        assert_eq!(lock(&hub.subscribers).len(), 1, "the dropped one is gone");
        assert_eq!(receiver.recv().unwrap().destination.get(), 4);
    }
}
