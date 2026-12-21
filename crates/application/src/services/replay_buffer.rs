//! The replay buffer (TASK.md 8.3, ADR-0121): the last seconds of the
//! program's encoded packets, kept in memory so that a save writes them to
//! a file while every output goes on.
//!
//! It holds encoded packets only, never frames or textures. Each payload
//! is copied once, when it is pushed, into memory of the buffer's own: a
//! packet's `Bytes` may point into an encoder's output arena (4 MiB each
//! for NVENC, ADR-0050), and holding it for the whole replay length would
//! pin that arena, so a byte cap on the payloads alone would not bound
//! the memory (ADR-0089 §4).
//!
//! The packets are held in whole groups of pictures (GOPs), each from a
//! video keyframe, so the buffer always starts on a keyframe. After every
//! push, GOPs leave from the front:
//!
//! 1. while the GOPs after the first still span the configured length, so
//!    the buffer holds at least that length once it has seen it, and at
//!    most one GOP more;
//! 2. while the held bytes exceed the cap and more than one GOP is held;
//! 3. when the newest GOP alone exceeds the cap, it is dropped too and the
//!    buffer waits for the next keyframe (counted as an oversized GOP).
//!
//! The cap therefore holds after every push. What counts against it is
//! every payload plus [`PACKET_OVERHEAD`] per packet.
//!
//! Audio packets go with the GOP whose keyframe presents at or before
//! them, so an audio packet that reaches the fan-out a little after the
//! next keyframe still lands in the GOP it plays in; one that presents
//! before the oldest keyframe is dropped.
//!
//! A save takes a snapshot under a short lock (reference counts on the
//! buffer's own copies), then writes it through the [`MuxingPort`] on the
//! caller's thread or on a thread of its own ([`spawn_save`]): pushes go
//! on meanwhile. The saved file starts at zero on its first keyframe.
//!
//! The buffer is meant to become a reader (a cursor) of the shared packet
//! store of ADR-0089 (TASK.md 17.2d); until that store exists it keeps
//! its own memory, with the same push and snapshot surface.

use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use bytes::Bytes;
use openrecord_media_core::Timestamp;
use thiserror::Error;

use crate::ports::encoding::EncodedPacket;
use crate::ports::muxing::{
    Container, MuxError, MuxSink, MuxSummary, MuxingPort, TrackConfig, TrackIndex,
};

/// Name of a save's thread ([`spawn_save`]).
pub const SAVE_THREAD: &str = "openrecord-replay-save";

/// What each held packet costs against the cap besides its payload: the
/// bookkeeping the buffer keeps for it.
pub const PACKET_OVERHEAD: u64 = std::mem::size_of::<Held>() as u64;

const MIB: u64 = 1024 * 1024;

/// How long the replay is and how much memory it may take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReplaySettings {
    seconds: u32,
    max_bytes: u64,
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
        Ok(Self { seconds, max_bytes })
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
}

/// What the buffer holds and what it left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ReplayStatus {
    /// Whether it has tracks and takes packets.
    pub active: bool,
    /// Bytes counted against the cap: payloads plus
    /// [`PACKET_OVERHEAD`] per packet.
    pub bytes: u64,
    /// Packets held, every track together.
    pub packets: usize,
    /// GOPs held.
    pub gops: usize,
    /// Video time from the oldest keyframe to the end of the newest
    /// frame.
    pub span: Duration,
    /// Video packets left out because no keyframe had started a GOP.
    pub skipped: u64,
    /// GOPs dropped because one alone was larger than the cap.
    pub oversized: u64,
    /// Times a video decode time going backwards (a new encoder session)
    /// emptied the buffer.
    pub resets: u64,
    /// Audio packets left out: before the oldest keyframe, out of order,
    /// of an unknown track or with a time that does not convert.
    pub audio_dropped: u64,
}

/// One packet held, with its decode time in nanoseconds.
#[derive(Debug)]
struct Held {
    track: TrackIndex,
    at: i64,
    packet: EncodedPacket,
}

/// A GOP: a video keyframe, the packets after it until the next one, and
/// the audio that plays meanwhile.
#[derive(Debug)]
struct Gop {
    key: Timestamp,
    /// The keyframe's decode time in nanoseconds.
    start: i64,
    packets: Vec<Held>,
    bytes: u64,
}

#[derive(Debug)]
struct Ring {
    settings: ReplaySettings,
    tracks: Option<Vec<TrackConfig>>,
    /// One video frame in nanoseconds.
    frame: i64,
    gops: VecDeque<Gop>,
    bytes: u64,
    packets: usize,
    last_video: Option<i64>,
    last_audio: Vec<Option<i64>>,
    skipped: u64,
    oversized: u64,
    resets: u64,
    audio_dropped: u64,
}

impl Ring {
    fn new(settings: ReplaySettings) -> Self {
        Self {
            settings,
            tracks: None,
            frame: 0,
            gops: VecDeque::new(),
            bytes: 0,
            packets: 0,
            last_video: None,
            last_audio: Vec::new(),
            skipped: 0,
            oversized: 0,
            resets: 0,
            audio_dropped: 0,
        }
    }

