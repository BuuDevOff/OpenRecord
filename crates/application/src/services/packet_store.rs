//! The shared encoded packet store of Instant Delay and the replay buffer
//! (TASK.md 17.2a and 17.2b, ADR-0089 §1, §3 and §4,
//! `docs/architecture/instant-delay.md` § 3.4, § 3.5 and § 4).
//!
//! **One writer.** [`PacketStore::new`] gives the only [`StoreWriter`].
//! It appends records: a copy of each packet's payload behind an inline
//! header ([`HEADER_LEN`] bytes) with the epoch, the track, the keyframe
//! flag, pts and dts with their time bases, the codec and framing, the
//! capture time from the media clock, the payload length and a CRC-32 of
//! header and payload. A gap record marks packets the hand-off had to
//! drop ([`hand_off`]). The payload is copied once into the store's own
//! medium, so an encoder's output arena is never pinned (ADR-0089 §4).
//!
//! **Epochs.** [`StoreWriter::begin_epoch`] opens an epoch: one encoder
//! session and its tracks (codec configuration, frame rate). Every record
//! carries the epoch it was written in; [`PacketStore::epoch_tracks`]
//! gives the tracks of the last [`StoreSettings::max_epochs`] epochs. An
//! older epoch's tracks are forgotten even if records of it are still
//! held: a reader that finds no tracks for an epoch treats its records
//! as unusable.
//!
//! **Keyframe index.** Each video keyframe gets an entry (epoch, capture
//! time, position, pts, dts) in a bounded index, so a cursor can seek the
//! latest keyframe at or before a time, never a newer one.
//!
//! **Cursors.** [`PacketStore::open_cursor`] registers a reader with the
//! delay it plays at. A cursor is a position and nothing else: the writer
//! never waits for one and never keeps a byte because of one. A read
//! takes no lock of the store; it copies the record out of the medium
//! (whose memory medium locks one segment per copy) and then checks that
//! the writer did not reuse those bytes meanwhile. A cursor whose
//! position fell behind the oldest record held gets
//! [`StoreError::Overrun`]; one whose record fails its checksum gets
//! [`StoreError::Corrupt`]. Either way it reads nothing stale and must
//! seek.
//!
//! **Retention (17.2b).** The store keeps content for the largest delay
//! of its open cursors (at most 1200 s, the limit of
//! [`StreamDelay`]) plus a GOP margin ([`StoreSettings::gop_margin`], at
//! most [`StoreSettings::MAX_GOP_MARGIN`]). After each append it lets go
//! of everything before the latest keyframe whose capture time is at or
//! before `newest capture - retention`, so the content held spans at
//! least the retention once that much was written, and at most the
//! retention plus one GOP: a cursor at the full 1200 s still finds its
//! keyframe at or before `now - 1200 s`. The medium's capacity bounds the
//! bytes whatever the retention: a record that does not fit pushes the
//! oldest ones out, and [`StoreStats::short_bytes`] counts what retention
//! wanted but the capacity could not keep.
//!
//! **Changing the medium.** [`StoreWriter::move_to`] moves the store onto
//! another medium while it runs (a longer delay needs a larger ring file,
//! the replay buffer alone needs memory only): [`StoreWriter::move_step`]
//! copies what is held a little at a time, between appends, at the same
//! positions, then the store reads and writes the new medium. No position
//! changes, so no cursor, keyframe or epoch does.
//!
//! Positions are logical byte offsets that only grow (see
//! [`crate::ports::packet_store`]). Once warm (every medium segment
//! written once, the index and the caller's read buffer at their size),
//! appending and reading allocate nothing.

pub mod hand_off;
pub mod hook;
mod memory;
mod record;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};
use std::time::Duration;

use bytes::Bytes;
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::Timestamp;
use thiserror::Error;

use crate::ports::encoding::{EncodedPacket, PacketFraming, VideoCodec};
use crate::ports::muxing::{TrackConfig, TrackIndex};
use crate::ports::packet_store::{MediumError, PacketMedium};

pub use memory::{MemoryMedium, DEFAULT_SEGMENT};
pub use record::HEADER_LEN;

use record::{checksum, Header, Kind};

