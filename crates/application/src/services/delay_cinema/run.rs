//! A thread that plays stored content at another speed a few seconds
//! ahead of the lanes that send it (`TASK.md` 17.7a, 17.7d; ADR-0301).
//!
//! [`Cinema`] holds what a run needs: the stream's encoders and the
//! decoders of what it encodes. [`Cinema::start`] begins a run of the
//! content from one stored keyframe; lanes that ask for the same run at the
//! same time share it, so channels in step cost one decoder and one
//! encoder together. Each reads it through a [`RunReader`], which never
//! waits: what is not made yet is not there, and a run that falls behind
//! or fails says so, and the controller plays stored packets instead.
//!
//! The run ends at a stored keyframe, where the untouched content goes on
//! ([`RunEnd`]).

use std::collections::VecDeque;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread::JoinHandle;
use std::time::Duration;

use bytes::Bytes;
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::Timestamp;
use tracing::{error, info, warn};

use super::retimer::{RetimeError, Retimed, Retimer, Retiming, TrackCodecs};
use crate::ports::decoding::{AudioDecoding, DecodedVideo, VideoDecoding};
use crate::ports::muxing::TrackConfig;
use crate::services::delay_protection::clip::ClipEncoders;
use crate::services::delay_timeline::Track;
use crate::services::live::delay::SchedulerThreads;
use crate::services::packet_store::{Cursor, KeyframeEntry, PacketStore, Read};

/// How far ahead of what plays a run is made.
pub const AHEAD: Duration = Duration::from_secs(3);
/// How much of a run is made before it can begin.
pub const READY: Duration = Duration::from_secs(1);
/// How late a run may be before it counts as failed.
pub const LATE: Duration = Duration::from_millis(500);
/// Played packets are kept this long for the other channels of a run.
const KEPT: Duration = Duration::from_secs(2);
/// Delay a catch-up leaves above its target: the stretched sound reads a
/// little ahead of the picture.
pub const MARGIN: Duration = Duration::from_millis(200);
/// How long the thread sleeps when it is far enough ahead or the content is
/// not stored yet.
const NAP: Duration = Duration::from_millis(5);

fn nanos(duration: Duration) -> i64 {
    i64::try_from(duration.as_nanos()).unwrap_or(i64::MAX)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Every critical section leaves a valid value before anything that
    // can panic.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Where a run stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Until {
    /// Before the keyframe at this position.
    Position(u64),
    /// At the last keyframe that leaves the output at least the target
    /// behind the capture, `lag_ns` behind being where the run begins.
    Lag {
        /// The delay when the run begins, in nanoseconds.
        lag_ns: i64,
        /// The delay to reach, in nanoseconds.
        target_ns: i64,
    },
}

/// What a run plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunSpec {
    /// The keyframe it begins at.
    pub start: KeyframeEntry,
    /// Where it stops.
    pub until: Until,
    /// How it is played.
    pub retiming: Retiming,
    /// The stream's audio tracks.
    pub audio: usize,
}

impl RunSpec {
    /// Whether the run stops at a keyframe captured at `capture_ns` at
    /// `position`, the one before it having been captured at `before_ns`.
    fn stops_at(&self, position: u64, capture_ns: i64, before_ns: i64) -> bool {
        match self.until {
            Until::Position(end) => position >= end,
            Until::Lag { lag_ns, target_ns } => {
                let played = capture_ns.saturating_sub(self.start.capture.ticks);
                let removed =
                    |content: i64| content.saturating_sub(self.retiming.speed.played_ns(content));
                // Another group of pictures as long as the last would go
                // below the target.
                let more = capture_ns.saturating_sub(before_ns).max(0);
                let left = lag_ns.saturating_sub(removed(played.saturating_add(more)));
                left < target_ns.saturating_add(nanos(MARGIN))
            }
        }
    }
}

/// How a run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunEnd {
    /// The stored keyframe the untouched content goes on at.
    pub resume: KeyframeEntry,
    /// How long the run plays, in nanoseconds.
    pub length_ns: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Status {
    Making,
    Done(RunEnd),
    /// Why.
    Failed(String),
}

/// The packets of one track not let go of yet.
#[derive(Debug, Default)]
struct Queue {
    packets: VecDeque<Arc<Retimed>>,
    /// Packets let go of.
    gone: u64,
}

#[derive(Debug)]
struct State {
    status: Status,
    /// The video, then each audio track.
    queues: Vec<Queue>,
    /// How much of the output is made, in nanoseconds.
    made_ns: i64,
    /// The furthest any reader played, in nanoseconds; `None` before one
    /// began.
    played_ns: Option<i64>,
}

