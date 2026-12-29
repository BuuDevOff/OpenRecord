//! The replay buffer (TASK.md 8.3 and 17.2d, ADR-0121): the last seconds
//! of the program's encoded packets, kept in memory so that a save writes
//! them to a file while every output goes on.
//!
//! It holds encoded packets only, never frames or textures, in a store of
//! encoded packets ([`crate::services::packet_store`], ADR-0212) read
//! through a cursor, the way Instant Delay reads it: there is no ring of
//! the buffer's own. Each payload is copied once, when it is pushed, into
//! the store's memory: a packet's `Bytes` may point into an encoder's
//! output arena (4 MiB each for NVENC, ADR-0050), and holding it for the
//! whole replay length would pin that arena (ADR-0089 §4).
//!
//! **The cap.** The store's medium is the memory cap: what the buffer
//! holds never takes more, however long the replay. Each packet costs its
//! payload plus [`PACKET_OVERHEAD`], the store's record header. The
//! medium is a ring: its memory is taken as it is first written and kept
//! for reuse, so a buffer that ran long enough to wrap holds the whole
//! cap.
//!
//! **The window.** The replay's cursor plays at the replay length, so the
//! store keeps that much content and the GOP before it. "The last N
//! seconds" start at the latest keyframe at or before the end of the
//! newest video frame minus N, so the buffer always starts on a keyframe
//! and holds between N and N plus one GOP once it has seen N. When the
//! cap cannot keep that keyframe, the window starts at the oldest keyframe
//! still held: the cap gives the length up, never the keyframe. A GOP
//! that alone does not fit the cap is let go with everything before it,
//! and the buffer waits for the next keyframe (counted as oversized).
//!
//! Audio belongs to the window when it plays at or after the window's
//! keyframe; audio that plays before the first keyframe is left out. The
//! encoder may hold video frames whose audio is already encoded, so audio
//! is pushed ahead of the video it plays with: it waits, at most two
//! seconds of each track beside the cap ([`AudioLead`], ADR-0340), and is
//! stored behind that video. A window's audio is thus never stored before
//! its keyframe, whose GOP before retention lets go. A save writes the
//! audio still waiting too.
//!
//! A save reads the window out of the store without the buffer's lock,
//! so pushes go on meanwhile, then writes it through the [`MuxingPort`]
//! on the caller's thread or on a thread of its own ([`spawn_save`]). The
//! saved file starts at zero on its first keyframe. A window the memory cap
//! does not bound is written as it is read ([`ReplayBuffer::take`]).
//!
//! **On the program's pipeline** ([`ReplayBuffer::begin_shared`]) the store
//! is the one the pipeline writes for Instant Delay too
//! ([`StoreHook`](crate::services::packet_store::hook::StoreHook), TASK.md
//! 17.2c): the replay is a cursor of it and copies nothing. It keeps the
//! store awake, in memory of the cap's size while no delay runs, on the
//! delay's own storage, long enough for both, while one does. What was
//! said of the window holds; packets the store's hand-off had to leave out
//! make the video go on at the next keyframe. The user may have the store on
//! the disk without a delay too ([`ReplaySettings::on_disk`], ADR-0404).
//! Without such a store
//! ([`ReplayBuffer::begin`]) the buffer writes one of its own:
//! [`ReplayBuffer::push`] is then its only writer.

mod clip;
mod session;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use bytes::Bytes;
use openrecord_media_core::Timestamp;
use thiserror::Error;

use crate::ports::audio_engine::TapId;
use crate::ports::clips::ClipStorage;
use crate::ports::encoding::EncodedPacket;
use crate::ports::muxing::{
    Container, MuxError, MuxSink, MuxSummary, MuxingPort, TrackConfig, TrackIndex,
};
use crate::ports::preferences::PreferencesStore;
use crate::services::audio_lead::AudioLead;
use crate::services::clip_storage::CLIPS_DISK_FAILED;
use crate::services::packet_store::hook::{HookError, StoreHold, StoreHook};
use crate::services::packet_store::{StoreError, StoredPacket, HEADER_LEN};

