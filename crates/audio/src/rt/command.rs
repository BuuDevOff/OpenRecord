//! Commands from the control thread to the mixer thread, and retired
//! objects on their way back.
//!
//! Both directions are wait-free rings allocated when the engine starts.
//! A command carries everything the mixer needs, built in advance on the
//! control thread; applying it only moves pointers. Whatever a command
//! replaces is sent back on the garbage ring and dropped on the control
//! thread, so the mixer thread never frees memory.

use openrecord_application::ports::audio_engine::NodeKey;
use rtrb::Producer;

use crate::effects::chain::{ChainEdit, EffectChain};
use crate::graph::compiled::CompiledGraph;
use crate::metrics::{bump, MixerCounters};
use crate::rt::source::SourceRuntime;
use crate::rt::tap::TapWriter;

/// Capacity of the command ring.
pub const COMMAND_CAPACITY: usize = 256;

/// Capacity of the garbage ring.
pub const GARBAGE_CAPACITY: usize = 256;

/// Retired objects the mixer keeps when the garbage ring is full.
pub const DEFERRED_CAPACITY: usize = 64;

/// Most commands applied per block, to bound the work of one block.
pub const COMMANDS_PER_BLOCK: usize = 16;

/// A change applied at a block boundary.
#[derive(Debug)]
pub enum Command {
    /// Install a source in a slot, retiring whatever was there.
    SetSource {
        /// Source slot.
        slot: usize,
        /// The new runtime.
        source: Box<SourceRuntime>,
    },
    /// Empty a source slot.
    ClearSource {
        /// Source slot.
        slot: usize,
    },
    /// Ramp the gain of a source to `gain` over the next block.
    SetGain {
        /// Source slot.
        slot: usize,
        /// Linear gain.
        gain: f32,
    },
    /// Mix a source `offset` later than it was captured (ADR-0155); it
    /// realigns on its next block.
    SetSyncOffset {
        /// Source slot.
        slot: usize,
        /// The offset, in `0..=MixPlan::MAX_SYNC_OFFSET`.
        offset: std::time::Duration,
    },
    /// Install a tap in a slot.
    SetTap {
        /// Tap slot.
        slot: usize,
        /// The writer.
        tap: TapWriter,
    },
    /// Empty a tap slot.
    ClearTap {
        /// Tap slot.
        slot: usize,
    },
    /// Replace the mix graph. At most one swap is applied per block, and
    /// it ends that block's batch of commands.
    SwapGraph(Box<CompiledGraph>),
    /// Install an effect chain for node `key` in a slot, retiring
    /// whatever was there (ADR-0071).
    SetChain {
        /// Chain slot.
        slot: usize,
        /// The node it runs on.
        key: NodeKey,
        /// The chain, prepared.
        chain: Box<EffectChain>,
    },
    /// Empty a chain slot.
    ClearChain {
        /// Chain slot.
        slot: usize,
    },
    /// Change the chain in a slot (bypass, mix, effect parameters).
    EditChain {
        /// Chain slot.
        slot: usize,
        /// The change.
        edit: ChainEdit,
    },
}

/// An object the mixer no longer uses.
#[derive(Debug)]
pub enum Garbage {
    /// A source runtime.
    Source(Box<SourceRuntime>),
    /// A tap writer.
    Tap(TapWriter),
    /// A mix graph.
    Graph(Box<CompiledGraph>),
    /// An effect chain.
    Chain(Box<EffectChain>),
}

/// Sends retired objects to the control thread.
#[derive(Debug)]
pub struct GarbageOut {
    ring: Producer<Garbage>,
    deferred: Vec<Garbage>,
}

impl GarbageOut {
    /// Wrap the producer of the garbage ring.
    #[must_use]
    pub fn new(ring: Producer<Garbage>) -> Self {
        Self {
            ring,
            deferred: Vec::with_capacity(DEFERRED_CAPACITY),
        }
    }

    /// Hand `item` to the control thread. When the ring is full the item
    /// is kept for a later block; when that store is full too it is
    /// leaked and counted, never freed here.
    pub fn retire(&mut self, item: Garbage, counters: &MixerCounters) {
        match self.ring.push(item) {
            Ok(()) => {}
            Err(rtrb::PushError::Full(item)) => {
                if self.deferred.len() < self.deferred.capacity() {
                    self.deferred.push(item);
                    bump(&counters.garbage_deferred, 1);
                } else {
                    std::mem::forget(item);
                    bump(&counters.garbage_leaked, 1);
                }
            }
        }
    }

    /// Retry the items kept back. Called at the start of each block.
    pub fn flush(&mut self) {
        while let Some(item) = self.deferred.pop() {
            if let Err(rtrb::PushError::Full(item)) = self.ring.push(item) {
                // Still full: keep it (capacity is unchanged, no realloc).
                self.deferred.push(item);
                break;
            }
        }
    }
}