/// Why the store refused a record, a cursor or its settings.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum StoreError {
    /// The settings are out of range.
    #[error("invalid packet store settings: {0}")]
    Settings(&'static str),
    /// No epoch was begun before a record.
    #[error("no epoch was begun")]
    NoEpoch,
    /// The epoch has no such track, or more tracks than a record can name.
    #[error("the epoch has no track {0}")]
    Track(TrackIndex),
    /// A time does not convert to nanoseconds.
    #[error("a packet time does not convert to nanoseconds")]
    Time,
    /// The record is larger than the whole medium.
    #[error("a record of {size} bytes does not fit a store of {capacity} bytes")]
    TooLarge {
        /// Bytes of the record, header included.
        size: u64,
        /// Capacity of the medium.
        capacity: u64,
    },
    /// Every cursor slot is taken.
    #[error("the packet store has no free cursor")]
    NoCursor,
    /// The cursor's position is no longer held: the writer went past it.
    #[error("the cursor at {position} was overrun; the store starts at {oldest}")]
    Overrun {
        /// The cursor's position.
        position: u64,
        /// The oldest position held.
        oldest: u64,
    },
    /// The record at the position does not check out.
    #[error("the record at {position} is corrupt")]
    Corrupt {
        /// The record's position.
        position: u64,
    },
    /// The medium failed.
    #[error(transparent)]
    Medium(#[from] MediumError),
}

/// An encoder session and its tracks, numbered from 1 in the order they
/// began.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Epoch(u32);

impl Epoch {
    /// The epoch's number.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

/// Bounds of the store besides the medium's capacity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoreSettings {
    gop_margin: Duration,
    max_keyframes: usize,
    max_cursors: usize,
    max_epochs: usize,
}

impl StoreSettings {
    /// The GOP margin by default: two GOPs of 2 s.
    pub const DEFAULT_GOP_MARGIN: Duration = Duration::from_secs(4);
    /// The largest GOP margin.
    pub const MAX_GOP_MARGIN: Duration = Duration::from_secs(60);
    /// Keyframes indexed by default: 1200 s with a keyframe every
    /// 0.3 s, and more than four times the 600 of a 2 s GOP.
    pub const DEFAULT_MAX_KEYFRAMES: usize = 4096;
    /// Cursors by default: one per destination, the replay buffer, clips
    /// and a delay being built. Nothing limits how many channels go live,
    /// and a channel without a cursor gets nothing, so the bound is far
    /// above any real count; a free slot costs one pointer.
    pub const DEFAULT_MAX_CURSORS: usize = 256;
    /// Epochs whose tracks are kept by default.
    pub const DEFAULT_MAX_EPOCHS: usize = 16;

    /// Settings with a GOP margin, an index of `max_keyframes` entries,
    /// `max_cursors` cursors and the tracks of `max_epochs` epochs.
    ///
    /// # Errors
    ///
    /// [`StoreError::Settings`] when the margin is above
    /// [`Self::MAX_GOP_MARGIN`] or a count is zero.
    pub fn new(
        gop_margin: Duration,
        max_keyframes: usize,
        max_cursors: usize,
        max_epochs: usize,
    ) -> Result<Self, StoreError> {
        if gop_margin > Self::MAX_GOP_MARGIN {
            return Err(StoreError::Settings("the GOP margin is at most 60 s"));
        }
        if max_keyframes == 0 || max_cursors == 0 || max_epochs == 0 {
            return Err(StoreError::Settings(
                "keyframes, cursors and epochs are at least one",
            ));
        }
        Ok(Self {
            gop_margin,
            max_keyframes,
            max_cursors,
            max_epochs,
        })
    }

    /// Content kept beyond the largest delay.
    pub fn gop_margin(self) -> Duration {
        self.gop_margin
    }

    /// Entries of the keyframe index.
    pub fn max_keyframes(self) -> usize {
        self.max_keyframes
    }

    /// Cursors open at once.
    pub fn max_cursors(self) -> usize {
        self.max_cursors
    }

    /// Epochs whose tracks are kept.
    pub fn max_epochs(self) -> usize {
        self.max_epochs
    }
}

impl Default for StoreSettings {
    fn default() -> Self {
        Self {
            gop_margin: Self::DEFAULT_GOP_MARGIN,
            max_keyframes: Self::DEFAULT_MAX_KEYFRAMES,
            max_cursors: Self::DEFAULT_MAX_CURSORS,
            max_epochs: Self::DEFAULT_MAX_EPOCHS,
        }
    }
}

/// An entry of the keyframe index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyframeEntry {
    /// The epoch of the keyframe.
    pub epoch: Epoch,
    /// Its position in the store.
    pub position: u64,
    /// Its capture time, in nanoseconds of the media clock.
    pub capture: Timestamp,
    /// Its presentation time.
    pub pts: Timestamp,
    /// Its decoding time.
    pub dts: Timestamp,
}

/// A packet read from the store; the payload is in the caller's buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoredPacket {
    /// The record's position.
    pub position: u64,
    /// The epoch it was written in.
    pub epoch: Epoch,
    /// Its track in the epoch's tracks.
    pub track: TrackIndex,
    /// Its capture time, in nanoseconds of the media clock.
    pub capture: Timestamp,
    /// The packet's video codec, `None` for audio.
    pub video_codec: Option<VideoCodec>,
    /// The payload's framing.
    pub framing: PacketFraming,
    /// Presentation time.
    pub pts: Timestamp,
    /// Decoding time.
    pub dts: Timestamp,
    /// Whether the packet begins with a keyframe.
    pub is_keyframe: bool,
    /// Bytes of the payload.
    pub length: u32,
}

impl StoredPacket {
    /// The packet as the encoder gave it, with `data` as its payload.
    #[must_use]
    pub fn packet(&self, data: Bytes) -> EncodedPacket {
        EncodedPacket {
            video_codec: self.video_codec,
            framing: self.framing,
            data,
            pts: self.pts,
            dts: self.dts,
            is_keyframe: self.is_keyframe,
        }
    }
}

/// A gap read from the store: packets the hand-off dropped here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoredGap {
    /// The record's position.
    pub position: u64,
    /// The epoch the gap is in.
    pub epoch: Epoch,
    /// Packets dropped.
    pub dropped: u32,
    /// Capture time of the first packet dropped.
    pub capture: Timestamp,
}

/// What a record keeps of a packet besides its payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PacketInfo {
    video_codec: Option<VideoCodec>,
    framing: PacketFraming,
    pts: Timestamp,
    dts: Timestamp,
    is_keyframe: bool,
}

