//! The program pipeline's hook into the packet store (TASK.md 17.2c,
//! ADR-0089 § 3, `docs/architecture/instant-delay.md` § 3.1, § 3.6 and
//! § 11).
//!
//! **Dormant by default.** A [`StoreHook`] holds nothing until someone
//! holds it: no store, no medium, no hand-off pool and no writer thread.
//! The fan-out's only cost while it is dormant is one atomic load per
//! packet ([`StoreTap`]), and none at all when no hook is set on the
//! program outputs.
//!
//! **Holders.** An Instant Delay that is on and the replay buffer each
//! take a [`StoreHold`] ([`StoreHook::hold`]). The first hold wakes the
//! store: it asks the [`PacketMediumSource`] for a medium (memory, or
//! the ring file of `openrecord-storage`), makes the hand-off of
//! [`hand_off`](super::hand_off) and starts the writer thread
//! ([`WRITER_THREAD`]). The last hold to go puts it back to sleep: the
//! fan-out's end of the hand-off is dropped, the writer appends what was
//! queued and ends, its thread is joined and the hook lets go of the
//! store. The medium goes back (its memory freed, its file deleted) once
//! no cursor of the store is left either.
//!
//! **Epochs and keyframes.** Each activation is a session. A pipeline's
//! [`StoreTap`] notices a new session at its next packet, begins an epoch
//! with the pipeline's tracks and asks the encoder for a keyframe, so the
//! store holds a decodable start soon after it wakes. A new pipeline
//! begins a new epoch too: its encoder is a new session.
//!
//! **Capture time.** A packet is stored at the later of its own time (the
//! presentation time, and for video the decoding time too) and the media
//! clock's time when the fan-out hands it over. The capture stamps each
//! frame on that clock before it is encoded, so the hand-over time is
//! never earlier than the capture, even when a recording's pause moved
//! the packet times back: a delay counted from the stored time never lets
//! a packet out early. It may be later than the capture by the encoder's
//! latency, which only lengthens the delay by as much.
//!
//! **Tracks.** The store keeps what a delayed stream sends: the video as
//! track 0, then the stream's audio tracks in the stream's order, as a
//! lane fed by a cursor maps them ([`crate::services::delay_timeline`]).
//! Audio tracks the stream does not carry are not stored.

#[cfg(test)]
pub(crate) mod fakes;
#[cfg(test)]
mod tests;

use std::fmt;
use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use openrecord_media_core::{MediaClock, Timestamp};
use thiserror::Error;

use super::hand_off::{hand_off, HandOffSettings, Offer, StoreFeed};
use super::{MemoryMedium, PacketStore, StoreSettings, StoreStats};
use crate::ports::encoding::EncodedPacket;
use crate::ports::muxing::{TrackConfig, TrackIndex};
use crate::ports::packet_store::{MediumError, PacketMedium, PacketMediumSource};

/// Name of the store's writer thread, which runs only while the store is
/// held.
pub const WRITER_THREAD: &str = "openrecord-store-writer";

/// How long the writer waits for a packet before it looks again; it
/// returns at once when the fan-out's end goes.
const PUMP_WAIT: Duration = Duration::from_millis(100);

/// Who keeps the store awake.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Holder {
    /// An Instant Delay is on for a destination.
    Delay,
    /// The replay buffer is on.
    Replay,
}

/// The hand-off and the store a hook makes at each activation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HookSettings {
    /// The store's bounds besides its medium.
    pub store: StoreSettings,
    /// The queue and pool between the fan-out and the writer.
    pub hand_off: HandOffSettings,
}

/// Starts the writer thread. The hook uses [`NamedThreads`]; tests count
/// the threads with one of their own.
pub trait WriterThreads: Send + Sync + fmt::Debug {
    /// Run `work` on a new thread.
    ///
    /// # Errors
    ///
    /// The system's refusal to start a thread.
    fn spawn(&self, work: Box<dyn FnOnce() + Send>) -> io::Result<JoinHandle<()>>;
}

/// Threads named [`WRITER_THREAD`].
#[derive(Debug, Clone, Copy, Default)]
pub struct NamedThreads;

impl WriterThreads for NamedThreads {
    fn spawn(&self, work: Box<dyn FnOnce() + Send>) -> io::Result<JoinHandle<()>> {
        std::thread::Builder::new()
            .name(WRITER_THREAD.into())
            .spawn(work)
    }
}

/// Media in memory of a fixed capacity, for the RAM-only mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryMediumSource {
    capacity: u64,
}

impl MemoryMediumSource {
    /// Media of `capacity` bytes; `None` when it is zero.
    #[must_use]
    pub fn new(capacity: u64) -> Option<Self> {
        (capacity > 0).then_some(Self { capacity })
    }
}

impl PacketMediumSource for MemoryMediumSource {
    fn open(&self) -> Result<Box<dyn PacketMedium>, MediumError> {
        // Segments are allocated as they are first written.
        Ok(Box::new(MemoryMedium::new(self.capacity)))
    }
}

