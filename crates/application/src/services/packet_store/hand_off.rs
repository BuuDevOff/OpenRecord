//! The hand-off from the fan-out to the store's writer (TASK.md 17.2a,
//! spec § 3.2 and § 3.6).
//!
//! The fan-out must never wait on the store. [`StoreFeed::offer`] copies
//! the packet's payload into chunks of a fixed pool and queues it; when
//! the pool or the queue is full it drops the packet and returns at once.
//! The packets dropped in a row become one gap record, written before the
//! next packet that gets through, so a reader knows content is missing
//! there. An epoch that cannot be queued is kept by the feed, and packets
//! are dropped (as a gap) until it goes through, so no packet lands in
//! the wrong epoch.
//!
//! Memory is bounded by the pool: [`HandOffSettings::max_bytes`] of
//! payload chunks and [`HandOffSettings::slots`] queue entries with room
//! for 32 chunks, each given its memory the first time it is used. What
//! came back last is used first, so the pool takes what was queued at once
//! at most rather than its bound, and the copies go to memory still in the
//! processor's cache (ADR-0430). Offering and pumping no more than that at
//! once allocate nothing, except an epoch's track list and the first time a
//! slot carries a packet of more than 32 chunks. Copying out of the packet
//! also means the queue never pins an encoder's arena.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::{bounded, Receiver, RecvTimeoutError, Sender, TryRecvError};
use openrecord_media_core::Timestamp;

use super::{PacketInfo, StoreWriter};
use crate::ports::encoding::EncodedPacket;
use crate::ports::muxing::{TrackConfig, TrackIndex};

/// Chunks a slot has room for from its first use: a packet of up to 64 KiB
/// in the default chunks.
const SLOT_CHUNKS: usize = 32;

/// The size and count of the hand-off's queue and pool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HandOffSettings {
    slots: usize,
    chunk: usize,
    chunks: usize,
}

impl HandOffSettings {
    /// Queue entries by default: 2.5 s of 60 fps video and seven tracks
    /// of 48 kHz AAC, about 390 packets a second.
    pub const DEFAULT_SLOTS: usize = 1024;
    /// Payload bytes by default: 4 MiB, the budget of spec § 4.3.
    pub const DEFAULT_MAX_BYTES: usize = 4 * 1024 * 1024;
    /// Bytes of one chunk by default. An audio packet, a few hundred
    /// bytes, takes a whole one: larger chunks empty the pool long before
    /// its bytes are used.
    pub const DEFAULT_CHUNK: usize = 2 * 1024;

    /// A queue of `slots` entries and a pool of `max_bytes` (rounded up
    /// to whole chunks) in chunks of `chunk` bytes. `None` when a value
    /// is zero.
    #[must_use]
    pub fn new(slots: usize, max_bytes: usize, chunk: usize) -> Option<Self> {
        if slots == 0 || max_bytes == 0 || chunk == 0 {
            return None;
        }
        Some(Self {
            slots,
            chunk,
            chunks: max_bytes.div_ceil(chunk),
        })
    }

    /// Queue entries.
    pub fn slots(self) -> usize {
        self.slots
    }

    /// Bytes of payload the pool holds.
    pub fn max_bytes(self) -> usize {
        self.chunk * self.chunks
    }

    /// Bytes of one chunk.
    pub fn chunk(self) -> usize {
        self.chunk
    }
}

impl Default for HandOffSettings {
    fn default() -> Self {
        Self {
            slots: Self::DEFAULT_SLOTS,
            chunk: Self::DEFAULT_CHUNK,
            chunks: Self::DEFAULT_MAX_BYTES / Self::DEFAULT_CHUNK,
        }
    }
}

/// Whether a packet or an epoch went into the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Offer {
    /// Queued for the writer.
    Queued,
    /// Dropped: the pool or the queue was full, the packet is larger than
    /// the pool, or the writer is gone. It is part of the next gap.
    Dropped,
}

/// Packets dropped in a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Gap {
    dropped: u32,
    capture: Timestamp,
}

#[derive(Debug)]
enum Item {
    Packet {
        track: TrackIndex,
        info: PacketInfo,
        capture: Timestamp,
    },
    Epoch(Vec<TrackConfig>),
}

#[derive(Debug)]
struct Slot {
    item: Item,
    gap: Option<Gap>,
    /// Chunks of the payload, in order. Room for [`SLOT_CHUNKS`] from its
    /// first use; a larger packet grows it once.
    chunks: Vec<Vec<u8>>,
}

/// What the feed may take, and what the writer gives back. The feed is the
/// only one to take, so it keeps the free ones to itself, the last to come
/// back on top, and neither end ever waits for the other.
#[derive(Debug)]
struct Pool<T> {
    free: Vec<T>,
    back: Receiver<T>,
}