impl PacketInfo {
    fn of(packet: &EncodedPacket) -> Self {
        Self {
            video_codec: packet.video_codec,
            framing: packet.framing,
            pts: packet.pts,
            dts: packet.dts,
            is_keyframe: packet.is_keyframe,
        }
    }
}

/// What a cursor read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Read {
    /// Nothing newer is held yet.
    Pending,
    /// The next record is of another epoch than the last one read (or
    /// the first since the cursor opened or sought): this one. Nothing
    /// was consumed; the next read gives the record.
    Epoch(Epoch),
    /// A packet; its payload is in the buffer.
    Packet(StoredPacket),
    /// A gap.
    Gap(StoredGap),
}

/// What the store holds and did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StoreStats {
    /// Bytes of the medium.
    pub capacity: u64,
    /// Bytes the medium allocated so far.
    pub allocated: u64,
    /// Bytes of records held, headers included.
    pub held_bytes: u64,
    /// The oldest position held.
    pub oldest: u64,
    /// The position the next record takes.
    pub newest: u64,
    /// Capture time from the oldest record held to the newest.
    pub span: Duration,
    /// Content kept: the largest cursor delay plus the GOP margin.
    pub retention: Duration,
    /// Packets appended since the store began.
    pub packets: u64,
    /// Gap records appended.
    pub gaps: u64,
    /// Packets the gap records say were dropped.
    pub dropped: u64,
    /// Bytes let go because retention no longer needed them.
    pub expired_bytes: u64,
    /// Bytes pushed out by the capacity.
    pub pushed_out_bytes: u64,
    /// Of those, bytes retention still wanted.
    pub short_bytes: u64,
    /// Keyframes indexed now.
    pub keyframes: usize,
    /// Index entries let go because the index was full.
    pub index_overflows: u64,
    /// Times the oldest record did not check out when it had to be
    /// pushed out, so the store went on from the next indexed keyframe
    /// (or let everything go); those bytes count as pushed out and
    /// short.
    pub damaged: u64,
    /// Cursors open.
    pub cursors: usize,
    /// Reads that found their cursor overrun, every cursor together.
    pub overruns: u64,
}

/// What a cursor stands at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorStatus {
    /// The delay it plays at.
    pub delay: StreamDelay,
    /// Its position.
    pub position: u64,
    /// Bytes held from its position to the newest record: what it has
    /// yet to read. Zero when overrun.
    pub behind_bytes: u64,
    /// Whether the writer went past its position.
    pub overrun: bool,
    /// Reads that found it overrun.
    pub overruns: u64,
}

#[derive(Debug)]
struct CursorSlot {
    delay: AtomicU32,
    position: AtomicU64,
    overruns: AtomicU64,
}

#[derive(Debug)]
struct Meta {
    epoch: Option<(Epoch, Arc<[TrackConfig]>)>,
    epochs: VecDeque<(Epoch, Arc<[TrackConfig]>)>,
    keyframes: VecDeque<KeyframeEntry>,
    cursors: Vec<Option<Arc<CursorSlot>>>,
    retention: i64,
    newest_capture: Option<i64>,
    oldest_capture: Option<i64>,
    packets: u64,
    gaps: u64,
    dropped: u64,
    expired_bytes: u64,
    pushed_out_bytes: u64,
    short_bytes: u64,
    index_overflows: u64,
    damaged: u64,
    closed_overruns: u64,
}

#[derive(Debug)]
struct Shared {
    /// Replaced only by the writer, once the new medium holds everything
    /// held ([`StoreWriter::move_step`]). A read clones the handle, so it
    /// ends on the medium it began with, whose bytes no one writes again.
    medium: RwLock<Arc<dyn PacketMedium>>,
    settings: StoreSettings,
    /// The oldest position held. Raised before the bytes are reused.
    tail: AtomicU64,
    /// The position after the newest record. Raised once it is written.
    head: AtomicU64,
    meta: Mutex<Meta>,
}

fn nanos(duration: Duration) -> i64 {
    i64::try_from(duration.as_nanos()).unwrap_or(i64::MAX)
}

fn duration_between(from: i64, to: i64) -> Duration {
    Duration::from_nanos(u64::try_from(to.saturating_sub(from)).unwrap_or(0))
}

impl Shared {
    fn medium(&self) -> Arc<dyn PacketMedium> {
        // The section only clones or replaces the handle.
        Arc::clone(&self.medium.read().unwrap_or_else(PoisonError::into_inner))
    }

    fn meta(&self) -> MutexGuard<'_, Meta> {
        // Every section leaves the metadata whole before it can panic.
        self.meta.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn retention_for(&self, meta: &Meta) -> i64 {
        let largest = meta
            .cursors
            .iter()
            .flatten()
            .map(|slot| slot.delay.load(Ordering::Relaxed))
            .max()
            .unwrap_or(0)
            .min(StreamDelay::MAX_SECONDS);
        nanos(Duration::from_secs(u64::from(largest)) + self.settings.gop_margin)
    }

    fn status_of(&self, slot: &CursorSlot, position: u64) -> CursorStatus {
        let tail = self.tail.load(Ordering::SeqCst);
        let head = self.head.load(Ordering::Acquire);
        let overrun = position < tail;
        CursorStatus {
            delay: StreamDelay::from_seconds(slot.delay.load(Ordering::Relaxed))
                .unwrap_or(StreamDelay::MAX),
            position,
            behind_bytes: if overrun {
                0
            } else {
                head.saturating_sub(position)
            },
            overrun,
            overruns: slot.overruns.load(Ordering::Relaxed),
        }
    }

