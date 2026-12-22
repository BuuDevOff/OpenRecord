//! The block processor run by the mixer thread.
//!
//! Each block: retired objects go back, commands are applied (at most one
//! graph swap, which ends the batch), every source renders its block, the
//! compiled graph mixes them ([`CompiledGraph::render`], ADR-0021) and
//! runs the effect chains of its nodes (ADR-0071), and each tap copies
//! the post-fader signal of its node. The chains live here, not in the
//! graph, so a graph swap keeps their state. A chain set on a node fades
//! in over the chain it replaces, or over the dry signal, and a removed
//! chain fades out; what a fade is done with is retired at the start of
//! the next block. One call renders
//! one block, at the next pts of the 48 kHz grid, allocating nothing.

use std::ops::Index;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use rtrb::Consumer;

use crate::config::{BLOCK_FRAMES, BLOCK_PTS};
use crate::graph::compiled::{CompiledGraph, Insert, MAX_CHANNELS};
use crate::meters::MeterBank;
use crate::metrics::{bump, GraphCounters, MixerCounters};
use crate::rt::command::{Command, Garbage, GarbageOut, COMMANDS_PER_BLOCK};
use crate::rt::params::ParamBank;
use crate::rt::source::SourceRuntime;
use crate::rt::tap::TapWriter;

/// Silence, for a planar view of a node that does not exist.
static SILENCE: [f32; BLOCK_FRAMES * 2] = [0.0; BLOCK_FRAMES * 2];

/// A planar block: `channels` runs of [`BLOCK_FRAMES`] samples.
#[derive(Debug, Clone, Copy)]
pub struct Planar<'a> {
    data: &'a [f32],
}

impl<'a> Planar<'a> {
    /// Wrap planar samples.
    #[must_use]
    pub fn new(data: &'a [f32]) -> Self {
        Self { data }
    }

    /// Number of channels.
    #[must_use]
    pub fn channels(&self) -> usize {
        self.data.len() / BLOCK_FRAMES
    }

    /// Channel `c`.
    #[must_use]
    pub fn channel(&self, c: usize) -> &'a [f32] {
        &self.data[c * BLOCK_FRAMES..(c + 1) * BLOCK_FRAMES]
    }

    /// All samples, channel after channel.
    #[must_use]
    pub fn samples(&self) -> &'a [f32] {
        self.data
    }
}

impl Index<usize> for Planar<'_> {
    type Output = [f32];

    fn index(&self, c: usize) -> &[f32] {
        &self.data[c * BLOCK_FRAMES..(c + 1) * BLOCK_FRAMES]
    }
}

#[derive(Debug)]
struct TapSlot {
    writer: TapWriter,
    node: Option<usize>,
}

/// Shared state the processor needs besides its rings.
#[derive(Debug)]
pub struct ProcessorLinks {
    /// Meters of every node.
    pub meters: Arc<MeterBank>,
    /// Mixer counters.
    pub counters: Arc<MixerCounters>,
    /// Gain targets.
    pub params: Arc<ParamBank>,
    /// Graph state published at each swap.
    pub graph: Arc<GraphCounters>,
}