#[derive(Debug)]
struct Shared {
    state: Mutex<State>,
    stop: AtomicBool,
}

/// One run; it stops when its last reader is dropped.
#[derive(Debug)]
struct Run {
    shared: Arc<Shared>,
}

impl Drop for Run {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
    }
}

/// What a reader finds.
#[derive(Debug, Clone)]
pub enum Next {
    /// A packet due.
    Packet(Arc<Retimed>),
    /// Nothing is due yet.
    Wait,
    /// Everything was played.
    Ended(RunEnd),
    /// The run failed or fell behind: what is stored must play instead.
    Failed,
}

/// Reads a run for one lane.
#[derive(Debug)]
pub struct RunReader {
    run: Arc<Run>,
    /// The next packet of each track.
    next: Vec<u64>,
}

impl RunReader {
    fn new(run: Arc<Run>) -> Self {
        let tracks = lock(&run.shared.state).queues.len();
        Self {
            run,
            next: vec![0; tracks],
        }
    }

    /// Whether enough is made to begin; `None` once the run failed.
    #[must_use]
    pub fn ready(&self) -> Option<bool> {
        let state = lock(&self.run.shared.state);
        match state.status {
            Status::Failed(_) => None,
            Status::Done(_) => Some(true),
            Status::Making => Some(state.made_ns >= nanos(READY)),
        }
    }

    /// Why the run failed; `None` while it did not.
    #[must_use]
    pub fn problem(&self) -> Option<String> {
        match &lock(&self.run.shared.state).status {
            Status::Failed(why) => Some(why.clone()),
            Status::Making | Status::Done(_) => None,
        }
    }

    /// How much of the output is made, in nanoseconds.
    #[must_use]
    pub fn made_ns(&self) -> i64 {
        lock(&self.run.shared.state).made_ns
    }

    /// Whether the run made everything it plays.
    #[cfg(test)]
    pub(super) fn is_made(&self) -> bool {
        matches!(lock(&self.run.shared.state).status, Status::Done(_))
    }

    /// The next packet due `played_ns` after the output began.
    pub fn next(&mut self, played_ns: i64) -> Next {
        let mut state = lock(&self.run.shared.state);
        let state = &mut *state;
        state.played_ns = Some(state.played_ns.unwrap_or(0).max(played_ns));
        if matches!(state.status, Status::Failed(_)) {
            return Next::Failed;
        }
        // The earliest due of every track, so that sound and picture leave
        // together.
        let mut due: Option<(usize, i64)> = None;
        for (track, (queue, next)) in state.queues.iter().zip(&self.next).enumerate() {
            let Some(at) = next.checked_sub(queue.gone) else {
                // Let go of before this reader played it.
                return Next::Failed;
            };
            let packet = usize::try_from(at)
                .ok()
                .and_then(|at| queue.packets.get(at));
            if let Some(packet) = packet.filter(|packet| packet.at_ns <= played_ns) {
                if due.is_none_or(|(_, at_ns)| packet.at_ns < at_ns) {
                    due = Some((track, packet.at_ns));
                }
            }
        }
        if let Some((track, _)) = due {
            let queue = &mut state.queues[track];
            let at = usize::try_from(self.next[track] - queue.gone).unwrap_or(usize::MAX);
            let packet = Arc::clone(&queue.packets[at]);
            self.next[track] += 1;
            let old = played_ns.saturating_sub(nanos(KEPT));
            while queue.packets.front().is_some_and(|p| p.at_ns < old)
                && self.next[track] > queue.gone + 1
            {
                queue.packets.pop_front();
                queue.gone += 1;
            }
            return Next::Packet(packet);
        }
        match state.status {
            Status::Done(end) if played_ns >= end.length_ns => Next::Ended(end),
            Status::Making if played_ns > state.made_ns.saturating_add(nanos(LATE)) => {
                warn!("the replayed content is not made in time");
                Next::Failed
            }
            _ => Next::Wait,
        }
    }
}

/// The codecs of the Cinematic effects and the runs that use them; see the
/// module documentation. Dropping it stops every run and waits for their
/// threads.
pub struct Cinema {
    encoders: ClipEncoders,
    video: Arc<dyn VideoDecoding>,
    audio: Arc<dyn AudioDecoding>,
    threads: Arc<dyn SchedulerThreads>,
    runs: Mutex<Vec<(RunSpec, Weak<Run>)>>,
    working: Mutex<Vec<(Weak<Shared>, JoinHandle<()>)>>,
}