    /// Let go of every packet.
    fn drop_media(&mut self) {
        self.gops = VecDeque::new();
        self.bytes = 0;
        self.packets = 0;
    }

    fn span(&self) -> Duration {
        match (self.gops.front(), self.last_video) {
            (Some(front), Some(last)) => {
                let nanos = last.saturating_sub(front.start).saturating_add(self.frame);
                Duration::from_nanos(u64::try_from(nanos).unwrap_or(0))
            }
            _ => Duration::ZERO,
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
            return;
        }
        self.evict();
    }

    fn push_video(&mut self, packet: &EncodedPacket) {
        let Ok(at) = packet.dts.as_nanos() else {
            self.skipped += 1;
            return;
        };
        if self.last_video.is_some_and(|last| at <= last) {
            // A new encoder session: its packets cannot follow the old
            // ones in one file.
            self.drop_media();
            self.last_audio.iter_mut().for_each(|last| *last = None);
            self.resets += 1;
        }
        self.last_video = Some(at);
        if packet.is_keyframe {
            self.gops.push_back(Gop {
                key: packet.dts,
                start: at,
                packets: Vec::new(),
                bytes: 0,
            });
        } else if self.gops.is_empty() {
            self.skipped += 1;
            return;
        }
        let newest = self.gops.len() - 1;
        self.hold(newest, 0, at, packet);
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
        let Some(gop) = self.gops.iter().rposition(|gop| gop.start <= presented) else {
            self.audio_dropped += 1;
            return;
        };
        *last = Some(at);
        self.hold(gop, track, at, packet);
    }

    /// Keep a copy of `packet` in GOP `gop`.
    fn hold(&mut self, gop: usize, track: TrackIndex, at: i64, packet: &EncodedPacket) {
        // Our own copy: the encoder's memory is never pinned.
        let data = Bytes::copy_from_slice(&packet.data);
        let cost = data.len() as u64 + PACKET_OVERHEAD;
        let gop = &mut self.gops[gop];
        gop.packets.push(Held {
            track,
            at,
            packet: EncodedPacket {
                video_codec: packet.video_codec,
                framing: packet.framing,
                data,
                pts: packet.pts,
                dts: packet.dts,
                is_keyframe: packet.is_keyframe,
            },
        });
        gop.bytes += cost;
        self.bytes += cost;
        self.packets += 1;
    }

    fn pop_front(&mut self) {
        if let Some(gop) = self.gops.pop_front() {
            self.bytes -= gop.bytes;
            self.packets -= gop.packets.len();
        }
    }

    fn evict(&mut self) {
        let length = i64::try_from(self.settings.duration().as_nanos()).unwrap_or(i64::MAX);
        if let Some(last) = self.last_video {
            while self.gops.len() > 1
                && last
                    .saturating_sub(self.gops[1].start)
                    .saturating_add(self.frame)
                    >= length
            {
                self.pop_front();
            }
        }
        let cap = self.settings.max_bytes;
        while self.bytes > cap && self.gops.len() > 1 {
            self.pop_front();
        }
        if self.bytes > cap {
            // One GOP alone is larger than the cap: wait for the next
            // keyframe rather than break the cap.
            self.drop_media();
            self.oversized += 1;
        }
    }

