//! Frame ring, protocol version 1.
//!
//! A fixed block of shared memory carries frames from Open Record (the
//! writer) to the camera media source (the reader). It is a sequence of
//! little-endian `u64` words accessed only through [`AtomicU64`], so
//! neither side ever forms a `&[u8]` over memory another process is
//! changing.
//!
//! ```text
//! bytes 0..4096        header
//!   words 0..6         magic, version, slot count, slot stride, max frame, total size
//!   words 16..23       reader block: state, heartbeat, request seqlock (seq,
//!                      size, fourcc, rate), pid
//!   words 32..36       writer block: state, heartbeat, latest sequence, pid
//! then 3 slots         each a 64-byte header (seq, width<<32|height,
//!                      fourcc<<32|stride, length, timestamp) and a data area
//!                      of the maximum frame size rounded up to 4 KiB
//! ```
//!
//! Frame `n` (counting from 1) goes to slot `n % 3`. The writer marks the
//! slot's sequence word odd (`2n - 1`), stores the metadata and data,
//! marks it even (`2n`), then publishes `n` as the latest frame. The
//! writer never waits for the reader. The reader takes the latest frame,
//! checks the slot's sequence word before and after copying, and reports
//! [`ReadOutcome::Torn`] when the writer lapped the slot meanwhile. The
//! orderings follow the seqlock pattern: sequence words, the latest
//! sequence and heartbeats are `SeqCst`, payload words are `Relaxed`, and
//! fences order the two.
//!
//! The reader runs with more privileges than the writer, so every field
//! it reads is untrusted: it keeps its own copy of the layout and only
//! checks that the header matches, bounds every frame against the format
//! it negotiated and the slot capacity, and never reads back the fields it
//! owns. Heartbeats are caller-supplied times in 100 ns units (QPC-based on
//! Windows), which keeps the logic testable with fake clocks.

use std::fmt;
use std::sync::atomic::{fence, AtomicU64, Ordering};

use super::formats::{self, Fourcc, MediaFormat};
use super::ids::PROTOCOL_VERSION;

/// First word of a valid ring: `"ORVCRING"` in little-endian.
pub const MAGIC: u64 = u64::from_le_bytes(*b"ORVCRING");

/// Number of frame slots.
pub const SLOT_COUNT: usize = 3;

/// Heartbeats older than this (100 ns units, so 1 s) mean the other side
/// is gone.
pub const HEARTBEAT_TIMEOUT: u64 = 10_000_000;

/// Value of a state word when the side is active.
pub const STATE_ACTIVE: u64 = 1;
/// Value of a state word when the side is idle or stopped.
pub const STATE_IDLE: u64 = 0;

/// Convert a performance counter reading to 100 ns units. Both sides
/// stamp heartbeats with `QueryPerformanceCounter` through this function,
/// so their clocks agree. Returns 0 for a non-positive frequency.
#[must_use]
pub fn counter_to_100ns(counter: i64, frequency: i64) -> u64 {
    let (Ok(counter), Ok(frequency)) = (u128::try_from(counter), u128::try_from(frequency)) else {
        return 0;
    };
    counter
        .checked_mul(u128::from(formats::UNITS_PER_SECOND))
        .and_then(|units| units.checked_div(frequency))
        .and_then(|units| u64::try_from(units).ok())
        .unwrap_or(0)
}

const WORD: usize = 8;
const PAGE: usize = 4096;
const HEADER_BYTES: usize = 4096;
const HEADER_WORDS: usize = HEADER_BYTES / WORD;
const SLOT_HEADER_WORDS: usize = 8;
const SLOT_HEADER_BYTES: usize = SLOT_HEADER_WORDS * WORD;

/// Word indices in the header.
mod word {
    pub const MAGIC: usize = 0;
    pub const VERSION: usize = 1;
    pub const SLOT_COUNT: usize = 2;
    pub const SLOT_STRIDE: usize = 3;
    pub const MAX_FRAME: usize = 4;
    pub const TOTAL: usize = 5;

    pub const READER_STATE: usize = 16;
    pub const READER_HEARTBEAT: usize = 17;
    pub const REQUEST_SEQ: usize = 18;
    pub const REQUEST_SIZE: usize = 19;
    pub const REQUEST_FOURCC: usize = 20;
    pub const REQUEST_RATE: usize = 21;
    pub const READER_PID: usize = 22;

    pub const WRITER_STATE: usize = 32;
    pub const WRITER_HEARTBEAT: usize = 33;
    pub const LATEST: usize = 34;
    pub const WRITER_PID: usize = 35;

    // Offsets inside a slot header. The sequence word is the first one,
    // at the slot's base.
    pub const SLOT_SIZE: usize = 1;
    pub const SLOT_FORMAT: usize = 2;
    pub const SLOT_LEN: usize = 3;
    pub const SLOT_TIMESTAMP: usize = 4;
}

/// Why a ring cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RingError {
    /// The memory is smaller than the layout.
    TooSmall,
    /// The header does not start with [`MAGIC`].
    BadMagic,
    /// The header carries another protocol version.
    BadVersion,
    /// Slot count, sizes or total size differ from the expected layout.
    LayoutMismatch,
    /// The frame does not fit the layout or its format is invalid.
    InvalidFrame,
    /// The 64-bit frame counter ran out.
    SequenceExhausted,
}

