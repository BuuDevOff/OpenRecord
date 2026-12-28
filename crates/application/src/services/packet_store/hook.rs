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
//! **One store for both.** The medium follows what the store is held for
//! ([`StoreNeeds`]): memory alone for the replay buffer, the delay's own
//! storage once an Instant Delay is on, memory again after it. When that
//! changes, or the delay needs a larger medium ([`StoreHook::refit`]), the
//! writer moves what is held to the new medium between packets
//! ([`StoreWriter::move_to`]): the session, its epochs, every position and
//! every cursor stay, so a delay that starts finds the replay's content
//! and the replay keeps its window.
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
//! The recorded audio tracks the stream does not carry come after them, and
//! their packets are stored only while the replay buffer holds the store
//! ([`StoreTap::offer_extra`]).

#[cfg(test)]
pub(crate) mod fakes;
#[cfg(test)]
mod tests;

use std::fmt;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use openrecord_media_core::{MediaClock, Timestamp};
use thiserror::Error;

use super::hand_off::{hand_off, HandOffSettings, Offer, StoreFeed, StoreIntake};
use super::{MemoryMedium, Moving, PacketStore, StoreSettings, StoreStats, StoreWriter};
use crate::ports::encoding::EncodedPacket;
use crate::ports::muxing::{TrackConfig, TrackIndex};
use crate::ports::packet_store::{
    MediumError, PacketMedium, PacketMediumSource, ReplayNeed, StoreNeeds,
};

/// Name of the store's writer thread, which runs only while the store is
/// held.
pub const WRITER_THREAD: &str = "openrecord-store-writer";

/// How long the writer waits for a packet before it looks again; it
/// returns at once when the fan-out's end goes.
const PUMP_WAIT: Duration = Duration::from_millis(100);

/// Bytes copied to a new medium between two looks at the queue: a few
/// milliseconds of a disk's time, far less than the hand-off holds.
const MOVE_PIECE: usize = 4 * 1024 * 1024;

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

/// Where the last move to another medium asked of the writer is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveProgress {
    /// The store is on the last medium made for it.
    Settled,
    /// The writer copies what is held, or is about to.
    Moving,
    /// The new medium refused what was copied: the store stays on the one
    /// it had, which may hold less than was asked.
    GivenUp,
}

/// The medium the writer is asked to move the store to, and where that
/// move is, read without waiting for the medium to be made.
#[derive(Debug, Default)]
struct NextMedium {
    asked: Mutex<Option<Box<dyn PacketMedium>>>,
    progress: AtomicU8,
}

impl NextMedium {
    fn ask(&self, medium: Box<dyn PacketMedium>) {
        let mut asked = lock(&self.asked);
        *asked = Some(medium);
        self.progress
            .store(MoveProgress::Moving as u8, Ordering::Release);
    }

    fn take(&self) -> Option<Box<dyn PacketMedium>> {
        lock(&self.asked).take()
    }

    /// The writer's move ended so; one asked meanwhile is still to come.
    fn ended(&self, how: MoveProgress) {
        let asked = lock(&self.asked);
        if asked.is_none() {
            self.progress.store(how as u8, Ordering::Release);
        }
    }

    fn progress(&self) -> MoveProgress {
        let progress = self.progress.load(Ordering::Acquire);
        [MoveProgress::Moving, MoveProgress::GivenUp]
            .into_iter()
            .find(|known| *known as u8 == progress)
            .unwrap_or(MoveProgress::Settled)
    }
}

/// The store while awake.
#[derive(Debug)]
struct Awake {
    store: PacketStore,
    writer: JoinHandle<()>,
}