    fn read_header(&self, position: u64) -> Result<([u8; HEADER_LEN], Header), StoreError> {
        let mut raw = [0_u8; HEADER_LEN];
        self.medium().read_at(position, &mut raw)?;
        let header = Header::decode(&raw).ok_or(StoreError::Corrupt { position })?;
        Ok((raw, header))
    }
}

/// The store, shared by its readers; see the module documentation.
/// Cloning gives another handle to the same store.
#[derive(Debug, Clone)]
pub struct PacketStore {
    shared: Arc<Shared>,
}

/// The only writer of a store.
#[derive(Debug)]
pub struct StoreWriter {
    shared: Arc<Shared>,
    /// The medium the store moves to, while it moves.
    moving: Option<Move>,
}

/// A move to another medium in progress.
#[derive(Debug)]
struct Move {
    to: Arc<dyn PacketMedium>,
    /// Everything held before this position is in `to` already.
    copied: u64,
    buffer: Vec<u8>,
}

/// Bytes read at a time where a medium cannot be read whole while the
/// store moves off it.
const MOVE_AROUND: usize = 64 * 1024;

/// Fill `out` with what `medium` holds from `position`. What it cannot
/// read is left as zeros, which no record checks out from: a cursor and
/// the writer find the hole there, as they would have on `medium`.
fn read_around(medium: &dyn PacketMedium, position: u64, out: &mut [u8]) {
    if medium.read_at(position, out).is_ok() {
        return;
    }
    let mut at = position;
    let mut lost = 0;
    for part in out.chunks_mut(MOVE_AROUND) {
        if medium.read_at(at, part).is_err() {
            part.fill(0);
            lost += part.len();
        }
        at += part.len() as u64;
    }
    tracing::warn!(
        bytes = lost,
        "content the packet store could not read stays behind as it moves"
    );
}

/// How far a move to another medium is ([`StoreWriter::move_step`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moving {
    /// The store is not moving.
    Settled,
    /// Held content is left to copy.
    Copying,
    /// The store reads and writes the new medium from now on.
    Moved,
}

impl PacketStore {
    /// A store over `medium`, and its only writer.
    #[must_use]
    pub fn new(medium: Box<dyn PacketMedium>, settings: StoreSettings) -> (Self, StoreWriter) {
        let meta = Meta {
            epoch: None,
            epochs: VecDeque::with_capacity(settings.max_epochs),
            keyframes: VecDeque::with_capacity(settings.max_keyframes),
            cursors: vec![None; settings.max_cursors],
            retention: nanos(settings.gop_margin),
            newest_capture: None,
            oldest_capture: None,
            packets: 0,
            gaps: 0,
            dropped: 0,
            expired_bytes: 0,
            pushed_out_bytes: 0,
            short_bytes: 0,
            index_overflows: 0,
            damaged: 0,
            closed_overruns: 0,
        };
        let shared = Arc::new(Shared {
            medium: RwLock::new(Arc::from(medium)),
            settings,
            tail: AtomicU64::new(0),
            head: AtomicU64::new(0),
            meta: Mutex::new(meta),
        });
        (
            Self {
                shared: Arc::clone(&shared),
            },
            StoreWriter {
                shared,
                moving: None,
            },
        )
    }

    /// The store as it is now, for a reader: what is written, moved or let
    /// go here later changes nothing there, and nothing is copied for it.
    /// `None` on a medium that cannot ([`PacketMedium::freeze`]). The writer
    /// waits meanwhile, a few milliseconds for gigabytes.
    #[must_use]
    pub fn freeze(&self) -> Option<Self> {
        // Held to the end: no record is appended or let go meanwhile.
        let meta = self.shared.meta();
        let medium = self.shared.medium().freeze()?;
        let settings = self.shared.settings;
        let meta = Meta {
            epoch: meta.epoch.clone(),
            epochs: meta.epochs.clone(),
            keyframes: meta.keyframes.clone(),
            cursors: vec![None; settings.max_cursors],
            ..*meta
        };
        Some(Self {
            shared: Arc::new(Shared {
                medium: RwLock::new(Arc::from(medium)),
                settings,
                tail: AtomicU64::new(self.shared.tail.load(Ordering::SeqCst)),
                head: AtomicU64::new(self.shared.head.load(Ordering::Acquire)),
                meta: Mutex::new(meta),
            }),
        })
    }

    /// The settings in force.
    pub fn settings(&self) -> StoreSettings {
        self.shared.settings
    }

    /// Open a cursor playing at `delay`, at the newest position: it reads
    /// what is appended from now on until it seeks.
    ///
    /// # Errors
    ///
    /// [`StoreError::NoCursor`] when every slot is taken.
    pub fn open_cursor(&self, delay: StreamDelay) -> Result<Cursor, StoreError> {
        let mut meta = self.shared.meta();
        let Some(free) = meta.cursors.iter().position(Option::is_none) else {
            return Err(StoreError::NoCursor);
        };
        let slot = Arc::new(CursorSlot {
            delay: AtomicU32::new(delay.seconds()),
            position: AtomicU64::new(self.shared.head.load(Ordering::Acquire)),
            overruns: AtomicU64::new(0),
        });
        meta.cursors[free] = Some(Arc::clone(&slot));
        meta.retention = self.shared.retention_for(&meta);
        let position = slot.position.load(Ordering::Relaxed);
        Ok(Cursor {
            shared: Arc::clone(&self.shared),
            slot,
            index: free,
            position,
            epoch: None,
        })
    }