impl fmt::Display for RingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooSmall => "the shared memory is smaller than the ring layout",
            Self::BadMagic => "the shared memory does not hold an Open Record frame ring",
            Self::BadVersion => "the frame ring uses another protocol version",
            Self::LayoutMismatch => "the frame ring layout differs from this build",
            Self::InvalidFrame => "the frame does not fit the ring",
            Self::SequenceExhausted => "the frame counter overflowed",
        })
    }
}

impl std::error::Error for RingError {}

/// Sizes of a ring, fixed at build time on both sides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    /// Largest frame, in bytes.
    max_frame: usize,
    /// Distance between two slots, in bytes.
    slot_stride: usize,
    /// Size of the whole ring, in bytes.
    total: usize,
}

impl Layout {
    /// The protocol v1 layout: slots sized for [`formats::MAX_FRAME_BYTES`].
    pub const V1: Self = Self {
        max_frame: formats::MAX_FRAME_BYTES,
        // 64-byte slot header plus 4_147_200 rounded up to 4 KiB.
        slot_stride: 4_149_312,
        total: 12_452_032,
    };

    /// A layout whose slots hold frames of up to `max_frame`.
    /// Production uses [`Layout::V1`]; tests use small layouts.
    #[must_use]
    pub fn for_max_frame(max_frame: usize) -> Option<Self> {
        if max_frame == 0 {
            return None;
        }
        let slot_data = max_frame.checked_next_multiple_of(PAGE)?;
        let slot_stride = slot_data.checked_add(SLOT_HEADER_BYTES)?;
        let total = slot_stride
            .checked_mul(SLOT_COUNT)?
            .checked_add(HEADER_BYTES)?;
        Some(Self {
            max_frame,
            slot_stride,
            total,
        })
    }

    /// Size of the shared memory in bytes.
    #[must_use]
    pub const fn total_bytes(&self) -> usize {
        self.total
    }

    /// Size of the shared memory in 64-bit words.
    #[must_use]
    pub const fn total_words(&self) -> usize {
        self.total / WORD
    }

    /// Largest frame a slot holds.
    #[must_use]
    pub const fn max_frame(&self) -> usize {
        self.max_frame
    }

    fn header_values(&self) -> [(usize, u64); 5] {
        [
            (word::VERSION, u64::from(PROTOCOL_VERSION)),
            (word::SLOT_COUNT, as_u64(SLOT_COUNT)),
            (word::SLOT_STRIDE, as_u64(self.slot_stride)),
            (word::MAX_FRAME, as_u64(self.max_frame)),
            (word::TOTAL, as_u64(self.total)),
        ]
    }

    /// First word of slot `slot`.
    fn slot_base(&self, slot: usize) -> Option<usize> {
        self.slot_stride
            .checked_div(WORD)?
            .checked_mul(slot)?
            .checked_add(HEADER_WORDS)
    }

    /// Slot holding frame `seq`.
    fn slot_of(seq: u64) -> Option<usize> {
        usize::try_from(seq.checked_rem(as_u64(SLOT_COUNT))?).ok()
    }
}