impl fmt::Debug for Cinema {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Cinema")
            .field("runs", &lock(&self.runs).len())
            .finish_non_exhaustive()
    }
}

impl Drop for Cinema {
    fn drop(&mut self) {
        for (shared, thread) in lock(&self.working).drain(..) {
            if let Some(shared) = shared.upgrade() {
                shared.stop.store(true, Ordering::Release);
            }
            if thread.join().is_err() {
                error!("a replay's thread panicked");
            }
        }
    }
}

impl Cinema {
    /// Effects over the stream `encoders` belong to, decoded by `video` and
    /// `audio`. Nothing opens until a run starts.
    #[must_use]
    pub fn new(
        encoders: ClipEncoders,
        video: Arc<dyn VideoDecoding>,
        audio: Arc<dyn AudioDecoding>,
        threads: Arc<dyn SchedulerThreads>,
    ) -> Self {
        Self {
            encoders,
            video,
            audio,
            threads,
            runs: Mutex::default(),
            working: Mutex::default(),
        }
    }

    /// Read `spec` of `store`, whose content is held `behind` the newest;
    /// the run begun already when one that nothing was read of yet plays
    /// the same. `None` when no cursor or thread could be had.
    pub fn start(
        &self,
        store: &PacketStore,
        spec: RunSpec,
        behind: StreamDelay,
    ) -> Option<RunReader> {
        let mut runs = lock(&self.runs);
        runs.retain(|(_, run)| run.strong_count() > 0);
        let begun = runs
            .iter()
            .filter(|(of, _)| *of == spec)
            .filter_map(|(_, run)| run.upgrade())
            .find(|run| {
                let state = lock(&run.shared.state);
                !matches!(state.status, Status::Failed(_)) && state.played_ns.is_none()
            });
        if let Some(run) = begun {
            return Some(RunReader::new(run));
        }
        let cursor = store
            .open_cursor(behind)
            .inspect_err(|error| warn!(%error, "no reader is free for a replay"))
            .ok()?;
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                status: Status::Making,
                queues: (0..=spec.audio).map(|_| Queue::default()).collect(),
                made_ns: 0,
                played_ns: None,
            }),
            stop: AtomicBool::new(false),
        });
        let work = Work {
            store: store.clone(),
            cursor,
            spec,
            encoders: self.encoders.clone(),
            video: Arc::clone(&self.video),
            audio: Arc::clone(&self.audio),
            shared: Arc::clone(&shared),
        };
        let thread = self
            .threads
            .spawn(Box::new(move || work.run()))
            .inspect_err(|error| warn!(%error, "a replay's thread did not start"))
            .ok()?;
        let mut working = lock(&self.working);
        working.retain(|(_, thread)| !thread.is_finished());
        working.push((Arc::downgrade(&shared), thread));
        let run = Arc::new(Run { shared });
        runs.push((spec, Arc::downgrade(&run)));
        Some(RunReader::new(run))
    }
}

/// The thread's work.
struct Work {
    store: PacketStore,
    cursor: Cursor,
    spec: RunSpec,
    encoders: ClipEncoders,
    video: Arc<dyn VideoDecoding>,
    audio: Arc<dyn AudioDecoding>,
    shared: Arc<Shared>,
}

impl Work {
    fn run(mut self) {
        match self.play() {
            Ok(Some(end)) => lock(&self.shared.state).status = Status::Done(end),
            // Stopped with the stream: a reader left has nothing more.
            Ok(None) => {
                lock(&self.shared.state).status = Status::Failed("the stream ended".to_owned());
            }
            Err(error) => {
                warn!(%error, "content could not be replayed at another speed");
                lock(&self.shared.state).status = Status::Failed(error.to_string());
            }
        }
    }

    fn stopped(&self) -> bool {
        self.shared.stop.load(Ordering::Acquire)
    }