/// The mixer: sources in, graph, taps out.
pub struct Processor {
    sources: Vec<Option<Box<SourceRuntime>>>,
    taps: Vec<Option<TapSlot>>,
    graph: Option<Box<CompiledGraph>>,
    inserts: Vec<Option<Insert>>,
    current: Box<[f32]>,
    interleaved: Vec<f32>,
    commands: Consumer<Command>,
    garbage: GarbageOut,
    next_pts: i64,
    links: ProcessorLinks,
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
            .field("graph", &self.graph.as_ref().map(|g| g.generation()))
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
        links: ProcessorLinks,
        graph: Option<Box<CompiledGraph>>,
    ) -> Self {
        let mut processor = Self {
            sources: (0..source_slots).map(|_| None).collect(),
            taps: (0..tap_slots).map(|_| None).collect(),
            graph: None,
            inserts: (0..crate::config::EFFECT_CHAIN_SLOTS)
                .map(|_| None)
                .collect(),
            current: vec![0.0; links.params.capacity()].into_boxed_slice(),
            interleaved: vec![0.0; BLOCK_FRAMES * MAX_CHANNELS],
            commands,
            garbage,
            next_pts: first_pts,
            links,
        };
        if let Some(graph) = graph {
            processor.swap(graph);
        }
        processor
    }

    /// Bytes the processor allocated up front (buffers, slots, the
    /// mixer's copy of the gains).
    #[must_use]
    pub fn preallocated_bytes(&self) -> usize {
        std::mem::size_of_val(&*self.current)
            + self.interleaved.capacity() * std::mem::size_of::<f32>()
            + self.sources.capacity() * std::mem::size_of::<Option<Box<SourceRuntime>>>()
            + self.taps.capacity() * std::mem::size_of::<Option<TapSlot>>()
            + self.inserts.capacity() * std::mem::size_of::<Option<Insert>>()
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

    /// The Master bus of the last block, planar (silence without one).
    #[must_use]
    pub fn master(&self) -> Planar<'_> {
        self.graph
            .as_ref()
            .and_then(|g| g.master().map(|i| Planar::new(g.post(i))))
            .unwrap_or(Planar::new(&SILENCE))
    }

    /// The running graph.
    #[must_use]
    pub fn graph(&self) -> Option<&CompiledGraph> {
        self.graph.as_deref()
    }

    /// The source in the slot holding `key`, if any.
    #[must_use]
    pub fn source(
        &self,
        key: openrecord_application::ports::audio_engine::SourceKey,
    ) -> Option<&SourceRuntime> {
        self.sources
            .iter()
            .flatten()
            .find(|s| s.key() == key)
            .map(|s| &**s)
    }

    /// Render one block and return its pts. Real time: no allocation,
    /// no lock, no logging, no blocking call.
    pub fn process_block(&mut self) -> i64 {
        self.garbage.flush();
        self.apply_commands();
        self.collect_chains();
        let pts = self.next_pts;

        for source in self.sources.iter_mut().flatten() {
            // The output is silence when nothing was rendered.
            let _ = source.render(pts);
        }
        if let Some(graph) = &mut self.graph {
            graph.render(
                &self.sources,
                &self.links.params,
                &mut self.current,
                &self.links.meters,
                &mut self.inserts,
            );
        }
        for tap in self.taps.iter_mut().flatten() {
            let channels = tap.writer.channels();
            let out = &mut self.interleaved[..BLOCK_FRAMES * channels];
            let node = self
                .graph
                .as_ref()
                .zip(tap.node)
                .map(|(graph, node)| Planar::new(graph.post(node)));
            match node {
                Some(planar) => {
                    let available = planar.channels();
                    for (frame, samples) in out.chunks_exact_mut(channels).enumerate() {
                        for (c, sample) in samples.iter_mut().enumerate() {
                            *sample = if c < available { planar[c][frame] } else { 0.0 };
                        }
                    }
                }
                None => out.fill(0.0),
            }
            tap.writer.write(pts, out);
        }

        bump(&self.links.counters.blocks, 1);
        self.next_pts += BLOCK_PTS;
        pts
    }

    fn resolve_taps(&mut self) {
        let graph = self.graph.as_deref();
        for tap in self.taps.iter_mut().flatten() {
            tap.node = graph.and_then(|g| g.tap_node(tap.writer.tap()));
        }
    }

    /// The effect chain of node `key`, if any: not a removed one still
    /// fading out.
    #[must_use]
    pub fn chain(
        &self,
        key: openrecord_application::ports::audio_engine::NodeKey,
    ) -> Option<&crate::effects::chain::EffectChain> {
        self.inserts
            .iter()
            .flatten()
            .find(|i| i.key == key && !i.chain.is_leaving())
            .map(|i| &*i.chain)
    }

    fn relink_inserts(&mut self) {
        if let Some(graph) = &mut self.graph {
            graph.link_inserts(&mut self.inserts);
        }
    }

    /// Take out of its slot a removed chain of node `key` still fading
    /// out, in a slot other than `except`.
    fn take_leaving(
        &mut self,
        key: openrecord_application::ports::audio_engine::NodeKey,
        except: usize,
    ) -> Option<Insert> {
        self.inserts
            .iter_mut()
            .enumerate()
            .find(|(slot, entry)| {
                *slot != except && matches!(entry, Some(i) if i.key == key && i.chain.is_leaving())
            })
            .and_then(|(_, entry)| entry.take())
    }

    /// Start the chain just set in `slot` fading in over what its node
    /// played (ADR-0071): `old`, the chain it replaced in the slot, when
    /// that ran on the same node; otherwise `leaving`, a removed chain of
    /// the node still fading out; otherwise the dry signal. Nothing fades
    /// when the node is not in the graph. A chain faded from is retired
    /// once the fade is over ([`Self::collect_chains`]), any other now.
    fn start_chain(&mut self, slot: usize, old: Option<Insert>, leaving: Option<Insert>) {
        let counters = &self.links.counters;
        let (new_key, new_linked) = match self.inserts.get(slot) {
            Some(Some(new)) => (Some(new.key), new.linked),
            _ => (None, false),
        };
        let mut from = None;
        for insert in [old, leaving].into_iter().flatten() {
            let Insert { key, chain, linked } = insert;
            if from.is_none() && new_linked && linked && new_key == Some(key) {
                from = Some(chain);
            } else {
                self.garbage.retire(Garbage::Chain(chain), counters);
            }
        }
        if new_linked {
            if let Some(Some(new)) = self.inserts.get_mut(slot) {
                from = new.chain.fade_in(from);
            }
        }
        if let Some(chain) = from {
            self.garbage.retire(Garbage::Chain(chain), counters);
        }
    }

    /// Remove the chain in `slot`. One whose node is in the graph fades
    /// out, and is retired once it has left ([`Self::collect_chains`]);
    /// any other is retired now.
    fn clear_chain(&mut self, slot: usize) {
        let counters = &self.links.counters;
        let state = self
            .inserts
            .get(slot)
            .and_then(Option::as_ref)
            .map(|i| (i.linked, i.chain.is_leaving()));
        match state {
            Some((true, false)) => {
                if let Some(Some(insert)) = self.inserts.get_mut(slot) {
                    if let Some(old) = insert.chain.fade_out() {
                        self.garbage.retire(Garbage::Chain(old), counters);
                    }
                }
            }
            Some((false, false)) => {
                if let Some(old) = self.inserts.get_mut(slot).and_then(Option::take) {
                    self.garbage.retire(Garbage::Chain(old.chain), counters);
                    self.relink_inserts();
                }
            }
            // Empty, or already leaving.
            Some((_, true)) | None => {}
        }
    }

    /// Retire what the chains are done with: the chains running chains
    /// have faded in over, and removed chains that have faded out. A
    /// chain whose node left the graph ends its fades first: nothing
    /// plays it.
    fn collect_chains(&mut self) {
        let counters = &self.links.counters;
        let mut left = false;
        for entry in &mut self.inserts {
            let Some(insert) = entry.as_mut() else {
                continue;
            };
            if !insert.linked {
                insert.chain.end_fade();
            }
            if let Some(old) = insert.chain.take_replaced() {
                self.garbage.retire(Garbage::Chain(old), counters);
            }
            if insert.chain.has_left() {
                if let Some(gone) = entry.take() {
                    self.garbage.retire(Garbage::Chain(gone.chain), counters);
                    left = true;
                }
            }
        }
        if left {
            self.relink_inserts();
        }
    }

    /// Install `graph`: take over the delay lines it keeps, start its new
    /// gains, publish it, retire the old one and point the taps and
    /// chains at their nodes.
    fn swap(&mut self, mut graph: Box<CompiledGraph>) {
        if let Some(running) = self.graph.as_deref_mut() {
            graph.adopt_lines(running);
        }
        graph.start_fresh(&mut self.current);
        graph.link_inserts(&mut self.inserts);
        let published = &self.links.graph;
        published
            .nodes
            .store(graph.nodes().len() as u64, Ordering::Relaxed);
        published
            .connections
            .store(graph.connections().len() as u64, Ordering::Relaxed);
        published
            .bytes
            .store(graph.bytes() as u64, Ordering::Relaxed);
        published
            .applied_pts
            .store(self.next_pts, Ordering::Relaxed);
        published
            .applied_generation
            .store(graph.generation(), Ordering::Release);
        bump(&published.swaps, 1);
        if let Some(old) = self.graph.replace(graph) {
            self.garbage
                .retire(Garbage::Graph(old), &self.links.counters);
        }
        self.resolve_taps();
    }

    /// Apply the commands waiting, up to [`COMMANDS_PER_BLOCK`]. At most
    /// one graph is swapped per block, so every graph renders at least
    /// one block (a removed connection gets its ramp out); a second swap
    /// waits for the next block, with the commands after it.
    fn apply_commands(&mut self) {
        let mut swapped = false;
        for _ in 0..COMMANDS_PER_BLOCK {
            if swapped && matches!(self.commands.peek(), Ok(Command::SwapGraph(_))) {
                return;
            }
            let Ok(command) = self.commands.pop() else {
                return;
            };
            let counters = &self.links.counters;
            bump(&counters.commands, 1);
            match command {
                Command::SetSource { slot, source } => {
                    if let Some(entry) = self.sources.get_mut(slot) {
                        if let Some(old) = entry.replace(source) {
                            self.garbage.retire(Garbage::Source(old), counters);
                        }
                    } else {
                        self.garbage.retire(Garbage::Source(source), counters);
                    }
                }
                Command::ClearSource { slot } => {
                    if let Some(old) = self.sources.get_mut(slot).and_then(Option::take) {
                        self.garbage.retire(Garbage::Source(old), counters);
                    }
                }
                Command::SetGain { slot, gain } => {
                    if let Some(Some(source)) = self.sources.get_mut(slot) {
                        source.set_gain(gain);
                    }
                }
                Command::SetSyncOffset { slot, offset } => {
                    if let Some(Some(source)) = self.sources.get_mut(slot) {
                        source.set_sync_offset(offset);
                    }
                }
                Command::SetTap { slot, tap } => {
                    let node = self.graph.as_ref().and_then(|g| g.tap_node(tap.tap()));
                    let entry = TapSlot { writer: tap, node };
                    if let Some(existing) = self.taps.get_mut(slot) {
                        if let Some(old) = existing.replace(entry) {
                            self.garbage.retire(Garbage::Tap(old.writer), counters);
                        }
                    } else {
                        self.garbage.retire(Garbage::Tap(entry.writer), counters);
                    }
                }
                Command::ClearTap { slot } => {
                    if let Some(old) = self.taps.get_mut(slot).and_then(Option::take) {
                        self.garbage.retire(Garbage::Tap(old.writer), counters);
                    }
                }
                Command::SwapGraph(graph) => {
                    self.swap(graph);
                    swapped = true;
                }
                Command::SetChain { slot, key, chain } => {
                    let Some(entry) = self.inserts.get_mut(slot) else {
                        self.garbage.retire(Garbage::Chain(chain), counters);
                        continue;
                    };
                    let old = entry.replace(Insert::new(key, chain));
                    let leaving = self.take_leaving(key, slot);
                    self.relink_inserts();
                    self.start_chain(slot, old, leaving);
                }
                Command::ClearChain { slot } => self.clear_chain(slot),
                Command::EditChain { slot, edit } => {
                    if let Some(Some(insert)) = self.inserts.get_mut(slot) {
                        insert.chain.edit(edit);
                    }
                }
            }
        }
    }
}