fn as_u64(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

fn load(words: &[AtomicU64], index: usize, order: Ordering) -> u64 {
    words.get(index).map_or(0, |w| w.load(order))
}

fn store(words: &[AtomicU64], index: usize, value: u64, order: Ordering) {
    if let Some(w) = words.get(index) {
        w.store(value, order);
    }
}

fn pack(high: u32, low: u32) -> u64 {
    (u64::from(high) << 32) | u64::from(low)
}

fn unpack(value: u64) -> (u32, u32) {
    let high = u32::try_from(value >> 32).unwrap_or(u32::MAX);
    let low = u32::try_from(value & u64::from(u32::MAX)).unwrap_or(u32::MAX);
    (high, low)
}

fn fresh(words: &[AtomicU64], state: usize, heartbeat: usize, now: u64) -> bool {
    load(words, state, Ordering::SeqCst) == STATE_ACTIVE
        && now.saturating_sub(load(words, heartbeat, Ordering::SeqCst)) <= HEARTBEAT_TIMEOUT
}

/// Check that `words` holds a ring with exactly `layout`.
fn validate(words: &[AtomicU64], layout: &Layout) -> Result<(), RingError> {
    if words.len() < layout.total_words() {
        return Err(RingError::TooSmall);
    }
    if load(words, word::MAGIC, Ordering::SeqCst) != MAGIC {
        return Err(RingError::BadMagic);
    }
    if load(words, word::VERSION, Ordering::SeqCst) != u64::from(PROTOCOL_VERSION) {
        return Err(RingError::BadVersion);
    }
    for (index, value) in layout.header_values() {
        if load(words, index, Ordering::SeqCst) != value {
            return Err(RingError::LayoutMismatch);
        }
    }
    Ok(())
}

/// Write the header of a new ring. Done by the reader, which creates the
/// shared memory. The writer block and the slots are left alone, so a
/// writer that already attached to an existing ring keeps working.
pub fn initialize(words: &[AtomicU64], layout: &Layout) -> Result<(), RingError> {
    if words.len() < layout.total_words() {
        return Err(RingError::TooSmall);
    }
    for (index, value) in layout.header_values() {
        store(words, index, value, Ordering::SeqCst);
    }
    store(words, word::READER_STATE, STATE_IDLE, Ordering::SeqCst);
    // The magic goes last: a writer that sees it sees a complete header.
    store(words, word::MAGIC, MAGIC, Ordering::SeqCst);
    Ok(())
}

/// Metadata of a frame stored in a slot.
fn frame_words(format: &MediaFormat) -> Option<(u64, u64, u64)> {
    let stride = format.stride()?;
    let len = format.frame_len()?;
    Some((
        pack(format.width, format.height),
        pack(format.fourcc.code(), stride),
        as_u64(len),
    ))
}

/// The writer side, used by Open Record.
#[derive(Debug)]
pub struct RingWriter<M> {
    memory: M,
    layout: Layout,
    /// Sequence number of the next frame. Kept locally.
    next: AtomicU64,
}

/// A frame being written, from [`RingWriter::begin_publish`].
#[derive(Debug)]
#[must_use = "a frame left unfinished keeps its slot marked busy"]
pub struct PendingFrame {
    seq: u64,
    base: usize,
    len: usize,
}

impl<M: AsRef<[AtomicU64]>> RingWriter<M> {
    /// Attach to an initialized ring with exactly `layout`.
    pub fn attach(memory: M, layout: Layout) -> Result<Self, RingError> {
        validate(memory.as_ref(), &layout)?;
        // Continue after the last published frame so that sequence numbers
        // stay increasing across writer restarts.
        let last = load(memory.as_ref(), word::LATEST, Ordering::SeqCst);
        let next = last.checked_add(1).unwrap_or(1).max(1);
        Ok(Self {
            memory,
            layout,
            next: AtomicU64::new(next),
        })
    }

    fn words(&self) -> &[AtomicU64] {
        self.memory.as_ref()
    }

    /// Mark the writer running or stopped.
    pub fn set_running(&self, running: bool, pid: u32, now: u64) {
        let words = self.words();
        store(words, word::WRITER_PID, u64::from(pid), Ordering::SeqCst);
        store(words, word::WRITER_HEARTBEAT, now, Ordering::SeqCst);
        let state = if running { STATE_ACTIVE } else { STATE_IDLE };
        store(words, word::WRITER_STATE, state, Ordering::SeqCst);
    }

    /// Tell the reader the writer is alive.
    pub fn heartbeat(&self, now: u64) {
        store(self.words(), word::WRITER_HEARTBEAT, now, Ordering::SeqCst);
    }

    /// Whether a reader is streaming and its heartbeat is recent.
    #[must_use]
    pub fn reader_streaming(&self, now: u64) -> bool {
        fresh(
            self.words(),
            word::READER_STATE,
            word::READER_HEARTBEAT,
            now,
        )
    }

    /// The format the reader asked for, if it is consistent and one of
    /// `table`. `None` while the reader is changing it.
    #[must_use]
    pub fn requested_format(&self, table: &[MediaFormat]) -> Option<MediaFormat> {
        let words = self.words();
        let before = load(words, word::REQUEST_SEQ, Ordering::SeqCst);
        if before == 0 || !before.is_multiple_of(2) {
            return None;
        }
        let size = load(words, word::REQUEST_SIZE, Ordering::Relaxed);
        let fourcc = load(words, word::REQUEST_FOURCC, Ordering::Relaxed);
        let rate = load(words, word::REQUEST_RATE, Ordering::Relaxed);
        fence(Ordering::Acquire);
        if load(words, word::REQUEST_SEQ, Ordering::SeqCst) != before {
            return None;
        }
        let (width, height) = unpack(size);
        let (fps_num, fps_den) = unpack(rate);
        let fourcc = Fourcc::from_code(u32::try_from(fourcc).ok()?)?;
        let format = MediaFormat::new(width, height, fourcc, fps_num, fps_den);
        formats::find(table, &format)
    }

    /// Start writing a frame of `format`: the slot is marked busy and the
    /// metadata stored. Finish with [`RingWriter::finish_publish`].
    pub fn begin_publish(
        &self,
        format: &MediaFormat,
        timestamp: u64,
    ) -> Result<PendingFrame, RingError> {
        let (size, layout_word, len_word) = frame_words(format).ok_or(RingError::InvalidFrame)?;
        let len = usize::try_from(len_word).map_err(|_| RingError::InvalidFrame)?;
        if len > self.layout.max_frame {
            return Err(RingError::InvalidFrame);
        }
        let seq = self.next.fetch_add(1, Ordering::Relaxed);
        if seq == u64::MAX {
            return Err(RingError::SequenceExhausted);
        }
        let slot = Layout::slot_of(seq).ok_or(RingError::InvalidFrame)?;
        let base = self
            .layout
            .slot_base(slot)
            .ok_or(RingError::LayoutMismatch)?;
        let busy = seq
            .checked_mul(2)
            .and_then(|s| s.checked_sub(1))
            .ok_or(RingError::SequenceExhausted)?;
        let words = self.words();
        store(words, base, busy, Ordering::SeqCst);
        fence(Ordering::Release);
        let meta = |offset: usize, value: u64| {
            if let Some(index) = base.checked_add(offset) {
                store(words, index, value, Ordering::Relaxed);
            }
        };
        meta(word::SLOT_SIZE, size);
        meta(word::SLOT_FORMAT, layout_word);
        meta(word::SLOT_LEN, len_word);
        meta(word::SLOT_TIMESTAMP, timestamp);
        Ok(PendingFrame { seq, base, len })
    }

    /// Store the frame data, mark the slot complete and publish it.
    /// Returns the frame's sequence number.
    // Taking the ticket by value ends its use, even though its fields are Copy.
    #[allow(clippy::needless_pass_by_value)]
    pub fn finish_publish(&self, pending: PendingFrame, data: &[u8]) -> Result<u64, RingError> {
        let PendingFrame { seq, base, len } = pending;
        let words = self.words();
        let complete = seq.checked_mul(2).ok_or(RingError::SequenceExhausted)?;
        let Some(data) = data.get(..len) else {
            // Leave the slot readable as a torn frame rather than busy.
            store(words, base, complete, Ordering::SeqCst);
            return Err(RingError::InvalidFrame);
        };
        let first = base
            .checked_add(SLOT_HEADER_WORDS)
            .ok_or(RingError::LayoutMismatch)?;
        let targets = words.get(first..).unwrap_or_default();
        for (chunk, target) in data.chunks(WORD).zip(targets) {
            let mut bytes = [0u8; WORD];
            for (to, from) in bytes.iter_mut().zip(chunk) {
                *to = *from;
            }
            target.store(u64::from_le_bytes(bytes), Ordering::Relaxed);
        }
        store(words, base, complete, Ordering::SeqCst);
        store(words, word::LATEST, seq, Ordering::SeqCst);
        Ok(seq)
    }

    /// Write one frame of `format` taken from the start of `data`.
    pub fn publish(
        &self,
        format: &MediaFormat,
        data: &[u8],
        timestamp: u64,
    ) -> Result<u64, RingError> {
        let needed = format.frame_len().ok_or(RingError::InvalidFrame)?;
        if data.len() < needed {
            return Err(RingError::InvalidFrame);
        }
        let pending = self.begin_publish(format, timestamp)?;
        self.finish_publish(pending, data)
    }
}

/// Result of a read attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadOutcome {
    /// A complete frame was copied.
    Frame {
        /// Its sequence number.
        seq: u64,
        /// The writer's timestamp, in 100 ns units.
        timestamp: u64,
    },
    /// Nothing was published yet.
    Empty,
    /// The writer is writing the latest slot right now.
    Busy,
    /// The writer reused the slot while it was read: discard the copy.
    Torn,
    /// The frame does not have the negotiated format, or does not fit.
    Mismatch,
}