/// Why the store could not wake up. It stays dormant.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum HookError {
    /// The medium could not be made.
    #[error(transparent)]
    Medium(#[from] MediumError),
    /// The writer thread did not start.
    #[error("the packet store's writer thread did not start: {0}")]
    Thread(String),
}

/// What the hook holds and did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HookStatus {
    /// Whether the store is awake.
    pub active: bool,
    /// Holds of Instant Delay.
    pub delay_holds: usize,
    /// Holds of the replay buffer.
    pub replay_holds: usize,
    /// Times the store woke up.
    pub activations: u64,
    /// Packets the hand-off dropped in this activation (written as gaps).
    pub dropped: u64,
    /// Packets left out because their times do not convert to
    /// nanoseconds.
    pub unstamped: u64,
    /// The store, while awake.
    pub store: Option<StoreStats>,
}

/// The store while awake.
#[derive(Debug)]
struct Awake {
    store: PacketStore,
    writer: JoinHandle<()>,
}

#[derive(Debug, Default)]
struct State {
    delay: usize,
    replay: usize,
    awake: Option<Awake>,
    activations: u64,
}

impl State {
    fn count(&mut self, holder: Holder) -> &mut usize {
        match holder {
            Holder::Delay => &mut self.delay,
            Holder::Replay => &mut self.replay,
        }
    }
}

/// The program pipeline's hook into the packet store; see the module
/// documentation.
#[derive(Debug)]
pub struct StoreHook {
    media: Arc<dyn PacketMediumSource>,
    threads: Arc<dyn WriterThreads>,
    settings: HookSettings,
    state: Mutex<State>,
    /// The activation in force, 0 while dormant.
    session: AtomicU64,
    /// The fan-out's end of the hand-off, while awake.
    feed: Mutex<Option<StoreFeed>>,
    unstamped: AtomicU64,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Every critical section leaves a valid value before anything that
    // can panic.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl StoreHook {
    /// A dormant hook whose store takes its medium from `media`.
    #[must_use]
    pub fn new(media: Arc<dyn PacketMediumSource>, settings: HookSettings) -> Self {
        Self::with_threads(media, Arc::new(NamedThreads), settings)
    }

    /// [`Self::new`], starting the writer through `threads`.
    #[must_use]
    pub fn with_threads(
        media: Arc<dyn PacketMediumSource>,
        threads: Arc<dyn WriterThreads>,
        settings: HookSettings,
    ) -> Self {
        Self {
            media,
            threads,
            settings,
            state: Mutex::new(State::default()),
            session: AtomicU64::new(0),
            feed: Mutex::new(None),
            unstamped: AtomicU64::new(0),
        }
    }

    /// Keep the store awake for `holder` until the hold is dropped,
    /// waking it if it slept. Call it off the fan-out's thread: waking
    /// makes the medium, which for a ring file allocates it on disk.
    ///
    /// # Errors
    ///
    /// [`HookError`] when the store could not wake; nothing is held then.
    pub fn hold(self: &Arc<Self>, holder: Holder) -> Result<StoreHold, HookError> {
        let mut state = lock(&self.state);
        if state.awake.is_none() {
            state.awake = Some(self.wake(state.activations + 1)?);
            state.activations += 1;
        }
        *state.count(holder) += 1;
        Ok(StoreHold {
            hook: Arc::clone(self),
            holder,
        })
    }

    /// The store while awake, for cursors.
    #[must_use]
    pub fn store(&self) -> Option<PacketStore> {
        lock(&self.state)
            .awake
            .as_ref()
            .map(|awake| awake.store.clone())
    }

    /// What the hook holds and did.
    #[must_use]
    pub fn status(&self) -> HookStatus {
        let state = lock(&self.state);
        HookStatus {
            active: state.awake.is_some(),
            delay_holds: state.delay,
            replay_holds: state.replay,
            activations: state.activations,
            dropped: lock(&self.feed).as_ref().map_or(0, StoreFeed::dropped),
            unstamped: self.unstamped.load(Ordering::Relaxed),
            store: state.awake.as_ref().map(|awake| awake.store.stats()),
        }
    }

    /// Make the store, the hand-off and the writer of activation
    /// `session`, and open the fan-out's end.
    fn wake(&self, session: u64) -> Result<Awake, HookError> {
        let medium = self.media.open()?;
        let (store, mut writer) = PacketStore::new(medium, self.settings.store);
        let (feed, mut intake) = hand_off(self.settings.hand_off);
        let work = Box::new(move || while intake.pump(&mut writer, PUMP_WAIT).is_ok() {});
        let writer = self
            .threads
            .spawn(work)
            .map_err(|error| HookError::Thread(error.to_string()))?;
        *lock(&self.feed) = Some(feed);
        self.session.store(session, Ordering::Release);
        Ok(Awake { store, writer })
    }