pub use clip::ReplayClip;
pub use session::StoredRates;
use session::{Refused, Session, Shared, Visited};

/// Name of a save's thread ([`spawn_save`]).
pub const SAVE_THREAD: &str = "openrecord-replay-save";

/// What each held packet costs against the cap besides its payload: the
/// header of its record in the store.
pub const PACKET_OVERHEAD: u64 = HEADER_LEN as u64;

const MIB: u64 = 1024 * 1024;

/// How long the replay is and how much memory it may take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReplaySettings {
    seconds: u32,
    max_bytes: u64,
    on_disk: bool,
}

impl ReplaySettings {
    /// The replay length by default.
    pub const DEFAULT_SECONDS: u32 = 15;
    /// The longest replay: the content limit of the packet store
    /// (ADR-0089).
    pub const MAX_SECONDS: u32 = 1200;
    /// The memory cap by default: 15 s and a GOP at up to about
    /// 30 Mbit/s.
    pub const DEFAULT_MAX_BYTES: u64 = 64 * MIB;
    /// The smallest memory cap.
    pub const MIN_BYTES: u64 = MIB;
    /// The largest memory cap.
    pub const MAX_BYTES: u64 = 4096 * MIB;

    /// A replay of `seconds` whole seconds held in at most `max_bytes`.
    ///
    /// # Errors
    ///
    /// [`ReplayError::Seconds`] outside 1 to [`Self::MAX_SECONDS`];
    /// [`ReplayError::MaxBytes`] outside [`Self::MIN_BYTES`] to
    /// [`Self::MAX_BYTES`].
    pub fn new(seconds: u32, max_bytes: u64) -> Result<Self, ReplayError> {
        if !(1..=Self::MAX_SECONDS).contains(&seconds) {
            return Err(ReplayError::Seconds(seconds));
        }
        if !(Self::MIN_BYTES..=Self::MAX_BYTES).contains(&max_bytes) {
            return Err(ReplayError::MaxBytes(max_bytes));
        }
        Ok(Self {
            seconds,
            max_bytes,
            on_disk: false,
        })
    }

    /// Keep the content in a file on the disk, long enough for the whole
    /// length, rather than in memory under the cap (ADR-0404). The memory
    /// still takes over when the disk refuses.
    #[must_use]
    pub fn on_disk(mut self, on_disk: bool) -> Self {
        self.on_disk = on_disk;
        self
    }

    /// These settings, on the disk when the choices about clips of
    /// `preferences` say so. Choices that cannot be read say memory.
    #[must_use]
    pub fn where_kept(self, preferences: &dyn PreferencesStore) -> Self {
        let on_disk = preferences
            .clip_preferences()
            .is_ok_and(|clips| clips.on_disk);
        self.on_disk(on_disk)
    }

    /// Whether the content is wanted on the disk.
    pub fn is_on_disk(self) -> bool {
        self.on_disk
    }

    /// The replay length in whole seconds.
    pub fn seconds(self) -> u32 {
        self.seconds
    }

    /// The replay length.
    pub fn duration(self) -> Duration {
        Duration::from_secs(u64::from(self.seconds))
    }

    /// The memory cap in bytes.
    pub fn max_bytes(self) -> u64 {
        self.max_bytes
    }
}

impl Default for ReplaySettings {
    fn default() -> Self {
        Self {
            seconds: Self::DEFAULT_SECONDS,
            max_bytes: Self::DEFAULT_MAX_BYTES,
            on_disk: false,
        }
    }
}