/// A read in progress, from [`RingReader::begin_read`].
#[derive(Debug, Clone, Copy)]
pub struct ReadTicket {
    seq: u64,
    seq_word: u64,
    base: usize,
    len: usize,
    timestamp: u64,
    matches: bool,
}

/// The reader side, used by the camera media source.
#[derive(Debug)]
pub struct RingReader<M> {
    memory: M,
    layout: Layout,
    /// Local counter of the request seqlock; never read back from memory.
    request_seq: u64,
}

impl<M: AsRef<[AtomicU64]>> RingReader<M> {
    /// Initialize the ring header in `memory` and attach to it.
    pub fn create(memory: M, layout: Layout) -> Result<Self, RingError> {
        initialize(memory.as_ref(), &layout)?;
        Self::attach(memory, layout)
    }

    /// Attach to a ring that must have exactly `layout`.
    pub fn attach(memory: M, layout: Layout) -> Result<Self, RingError> {
        validate(memory.as_ref(), &layout)?;
        Ok(Self {
            memory,
            layout,
            request_seq: 0,
        })
    }

    fn words(&self) -> &[AtomicU64] {
        self.memory.as_ref()
    }

    /// Ask the writer for frames of `format`.
    pub fn request(&mut self, format: &MediaFormat, pid: u32) {
        self.request_seq = self.request_seq.wrapping_add(1);
        let busy = self.request_seq.wrapping_mul(2).wrapping_sub(1);
        let done = self.request_seq.wrapping_mul(2);
        let words = self.words();
        store(words, word::REQUEST_SEQ, busy, Ordering::SeqCst);
        fence(Ordering::Release);
        store(
            words,
            word::REQUEST_SIZE,
            pack(format.width, format.height),
            Ordering::Relaxed,
        );
        store(
            words,
            word::REQUEST_FOURCC,
            u64::from(format.fourcc.code()),
            Ordering::Relaxed,
        );
        store(
            words,
            word::REQUEST_RATE,
            pack(format.fps_num, format.fps_den),
            Ordering::Relaxed,
        );
        store(words, word::READER_PID, u64::from(pid), Ordering::Relaxed);
        store(words, word::REQUEST_SEQ, done, Ordering::SeqCst);
    }

    /// Mark the reader streaming or idle.
    pub fn set_streaming(&self, streaming: bool, now: u64) {
        let words = self.words();
        store(words, word::READER_HEARTBEAT, now, Ordering::SeqCst);
        let state = if streaming { STATE_ACTIVE } else { STATE_IDLE };
        store(words, word::READER_STATE, state, Ordering::SeqCst);
    }