    /// Let go of one hold of `holder`; the last one puts the store to
    /// sleep.
    fn release(&self, holder: Holder) {
        let mut state = lock(&self.state);
        let count = state.count(holder);
        *count = count.saturating_sub(1);
        if state.delay > 0 || state.replay > 0 {
            return;
        }
        let Some(awake) = state.awake.take() else {
            return;
        };
        self.session.store(0, Ordering::Release);
        // The writer drains what was queued, then sees the feed gone.
        drop(lock(&self.feed).take());
        if awake.writer.join().is_err() {
            tracing::warn!("the packet store's writer thread panicked");
        }
    }

    /// The activation in force, 0 while dormant.
    fn session(&self) -> u64 {
        self.session.load(Ordering::Acquire)
    }

    /// Begin an epoch with `tracks` in activation `session`, if it is
    /// still the one in force.
    fn begin_epoch(&self, session: u64, tracks: Vec<TrackConfig>) {
        let mut feed = lock(&self.feed);
        if let Some(feed) = feed.as_mut().filter(|_| self.session() == session) {
            feed.begin_epoch(tracks);
        }
    }

    /// Offer `packet` of `track` in activation `session`, handed over at
    /// `now`. Never waits longer than a copy into the hand-off's pool.
    fn offer(
        &self,
        session: u64,
        track: TrackIndex,
        packet: &EncodedPacket,
        video: bool,
        now: Timestamp,
    ) {
        let Some(capture) = capture_time(packet, video, now) else {
            self.unstamped.fetch_add(1, Ordering::Relaxed);
            return;
        };
        let mut feed = lock(&self.feed);
        if let Some(feed) = feed.as_mut().filter(|_| self.session() == session) {
            let _: Offer = feed.offer(track, packet, capture);
        }
    }
}

/// The capture time of `packet` handed over at `now`: see the module
/// documentation.
fn capture_time(packet: &EncodedPacket, video: bool, now: Timestamp) -> Option<Timestamp> {
    let presented = packet.pts.as_nanos().ok()?;
    let at = if video {
        presented.max(packet.dts.as_nanos().ok()?)
    } else {
        presented
    };
    Some(Timestamp::from_nanos(at.max(now.as_nanos().ok()?)))
}

/// One holder's claim on the store; dropping it lets go.
#[derive(Debug)]
pub struct StoreHold {
    hook: Arc<StoreHook>,
    holder: Holder,
}

impl StoreHold {
    /// Who holds.
    #[must_use]
    pub fn holder(&self) -> Holder {
        self.holder
    }

    /// The store this hold keeps awake.
    #[must_use]
    pub fn store(&self) -> Option<PacketStore> {
        self.hook.store()
    }
}

impl Drop for StoreHold {
    fn drop(&mut self) {
        self.hook.release(self.holder);
    }
}

/// A pipeline's end of a hook, kept by its fan-out: the tracks it stores
/// and the activation it last began an epoch in.
#[derive(Debug)]
pub struct StoreTap {
    hook: Arc<StoreHook>,
    tracks: Vec<TrackConfig>,
    /// The media clock the pipeline's capture stamps frames on.
    clock: Arc<dyn MediaClock>,
    session: u64,
    /// An epoch began and no video packet said so yet.
    keyframe: bool,
}

impl StoreTap {
    /// A tap of `hook` storing `tracks` (the video, then the stream's
    /// audio tracks in the stream's order) of a pipeline on `clock`.
    #[must_use]
    pub fn new(hook: Arc<StoreHook>, tracks: Vec<TrackConfig>, clock: Arc<dyn MediaClock>) -> Self {
        Self {
            hook,
            tracks,
            clock,
            session: 0,
            keyframe: false,
        }
    }

    /// Store video `packet` while the store is awake. `true` once after
    /// the store woke for this pipeline: the encoder should make a
    /// keyframe.
    pub fn offer_video(&mut self, packet: &EncodedPacket) -> bool {
        let Some(session) = self.sync() else {
            return false;
        };
        self.hook.offer(session, 0, packet, true, self.clock.now());
        std::mem::take(&mut self.keyframe)
    }

    /// Store audio `packet` of the stream's audio track `index` while the
    /// store is awake.
    pub fn offer_audio(&mut self, index: u8, packet: &EncodedPacket) {
        if let Some(session) = self.sync() {
            let now = self.clock.now();
            self.hook
                .offer(session, usize::from(index) + 1, packet, false, now);
        }
    }

    /// The activation in force, beginning this pipeline's epoch in it
    /// first if it is new; `None` while dormant.
    fn sync(&mut self) -> Option<u64> {
        let session = self.hook.session();
        if session == 0 {
            return None;
        }
        if session != self.session {
            self.hook.begin_epoch(session, self.tracks.clone());
            self.session = session;
            self.keyframe = true;
        }
        Some(session)
    }
}