/// The writer thread's work: append what is queued, and between two looks
/// at the queue move the store to the medium asked for, until the
/// fan-out's end is gone.
fn write_store(intake: &mut StoreIntake, writer: &mut StoreWriter, next: &NextMedium) {
    let mut wait = PUMP_WAIT;
    while intake.pump(writer, wait).is_ok() {
        if let Some(medium) = next.take() {
            writer.move_to(medium);
        }
        wait = match writer.move_step(MOVE_PIECE) {
            Ok(Moving::Copying) => Duration::ZERO,
            Ok(Moving::Settled) => PUMP_WAIT,
            Ok(Moving::Moved) => {
                next.ended(MoveProgress::Settled);
                PUMP_WAIT
            }
            Err(error) => {
                next.ended(MoveProgress::GivenUp);
                tracing::warn!(%error, "the packet store stays on the medium it had");
                PUMP_WAIT
            }
        };
    }
}

#[derive(Debug, Default)]
struct State {
    delay: usize,
    replay: usize,
    /// What the replay's holder asked for last.
    replay_need: Option<ReplayNeed>,
    awake: Option<Awake>,
    activations: u64,
}

impl State {
    /// What the store is held for now.
    fn needs(&self) -> StoreNeeds {
        StoreNeeds {
            delay: self.delay > 0,
            replay: self.replay_need.filter(|_| self.replay > 0),
        }
    }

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
    /// Whether the replay buffer holds the store: the recorded audio
    /// tracks the stream does not carry are stored then.
    extras: AtomicBool,
    /// Whether a delay holds the store: it needs the stream's audio
    /// tracks, the ones that are not recorded too.
    delayed: AtomicBool,
    /// The fan-out's end of the hand-off, while awake.
    feed: Mutex<Option<StoreFeed>>,
    /// The medium asked of the writer in force.
    next: Arc<NextMedium>,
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
            extras: AtomicBool::new(false),
            delayed: AtomicBool::new(false),
            feed: Mutex::new(None),
            next: Arc::default(),
            unstamped: AtomicU64::new(0),
        }
    }

    /// Keep the store awake for `holder` until the hold is dropped,
    /// waking it if it slept, on a medium for everything it is held for.
    /// Call it off the fan-out's thread: waking makes the medium, which
    /// for a ring file allocates it on disk.
    ///
    /// # Errors
    ///
    /// [`HookError`] when the store could not wake or its medium could not
    /// be made; nothing is held then, and a store already awake goes on
    /// as it was.
    pub fn hold(self: &Arc<Self>, holder: Holder) -> Result<StoreHold, HookError> {
        self.hold_with(holder, None)
    }

    /// [`Self::hold`] for the replay buffer, which needs `need`.
    ///
    /// # Errors
    ///
    /// As [`Self::hold`].
    pub fn hold_replay(self: &Arc<Self>, need: ReplayNeed) -> Result<StoreHold, HookError> {
        self.hold_with(Holder::Replay, Some(need))
    }

    fn hold_with(
        self: &Arc<Self>,
        holder: Holder,
        need: Option<ReplayNeed>,
    ) -> Result<StoreHold, HookError> {
        let mut state = lock(&self.state);
        let (before, asked) = (state.needs(), state.replay_need);
        *state.count(holder) += 1;
        state.replay_need = need.or(asked);
        let result = if state.awake.is_none() {
            self.wake(state.activations + 1, &state.needs())
                .map(|awake| {
                    state.awake = Some(awake);
                    state.activations += 1;
                })
        } else if state.needs() == before {
            Ok(())
        } else {
            self.ask_medium(&state)
        };
        if let Err(error) = result {
            *state.count(holder) -= 1;
            state.replay_need = asked;
            return Err(error);
        }
        self.extras.store(state.replay > 0, Ordering::Release);
        self.delayed.store(state.delay > 0, Ordering::Release);
        Ok(StoreHold {
            hook: Arc::clone(self),
            holder,
        })
    }

    /// Ask the medium source again and move the store there: what a
    /// holder needs grew or shrank. Nothing to do while dormant. Returns
    /// once the medium is made; the writer copies what is held meanwhile.
    ///
    /// # Errors
    ///
    /// [`HookError::Medium`] when it could not be made: the store goes on
    /// as it was.
    pub fn refit(&self) -> Result<(), HookError> {
        let state = lock(&self.state);
        if state.awake.is_none() {
            return Ok(());
        }
        self.ask_medium(&state)
    }

    /// [`Self::refit`] for a replay buffer that now needs `need`.
    ///
    /// # Errors
    ///
    /// As [`Self::refit`].
    pub fn refit_replay(&self, need: ReplayNeed) -> Result<(), HookError> {
        let mut state = lock(&self.state);
        let asked = state.replay_need.replace(need);
        if state.awake.is_none() || state.replay == 0 || asked == Some(need) {
            return Ok(());
        }
        self.ask_medium(&state)
            .inspect_err(|_| state.replay_need = asked)
    }

    /// Make the medium for what the store is held for now and hand it to
    /// the writer.
    fn ask_medium(&self, state: &State) -> Result<(), HookError> {
        if state.awake.is_some() {
            self.next.ask(self.media.open_for(&state.needs())?);
        }
        Ok(())
    }

    /// Keep the store as it is held now, on the medium it is held for, for
    /// a reader that goes on after its holders left. Nothing while dormant.
    #[must_use]
    pub fn hold_as_held(self: &Arc<Self>) -> Vec<StoreHold> {
        let mut state = lock(&self.state);
        if state.awake.is_none() {
            return Vec::new();
        }
        let mut holds = Vec::new();
        for holder in [Holder::Delay, Holder::Replay] {
            let count = state.count(holder);
            if *count > 0 {
                *count += 1;
                holds.push(StoreHold {
                    hook: Arc::clone(self),
                    holder,
                });
            }
        }
        holds
    }

    /// Why a replay buffer wanted on the disk is in memory; `None` when it
    /// is not.
    #[must_use]
    pub fn replay_in_memory(&self) -> Option<String> {
        self.media.replay_in_memory()
    }

    /// Where the last move asked for ([`Self::refit`], or a holder that
    /// joined or left) is. Never waits, not even while a medium is made.
    #[must_use]
    pub fn move_progress(&self) -> MoveProgress {
        self.next.progress()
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
    fn wake(&self, session: u64, needs: &StoreNeeds) -> Result<Awake, HookError> {
        let medium = self.media.open_for(needs)?;
        let (store, mut writer) = PacketStore::new(medium, self.settings.store);
        let (feed, mut intake) = hand_off(self.settings.hand_off);
        // The writer before is gone: nobody else uses it.
        self.next.ended(MoveProgress::Settled);
        let asked = Arc::clone(&self.next);
        let work = Box::new(move || write_store(&mut intake, &mut writer, &asked));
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
        let before = state.needs();
        let count = state.count(holder);
        *count = count.saturating_sub(1);
        self.extras.store(state.replay > 0, Ordering::Release);
        self.delayed.store(state.delay > 0, Ordering::Release);
        if state.delay > 0 || state.replay > 0 {
            // The delay's storage goes back when the replay stays alone;
            // the delay keeps its own without the replay.
            if before.delay && !state.needs().delay {
                if let Err(error) = self.ask_medium(&state) {
                    tracing::warn!(%error, "the packet store stays on the delay's storage");
                }
            }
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
        // One it had no time to go to.
        drop(self.next.take());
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
    /// A tap of `hook` storing `tracks` (the video, the stream's audio
    /// tracks in the stream's order, then the recorded ones it does not
    /// carry) of a pipeline on `clock`.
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

    /// The hook it taps into.
    #[must_use]
    pub fn hook(&self) -> Arc<StoreHook> {
        Arc::clone(&self.hook)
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

    /// Whether the store needs the audio only a stream carries: for a
    /// delay, never for the replay buffer, which saves recorded tracks.
    pub(crate) fn takes_stream_audio(&self) -> bool {
        self.hook.delayed.load(Ordering::Acquire)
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

    /// Store audio `packet` of track `track` of the tap's tracks, a
    /// recorded track the stream does not carry, while the replay buffer
    /// holds the store.
    pub fn offer_extra(&mut self, track: TrackIndex, packet: &EncodedPacket) {
        if !self.hook.extras.load(Ordering::Acquire) {
            return;
        }
        if let Some(session) = self.sync() {
            let now = self.clock.now();
            self.hook.offer(session, track, packet, false, now);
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