    /// Tell the writer the reader is alive.
    pub fn heartbeat(&self, now: u64) {
        store(self.words(), word::READER_HEARTBEAT, now, Ordering::SeqCst);
    }

    /// Whether the writer is running and its heartbeat is recent.
    #[must_use]
    pub fn writer_alive(&self, now: u64) -> bool {
        fresh(
            self.words(),
            word::WRITER_STATE,
            word::WRITER_HEARTBEAT,
            now,
        )
    }

    /// Whether the writer said that it stopped, or none ever ran: it did
    /// not merely fall silent.
    #[must_use]
    pub fn writer_stopped(&self) -> bool {
        load(self.words(), word::WRITER_STATE, Ordering::SeqCst) != STATE_ACTIVE
    }

    /// Sequence number of the latest published frame, 0 if none.
    #[must_use]
    pub fn latest(&self) -> u64 {
        load(self.words(), word::LATEST, Ordering::SeqCst)
    }

    /// Start reading the latest frame, expected in `format`.
    pub fn begin_read(&self, format: &MediaFormat) -> Result<ReadTicket, ReadOutcome> {
        let words = self.words();
        let seq = load(words, word::LATEST, Ordering::SeqCst);
        if seq == 0 {
            return Err(ReadOutcome::Empty);
        }
        let base = Layout::slot_of(seq)
            .and_then(|slot| self.layout.slot_base(slot))
            .ok_or(ReadOutcome::Mismatch)?;
        let seq_word = load(words, base, Ordering::SeqCst);
        if !seq_word.is_multiple_of(2) {
            return Err(ReadOutcome::Busy);
        }
        if Some(seq_word) != seq.checked_mul(2) {
            // The writer already reused the slot for a later frame.
            return Err(ReadOutcome::Torn);
        }
        let at = |offset: usize| {
            base.checked_add(offset)
                .map_or(0, |index| load(words, index, Ordering::Relaxed))
        };
        let (size, layout_word, len_word, timestamp) = (
            at(word::SLOT_SIZE),
            at(word::SLOT_FORMAT),
            at(word::SLOT_LEN),
            at(word::SLOT_TIMESTAMP),
        );
        let expected = frame_words(format);
        let len = usize::try_from(len_word).unwrap_or(usize::MAX);
        let matches =
            expected == Some((size, layout_word, len_word)) && len <= self.layout.max_frame;
        Ok(ReadTicket {
            seq,
            seq_word,
            base,
            len,
            timestamp,
            matches,
        })
    }

    /// Copy the frame of `ticket` into the start of `out`. Returns `false`
    /// without copying when the frame does not match or `out` is short.
    pub fn copy(&self, ticket: &ReadTicket, out: &mut [u8]) -> bool {
        if !ticket.matches {
            return false;
        }
        let Some(out) = out.get_mut(..ticket.len) else {
            return false;
        };
        let Some(first) = ticket.base.checked_add(SLOT_HEADER_WORDS) else {
            return false;
        };
        let sources = self.words().get(first..).unwrap_or_default();
        for (chunk, source) in out.chunks_mut(WORD).zip(sources) {
            let bytes = source.load(Ordering::Relaxed).to_le_bytes();
            for (to, from) in chunk.iter_mut().zip(bytes) {
                *to = from;
            }
        }
        true
    }

    /// Finish a read: [`ReadOutcome::Frame`] only if the slot did not
    /// change since [`RingReader::begin_read`] and the frame matched.
    #[must_use]
    pub fn finish_read(&self, ticket: &ReadTicket) -> ReadOutcome {
        fence(Ordering::Acquire);
        if load(self.words(), ticket.base, Ordering::SeqCst) != ticket.seq_word {
            return ReadOutcome::Torn;
        }
        if !ticket.matches {
            return ReadOutcome::Mismatch;
        }
        ReadOutcome::Frame {
            seq: ticket.seq,
            timestamp: ticket.timestamp,
        }
    }

    /// Copy the latest frame, expected in `format`, into `out`.
    pub fn read_latest(&self, format: &MediaFormat, out: &mut [u8]) -> ReadOutcome {
        let ticket = match self.begin_read(format) {
            Ok(ticket) => ticket,
            Err(outcome) => return outcome,
        };
        if ticket.matches && !self.copy(&ticket, out) {
            return ReadOutcome::Mismatch;
        }
        self.finish_read(&ticket)
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::panic
)]
mod tests {
    use std::sync::atomic::AtomicBool;

    use super::*;

    /// A small layout and format so that thousands of publishes stay fast
    /// in debug builds.
    const SMALL: MediaFormat = MediaFormat::new(32, 16, Fourcc::Nv12, 30, 1);
    const SMALL_LEN: usize = 32 * 16 * 3 / 2;

    fn memory(layout: &Layout) -> Vec<AtomicU64> {
        (0..layout.total_words())
            .map(|_| AtomicU64::new(0))
            .collect()
    }

    fn small_layout() -> Layout {
        Layout::for_max_frame(SMALL_LEN * 2).unwrap()
    }

    /// Frame content derived from its sequence number.
    fn frame(seq: u64) -> Vec<u8> {
        (0..SMALL_LEN)
            .map(|i| (seq as usize).wrapping_mul(31).wrapping_add(i) as u8)
            .collect()
    }

