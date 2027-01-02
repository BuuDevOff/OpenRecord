//! Mixer-thread side of a tap: copies each block into a wait-free ring.
//!
//! A tap the pump reads has two rings of samples (ADR-0480): a short one
//! that takes every block while the reader keeps up, and a long one that
//! takes the blocks the short one has no room for. Each header says which
//! ring holds its block, so the reader finds them in the order they were
//! written. A ring is written round and round, so all of it is in memory
//! once it was gone through: the long one is only gone through while the
//! reader is late.

use std::sync::Arc;

use openrecord_application::ports::audio_engine::TapId;
use rtrb::{Consumer, Producer, RingBuffer};

use crate::metrics::{bump, TapCounters};

/// Header of one block in a tap ring.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TapHeader {
    /// First sample of the block on the 48 kHz grid.
    pub pts: i64,
    /// Frames in the block.
    pub frames: u32,
    /// Whether its samples are in [`TapRing::spill`] instead of
    /// [`TapRing::samples`].
    pub spilled: bool,
}

/// Writer half of a tap, owned by the mixer thread.
#[derive(Debug)]
pub struct TapWriter {
    tap: TapId,
    channels: usize,
    samples: Producer<f32>,
    spill: Producer<f32>,
    headers: Producer<TapHeader>,
    counters: Arc<TapCounters>,
}

/// Reader half of a tap ring, owned by the tap pump.
#[derive(Debug)]
pub struct TapRing {
    /// Interleaved samples.
    pub samples: Consumer<f32>,
    /// Interleaved samples of the blocks whose header says
    /// [`spilled`](TapHeader::spilled).
    pub spill: Consumer<f32>,
    /// One header per block.
    pub headers: Consumer<TapHeader>,
}

/// Allocate a tap ring of `blocks` blocks of `block_frames` frames, all
/// in [`TapRing::samples`]: for a reader that takes the samples as one
/// stream.
#[must_use]
pub fn tap_ring(
    tap: TapId,
    channels: usize,
    block_frames: usize,
    blocks: usize,
    counters: Arc<TapCounters>,
) -> (TapWriter, TapRing) {
    tap_rings(tap, channels, block_frames, (blocks, 0), counters)
}

/// Allocate a tap ring of `blocks.0 + blocks.1` blocks of `block_frames`
/// frames: the first in [`TapRing::samples`], which every block goes to
/// while it has room, the others in [`TapRing::spill`].
#[must_use]
pub fn tap_rings(
    tap: TapId,
    channels: usize,
    block_frames: usize,
    blocks: (usize, usize),
    counters: Arc<TapCounters>,
) -> (TapWriter, TapRing) {
    let (sample_tx, sample_rx) = RingBuffer::new(blocks.0 * block_frames * channels);
    let (spill_tx, spill_rx) = RingBuffer::new(blocks.1 * block_frames * channels);
    let (header_tx, header_rx) = RingBuffer::new(blocks.0 + blocks.1);
    (
        TapWriter {
            tap,
            channels,
            samples: sample_tx,
            spill: spill_tx,
            headers: header_tx,
            counters,
        },
        TapRing {
            samples: sample_rx,
            spill: spill_rx,
            headers: header_rx,
        },
    )
}

impl TapWriter {
    /// The tapped point.
    #[must_use]
    pub fn tap(&self) -> TapId {
        self.tap
    }

    /// Channels of each frame.
    #[must_use]
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Write one interleaved block, or count an overflow when the reader
    /// is behind. Never blocks or allocates.
    pub fn write(&mut self, pts: i64, interleaved: &[f32]) {
        let frames = interleaved.len() / self.channels;
        if self.headers.slots() == 0 {
            bump(&self.counters.overflow_blocks, 1);
            return;
        }
        // The short ring while it has room. The reader frees each ring in
        // the order it was written, so a block in one and the next in the
        // other are still read in the order of their headers.
        let spilled = self.samples.slots() < interleaved.len();
        let ring = if spilled {
            &mut self.spill
        } else {
            &mut self.samples
        };
        if ring.push_entire_slice(interleaved).is_err() {
            bump(&self.counters.overflow_blocks, 1);
            return;
        }
        if spilled {
            bump(&self.counters.spilled_blocks, 1);
        }
        let _ = self.headers.push(TapHeader {
            pts,
            frames: u32::try_from(frames).unwrap_or(u32::MAX),
            spilled,
        });
    }
}