    fn status(&self) -> ReplayStatus {
        ReplayStatus {
            active: self.tracks.is_some(),
            bytes: self.bytes,
            packets: self.packets,
            gops: self.gops.len(),
            span: self.span(),
            skipped: self.skipped,
            oversized: self.oversized,
            resets: self.resets,
            audio_dropped: self.audio_dropped,
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Every critical section leaves a valid ring before anything that can
    // panic.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The replay buffer; see the module documentation. Shared between the
/// fan-out that pushes and whoever saves.
#[derive(Debug)]
pub struct ReplayBuffer {
    ring: Mutex<Ring>,
}

impl Default for ReplayBuffer {
    fn default() -> Self {
        Self::new(ReplaySettings::default())
    }
}

impl ReplayBuffer {
    /// An inactive buffer with `settings`: it takes packets once
    /// [`ReplayBuffer::begin`] gave it its tracks.
    #[must_use]
    pub fn new(settings: ReplaySettings) -> Self {
        Self {
            ring: Mutex::new(Ring::new(settings)),
        }
    }

    /// The length and cap in force.
    pub fn settings(&self) -> ReplaySettings {
        lock(&self.ring).settings
    }

    /// Change the length and the cap; what no longer fits leaves at once.
    pub fn set_settings(&self, settings: ReplaySettings) {
        let mut ring = lock(&self.ring);
        ring.settings = settings;
        ring.evict();
    }

    /// Start holding packets of `tracks`: the video at index 0, then the
    /// audio tracks, as a save will write them. Whatever was held before
    /// is let go, as it belongs to another encoder session.
    ///
    /// # Errors
    ///
    /// [`ReplayError::Tracks`] unless the first track is video and every
    /// other is audio.
    pub fn begin(&self, tracks: Vec<TrackConfig>) -> Result<(), ReplayError> {
        let frame = match tracks.first() {
            Some(TrackConfig::Video(video)) => video.frame_rate.frame_duration(),
            _ => return Err(ReplayError::Tracks),
        };
        if tracks[1..]
            .iter()
            .any(|track| !matches!(track, TrackConfig::Audio(_)))
        {
            return Err(ReplayError::Tracks);
        }
        let mut ring = lock(&self.ring);
        ring.drop_media();
        ring.frame = frame.map_or(0, |frame| i64::try_from(frame.as_nanos()).unwrap_or(0));
        ring.last_video = None;
        ring.last_audio = vec![None; tracks.len() - 1];
        ring.tracks = Some(tracks);
        Ok(())
    }

    /// Stop taking packets and let go of everything held.
    pub fn end(&self) {
        let mut ring = lock(&self.ring);
        ring.drop_media();
        ring.tracks = None;
        ring.last_video = None;
        ring.last_audio.clear();
    }

    /// Hold a copy of `packet` of track `track` (0 for the video), in
    /// decoding order per track. Ignored while inactive. Takes the lock
    /// for one copy of the payload and the evictions it causes.
    pub fn push(&self, track: TrackIndex, packet: &EncodedPacket) {
        lock(&self.ring).push(track, packet);
    }

    /// What the buffer holds now.
    pub fn status(&self) -> ReplayStatus {
        lock(&self.ring).status()
    }

    /// Everything held now, ready to write: from the oldest keyframe, in
    /// decoding time order, with timestamps from zero. The lock is held
    /// only to count references to the held packets.
    ///
    /// # Errors
    ///
    /// [`ReplayError::Empty`] while nothing is held.
    pub fn snapshot(&self) -> Result<ReplayClip, ReplayError> {
        let ring = lock(&self.ring);
        let (Some(tracks), Some(front)) = (ring.tracks.as_ref(), ring.gops.front()) else {
            return Err(ReplayError::Empty);
        };
        let origin = front.key;
        let tracks = tracks.clone();
        let duration = ring.span();
        let mut held: Vec<(i64, TrackIndex, EncodedPacket)> = Vec::with_capacity(ring.packets);
        held.extend(
            ring.gops
                .iter()
                .flat_map(|gop| &gop.packets)
                .map(|held| (held.at, held.track, held.packet.clone())),
        );
        drop(ring);
        // Stable: each track keeps its own order.
        held.sort_by_key(|(at, _, _)| *at);
        let packets = held
            .into_iter()
            .map(|(_, track, packet)| (track, rebased(packet, origin)))
            .collect();
        Ok(ReplayClip {
            tracks,
            packets,
            duration,
        })
    }

    /// Write everything held now into `sink` as `container`, on this
    /// thread; pushes go on meanwhile.
    ///
    /// # Errors
    ///
    /// [`ReplayError::Empty`], or why the muxer failed.
    pub fn save(
        &self,
        muxing: &dyn MuxingPort,
        container: Container,
        sink: MuxSink,
    ) -> Result<MuxSummary, ReplayError> {
        self.snapshot()?.write(muxing, container, sink)
    }
}

/// `packet` with `origin` taken off both timestamps, never below zero.
fn rebased(mut packet: EncodedPacket, origin: Timestamp) -> EncodedPacket {
    let shift = |at: Timestamp| {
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
    };
    packet.pts = shift(packet.pts);
    packet.dts = shift(packet.dts);
    packet
}

/// A snapshot of the replay buffer, ready to write.
#[derive(Clone)]
pub struct ReplayClip {
    tracks: Vec<TrackConfig>,
    packets: Vec<(TrackIndex, EncodedPacket)>,
    duration: Duration,
}

impl fmt::Debug for ReplayClip {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReplayClip")
            .field("tracks", &self.tracks.len())
            .field("packets", &self.packets.len())
            .field("duration", &self.duration)
            .finish()
    }
}

impl ReplayClip {
    /// The tracks, video first.
    pub fn tracks(&self) -> &[TrackConfig] {
        &self.tracks
    }

    /// Every packet with its track, in decoding time order, from zero.
    pub fn packets(&self) -> &[(TrackIndex, EncodedPacket)] {
        &self.packets
    }

    /// Video time from the first keyframe to the end of the last frame.
    pub fn duration(&self) -> Duration {
        self.duration
    }

    /// Write the clip into `sink` as `container` through `muxing`.
    ///
    /// # Errors
    ///
    /// Why the muxer refused the tracks or a packet, or the sink failed;
    /// the sink then holds a partial file.
    pub fn write(
        &self,
        muxing: &dyn MuxingPort,
        container: Container,
        sink: MuxSink,
    ) -> Result<MuxSummary, ReplayError> {
        let mut writer = muxing.open(container, self.tracks.clone(), sink)?;
        for (track, packet) in &self.packets {
            writer.write_packet(*track, packet)?;
        }
        Ok(writer.finish()?)
    }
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
        .spawn(move || clip.write(muxing.as_ref(), container, sink))
}

#[cfg(test)]
mod tests;