    #[test]
    fn counter_readings_convert_to_100ns_units() {
        assert_eq!(counter_to_100ns(10_000_000, 10_000_000), 10_000_000);
        assert_eq!(counter_to_100ns(3_000_000, 3_000_000), 10_000_000);
        assert_eq!(
            counter_to_100ns(i64::MAX, 10_000_000),
            u64::try_from(i64::MAX).unwrap()
        );
        assert_eq!(counter_to_100ns(-1, 10_000_000), 0);
        assert_eq!(counter_to_100ns(5, 0), 0);
    }

    #[test]
    fn the_v1_layout_is_what_the_maths_gives() {
        assert_eq!(
            Layout::for_max_frame(formats::MAX_FRAME_BYTES),
            Some(Layout::V1)
        );
        assert_eq!(Layout::V1.total_bytes() % PAGE, 3 * SLOT_HEADER_BYTES);
        assert_eq!(Layout::for_max_frame(0), None);
    }

    #[test]
    fn attach_validates_the_header() {
        let layout = small_layout();
        let words = memory(&layout);
        assert_eq!(
            RingWriter::attach(&words[..], layout).unwrap_err(),
            RingError::BadMagic
        );
        RingReader::create(&words[..], layout).unwrap();
        RingWriter::attach(&words[..], layout).unwrap();

        assert_eq!(
            RingWriter::attach(&words[..layout.total_words() - 1], layout).unwrap_err(),
            RingError::TooSmall
        );
        let other = Layout::for_max_frame(SMALL_LEN).unwrap();
        assert_eq!(
            RingWriter::attach(&words[..other.total_words()], other).unwrap_err(),
            RingError::LayoutMismatch
        );
        words[word::VERSION].store(2, Ordering::SeqCst);
        assert_eq!(
            RingReader::attach(&words[..], layout).unwrap_err(),
            RingError::BadVersion
        );
        words[word::VERSION].store(1, Ordering::SeqCst);
        words[word::TOTAL].store(1 << 40, Ordering::SeqCst);
        assert_eq!(
            RingWriter::attach(&words[..], layout).unwrap_err(),
            RingError::LayoutMismatch
        );
        words[word::MAGIC].store(0, Ordering::SeqCst);
        assert_eq!(
            RingReader::attach(&words[..], layout).unwrap_err(),
            RingError::BadMagic
        );
    }

    #[test]
    fn a_frame_round_trips() {
        let layout = small_layout();
        let words = memory(&layout);
        let reader = RingReader::create(&words[..], layout).unwrap();
        let writer = RingWriter::attach(&words[..], layout).unwrap();
        let mut out = vec![0u8; SMALL_LEN];
        assert_eq!(reader.read_latest(&SMALL, &mut out), ReadOutcome::Empty);

        assert_eq!(writer.publish(&SMALL, &frame(1), 777).unwrap(), 1);
        assert_eq!(
            reader.read_latest(&SMALL, &mut out),
            ReadOutcome::Frame {
                seq: 1,
                timestamp: 777
            }
        );
        assert_eq!(out, frame(1));
    }

    #[test]
    fn wrap_around_keeps_the_latest_frame_and_increasing_sequences() {
        let layout = small_layout();
        let words = memory(&layout);
        let reader = RingReader::create(&words[..], layout).unwrap();
        let writer = RingWriter::attach(&words[..], layout).unwrap();
        let mut out = vec![0u8; SMALL_LEN];
        let mut last = 0;
        for n in 1..=10 {
            assert_eq!(writer.publish(&SMALL, &frame(n), n * 10).unwrap(), n);
            match reader.read_latest(&SMALL, &mut out) {
                ReadOutcome::Frame { seq, timestamp } => {
                    assert!(seq > last);
                    assert_eq!((seq, timestamp), (n, n * 10));
                    last = seq;
                }
                other => panic!("frame {n}: {other:?}"),
            }
            assert_eq!(out, frame(n));
        }
        // A writer restarting on the same ring continues the sequence.
        let again = RingWriter::attach(&words[..], layout).unwrap();
        assert_eq!(again.publish(&SMALL, &frame(11), 0).unwrap(), 11);
    }

    #[test]
    fn a_slot_reused_during_the_copy_is_reported_torn() {
        let layout = small_layout();
        let words = memory(&layout);
        let reader = RingReader::create(&words[..], layout).unwrap();
        let writer = RingWriter::attach(&words[..], layout).unwrap();
        writer.publish(&SMALL, &frame(1), 0).unwrap();

        // Read frame 1 while the writer laps the ring and rewrites its slot.
        let ticket = reader.begin_read(&SMALL).unwrap();
        for n in 2..=4 {
            writer.publish(&SMALL, &frame(n), 0).unwrap();
        }
        let mut out = vec![0u8; SMALL_LEN];
        assert!(reader.copy(&ticket, &mut out));
        assert_eq!(out, frame(4), "the copy really is the wrong frame");
        assert_eq!(reader.finish_read(&ticket), ReadOutcome::Torn);

        // The same when the writer is half-way through the slot.
        let ticket = reader.begin_read(&SMALL).unwrap();
        let pending = writer.begin_publish(&SMALL, 0).unwrap();
        let pending_slot_is_ticket_slot = pending.base == ticket.base;
        writer.finish_publish(pending, &frame(5)).unwrap();
        let more = writer.begin_publish(&SMALL, 0).unwrap();
        writer.finish_publish(more, &frame(6)).unwrap();
        let last = writer.begin_publish(&SMALL, 0).unwrap();
        assert!(!pending_slot_is_ticket_slot);
        assert_eq!(last.base, ticket.base);
        assert!(reader.copy(&ticket, &mut out));
        assert_eq!(reader.finish_read(&ticket), ReadOutcome::Torn);
        writer.finish_publish(last, &frame(7)).unwrap();
    }