    /// The latest keyframe whose capture time is at or before `at`, of
    /// `epoch` if one is given: never a newer one.
    pub fn keyframe_at_or_before(
        &self,
        at: Timestamp,
        epoch: Option<Epoch>,
    ) -> Option<KeyframeEntry> {
        let at = at.as_nanos().ok()?;
        let tail = self.shared.tail.load(Ordering::SeqCst);
        self.shared
            .meta()
            .keyframes
            .iter()
            .rev()
            .find(|entry| {
                entry.position >= tail
                    && entry.capture.ticks <= at
                    && epoch.is_none_or(|epoch| entry.epoch == epoch)
            })
            .copied()
    }

    /// The oldest held keyframe at or after `position`, of `epoch` if one
    /// is given: where a reader that must not go back past `position`
    /// starts.
    pub fn keyframe_from(&self, position: u64, epoch: Option<Epoch>) -> Option<KeyframeEntry> {
        let tail = self.shared.tail.load(Ordering::SeqCst);
        let from = position.max(tail);
        self.shared
            .meta()
            .keyframes
            .iter()
            .find(|entry| entry.position >= from && epoch.is_none_or(|epoch| entry.epoch == epoch))
            .copied()
    }

    /// Every held keyframe, oldest first, into `out` (cleared first): the
    /// index a flashback or a skip is chosen from.
    pub fn held_keyframes(&self, out: &mut Vec<KeyframeEntry>) {
        out.clear();
        let tail = self.shared.tail.load(Ordering::SeqCst);
        out.extend(
            self.shared
                .meta()
                .keyframes
                .iter()
                .filter(|entry| entry.position >= tail),
        );
    }

    /// The tracks of `epoch`, while the store remembers it.
    pub fn epoch_tracks(&self, epoch: Epoch) -> Option<Arc<[TrackConfig]>> {
        self.shared
            .meta()
            .epochs
            .iter()
            .find(|(number, _)| *number == epoch)
            .map(|(_, tracks)| Arc::clone(tracks))
    }

    /// The capture time of the newest record, in nanoseconds of the media
    /// clock; `None` while nothing was appended.
    pub fn newest_capture(&self) -> Option<Timestamp> {
        self.shared.meta().newest_capture.map(Timestamp::from_nanos)
    }

    /// The content kept now: the largest delay of the open cursors plus
    /// the GOP margin.
    pub fn retention(&self) -> Duration {
        let retention = self.shared.meta().retention;
        Duration::from_nanos(u64::try_from(retention).unwrap_or(0))
    }

    /// Where each open cursor stands, in the order they opened in their
    /// slots.
    pub fn cursors(&self) -> Vec<CursorStatus> {
        let meta = self.shared.meta();
        meta.cursors
            .iter()
            .flatten()
            .map(|slot| {
                self.shared
                    .status_of(slot, slot.position.load(Ordering::Relaxed))
            })
            .collect()
    }

    /// What the store holds and did.
    pub fn stats(&self) -> StoreStats {
        let meta = self.shared.meta();
        let tail = self.shared.tail.load(Ordering::SeqCst);
        let head = self.shared.head.load(Ordering::Acquire);
        let cursors = meta.cursors.iter().flatten();
        let medium = self.shared.medium();
        StoreStats {
            capacity: medium.capacity(),
            allocated: medium.allocated(),
            held_bytes: head - tail,
            oldest: tail,
            newest: head,
            span: match (meta.oldest_capture, meta.newest_capture) {
                (Some(oldest), Some(newest)) => duration_between(oldest, newest),
                _ => Duration::ZERO,
            },
            retention: Duration::from_nanos(u64::try_from(meta.retention).unwrap_or(0)),
            packets: meta.packets,
            gaps: meta.gaps,
            dropped: meta.dropped,
            expired_bytes: meta.expired_bytes,
            pushed_out_bytes: meta.pushed_out_bytes,
            short_bytes: meta.short_bytes,
            keyframes: meta.keyframes.len(),
            index_overflows: meta.index_overflows,
            damaged: meta.damaged,
            cursors: cursors.clone().count(),
            overruns: meta.closed_overruns
                + cursors
                    .map(|slot| slot.overruns.load(Ordering::Relaxed))
                    .sum::<u64>(),
        }
    }
}

impl StoreWriter {
    /// A handle for readers of this writer's store.
    #[must_use]
    pub fn store(&self) -> PacketStore {
        PacketStore {
            shared: Arc::clone(&self.shared),
        }
    }

    /// The bytes held at most: of the medium in use, and while moving of
    /// the one moved to as well.
    fn capacity(&self, medium: &dyn PacketMedium) -> u64 {
        let capacity = medium.capacity();
        self.moving
            .as_ref()
            .map_or(capacity, |moving| capacity.min(moving.to.capacity()))
    }

    /// Move the store onto `medium`, empty and written by nobody else:
    /// [`Self::move_step`] copies what is held there. What does not fit a
    /// smaller medium is let go, the oldest first. A move in progress is
    /// given up for this one.
    pub fn move_to(&mut self, medium: Box<dyn PacketMedium>) {
        let shared = Arc::clone(&self.shared);
        let mut meta = shared.meta();
        self.moving = Some(Move {
            to: Arc::from(medium),
            copied: 0,
            buffer: Vec::new(),
        });
        let head = shared.head.load(Ordering::Relaxed);
        if let Some(newest) = meta.newest_capture {
            let capacity = self.capacity(shared.medium().as_ref());
            self.make_room(&mut meta, head, 0, newest, capacity);
        }
    }

