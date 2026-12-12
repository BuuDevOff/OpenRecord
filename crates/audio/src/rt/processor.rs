//! The block processor run by the mixer thread.
//!
//! Today's graph is fixed: every source, after its gain, is summed into
//! the stereo master bus, and the master feeds the master tap and track 1
//! (ADR-0019). The routing graph replaces this body later without
//! changing its contract: one call renders one block, at the next pts of
//! the 48 kHz grid, allocating nothing.

use std::sync::Arc;

use rtrb::Consumer;

use crate::config::{BLOCK_FRAMES, BLOCK_PTS, MIX_CHANNELS};
use crate::meters::MeterBank;
use crate::metrics::{bump, MixerCounters};
use crate::rt::command::{Command, Garbage, GarbageOut, COMMANDS_PER_BLOCK};
use crate::rt::source::{Rendered, SourceRuntime};
use crate::rt::tap::TapWriter;

/// The mixer: sources in, master bus and taps out.
pub struct Processor {
    sources: Vec<Option<Box<SourceRuntime>>>,
    taps: Vec<Option<TapWriter>>,
    master: Vec<Vec<f32>>,
    interleaved: Vec<f32>,
    commands: Consumer<Command>,
    garbage: GarbageOut,
    next_pts: i64,
    meters: Arc<MeterBank>,
    counters: Arc<MixerCounters>,
}

impl std::fmt::Debug for Processor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Processor")
            .field("next_pts", &self.next_pts)
            .field(
                "sources",
                &self.sources.iter().filter(|s| s.is_some()).count(),
            )
            .field("taps", &self.taps.iter().filter(|t| t.is_some()).count())
            .finish_non_exhaustive()
    }
}

impl Processor {
    /// A processor whose first block starts at `first_pts` (48 kHz grid).
    #[must_use]
    pub fn new(
        source_slots: usize,
        tap_slots: usize,
        commands: Consumer<Command>,
        garbage: GarbageOut,
        first_pts: i64,
        meters: Arc<MeterBank>,
        counters: Arc<MixerCounters>,
    ) -> Self {
        Self {
            sources: (0..source_slots).map(|_| None).collect(),
            taps: (0..tap_slots).map(|_| None).collect(),
            master: vec![vec![0.0; BLOCK_FRAMES]; MIX_CHANNELS],
            interleaved: vec![0.0; BLOCK_FRAMES * MIX_CHANNELS],
            commands,
            garbage,
            next_pts: first_pts,
            meters,
            counters,
        }
    }

    /// Pts of the next block.
    #[must_use]
    pub fn next_pts(&self) -> i64 {
        self.next_pts
    }

    /// Jump the timeline to `pts`, when the thread fell too far behind to
    /// catch up. Sources re-anchor on their next block.
    pub fn skip_to(&mut self, pts: i64) {
        for source in self.sources.iter_mut().flatten() {
            source.reset_timeline();
        }
        self.next_pts = pts;
    }

    /// The master bus of the last block, planar.
    #[must_use]
    pub fn master(&self) -> &[Vec<f32>] {
        &self.master
    }

    /// Render one block and return its pts. Real time: no allocation,
    /// no lock, no logging, no blocking call.
    pub fn process_block(&mut self) -> i64 {
        self.garbage.flush();
        self.apply_commands();
        let pts = self.next_pts;

        for channel in &mut self.master {
            channel.fill(0.0);
        }
        for (slot, entry) in self.sources.iter_mut().enumerate() {
            let Some(source) = entry else {
                continue;
            };
            let rendered = source.render(pts);
            let output = source.output();
            if rendered == Rendered::Audio {
                for (bus, input) in self.master.iter_mut().zip(output) {
                    for (sum, sample) in bus.iter_mut().zip(input) {
                        *sum += *sample;
                    }
                }
            }
            self.meters.write(slot, output, BLOCK_FRAMES);
        }
        self.meters
            .write(self.meters.master_slot(), &self.master, BLOCK_FRAMES);

        for (frame, out) in self
            .interleaved
            .as_chunks_mut::<MIX_CHANNELS>()
            .0
            .iter_mut()
            .enumerate()
        {
            for (channel, sample) in out.iter_mut().enumerate() {
                *sample = self.master[channel][frame];
            }
        }
        for tap in self.taps.iter_mut().flatten() {
            tap.write(pts, &self.interleaved);
        }

        bump(&self.counters.blocks, 1);
        self.next_pts += BLOCK_PTS;
        pts
    }

    fn apply_commands(&mut self) {
        for _ in 0..COMMANDS_PER_BLOCK {
            let Ok(command) = self.commands.pop() else {
                return;
            };
            bump(&self.counters.commands, 1);
            match command {
                Command::SetSource { slot, source } => {
                    if let Some(entry) = self.sources.get_mut(slot) {
                        if let Some(old) = entry.replace(source) {
                            self.garbage.retire(Garbage::Source(old), &self.counters);
                        }
                    } else {
                        self.garbage.retire(Garbage::Source(source), &self.counters);
                    }
                }
                Command::ClearSource { slot } => {
                    if let Some(old) = self.sources.get_mut(slot).and_then(Option::take) {
                        self.garbage.retire(Garbage::Source(old), &self.counters);
                    }
                }
                Command::SetGain { slot, gain } => {
                    if let Some(Some(source)) = self.sources.get_mut(slot) {
                        source.set_gain(gain);
                    }
                }
                Command::SetTap { slot, tap } => {
                    if let Some(entry) = self.taps.get_mut(slot) {
                        if let Some(old) = entry.replace(tap) {
                            self.garbage.retire(Garbage::Tap(old), &self.counters);
                        }
                    } else {
                        self.garbage.retire(Garbage::Tap(tap), &self.counters);
                    }
                }
                Command::ClearTap { slot } => {
                    if let Some(old) = self.taps.get_mut(slot).and_then(Option::take) {
                        self.garbage.retire(Garbage::Tap(old), &self.counters);
                    }
                }
            }
        }
    }
}