    #[test]
    fn a_slot_being_written_is_busy() {
        let layout = small_layout();
        let words = memory(&layout);
        let reader = RingReader::create(&words[..], layout).unwrap();
        let writer = RingWriter::attach(&words[..], layout).unwrap();
        writer.publish(&SMALL, &frame(1), 0).unwrap();
        // Simulate a writer stopped between marking and publishing by
        // rewinding `latest` onto the busy slot.
        let pending = writer.begin_publish(&SMALL, 0).unwrap();
        words[word::LATEST].store(2, Ordering::SeqCst);
        let mut out = vec![0u8; SMALL_LEN];
        assert_eq!(reader.read_latest(&SMALL, &mut out), ReadOutcome::Busy);
        writer.finish_publish(pending, &frame(2)).unwrap();
        assert!(matches!(
            reader.read_latest(&SMALL, &mut out),
            ReadOutcome::Frame { seq: 2, .. }
        ));
    }

    #[test]
    fn a_stalled_reader_never_blocks_the_writer_and_then_reads_the_latest() {
        let layout = small_layout();
        let words = memory(&layout);
        let reader = RingReader::create(&words[..], layout).unwrap();
        let writer = RingWriter::attach(&words[..], layout).unwrap();
        for n in 1..=10_000 {
            writer.publish(&SMALL, &frame(n), n).unwrap();
        }
        let mut out = vec![0u8; SMALL_LEN];
        assert_eq!(
            reader.read_latest(&SMALL, &mut out),
            ReadOutcome::Frame {
                seq: 10_000,
                timestamp: 10_000
            }
        );
        assert_eq!(out, frame(10_000));
    }

    #[test]
    fn concurrent_reads_never_return_a_frame_that_mismatches_its_sequence() {
        let layout = small_layout();
        let words = memory(&layout);
        let reader = RingReader::create(&words[..], layout).unwrap();
        let writer = RingWriter::attach(&words[..], layout).unwrap();
        let done = AtomicBool::new(false);
        let (frames, torn) = std::thread::scope(|scope| {
            scope.spawn(|| {
                for n in 1..=20_000 {
                    writer.publish(&SMALL, &frame(n), n).unwrap();
                }
                done.store(true, Ordering::SeqCst);
            });
            let mut out = vec![0u8; SMALL_LEN];
            let (mut frames, mut torn) = (0u64, 0u64);
            loop {
                // One last read after the writer finished always succeeds.
                let finished = done.load(Ordering::SeqCst);
                match reader.read_latest(&SMALL, &mut out) {
                    ReadOutcome::Frame { seq, timestamp } => {
                        assert_eq!(timestamp, seq);
                        assert_eq!(out, frame(seq), "frame {seq} is torn");
                        frames += 1;
                    }
                    ReadOutcome::Torn | ReadOutcome::Busy => torn += 1,
                    ReadOutcome::Empty => {}
                    ReadOutcome::Mismatch => panic!("mismatch"),
                }
                if finished {
                    break;
                }
            }
            (frames, torn)
        });
        assert!(frames > 0, "the reader saw no frame ({torn} torn)");
        let mut out = vec![0u8; SMALL_LEN];
        assert!(matches!(
            reader.read_latest(&SMALL, &mut out),
            ReadOutcome::Frame { seq: 20_000, .. }
        ));
    }

    #[test]
    fn heartbeats_go_stale_after_one_second() {
        let layout = small_layout();
        let words = memory(&layout);
        let reader = RingReader::create(&words[..], layout).unwrap();
        let writer = RingWriter::attach(&words[..], layout).unwrap();
        let t0 = 50_000_000;
        assert!(!writer.reader_streaming(t0));
        assert!(!reader.writer_alive(t0));

        reader.set_streaming(true, t0);
        writer.set_running(true, 42, t0);
        assert!(writer.reader_streaming(t0 + HEARTBEAT_TIMEOUT));
        assert!(reader.writer_alive(t0 + HEARTBEAT_TIMEOUT));
        assert!(!writer.reader_streaming(t0 + HEARTBEAT_TIMEOUT + 1));
        assert!(!reader.writer_alive(t0 + HEARTBEAT_TIMEOUT + 1));

        reader.heartbeat(t0 + 15_000_000);
        writer.heartbeat(t0 + 15_000_000);
        assert!(writer.reader_streaming(t0 + 20_000_000));
        assert!(reader.writer_alive(t0 + 20_000_000));

        reader.set_streaming(false, t0 + 20_000_000);
        writer.set_running(false, 42, t0 + 20_000_000);
        assert!(!writer.reader_streaming(t0 + 20_000_000));
        assert!(!reader.writer_alive(t0 + 20_000_000));
    }