    /// Copy up to `bytes` more of what is held to the medium the store
    /// moves to, and go over to it once it holds everything. Called
    /// between appends, so a long copy never keeps packets waiting. What
    /// the medium in use cannot read any more is damaged on the new one
    /// too: it does not keep the rest from moving.
    ///
    /// # Errors
    ///
    /// The new medium's failure: the move is given up and the store stays
    /// on the medium it had.
    pub fn move_step(&mut self, bytes: usize) -> Result<Moving, StoreError> {
        let Some(mut moving) = self.moving.take() else {
            return Ok(Moving::Settled);
        };
        // Only this writer moves both.
        let head = self.shared.head.load(Ordering::Relaxed);
        let from = self.shared.tail.load(Ordering::Relaxed);
        moving.copied = moving.copied.max(from);
        let left = usize::try_from(head - moving.copied).unwrap_or(usize::MAX);
        let piece = left.min(bytes.max(1));
        if piece > 0 {
            moving.buffer.resize(piece, 0);
            read_around(
                self.shared.medium().as_ref(),
                moving.copied,
                &mut moving.buffer,
            );
            moving.to.write_at(moving.copied, &moving.buffer)?;
            moving.copied += piece as u64;
        }
        if moving.copied < head {
            self.moving = Some(moving);
            return Ok(Moving::Copying);
        }
        *self
            .shared
            .medium
            .write()
            .unwrap_or_else(PoisonError::into_inner) = moving.to;
        Ok(Moving::Moved)
    }

    /// Begin an epoch: a new encoder session with `tracks`, the video
    /// first as the muxing port takes them. The records after this are
    /// of the new epoch; the oldest epochs' tracks are forgotten once
    /// more than [`StoreSettings::max_epochs`] are known.
    ///
    /// # Errors
    ///
    /// [`StoreError::Track`] with more than 256 tracks.
    pub fn begin_epoch(&mut self, tracks: Vec<TrackConfig>) -> Result<Epoch, StoreError> {
        if tracks.len() > usize::from(u8::MAX) + 1 {
            return Err(StoreError::Track(tracks.len()));
        }
        let mut meta = self.shared.meta();
        let number = meta.epoch.as_ref().map_or(1, |(epoch, _)| epoch.0 + 1);
        let epoch = Epoch(number);
        let tracks: Arc<[TrackConfig]> = tracks.into();
        if meta.epochs.len() == self.shared.settings.max_epochs {
            meta.epochs.pop_front();
        }
        meta.epochs.push_back((epoch, Arc::clone(&tracks)));
        meta.epoch = Some((epoch, tracks));
        Ok(epoch)
    }

    /// Append a copy of `packet` of track `track`, captured at `capture`
    /// on the media clock, to the current epoch. Returns its position.
    ///
    /// # Errors
    ///
    /// [`StoreError::NoEpoch`], [`StoreError::Track`],
    /// [`StoreError::Time`], [`StoreError::TooLarge`], or the medium's
    /// failure.
    pub fn append(
        &mut self,
        track: TrackIndex,
        packet: &EncodedPacket,
        capture: Timestamp,
    ) -> Result<u64, StoreError> {
        self.append_parts(
            track,
            PacketInfo::of(packet),
            std::slice::from_ref(&packet.data),
            capture,
        )
    }

    /// [`Self::append`] with the payload in pieces, as the hand-off holds
    /// it.
    fn append_parts<P: AsRef<[u8]>>(
        &mut self,
        track: TrackIndex,
        info: PacketInfo,
        parts: &[P],
        capture: Timestamp,
    ) -> Result<u64, StoreError> {
        let capture = capture.as_nanos().map_err(|_| StoreError::Time)?;
        let bytes: usize = parts.iter().map(|part| part.as_ref().len()).sum();
        let length = u32::try_from(bytes).map_err(|_| StoreError::TooLarge {
            size: bytes as u64,
            capacity: self.shared.medium().capacity(),
        })?;
        let mut meta = self.shared.meta();
        let Some((epoch, tracks)) = meta.epoch.as_ref() else {
            return Err(StoreError::NoEpoch);
        };
        let epoch = *epoch;
        let video = match tracks.get(track) {
            Some(TrackConfig::Video(_)) => true,
            Some(TrackConfig::Audio(_)) => false,
            None => return Err(StoreError::Track(track)),
        };
        let header = Header {
            kind: Kind::Packet,
            keyframe: info.is_keyframe,
            track: u8::try_from(track).map_err(|_| StoreError::Track(track))?,
            video_codec: info.video_codec,
            framing: info.framing,
            epoch: epoch.0,
            length,
            checksum: 0,
            pts: info.pts,
            dts: info.dts,
            dropped: 0,
            capture,
        };
        let position = self.write(&mut meta, header, parts)?;
        meta.packets += 1;
        if video && info.is_keyframe {
            if meta.keyframes.len() == self.shared.settings.max_keyframes {
                meta.keyframes.pop_front();
                meta.index_overflows += 1;
            }
            meta.keyframes.push_back(KeyframeEntry {
                epoch,
                position,
                capture: Timestamp::from_nanos(capture),
                pts: info.pts,
                dts: info.dts,
            });
        }
        Ok(position)
    }