impl<T> Pool<T> {
    /// `count` of what `make` gives, and where to give them back.
    fn new(count: usize, make: impl FnMut() -> T) -> (Self, Sender<T>) {
        let (give, back) = bounded(count);
        let free = std::iter::repeat_with(make).take(count).collect();
        (Self { free, back }, give)
    }

    /// How many are free, those given back meanwhile included.
    fn free(&mut self) -> usize {
        self.free.extend(self.back.try_iter());
        self.free.len()
    }

    /// The last one [`Self::free`] counted.
    fn take(&mut self) -> Option<T> {
        self.free.pop()
    }
}

/// The fan-out's end: see the module documentation.
#[derive(Debug)]
pub struct StoreFeed {
    chunk: usize,
    slots: Pool<Slot>,
    chunks: Pool<Vec<u8>>,
    queue: Sender<Slot>,
    gap: Option<Gap>,
    epoch: Option<Vec<TrackConfig>>,
    dropped: Arc<AtomicU64>,
}

/// The writer's end: see the module documentation.
#[derive(Debug)]
pub struct StoreIntake {
    free_slots: Sender<Slot>,
    free_chunks: Sender<Vec<u8>>,
    queue: Receiver<Slot>,
    dropped: Arc<AtomicU64>,
    failed: u64,
    /// Packets lost with no gap record yet: the store refused the gap
    /// too (its disk is full). Written before any later packet, which is
    /// lost with them until the store takes the gap, so a reader never
    /// meets a hole that no gap marks.
    lost: Option<Gap>,
}

/// What one [`StoreIntake::pump`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Pumped {
    /// Packets and epochs taken from the queue.
    pub items: usize,
    /// Of those, the ones the store refused (written as a gap instead).
    pub failed: usize,
}

/// The feed has gone and the queue is empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Closed;

/// A hand-off of `settings`: the feed for the fan-out, the intake for the
/// writer's thread.
#[must_use]
pub fn hand_off(settings: HandOffSettings) -> (StoreFeed, StoreIntake) {
    let (slots, free_slots) = Pool::new(settings.slots, || Slot {
        item: Item::Epoch(Vec::new()),
        gap: None,
        chunks: Vec::new(),
    });
    let (chunks, free_chunks) = Pool::new(settings.chunks, Vec::new);
    let (queue_tx, queue_rx) = bounded(settings.slots);
    let dropped = Arc::new(AtomicU64::new(0));
    (
        StoreFeed {
            chunk: settings.chunk,
            slots,
            chunks,
            queue: queue_tx,
            gap: None,
            epoch: None,
            dropped: Arc::clone(&dropped),
        },
        StoreIntake {
            free_slots,
            free_chunks,
            queue: queue_rx,
            dropped,
            failed: 0,
            lost: None,
        },
    )
}

impl StoreFeed {
    /// Queue a copy of `packet` of track `track`, captured at `capture`.
    /// Never waits.
    pub fn offer(
        &mut self,
        track: TrackIndex,
        packet: &EncodedPacket,
        capture: Timestamp,
    ) -> Offer {
        if self.epoch.is_some() && self.send_epoch() == Offer::Dropped {
            return self.drop_packet(capture);
        }
        let data = &packet.data[..];
        let needed = data.len().div_ceil(self.chunk);
        if self.chunks.free() < needed {
            return self.drop_packet(capture);
        }
        let Some(mut slot) = self.slot() else {
            return self.drop_packet(capture);
        };
        if slot.chunks.capacity() == 0 {
            slot.chunks.reserve_exact(needed.max(SLOT_CHUNKS));
        }
        for piece in data.chunks(self.chunk) {
            // The feed is the only taker of free chunks, so the count
            // above holds.
            let Some(mut chunk) = self.chunks.take() else {
                break;
            };
            chunk.clear();
            // A chunk takes its whole size the first time it is used, so
            // a later, fuller piece never grows it.
            chunk.reserve_exact(self.chunk);
            chunk.extend_from_slice(piece);
            slot.chunks.push(chunk);
        }
        slot.item = Item::Packet {
            track,
            info: PacketInfo::of(packet),
            capture,
        };
        self.send(slot, Some(capture))
    }

    /// Begin an epoch with `tracks`, in order with the packets. When it
    /// cannot be queued now, the feed keeps it and drops packets until it
    /// goes through.
    pub fn begin_epoch(&mut self, tracks: Vec<TrackConfig>) -> Offer {
        self.epoch = Some(tracks);
        self.send_epoch()
    }

    /// Packets dropped since the hand-off began.
    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// A free queue entry, if there is one.
    fn slot(&mut self) -> Option<Slot> {
        self.slots.free();
        self.slots.take()
    }