    #[test]
    fn a_reader_recreating_a_live_ring_keeps_the_writer_working() {
        // A consumer closes and reopens the camera while Open Record keeps
        // its mapping: the new reader re-creates the header of a ring the
        // writer is still attached to.
        let layout = small_layout();
        let words = memory(&layout);
        let mut first = RingReader::create(&words[..], layout).unwrap();
        let writer = RingWriter::attach(&words[..], layout).unwrap();
        let t0 = 50_000_000;
        writer.set_running(true, 42, t0);
        for _ in 0..3 {
            first.request(&SMALL, 7);
        }
        assert_eq!(writer.publish(&SMALL, &frame(1), t0).unwrap(), 1);

        let mut second = RingReader::create(&words[..], layout).unwrap();
        assert!(second.writer_alive(t0), "the writer block survives");
        assert!(!writer.reader_streaming(t0), "the new reader starts idle");
        second.request(&SMALL, 8);
        second.set_streaming(true, t0);
        assert_eq!(writer.requested_format(&[SMALL]), Some(SMALL));
        assert!(writer.reader_streaming(t0));
        assert_eq!(writer.publish(&SMALL, &frame(2), t0).unwrap(), 2);
        let mut out = vec![0u8; SMALL_LEN];
        assert_eq!(
            second.read_latest(&SMALL, &mut out),
            ReadOutcome::Frame {
                seq: 2,
                timestamp: t0
            }
        );
        assert_eq!(out, frame(2));
    }

    #[test]
    fn the_requested_format_must_be_consistent_and_in_the_table() {
        let layout = small_layout();
        let words = memory(&layout);
        let mut reader = RingReader::create(&words[..], layout).unwrap();
        let writer = RingWriter::attach(&words[..], layout).unwrap();
        let table = formats::MEDIA_FORMATS;
        assert_eq!(writer.requested_format(&table), None);

        reader.request(&table[5], 7);
        assert_eq!(writer.requested_format(&table), Some(table[5]));
        reader.request(&table[1], 7);
        assert_eq!(writer.requested_format(&table), Some(table[1]));

        // Mid-update (odd sequence) and off-table requests are ignored.
        words[word::REQUEST_SEQ].store(5, Ordering::SeqCst);
        assert_eq!(writer.requested_format(&table), None);
        reader.request(&MediaFormat::new(1920, 1080, Fourcc::Nv12, 25, 1), 7);
        assert_eq!(writer.requested_format(&table), None);
        words[word::REQUEST_FOURCC].store(u64::MAX, Ordering::SeqCst);
        assert_eq!(writer.requested_format(&table), None);
    }

    #[test]
    fn frames_with_bad_metadata_are_rejected() {
        let layout = small_layout();
        let words = memory(&layout);
        let reader = RingReader::create(&words[..], layout).unwrap();
        let writer = RingWriter::attach(&words[..], layout).unwrap();
        let mut out = vec![0u8; SMALL_LEN];

        // Writer side: too large for the slots, invalid, or short data.
        let big = MediaFormat::new(64, 64, Fourcc::Yuy2, 30, 1);
        assert_eq!(
            writer.publish(&big, &vec![0; 64 * 64 * 2], 0).unwrap_err(),
            RingError::InvalidFrame
        );
        let odd = MediaFormat::new(33, 16, Fourcc::Nv12, 30, 1);
        assert_eq!(
            writer.publish(&odd, &[0; 1024], 0).unwrap_err(),
            RingError::InvalidFrame
        );
        assert_eq!(
            writer.publish(&SMALL, &[0; 10], 0).unwrap_err(),
            RingError::InvalidFrame
        );

        // Reader side: another format is a mismatch, not a frame.
        writer.publish(&SMALL, &frame(1), 0).unwrap();
        let other = MediaFormat::new(16, 16, Fourcc::Nv12, 30, 1);
        assert_eq!(reader.read_latest(&other, &mut out), ReadOutcome::Mismatch);

        // A hostile writer announcing a huge length is a mismatch too.
        let base = small_layout().slot_base(1).unwrap();
        words[base + word::SLOT_LEN].store(u64::MAX, Ordering::SeqCst);
        assert_eq!(reader.read_latest(&SMALL, &mut out), ReadOutcome::Mismatch);
        words[base + word::SLOT_LEN].store(SMALL_LEN as u64, Ordering::SeqCst);
        words[base + word::SLOT_FORMAT].store(pack(0x1234, 32), Ordering::SeqCst);
        assert_eq!(reader.read_latest(&SMALL, &mut out), ReadOutcome::Mismatch);

        // A short output buffer is never overrun.
        writer.publish(&SMALL, &frame(2), 0).unwrap();
        let mut short = vec![0u8; SMALL_LEN - 1];
        assert_eq!(
            reader.read_latest(&SMALL, &mut short),
            ReadOutcome::Mismatch
        );

        // A hostile `latest` pointing at a stale slot is torn.
        words[word::LATEST].store(9, Ordering::SeqCst);
        assert_eq!(reader.read_latest(&SMALL, &mut out), ReadOutcome::Torn);
    }
}