    /// Append a gap: `dropped` packets were lost here, the first captured
    /// at `capture`.
    ///
    /// # Errors
    ///
    /// [`StoreError::NoEpoch`], [`StoreError::Time`], or the medium's
    /// failure.
    pub fn append_gap(&mut self, dropped: u32, capture: Timestamp) -> Result<u64, StoreError> {
        let capture = capture.as_nanos().map_err(|_| StoreError::Time)?;
        let mut meta = self.shared.meta();
        let Some((epoch, _)) = meta.epoch.as_ref() else {
            return Err(StoreError::NoEpoch);
        };
        let header = Header {
            kind: Kind::Gap,
            keyframe: false,
            track: 0,
            video_codec: None,
            framing: PacketFraming::Raw,
            epoch: epoch.0,
            length: 0,
            checksum: 0,
            pts: Timestamp::new(0, 1),
            dts: Timestamp::new(0, 1),
            dropped,
            capture,
        };
        let position = self.write::<&[u8]>(&mut meta, header, &[])?;
        meta.gaps += 1;
        meta.dropped += u64::from(dropped);
        Ok(position)
    }

    /// Make room for `header` and its payload, then write them at the
    /// newest position and publish them.
    fn write<P: AsRef<[u8]>>(
        &self,
        meta: &mut Meta,
        mut header: Header,
        parts: &[P],
    ) -> Result<u64, StoreError> {
        let medium = self.shared.medium();
        let capacity = self.capacity(medium.as_ref());
        let size = header.size();
        if size > capacity {
            return Err(StoreError::TooLarge { size, capacity });
        }
        let mut raw = header.encode();
        header.checksum = checksum(&raw, parts);
        raw[16..20].copy_from_slice(&header.checksum.to_le_bytes());
        let head = self.shared.head.load(Ordering::Relaxed);
        self.make_room(meta, head, size, header.capture, capacity);
        medium.release(self.shared.tail.load(Ordering::Relaxed), head);
        medium.write_at(head, &raw)?;
        let mut at = head + HEADER_LEN as u64;
        for part in parts {
            let part = part.as_ref();
            medium.write_at(at, part)?;
            at += part.len() as u64;
        }
        self.shared.head.store(head + size, Ordering::Release);
        meta.newest_capture = Some(
            meta.newest_capture
                .map_or(header.capture, |newest| newest.max(header.capture)),
        );
        if meta.oldest_capture.is_none() {
            meta.oldest_capture = Some(header.capture);
        }
        Ok(head)
    }

    /// Let go of what retention no longer needs, then of the oldest
    /// records until `size` more bytes fit `capacity`. Publishes the new oldest
    /// position before any byte is reused.
    fn make_room(&self, meta: &mut Meta, head: u64, size: u64, capture: i64, capacity: u64) {
        let shared = &self.shared;
        let mut tail = shared.tail.load(Ordering::Relaxed);
        let newest = meta
            .newest_capture
            .map_or(capture, |newest| newest.max(capture));
        let cut = newest.saturating_sub(meta.retention);
        // Retention: start at the latest keyframe at or before the cut.
        while meta.keyframes.len() > 1 && meta.keyframes[1].capture.ticks <= cut {
            meta.keyframes.pop_front();
        }
        if let Some(first) = meta.keyframes.front().copied() {
            if first.capture.ticks <= cut && first.position > tail {
                meta.expired_bytes += first.position - tail;
                tail = first.position;
                meta.oldest_capture = Some(first.capture.ticks);
            }
        }
        // Capacity: push the oldest records out until the new one fits.
        let mut pushed = false;
        while head + size - tail > capacity {
            match shared.read_header(tail) {
                Ok((_, oldest)) if tail + oldest.size() <= head => {
                    meta.pushed_out_bytes += oldest.size();
                    if oldest.capture > cut {
                        meta.short_bytes += oldest.size();
                    }
                    tail += oldest.size();
                }
                _ => {
                    // The oldest record does not check out, so the next
                    // one cannot be found from it: go on from the next
                    // indexed keyframe, or let everything go.
                    let next = meta
                        .keyframes
                        .iter()
                        .map(|entry| entry.position)
                        .find(|&position| position > tail)
                        .unwrap_or(head);
                    meta.pushed_out_bytes += next - tail;
                    meta.short_bytes += next - tail;
                    meta.damaged += 1;
                    tail = next;
                }
            }
            pushed = true;
        }
        if pushed {
            meta.oldest_capture = if tail < head {
                shared
                    .read_header(tail)
                    .ok()
                    .map(|(_, header)| header.capture)
            } else {
                None
            };
        }
        while meta
            .keyframes
            .front()
            .is_some_and(|entry| entry.position < tail)
        {
            meta.keyframes.pop_front();
        }
        shared.tail.store(tail, Ordering::SeqCst);
    }
}

/// A reader of the store; see the module documentation. Closing it
/// (dropping it) frees its slot and lowers the retention if its delay was
/// the largest.
#[derive(Debug)]
pub struct Cursor {
    shared: Arc<Shared>,
    slot: Arc<CursorSlot>,
    index: usize,
    position: u64,
    epoch: Option<u32>,
}

impl Cursor {
    /// The position the next read starts at.
    pub fn position(&self) -> u64 {
        self.position
    }

    /// The store it reads.
    #[must_use]
    pub fn store(&self) -> PacketStore {
        PacketStore {
            shared: Arc::clone(&self.shared),
        }
    }

