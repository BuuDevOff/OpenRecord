//! Mixer-thread side of a tap: copies each block into a wait-free ring.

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
}

/// Writer half of a tap, owned by the mixer thread.
#[derive(Debug)]
pub struct TapWriter {
    tap: TapId,
    channels: usize,
    samples: Producer<f32>,
    headers: Producer<TapHeader>,
    counters: Arc<TapCounters>,
}

/// Reader half of a tap ring, owned by the tap pump.
#[derive(Debug)]
pub struct TapRing {
    /// Interleaved samples.
    pub samples: Consumer<f32>,
    /// One header per block.
    pub headers: Consumer<TapHeader>,
}

/// Allocate a tap ring of `blocks` blocks of `block_frames` frames.
#[must_use]
pub fn tap_ring(
    tap: TapId,
    channels: usize,
    block_frames: usize,
    blocks: usize,
    counters: Arc<TapCounters>,
) -> (TapWriter, TapRing) {
    let (sample_tx, sample_rx) = RingBuffer::new(blocks * block_frames * channels);
    let (header_tx, header_rx) = RingBuffer::new(blocks);
    (
        TapWriter {
            tap,
            channels,
            samples: sample_tx,
            headers: header_tx,
            counters,
        },
        TapRing {
            samples: sample_rx,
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
        if self.samples.slots() < interleaved.len() || self.headers.slots() == 0 {
            bump(&self.counters.overflow_blocks, 1);
            return;
        }
        if self.samples.push_entire_slice(interleaved).is_err() {
            bump(&self.counters.overflow_blocks, 1);
            return;
        }
        let _ = self.headers.push(TapHeader {
            pts,
            frames: u32::try_from(frames).unwrap_or(u32::MAX),
        });
    }
}