    /// The codecs of the run, checked against the connection's.
    fn open(&self) -> Result<Retimer, RetimeError> {
        let failed = |error: &dyn fmt::Display| RetimeError(error.to_string());
        let tracks = self
            .store
            .epoch_tracks(self.spec.start.epoch)
            .ok_or_else(|| failed(&"the stream's tracks are not known any more"))?;
        let Some((TrackConfig::Video(video), sounds)) = tracks.split_first() else {
            return Err(failed(&"the stream has no video first"));
        };
        let decoder = self
            .video
            .open(&DecodedVideo {
                codec: video.codec,
                width: video.width,
                height: video.height,
                frame_rate: video.frame_rate,
                color_space: video.color_space,
                codec_config: video.codec_config.clone(),
            })
            .map_err(|error| failed(&error))?;
        let mut codecs = Vec::new();
        for track in sounds.iter().take(self.spec.audio) {
            let TrackConfig::Audio(track) = track else {
                return Err(failed(&"the stream's tracks are not sound after the video"));
            };
            let encoder = self
                .encoders
                .open_audio()
                .map_err(|error| failed(&error))?
                .ok_or_else(|| failed(&"the stream's sound cannot be encoded again"))?;
            if encoder.codec_config().as_ref() != track.codec_config.as_ref() {
                return Err(failed(&"the sound would need another configuration"));
            }
            let decoder = self
                .audio
                .open(encoder.config(), track.codec_config.as_ref())
                .map_err(|error| failed(&error))?;
            codecs.push(TrackCodecs { decoder, encoder });
        }
        let studio = self.encoders.open().map_err(|error| failed(&error))?;
        let retimer = Retimer::new(
            studio,
            decoder,
            codecs,
            self.spec.start.pts,
            self.spec.retiming,
        )?;
        if !retimer.makes_video_of(video.codec_config.as_ref()) {
            return Err(failed(&"the video would need another configuration"));
        }
        Ok(retimer)
    }

    /// Play the content until the run ends; `None` when it was stopped.
    fn play(&mut self) -> Result<Option<RunEnd>, RetimeError> {
        let failed = |error: &dyn fmt::Display| RetimeError(error.to_string());
        let start = self.spec.start;
        self.seek();
        let mut retimer = self.open()?;
        let mut payload = Vec::new();
        let mut before_ns = start.capture.ticks;
        let mut begun = false;
        loop {
            if self.stopped() {
                return Ok(None);
            }
            if self.far_ahead() {
                std::thread::sleep(NAP);
                continue;
            }
            let record = match self
                .cursor
                .next(&mut payload)
                .map_err(|error| failed(&error))?
            {
                Read::Pending => {
                    std::thread::sleep(NAP);
                    continue;
                }
                Read::Epoch(_) => continue,
                Read::Gap(gap) if gap.position < start.position => continue,
                Read::Gap(_) => return Err(failed(&"packets are missing from the content")),
                Read::Packet(record) => record,
            };
            if record.epoch != start.epoch {
                if record.position < start.position {
                    continue;
                }
                return Err(failed(&"the encoder restarted in the content"));
            }
            let packet = record.packet(Bytes::copy_from_slice(&payload));
            let capture_ns = record.capture.ticks;
            if record.track > 0 {
                retimer.audio(record.track - 1, &packet, capture_ns)?;
            } else if record.position >= start.position {
                if record.is_keyframe && begun {
                    if self.spec.stops_at(record.position, capture_ns, before_ns) {
                        retimer.finish()?;
                        let end = RunEnd {
                            resume: KeyframeEntry {
                                epoch: record.epoch,
                                position: record.position,
                                capture: record.capture,
                                pts: record.pts,
                                dts: record.dts,
                            },
                            length_ns: retimer.length_ns(),
                        };
                        self.publish(&mut retimer);
                        info!(
                            seconds = end.length_ns / 1_000_000_000,
                            "content was played again at another speed"
                        );
                        return Ok(Some(end));
                    }
                    before_ns = capture_ns;
                }
                begun = true;
                retimer.video(&packet, capture_ns)?;
            }
            self.publish(&mut retimer);
        }
    }

    /// Read from the keyframe before the first, for the sound stored a
    /// little before it.
    fn seek(&mut self) {
        let start = self.spec.start;
        let before = Timestamp::from_nanos(start.capture.ticks.saturating_sub(1));
        match self.store.keyframe_at_or_before(before, None) {
            Some(entry) if entry.position < start.position => {
                self.cursor.seek_keyframe_from(entry.position, None);
            }
            _ => {
                self.cursor.seek_keyframe_from(start.position, None);
            }
        }
    }

    fn far_ahead(&self) -> bool {
        let state = lock(&self.shared.state);
        let played = state.played_ns.unwrap_or(0);
        state.made_ns.saturating_sub(played) >= nanos(AHEAD)
    }

    fn publish(&self, retimer: &mut Retimer) {
        let mut state = lock(&self.shared.state);
        for made in retimer.made() {
            let queue = match made.track {
                Track::Video => 0,
                Track::Audio(index) => usize::from(index) + 1,
            };
            if queue == 0 {
                state.made_ns = state.made_ns.max(made.at_ns);
            }
            if let Some(queue) = state.queues.get_mut(queue) {
                queue.packets.push_back(Arc::new(made));
            }
        }
    }
}