    /// The delay the cursor plays at.
    pub fn delay(&self) -> StreamDelay {
        self.status().delay
    }

    /// Play at `delay` from now on; the retention follows at once.
    pub fn set_delay(&mut self, delay: StreamDelay) {
        let mut meta = self.shared.meta();
        self.slot.delay.store(delay.seconds(), Ordering::Relaxed);
        meta.retention = self.shared.retention_for(&meta);
    }

    fn move_to(&mut self, position: u64) {
        self.position = position;
        self.epoch = None;
        self.slot.position.store(position, Ordering::Relaxed);
    }

    /// Go to the oldest record held.
    pub fn seek_oldest(&mut self) {
        self.move_to(self.shared.tail.load(Ordering::SeqCst));
    }

    /// Go past the newest record: read only what comes next.
    pub fn seek_newest(&mut self) {
        self.move_to(self.shared.head.load(Ordering::Acquire));
    }

    /// Go to the latest keyframe whose capture time is at or before `at`,
    /// of `epoch` if one is given. Without one, the cursor stays.
    pub fn seek_keyframe(&mut self, at: Timestamp, epoch: Option<Epoch>) -> Option<KeyframeEntry> {
        let entry = PacketStore {
            shared: Arc::clone(&self.shared),
        }
        .keyframe_at_or_before(at, epoch)?;
        self.move_to(entry.position);
        Some(entry)
    }

    /// Go to the oldest held keyframe at or after `position`, of `epoch`
    /// if one is given. Without one, the cursor stays.
    pub fn seek_keyframe_from(
        &mut self,
        position: u64,
        epoch: Option<Epoch>,
    ) -> Option<KeyframeEntry> {
        let entry = PacketStore {
            shared: Arc::clone(&self.shared),
        }
        .keyframe_from(position, epoch)?;
        self.move_to(entry.position);
        Some(entry)
    }

    /// Where the cursor stands.
    pub fn status(&self) -> CursorStatus {
        self.shared.status_of(&self.slot, self.position)
    }

    fn held(&self, position: u64) -> Result<(), StoreError> {
        let oldest = self.shared.tail.load(Ordering::SeqCst);
        if position < oldest {
            self.slot.overruns.fetch_add(1, Ordering::Relaxed);
            return Err(StoreError::Overrun { position, oldest });
        }
        Ok(())
    }

    /// Read the next record; a packet's payload goes into `payload`,
    /// which keeps its memory from one read to the next.
    ///
    /// # Errors
    ///
    /// [`StoreError::Overrun`] when the writer went past the cursor;
    /// [`StoreError::Corrupt`] when the record fails its checks; the
    /// medium's failure. The cursor stays where it was: seek to go on.
    pub fn next(&mut self, payload: &mut Vec<u8>) -> Result<Read, StoreError> {
        self.step(Some(payload))
    }

    /// [`Self::next`] without the payload: the record's header is read
    /// and checked, its payload and checksum are not. For a reader that
    /// only needs to know what is held, such as the size of a clip.
    ///
    /// # Errors
    ///
    /// As [`Self::next`], except that a damaged payload is not noticed.
    pub fn skip(&mut self) -> Result<Read, StoreError> {
        self.step(None)
    }

    fn step(&mut self, payload: Option<&mut Vec<u8>>) -> Result<Read, StoreError> {
        let position = self.position;
        if position >= self.shared.head.load(Ordering::Acquire) {
            return Ok(Read::Pending);
        }
        self.held(position)?;
        let read = self.shared.read_header(position);
        // Bytes the writer reused while they were read are not a record.
        self.held(position)?;
        let (raw, header) = read?;
        if u64::from(header.length) + HEADER_LEN as u64 > self.shared.medium().capacity() {
            return Err(StoreError::Corrupt { position });
        }
        if self.epoch != Some(header.epoch) {
            self.epoch = Some(header.epoch);
            return Ok(Read::Epoch(Epoch(header.epoch)));
        }
        if let Some(payload) = payload {
            payload.clear();
            payload.resize(header.length as usize, 0);
            let read = self
                .shared
                .medium()
                .read_at(position + HEADER_LEN as u64, payload);
            self.held(position)?;
            read?;
            if checksum(&raw, std::slice::from_ref(payload)) != header.checksum {
                return Err(StoreError::Corrupt { position });
            }
        }
        self.position = position + header.size();
        self.slot.position.store(self.position, Ordering::Relaxed);
        let epoch = Epoch(header.epoch);
        let capture = Timestamp::from_nanos(header.capture);
        Ok(match header.kind {
            Kind::Packet => Read::Packet(StoredPacket {
                position,
                epoch,
                track: usize::from(header.track),
                capture,
                video_codec: header.video_codec,
                framing: header.framing,
                pts: header.pts,
                dts: header.dts,
                is_keyframe: header.keyframe,
                length: header.length,
            }),
            Kind::Gap => Read::Gap(StoredGap {
                position,
                epoch,
                dropped: header.dropped,
                capture,
            }),
        })
    }
}

impl Drop for Cursor {
    fn drop(&mut self) {
        let mut meta = self.shared.meta();
        meta.closed_overruns += self.slot.overruns.load(Ordering::Relaxed);
        meta.cursors[self.index] = None;
        meta.retention = self.shared.retention_for(&meta);
    }
}

#[cfg(test)]
mod tests;