/// Why the replay buffer refused or could not save.
#[derive(Debug, Error)]
pub enum ReplayError {
    /// The length is not 1 to 1200 whole seconds.
    #[error("a replay lasts 1 to 1200 seconds, not {0}")]
    Seconds(u32),
    /// The memory cap is out of range.
    #[error("a replay's memory cap is 1 MiB to 4 GiB, not {0} bytes")]
    MaxBytes(u64),
    /// The tracks are not one video track followed by audio tracks.
    #[error("a replay holds one video track, then audio tracks")]
    Tracks,
    /// Nothing is held yet: no keyframe came since the buffer started.
    #[error("the replay buffer holds nothing to save yet")]
    Empty,
    /// The muxer refused the tracks or a packet, or the sink failed.
    #[error("the replay could not be written: {0}")]
    Mux(#[from] MuxError),
    /// The save's thread did not start.
    #[error("the replay's save did not start: {0}")]
    Thread(String),
    /// The store could not be made or read.
    #[error("the replay's packet store failed: {0}")]
    Store(#[from] StoreError),
    /// The program's store could not be kept awake.
    #[error("the replay could not use the program's packet store: {0}")]
    Shared(#[from] HookError),
}

/// What the buffer holds and what it left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ReplayStatus {
    /// Whether it has tracks and takes packets.
    pub active: bool,
    /// Bytes of the window, counted against the cap: payloads plus
    /// [`PACKET_OVERHEAD`] per packet.
    pub bytes: u64,
    /// Packets of the window, every track together.
    pub packets: usize,
    /// GOPs of the window.
    pub gops: usize,
    /// Video time from the window's keyframe to the end of the newest
    /// frame.
    pub span: Duration,
    /// Video packets left out because no keyframe had started a GOP.
    pub skipped: u64,
    /// GOPs let go because one alone was larger than the cap.
    pub oversized: u64,
    /// Times a video decode time going backwards (a new encoder session)
    /// emptied the buffer.
    pub resets: u64,
    /// Audio packets left out: before the first keyframe, out of order,
    /// of an unknown track or with a time that does not convert.
    pub audio_dropped: u64,
    /// Bytes of memory the store took so far: at most the cap.
    pub memory: u64,
}

/// The size of a window, gathered by reading its records' headers.
#[derive(Debug, Default)]
struct Measure {
    bytes: u64,
    packets: usize,
    gops: usize,
}

/// What a video frame's end is brought forward by, in nanoseconds: the
/// next frame's time may be rounded down by one, and audio that plays
/// from that frame on is stored behind it.
const ROUNDING: i64 = 1_000;

/// A window's packets: decoding time in ns, track and packet.
type Gathered = Vec<(i64, TrackIndex, EncodedPacket)>;

/// The writer's side of the buffer, under its lock.
#[derive(Debug)]
struct Feed {
    settings: ReplaySettings,
    tracks: Option<Vec<TrackConfig>>,
    /// The routing track each audio track comes from, in the order of
    /// `tracks` without the video; empty when nobody said.
    taps: Vec<TapId>,
    /// One video frame in nanoseconds.
    frame: i64,
    session: Option<Session>,
    /// The program's store, instead of `session`.
    shared: Option<Shared>,
    last_video: Option<i64>,
    last_audio: Vec<Option<i64>>,
    /// Audio ahead of the newest video packet, by its track less one.
    lead: AudioLead,
    skipped: u64,
    oversized: u64,
    resets: u64,
    audio_dropped: u64,
}

impl Feed {
    fn new(settings: ReplaySettings) -> Self {
        Self {
            settings,
            tracks: None,
            taps: Vec::new(),
            frame: 0,
            session: None,
            shared: None,
            last_video: None,
            last_audio: Vec::new(),
            lead: AudioLead::default(),
            skipped: 0,
            oversized: 0,
            resets: 0,
            audio_dropped: 0,
        }
    }

    fn push(&mut self, track: TrackIndex, packet: &EncodedPacket) {
        let Some(tracks) = self.tracks.as_ref().map(Vec::len) else {
            return;
        };
        if track == 0 {
            self.push_video(packet);
        } else if track < tracks {
            self.push_audio(track, packet);
        } else {
            self.audio_dropped += 1;
        }
    }

    fn push_video(&mut self, packet: &EncodedPacket) {
        let (Ok(at), Some(session), Some(tracks)) = (
            packet.dts.as_nanos(),
            self.session.as_mut(),
            self.tracks.as_ref(),
        ) else {
            self.skipped += 1;
            return;
        };
        if self.last_video.is_some_and(|last| at <= last) {
            // A new encoder session: its packets cannot follow the old
            // ones in one file.
            session.restart(tracks, at, self.frame);
            self.audio_dropped += self.lead.iter().count() as u64;
            self.lead.clear();
            self.last_audio.iter_mut().for_each(|last| *last = None);
            self.resets += 1;
        }
        self.last_video = Some(at);
        if packet.is_keyframe || session.has_gop() {
            let capture = session.video_capture(at);
            if let Err(Refused::Oversized) = session.append(0, packet, capture) {
                self.oversized += 1;
            }
        } else {
            self.skipped += 1;
        }
        // The video passed the audio that waited for it.
        for track in 0..self.lead.tracks() {
            while let Some(audio) = self.lead.take_if(track, |pts| {
                pts.as_nanos().is_ok_and(|pts| pts < passed(at, self.frame))
            }) {
                self.store_audio(track + 1, &audio);
            }
        }
    }

    /// Store audio the video has passed, or that can wait no longer.
    fn store_audio(&mut self, track: TrackIndex, packet: &EncodedPacket) {
        let (Ok(presented), Some(session)) = (packet.pts.as_nanos(), self.session.as_mut()) else {
            self.audio_dropped += 1;
            return;
        };
        if !session.takes_audio(presented) {
            self.audio_dropped += 1;
            return;
        }
        let capture = session.audio_capture();
        if let Err(Refused::Oversized) = session.append(track, packet, capture) {
            self.oversized += 1;
        }
    }

    fn push_audio(&mut self, track: TrackIndex, packet: &EncodedPacket) {
        let (Ok(presented), Ok(at)) = (packet.pts.as_nanos(), packet.dts.as_nanos()) else {
            self.audio_dropped += 1;
            return;
        };
        let last = &mut self.last_audio[track - 1];
        if last.is_some_and(|last| at <= last) {
            self.audio_dropped += 1;
            return;
        }
        *last = Some(at);
        if self
            .last_video
            .is_some_and(|video| presented < passed(video, self.frame))
        {
            self.store_audio(track, packet);
            return;
        }
        for over in self.lead.hold(track - 1, packet.clone()) {
            self.store_audio(track, &over);
        }
    }

    /// The audio still ahead of the video, with its track in the file.
    fn ahead(&self) -> Vec<(TrackIndex, EncodedPacket)> {
        self.lead
            .iter()
            .map(|(track, packet)| (track + 1, packet.clone()))
            .collect()
    }

    /// Change the settings. A new cap moves the window into a store of
    /// that size; a new length only moves the cursor.
    fn set_settings(&mut self, settings: ReplaySettings) {
        let old = std::mem::replace(&mut self.settings, settings);
        if let Some(shared) = &mut self.shared {
            shared.set_settings(settings);
            return;
        }
        let (Some(session), Some(tracks)) = (self.session.as_ref(), self.tracks.as_ref()) else {
            return;
        };
        if settings.max_bytes() == old.max_bytes() {
            session.set_length(settings);
            return;
        }
        let view = session.view(settings, self.frame);
        let Ok(mut moved) = Session::new(settings, tracks) else {
            return;
        };
        moved.carry(session);
        let read = view.read(
            true,
            |held: &mut Vec<(StoredPacket, Bytes)>, visited: Visited<'_>| {
                if let Some(payload) = visited.payload {
                    held.push((*visited.packet, payload));
                }
            },
        );
        let mut held = match read {
            Ok(Some(window)) => window.gathered,
            _ => Vec::new(),
        };
        // The keyframe first, then the audio stored just before it: the
        // order of each track is kept.
        if let Some(first) = held.iter().position(|(stored, _)| stored.track == 0) {
            held[..=first].rotate_right(1);
        }
        for (stored, payload) in held {
            let packet = stored.packet(payload);
            let wanted = if stored.track == 0 {
                packet.is_keyframe || moved.has_gop()
            } else {
                packet
                    .pts
                    .as_nanos()
                    .is_ok_and(|presented| moved.takes_audio(presented))
            };
            if !wanted {
                continue;
            }
            if let Err(Refused::Oversized) =
                moved.append(stored.track, &packet, stored.capture.ticks)
            {
                self.oversized += 1;
            }
        }
        self.session = Some(moved);
    }

    /// `rates` with the video's as the pipeline before turned out to need:
    /// the next one encodes the same way.
    fn learned(&self, rates: StoredRates) -> StoredRates {
        let known = self
            .shared
            .as_ref()
            .map_or(0, |shared| shared.rates().video_kbps);
        StoredRates {
            video_kbps: rates.video_kbps.max(known),
            ..rates
        }
    }

    fn view(&self) -> Option<session::View> {
        if let Some(shared) = &self.shared {
            return shared.view(self.settings, self.frame);
        }
        self.session
            .as_ref()
            .map(|session| session.view(self.settings, self.frame))
    }

    fn counters(&self) -> ReplayStatus {
        ReplayStatus {
            active: self.tracks.is_some(),
            skipped: self.skipped,
            oversized: self.oversized,
            resets: self.resets,
            audio_dropped: self.audio_dropped,
            ..ReplayStatus::default()
        }
    }
}

/// Audio that plays before this time plays with the video frame decoded
/// at `video` or before it, not with a later one.
fn passed(video: i64, frame: i64) -> i64 {
    video.saturating_add(frame).saturating_sub(ROUNDING)
}

/// Whether what is presented at `pts` plays at or after `key`, a window's
/// keyframe.
fn plays_from(pts: Timestamp, key: Timestamp) -> bool {
    match (pts.as_nanos(), key.as_nanos()) {
        (Ok(at), Ok(key)) => at >= key,
        _ => false,
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Every critical section leaves valid state before anything that can
    // panic.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The replay buffer; see the module documentation. Shared between the
/// fan-out that pushes and whoever saves.
#[derive(Debug)]
pub struct ReplayBuffer {
    feed: Mutex<Feed>,
}

impl Default for ReplayBuffer {
    fn default() -> Self {
        Self::new(ReplaySettings::default())
    }
}

impl ReplayBuffer {
    /// An inactive buffer with `settings`: it takes packets once
    /// [`ReplayBuffer::begin`] gave it its tracks. It takes no memory
    /// until then.
    #[must_use]
    pub fn new(settings: ReplaySettings) -> Self {
        Self {
            feed: Mutex::new(Feed::new(settings)),
        }
    }

    /// The length and cap in force.
    pub fn settings(&self) -> ReplaySettings {
        lock(&self.feed).settings
    }

    /// Change the length and the cap; what no longer fits leaves at once.
    /// A new cap moves the window into a store of the new size, so pushes
    /// wait for that copy.
    pub fn set_settings(&self, settings: ReplaySettings) {
        lock(&self.feed).set_settings(settings);
    }

    /// Take `settings` if they changed, and give the disk's file more room
    /// when it turned out too small for the length: the first size is only a
    /// guess for an encoder that keeps a quality and no rate. Call it now
    /// and then, off the pipeline's threads.
    pub fn follow(&self, settings: ReplaySettings) {
        let mut feed = lock(&self.feed);
        if feed.settings != settings {
            feed.set_settings(settings);
        }
        if let Some(shared) = &mut feed.shared {
            shared.grow(settings);
        }
    }

    /// Where the content is kept.
    pub fn storage(&self) -> ClipStorage {
        let feed = lock(&self.feed);
        match &feed.shared {
            _ if !feed.settings.on_disk => ClipStorage::Memory,
            Some(shared) => shared.storage(),
            None if feed.session.is_some() => ClipStorage::Refused(CLIPS_DISK_FAILED.to_owned()),
            None => ClipStorage::Memory,
        }
    }

    /// Start holding packets of `tracks`: the video at index 0, then the
    /// audio tracks, as a save will write them, in a new store of the
    /// cap's size. Whatever was held before is let go, as it belongs to
    /// another encoder session.
    ///
    /// # Errors
    ///
    /// [`ReplayError::Tracks`] unless the first track is video and every
    /// other is audio; [`ReplayError::Store`] when the store refuses
    /// them (more than 256 tracks).
    pub fn begin(&self, tracks: Vec<TrackConfig>) -> Result<(), ReplayError> {
        let frame = frame_of(&tracks)?;
        let mut feed = lock(&self.feed);
        // Let go of the old store before the new one takes memory.
        feed.session = None;
        feed.shared = None;
        let session = Session::new(feed.settings, &tracks)?;
        feed.session = Some(session);
        feed.frame = frame;
        feed.last_video = None;
        feed.last_audio = vec![None; tracks.len() - 1];
        feed.taps.clear();
        feed.lead.clear();
        feed.tracks = Some(tracks);
        Ok(())
    }

    /// Wake the store of `hook` for this buffer, before
    /// [`Self::begin_shared`] takes it with a lock held: the first holder
    /// makes the medium. `None` when it does not wake.
    pub(crate) fn wake(&self, hook: &Arc<StoreHook>, rates: StoredRates) -> Option<StoreHold> {
        let (settings, rates) = {
            let feed = lock(&self.feed);
            (feed.settings, feed.learned(rates))
        };
        hook.hold_replay(session::need(settings, rates)).ok()
    }

    /// [`Self::begin`] over the store `hook` keeps for the program's
    /// pipeline: the replay's track `i` is the store's track `stored[i]`,
    /// the video first, written at `rates`. [`Self::push`] does nothing
    /// then.
    ///
    /// # Errors
    ///
    /// [`ReplayError::Tracks`] as [`Self::begin`], or without a stored
    /// track for each; [`ReplayError::Shared`] when the store could not be
    /// kept awake.
    pub fn begin_shared(
        &self,
        hook: &Arc<StoreHook>,
        tracks: Vec<TrackConfig>,
        stored: Vec<TrackIndex>,
        rates: StoredRates,
    ) -> Result<(), ReplayError> {
        let frame = frame_of(&tracks)?;
        if stored.len() != tracks.len() || stored.first() != Some(&0) {
            return Err(ReplayError::Tracks);
        }
        let mut feed = lock(&self.feed);
        feed.session = None;
        let rates = feed.learned(rates);
        // The store stays awake from one pipeline to the next.
        let shared = Shared::new(hook, feed.settings, stored, rates)?;
        feed.shared = Some(shared);
        feed.frame = frame;
        feed.last_audio.clear();
        feed.lead.clear();
        feed.taps.clear();
        feed.tracks = Some(tracks);
        Ok(())
    }

    /// Say which routing track each audio track given to [`Self::begin`]
    /// or [`Self::begin_shared`] comes from, in their order. It stays with
    /// what the buffer holds, so a save can still choose tracks once the
    /// pipeline is gone.
    pub fn name_tracks(&self, taps: Vec<TapId>) {
        lock(&self.feed).taps = taps;
    }

    /// The pipeline feeds the buffer no more; it keeps what it holds.
    pub fn detach(&self) {
        if let Some(shared) = &mut lock(&self.feed).shared {
            shared.detach();
        }
    }

    /// Stop taking packets and let go of everything held, store included.
    pub fn end(&self) {
        let mut feed = lock(&self.feed);
        feed.session = None;
        feed.shared = None;
        feed.tracks = None;
        feed.taps.clear();
        feed.last_video = None;
        feed.last_audio.clear();
        feed.lead.clear();
    }

    /// Hold a copy of `packet` of track `track` (0 for the video), in
    /// decoding order per track. Ignored while inactive. Takes the lock
    /// for one copy of the payload into the store.
    pub fn push(&self, track: TrackIndex, packet: &EncodedPacket) {
        lock(&self.feed).push(track, packet);
    }

    /// What the buffer holds now: the window a save would write, measured
    /// from its records' headers without the buffer's lock.
    pub fn status(&self) -> ReplayStatus {
        let (status, view, ahead, max_bytes) = {
            let feed = lock(&self.feed);
            (
                feed.counters(),
                feed.view(),
                feed.ahead(),
                feed.settings.max_bytes(),
            )
        };
        let Some(view) = view else {
            return status;
        };
        let status = ReplayStatus {
            memory: view.memory(max_bytes),
            ..status
        };
        let measured = view.read(false, |measure: &mut Measure, visited: Visited<'_>| {
            let packet = visited.packet;
            measure.bytes += PACKET_OVERHEAD + u64::from(packet.length);
            measure.packets += 1;
            if visited.track == 0 && packet.is_keyframe {
                measure.gops += 1;
            }
        });
        match measured {
            Ok(Some(mut window)) => {
                for (_, packet) in &ahead {
                    if window.origin.plays(packet) {
                        window.gathered.bytes += PACKET_OVERHEAD + packet.data.len() as u64;
                        window.gathered.packets += 1;
                    }
                }
                ReplayStatus {
                    bytes: window.gathered.bytes,
                    packets: window.gathered.packets,
                    gops: window.gathered.gops,
                    span: window.span,
                    ..status
                }
            }
            _ => status,
        }
    }

    /// Everything held now, to be saved. What may be larger than the memory
    /// cap, on the disk or on a delay's storage, stays where it is and is
    /// read as it is written, so a save of twenty minutes takes a few
    /// seconds of it in memory (ADR-0404). What the program's store holds in
    /// memory is not copied either: the store is
    /// [frozen](crate::services::packet_store::PacketStore::freeze) for the
    /// clip and goes on in other memory (ADR-0430). The rest is a
    /// [snapshot](Self::snapshot).
    ///
    /// # Errors
    ///
    /// As [`Self::snapshot`].
    pub fn take(&self) -> Result<ReplayClip, ReplayError> {
        self.take_last(None)
    }

    /// [`Self::take`], then the last `length` of it alone when one is given,
    /// as [`ReplayClip::last`] cuts it; what comes before is not read.
    ///
    /// # Errors
    ///
    /// As [`Self::snapshot`].
    pub fn take_last(&self, length: Option<Duration>) -> Result<ReplayClip, ReplayError> {
        let frozen = {
            let feed = lock(&self.feed);
            if let (Some(tracks), Some(shared)) = (&feed.tracks, &feed.shared) {
                if shared.outgrows(feed.settings) {
                    let stored = shared
                        .stored(feed.settings, feed.frame)?
                        .ok_or(ReplayError::Empty)?;
                    let clip = ReplayClip::stored(tracks.clone(), feed.taps.clone(), stored)?;
                    return Ok(match length {
                        Some(length) => clip.last(length),
                        None => clip,
                    });
                }
                let taps = feed.taps.clone();
                Some((
                    tracks.clone(),
                    taps,
                    shared.source(),
                    feed.settings,
                    feed.frame,
                ))
            } else {
                None
            }
        };
        // Without the buffer's lock: the fan-out never waits for it.
        if let Some((tracks, taps, source, settings, frame)) = frozen {
            if let Some(stored) = source.frozen(settings, frame) {
                let clip = ReplayClip::stored(tracks, taps, stored?)?;
                return Ok(match length {
                    Some(length) => clip.last(length),
                    None => clip,
                });
            }
        }
        self.copied(length)
    }

    /// Everything held now, ready to write: from the window's keyframe,
    /// in decoding time order, with timestamps from zero. The window is
    /// read out of the store without the buffer's lock.
    ///
    /// # Errors
    ///
    /// [`ReplayError::Empty`] while nothing is held;
    /// [`ReplayError::Store`] when the window could not be read.
    pub fn snapshot(&self) -> Result<ReplayClip, ReplayError> {
        self.copied(None)
    }

    /// [`Self::snapshot`] of the last `length`.
    fn copied(&self, length: Option<Duration>) -> Result<ReplayClip, ReplayError> {
        let (tracks, taps, view, ahead) = {
            let feed = lock(&self.feed);
            match (feed.tracks.clone(), feed.view()) {
                (Some(tracks), Some(view)) => (tracks, feed.taps.clone(), view, feed.ahead()),
                _ => return Err(ReplayError::Empty),
            }
        };
        let window = view
            .last(length)
            .read(true, |held: &mut Gathered, visited: Visited<'_>| {
                let stored = visited.packet;
                if let (Some(payload), Ok(at)) = (visited.payload, stored.dts.as_nanos()) {
                    held.push((at, visited.track, stored.packet(payload)));
                }
            })?
            .ok_or(ReplayError::Empty)?;
        let origin = window.origin;
        let mut held = window.gathered;
        for (track, packet) in ahead {
            if let (true, Ok(at)) = (origin.plays(&packet), packet.dts.as_nanos()) {
                held.push((at, track, packet));
            }
        }
        // Stable: each track keeps its own order; the video first at a tie,
        // so the clip starts on its keyframe.
        held.sort_by_key(|(at, track, _)| (*at, *track != 0));
        let packets = held
            .into_iter()
            .map(|(_, track, packet)| (track, origin.rebase(packet)))
            .collect();
        Ok(ReplayClip::held(tracks, taps, packets, window.span))
    }

    /// Write everything held now into `sink` as `container`, on this
    /// thread; pushes go on meanwhile.
    ///
    /// # Errors
    ///
    /// [`ReplayError::Empty`], or why the store or the muxer failed.
    pub fn save(
        &self,
        muxing: &dyn MuxingPort,
        container: Container,
        sink: MuxSink,
    ) -> Result<MuxSummary, ReplayError> {
        self.take()?
            .write(muxing, container, sink)
            .map(|(summary, _)| summary)
    }
}

/// One frame of `tracks`' video in nanoseconds, 0 when it has no rate.
///
/// # Errors
///
/// [`ReplayError::Tracks`] unless the first track is video and every other
/// is audio.
fn frame_of(tracks: &[TrackConfig]) -> Result<i64, ReplayError> {
    let Some((TrackConfig::Video(video), audio)) = tracks.split_first() else {
        return Err(ReplayError::Tracks);
    };
    if audio
        .iter()
        .any(|track| !matches!(track, TrackConfig::Audio(_)))
    {
        return Err(ReplayError::Tracks);
    }
    Ok(video
        .frame_rate
        .frame_duration()
        .map_or(0, |frame| i64::try_from(frame.as_nanos()).unwrap_or(0)))
}

/// `at` with `origin` taken off, never below zero.
fn shifted(at: Timestamp, origin: Timestamp) -> Timestamp {
    let origin = if origin.time_base_hz == at.time_base_hz {
        Some(origin)
    } else {
        origin.rescale(at.time_base_hz).ok()
    };
    origin.map_or(at, |origin| {
        Timestamp::new(
            at.ticks.saturating_sub(origin.ticks).max(0),
            at.time_base_hz,
        )
    })
}

/// `packet` with `origin` taken off both timestamps, never below zero.
fn rebased(mut packet: EncodedPacket, origin: Timestamp) -> EncodedPacket {
    packet.pts = shifted(packet.pts, origin);
    packet.dts = shifted(packet.dts, origin);
    packet
}

/// Write `clip` into `sink` as `container` on a thread of its own named
/// [`SAVE_THREAD`], so that neither the caller nor the pipeline waits on
/// the disk.
///
/// # Errors
///
/// The thread could not start.
pub fn spawn_save(
    clip: ReplayClip,
    muxing: Arc<dyn MuxingPort>,
    container: Container,
    sink: MuxSink,
) -> std::io::Result<JoinHandle<Result<MuxSummary, ReplayError>>> {
    std::thread::Builder::new()
        .name(SAVE_THREAD.into())
        .spawn(move || {
            clip.write(muxing.as_ref(), container, sink)
                .map(|(summary, _)| summary)
        })
}

#[cfg(test)]
mod disk_tests;
#[cfg(test)]
mod shared_tests;
#[cfg(test)]
mod store_tests;
#[cfg(test)]
mod tests;