    /// The chunks and the queue entries that were given memory so far, of
    /// those that are free.
    #[cfg(test)]
    pub(super) fn used(&mut self) -> (usize, usize) {
        self.chunks.free();
        self.slots.free();
        let chunks = self.chunks.free.iter().filter(|it| it.capacity() > 0);
        let slots = self.slots.free.iter();
        (
            chunks.count(),
            slots.filter(|slot| slot.chunks.capacity() > 0).count(),
        )
    }

    fn send_epoch(&mut self) -> Offer {
        let Some(mut slot) = self.slot() else {
            return Offer::Dropped;
        };
        slot.item = Item::Epoch(self.epoch.take().unwrap_or_default());
        self.send(slot, None)
    }

    fn send(&mut self, mut slot: Slot, capture: Option<Timestamp>) -> Offer {
        slot.gap = self.gap.take();
        match self.queue.try_send(slot) {
            Ok(()) => Offer::Queued,
            Err(error) => {
                // The writer is gone (the queue holds every slot, so it
                // is never full): keep what the slot carried.
                let slot = error.into_inner();
                self.gap = slot.gap;
                if let Item::Epoch(tracks) = slot.item {
                    self.epoch = Some(tracks);
                }
                match capture {
                    Some(capture) => self.drop_packet(capture),
                    None => Offer::Dropped,
                }
            }
        }
    }

    fn drop_packet(&mut self, capture: Timestamp) -> Offer {
        self.dropped.fetch_add(1, Ordering::Relaxed);
        match &mut self.gap {
            Some(gap) => gap.dropped = gap.dropped.saturating_add(1),
            None => {
                self.gap = Some(Gap {
                    dropped: 1,
                    capture,
                });
            }
        }
        Offer::Dropped
    }
}

impl StoreIntake {
    /// Wait up to `timeout` for something queued, then append everything
    /// queued to `writer`, in order. A packet the store refuses is
    /// written as a gap of one packet; when the store refuses that gap
    /// too, the gap is kept and the packets after it are added to it
    /// until the store takes it.
    ///
    /// # Errors
    ///
    /// [`Closed`] once the feed is gone and the queue is empty.
    pub fn pump(&mut self, writer: &mut StoreWriter, timeout: Duration) -> Result<Pumped, Closed> {
        let mut pumped = Pumped::default();
        let first = match self.queue.recv_timeout(timeout) {
            Ok(slot) => slot,
            Err(RecvTimeoutError::Timeout) => return Ok(pumped),
            Err(RecvTimeoutError::Disconnected) => return Err(Closed),
        };
        self.take(writer, first, &mut pumped);
        loop {
            match self.queue.try_recv() {
                Ok(slot) => self.take(writer, slot, &mut pumped),
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => return Ok(pumped),
            }
        }
    }

    /// Packets dropped by the feed since the hand-off began.
    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// Packets and gaps the store refused since the hand-off began.
    pub fn failed(&self) -> u64 {
        self.failed
    }

    fn take(&mut self, writer: &mut StoreWriter, mut slot: Slot, pumped: &mut Pumped) {
        pumped.items += 1;
        // What the store could not mark before goes first, with the
        // feed's own gap.
        let gap = match slot.gap.take() {
            Some(gap) => Some(merge(self.lost.take(), gap)),
            None => self.lost.take(),
        };
        if let Some(gap) = gap {
            self.mark(writer, gap);
        }
        match std::mem::replace(&mut slot.item, Item::Epoch(Vec::new())) {
            Item::Packet {
                track,
                info,
                capture,
            } => {
                let stored = self.lost.is_none()
                    && writer
                        .append_parts(track, info, &slot.chunks, capture)
                        .is_ok();
                if !stored {
                    pumped.failed += 1;
                    self.failed += 1;
                    let gap = Gap {
                        dropped: 1,
                        capture,
                    };
                    let gap = merge(self.lost.take(), gap);
                    self.mark(writer, gap);
                }
            }
            Item::Epoch(tracks) => {
                if writer.begin_epoch(tracks).is_err() {
                    pumped.failed += 1;
                    self.failed += 1;
                }
            }
        }
        for chunk in slot.chunks.drain(..) {
            // Never full: the pool holds every chunk.
            let _ = self.free_chunks.try_send(chunk);
        }
        let _ = self.free_slots.try_send(slot);
    }

    /// Write `gap`, or keep it for the next item when the store refuses
    /// it.
    fn mark(&mut self, writer: &mut StoreWriter, gap: Gap) {
        if writer.append_gap(gap.dropped, gap.capture).is_err() {
            self.failed += 1;
            self.lost = Some(gap);
        }
    }
}

/// One gap for the packets of `first`, if any, and then of `then`,
/// from the first one lost.
fn merge(first: Option<Gap>, then: Gap) -> Gap {
    match first {
        Some(first) => Gap {
            dropped: first.dropped.saturating_add(then.dropped),
            capture: first.capture,
        },
        None => then,
    }
}
