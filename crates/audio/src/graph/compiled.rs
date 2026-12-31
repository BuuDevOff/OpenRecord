//! A compiled graph and its block render (ADR-0021).
//!
//! Built on the control thread by [`super::compile`]; rendered on the
//! mixer thread. [`CompiledGraph::render`] and everything it calls is
//! real-time code: no allocation, no lock, no logging, no blocking call.
//!
//! Every node owns two regions of one arena: its *pre-fader* signal (its
//! input layout) followed by its *post-fader* signal (its output
//! layout), each a run of [`BLOCK_FRAMES`] samples per channel. Nodes are
//! laid out in topological order, so every node a node reads from lies
//! entirely before it, and one `split_at_mut` separates what a node
//! reads from what it writes.
//!
//! A node may carry an effect chain (ADR-0071), run in place on its
//! pre-fader signal once its connections are summed: the fader, the
//! node's own processing, pre-fader sends and meters all see the
//! processed signal. Chains belong to the processor, not to the graph,
//! so they keep their state (reverb tails, delay lines) across graph
//! swaps; the graph only records which chain each node runs
//! ([`CompiledGraph::link_inserts`]).
//!
//! A node that a connection reads before its effects (ADR-0352) owns a
//! third region after the two, where its pre-fader signal is copied
//! before the chain runs on it. No other node has one: the tap costs one
//! copy per block where it is used, and nothing elsewhere.
//!
//! Latency compensation (ADR-0156, ADR-0200) runs as delay lines: a
//! connection with a delay reads its source through its own line, and an
//! output padded to line up with the others delivers a delayed copy of
//! its post-fader signal to the taps ([`CompiledGraph::post`]), while its
//! meter and the nodes it feeds read the signal as it is, so the padding
//! moves no other path. Lines are sized on the control thread; at a
//! swap the new graph takes over, without copying, the lines of the
//! connections and nodes it keeps with the same delay
//! ([`CompiledGraph::adopt_lines`]), so a kept path plays on without a
//! gap.
//!
//! A node keyed by a sidechain input hands that input's post-fader
//! signal, as one peak per frame, to the compressors of its chain
//! before the chain runs ([`EffectChain::set_sidechain`]).

use openrecord_application::ports::audio_engine::{NodeKey, SourceKey, TapId};

use crate::config::BLOCK_FRAMES;
use crate::effects::chain::EffectChain;
use crate::effects::{AudioBlockMut, Effect};
use crate::meters::MeterBank;
use crate::rt::params::ParamBank;
use crate::rt::ramp::{mix_ramp, ramp_at, scale_ramp};
use crate::rt::source::SourceRuntime;

/// Most channels of a node layout (7.1).
pub const MAX_CHANNELS: usize = 8;

/// Source slot of an input node whose input has no device stream.
pub const NO_SOURCE: usize = usize::MAX;

/// Insert slot of a node without an effect chain.
pub const NO_INSERT: u32 = u32::MAX;

/// An effect chain on the node `key`, owned by the processor.
#[derive(Debug)]
pub struct Insert {
    /// The node it runs on.
    pub key: NodeKey,
    /// The chain, prepared on the control thread.
    pub chain: Box<EffectChain>,
    /// Whether the running graph has the node. A chain whose node comes
    /// back is reset first, so it does not play what it held when the
    /// node left.
    pub linked: bool,
}

impl Insert {
    /// A chain for node `key`, not linked yet.
    #[must_use]
    pub fn new(key: NodeKey, chain: Box<EffectChain>) -> Self {
        Self {
            key,
            chain,
            linked: false,
        }
    }
}

/// What a node does after summing its connections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeOp {
    /// Takes the stereo output of the source in `slot`, if that source is
    /// `key`, then applies the fader.
    Input {
        /// Source slot of the processor, or [`NO_SOURCE`].
        slot: usize,
        /// The source the slot must hold.
        key: SourceKey,
    },
    /// Applies the fader (buses, tracks, destination mixes, gain stages).
    Fader,
    /// Applies the fader and a stereo balance ramped through slot `aux`.
    Balance {
        /// Parameter slot of the balance (`-1.0..=1.0`).
        aux: u32,
    },
    /// Applies the fader through a channel matrix.
    Map {
        /// Range of [`CompiledGraph::routes`].
        routes: (u32, u32),
    },
    /// Applies the fader, then a gate ramped through slot `aux` (1 open,
    /// 0 closed): a conditional routing node.
    Conditional {
        /// Parameter slot of the gate.
        aux: u32,
    },
}

/// The signal a sidechain input gives the node it keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SidechainRt {
    /// Arena offset of the sidechain input's post-fader signal, before
    /// the keyed node.
    pub source: u32,
    /// Channels of that signal.
    pub channels: u8,
}

/// Longest delay line of one connection or one output, in samples: one
/// second, the planner's limit (ADR-0156).
pub const MAX_DELAY_FRAMES: usize = crate::config::SAMPLE_RATE as usize;

/// Most samples of delay line one graph may hold, all channels counted
/// (16 MiB of `f32`).
pub const MAX_LINE_SAMPLES: usize = 1 << 22;

/// Line index of a connection or node that adopts no line.
pub const NO_LINE: u32 = u32::MAX;

/// One node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeRt {
    /// Stable key.
    pub key: NodeKey,
    /// What it does.
    pub op: NodeOp,
    /// Channels of the pre-fader signal.
    pub in_channels: u8,
    /// Channels of the post-fader signal.
    pub out_channels: u8,
    /// Arena offset of the pre-fader signal.
    pub pre: u32,
    /// Arena offset of the post-fader signal.
    pub post: u32,
    /// Arena offset of the copy of the pre-fader signal taken before the
    /// effects, with the same channels; `None` when no connection reads
    /// it.
    pub dry: Option<u32>,
    /// Parameter slot of the fader.
    pub fader: u32,
    /// Parameter slot of the pan of a stereo input, bus or track, applied
    /// after the fader with the balance law; centred, it changes nothing.
    pub pan: Option<u32>,
    /// Meter slot, if the node is metered.
    pub meter: Option<u32>,
    /// Range of [`CompiledGraph::connections`] feeding this node.
    pub connections: (u32, u32),
    /// Whether this is the Master bus.
    pub master: bool,
    /// Samples the post-fader signal is delayed by, to line up with the
    /// other outputs (0: none).
    pub delay: u32,
    /// The sidechain input keying the node's compressors, if any.
    pub sidechain: Option<SidechainRt>,
}

impl NodeRt {
    /// Arena offset of the first sample after the node's signals.
    #[must_use]
    pub fn end(&self) -> usize {
        let (last, channels) = match self.dry {
            Some(dry) => (dry, self.in_channels),
            None => (self.post, self.out_channels),
        };
        last as usize + usize::from(channels) * B
    }
}

/// One connection, stored with the node it feeds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnRt {
    /// Arena offset of the signal read (before the effects, pre- or
    /// post-fader of a node earlier in the order).
    pub source: u32,
    /// Channels of that signal.
    pub source_channels: u8,
    /// Parameter slot of the gain.
    pub slot: u32,
    /// Range of [`CompiledGraph::routes`].
    pub routes: (u32, u32),
    /// A removed connection ramping out: its target is 0.
    pub ghost: bool,
    /// Samples the signal read is delayed by (0: none).
    pub delay: u32,
}

/// A planar delay line of `channels` channels: each a ring of
/// `delay + BLOCK_FRAMES` samples, so the oldest sample a block reads is
/// never overwritten by that block.
#[derive(Debug)]
pub struct DelayLine {
    data: Box<[f32]>,
    channels: usize,
    delay: usize,
    size: usize,
    pos: usize,
}

impl DelayLine {
    /// A silent line of `delay` samples per channel. Control thread.
    #[must_use]
    pub fn new(channels: usize, delay: usize) -> Self {
        let size = delay + B;
        Self {
            data: vec![0.0; channels * size].into_boxed_slice(),
            channels,
            delay,
            size,
            pos: 0,
        }
    }

    /// Delay in samples.
    #[must_use]
    pub fn delay(&self) -> usize {
        self.delay
    }

    /// Channels.
    #[must_use]
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Bytes of its ring.
    #[must_use]
    pub fn bytes(&self) -> usize {
        std::mem::size_of_val(&*self.data)
    }

    /// Write block `input` of channel `c` and read that channel `delay`
    /// samples late into `out`. Call it once per channel per block, then
    /// [`advance`](Self::advance). Real time.
    pub fn process_channel(&mut self, c: usize, input: &[f32; B], out: &mut [f32; B]) {
        let ring = &mut self.data[c * self.size..(c + 1) * self.size];
        copy_into_ring(ring, self.pos, input);
        let start = (self.pos + self.size - self.delay) % self.size;
        copy_from_ring(ring, start, out);
    }

    /// Move on by one block, once every channel went through.
    pub fn advance(&mut self) {
        self.pos = (self.pos + B) % self.size;
    }
}

fn copy_into_ring(ring: &mut [f32], at: usize, input: &[f32]) {
    let first = (ring.len() - at).min(input.len());
    ring[at..at + first].copy_from_slice(&input[..first]);
    ring[..input.len() - first].copy_from_slice(&input[first..]);
}

fn copy_from_ring(ring: &[f32], at: usize, out: &mut [f32]) {
    let first = (ring.len() - at).min(out.len());
    out[..first].copy_from_slice(&ring[at..at + first]);
    let rest = out.len() - first;
    out[first..].copy_from_slice(&ring[..rest]);
}

/// Which lines of the graph before a new graph the new one takes over:
/// for each connection and each node, the index of the same one in the
/// previous graph, or [`NO_LINE`].
#[derive(Debug, Clone, Default)]
pub struct Adoption {
    /// Generation of the graph the lines come from.
    pub from_generation: u64,
    /// Per connection of the new graph.
    pub connections: Vec<u32>,
    /// Per node of the new graph.
    pub nodes: Vec<u32>,
}

/// One coefficient of a channel matrix.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RouteRt {
    /// Output channel.
    pub output: u8,
    /// Input channel.
    pub input: u8,
    /// Gain.
    pub gain: f32,
}

/// A graph ready to render.
#[derive(Debug)]
pub struct CompiledGraph {
    generation: u64,
    nodes: Box<[NodeRt]>,
    connections: Box<[ConnRt]>,
    routes: Box<[RouteRt]>,
    fresh: Box<[(u32, f32)]>,
    arena: Box<[f32]>,
    master: Option<usize>,
    /// Insert slot run by each node, or [`NO_INSERT`].
    inserts: Box<[u32]>,
    /// The delay line of each connection with a delay.
    connection_lines: Box<[Option<DelayLine>]>,
    /// The delay line of each node whose output is padded.
    node_lines: Box<[Option<DelayLine>]>,
    /// The padded copy of each such node's post-fader signal, at the
    /// offset `padded_at` gives ([`NO_LINE`] for a node without one).
    padded: Box<[f32]>,
    padded_at: Box<[u32]>,
    adoption: Adoption,
}

const B: usize = BLOCK_FRAMES;

fn range(r: (u32, u32)) -> std::ops::Range<usize> {
    r.0 as usize..r.1 as usize
}

/// Run the chain in insert slot `link`, if any, on a node's pre-fader
/// signal.
fn run_insert(inserts: &mut [Option<Insert>], link: u32, pre: &mut [f32], channels: u8) {
    if link == NO_INSERT {
        return;
    }
    if let Some(Some(insert)) = inserts.get_mut(link as usize) {
        if let Some(mut block) = AudioBlockMut::new(pre, usize::from(channels)) {
            insert.chain.process(&mut block);
        }
    }
}

/// Peak of each frame of `signal` (`channels` planar channels) into
/// `peaks`. Real time.
fn frame_peaks(signal: &[f32], channels: usize, peaks: &mut [f32; B]) {
    peaks.fill(0.0);
    for channel in signal.as_chunks::<B>().0.iter().take(channels) {
        for (peak, sample) in peaks.iter_mut().zip(channel) {
            *peak = peak.max(sample.abs());
        }
    }
}

/// Delay every channel of `signal` through `line` into `out`. Real time.
fn delay_into(line: &mut DelayLine, signal: &[f32], out: &mut [f32]) {
    let channels = signal.as_chunks::<B>().0.iter();
    for (c, (channel, out)) in channels.zip(out.as_chunks_mut::<B>().0).enumerate() {
        if c >= line.channels() {
            break;
        }
        line.process_channel(c, channel, out);
    }
    line.advance();
}

/// Exchange each line of `mine` with the line of `theirs` that `from`
/// names, when both exist with the same delay and channels. Real time.
fn exchange(mine: &mut [Option<DelayLine>], theirs: &mut [Option<DelayLine>], from: &[u32]) {
    for (line, &from) in mine.iter_mut().zip(from) {
        let (Some(new), Some(Some(old))) = (line.as_ref(), theirs.get(from as usize)) else {
            continue;
        };
        if new.delay == old.delay && new.channels == old.channels {
            std::mem::swap(line, &mut theirs[from as usize]);
        }
    }
}

/// Clear `pre`, then copy into it the output of the source an input
/// node reads, if that source is in its slot. Real time.
fn take_source(pre: &mut [f32], op: NodeOp, sources: &[Option<Box<SourceRuntime>>]) {
    pre.fill(0.0);
    let NodeOp::Input { slot, key } = op else {
        return;
    };
    if let Some(Some(source)) = sources.get(slot) {
        if source.key() == key {
            for (out, channel) in pre.as_chunks_mut::<B>().0.iter_mut().zip(source.output()) {
                out.copy_from_slice(&channel[..B]);
            }
        }
    }
}

/// Hand the chain in insert slot `link`, if any, the peaks of its
/// node's sidechain input (in `before`), or no key. Real time.
fn key_insert(
    inserts: &mut [Option<Insert>],
    link: u32,
    sidechain: Option<SidechainRt>,
    before: &[f32],
) {
    let Some(Some(insert)) = inserts.get_mut(link as usize) else {
        return;
    };
    match sidechain {
        Some(key) => {
            let start = key.source as usize;
            let channels = usize::from(key.channels);
            let mut peaks = [0.0_f32; B];
            frame_peaks(&before[start..start + channels * B], channels, &mut peaks);
            insert.chain.set_sidechain(Some(&peaks));
        }
        None => insert.chain.set_sidechain(None),
    }
}

/// Mix `source` into `pre` through `routes` with a gain ramping from
/// `g0` to `g1`, through `line` when the connection is delayed. Real
/// time.
fn mix_connection(
    pre: &mut [f32],
    source: &[f32],
    routes: &[RouteRt],
    line: Option<&mut DelayLine>,
    g0: f32,
    g1: f32,
) {
    #[allow(clippy::float_cmp)]
    let silent = g0 == 0.0 && g1 == 0.0;
    if let Some(line) = line {
        // The line hears every block, silent or not, so a connection
        // unmuted later plays what was sent then.
        let mut delayed = [0.0_f32; B];
        for (c, channel) in source.as_chunks::<B>().0.iter().enumerate() {
            line.process_channel(c, channel, &mut delayed);
            if silent {
                continue;
            }
            for route in routes.iter().filter(|r| usize::from(r.input) == c) {
                let output = usize::from(route.output) * B;
                mix_ramp(
                    &mut pre[output..output + B],
                    &delayed,
                    g0 * route.gain,
                    g1 * route.gain,
                );
            }
        }
        line.advance();
        return;
    }
    if silent {
        return;
    }
    for route in routes {
        let input = usize::from(route.input) * B;
        let output = usize::from(route.output) * B;
        mix_ramp(
            &mut pre[output..output + B],
            &source[input..input + B],
            g0 * route.gain,
            g1 * route.gain,
        );
    }
}

/// `post` = `pre` times the fader ramp `fader`, then the gate ramp
/// `gate` (1 open, 0 closed). Real time.
fn gate_ramp(post: &mut [f32], pre: &[f32], fader: (f32, f32), gate: (f32, f32)) {
    let (a0, a1) = gate;
    for (out, input) in post
        .as_chunks_mut::<B>()
        .0
        .iter_mut()
        .zip(pre.as_chunks::<B>().0)
    {
        scale_ramp(out, input, fader.0, fader.1);
        // Open on both ends: the fader's signal as it is.
        #[allow(clippy::float_cmp)]
        if a0 != 1.0 || a1 != 1.0 {
            for (n, sample) in out.iter_mut().enumerate() {
                *sample *= ramp_at(a0, a1, n, B);
            }
        }
    }
}

/// Pan a stereo node's post-fader signal by the value of parameter slot
/// `pan`, ramped over the block from where the last block left it. Real
/// time: no allocation, lock or blocking call.
fn apply_pan(post: &mut [f32], pan: u32, params: &ParamBank, current: &mut [f32]) {
    let p0 = current.get(pan as usize).copied().unwrap_or(0.0);
    let p1 = params.get(pan);
    if let Some(c) = current.get_mut(pan as usize) {
        *c = p1;
    }
    // Centred is unity on both sides: the signal is left exactly as the
    // fader made it.
    #[allow(clippy::float_cmp)]
    if (p0 != 0.0 || p1 != 0.0) && post.len() >= 2 * B {
        let (left, right) = post.split_at_mut(B);
        for n in 0..B {
            let pan = ramp_at(p0, p1, n, B);
            left[n] *= 1.0 - pan.max(0.0);
            right[n] *= 1.0 + pan.min(0.0);
        }
    }
}

impl CompiledGraph {
    /// Assemble a graph. `fresh` lists parameter slots that are new in
    /// this graph and the value their ramp starts from.
    #[must_use]
    pub fn new(
        generation: u64,
        nodes: Vec<NodeRt>,
        connections: Vec<ConnRt>,
        routes: Vec<RouteRt>,
        fresh: Vec<(u32, f32)>,
        arena_len: usize,
    ) -> Self {
        let master = nodes.iter().position(|n| n.master);
        let inserts = vec![NO_INSERT; nodes.len()].into_boxed_slice();
        let connection_lines = connections
            .iter()
            .map(|c| {
                (c.delay > 0)
                    .then(|| DelayLine::new(usize::from(c.source_channels), c.delay as usize))
            })
            .collect();
        let node_lines = nodes
            .iter()
            .map(|n| {
                (n.delay > 0).then(|| DelayLine::new(usize::from(n.out_channels), n.delay as usize))
            })
            .collect();
        let mut padded_len = 0_usize;
        let padded_at = nodes
            .iter()
            .map(|n| {
                if n.delay == 0 {
                    return NO_LINE;
                }
                let at = u32::try_from(padded_len).unwrap_or(NO_LINE);
                padded_len += usize::from(n.out_channels) * B;
                at
            })
            .collect();
        Self {
            generation,
            nodes: nodes.into_boxed_slice(),
            connections: connections.into_boxed_slice(),
            routes: routes.into_boxed_slice(),
            fresh: fresh.into_boxed_slice(),
            arena: vec![0.0; arena_len].into_boxed_slice(),
            master,
            inserts,
            connection_lines,
            node_lines,
            padded: vec![0.0; padded_len].into_boxed_slice(),
            padded_at,
            adoption: Adoption::default(),
        }
    }

    /// Say which lines this graph takes over from the graph of
    /// generation `adoption.from_generation` when it replaces it.
    #[must_use]
    pub fn with_adoption(mut self, adoption: Adoption) -> Self {
        self.adoption = adoption;
        self
    }

    /// Take over the delay lines of `previous` named by this graph's
    /// adoption, when `previous` is the graph it was built to follow and
    /// a line has the same delay and channels: the two are exchanged, so
    /// `previous` leaves with this graph's silent lines. Mixer thread, at
    /// the swap; real time: no allocation, no copy.
    pub fn adopt_lines(&mut self, previous: &mut CompiledGraph) {
        if previous.generation != self.adoption.from_generation {
            return;
        }
        exchange(
            &mut self.connection_lines,
            &mut previous.connection_lines,
            &self.adoption.connections,
        );
        exchange(
            &mut self.node_lines,
            &mut previous.node_lines,
            &self.adoption.nodes,
        );
    }

    /// Samples of delay line of this graph, per channel, summed.
    #[must_use]
    pub fn delay_frames(&self) -> usize {
        self.connection_lines
            .iter()
            .chain(self.node_lines.iter())
            .flatten()
            .map(DelayLine::delay)
            .sum()
    }

    /// Point every node at the insert slot holding a chain for its key
    /// (mixer thread, at a swap or when a chain is set or cleared), and
    /// reset every chain whose node is back in the graph. Real time: no
    /// allocation.
    pub fn link_inserts(&mut self, inserts: &mut [Option<Insert>]) {
        for (node, link) in self.nodes.iter().zip(self.inserts.iter_mut()) {
            *link = inserts
                .iter()
                .position(|i| i.as_ref().is_some_and(|i| i.key == node.key))
                .map_or(NO_INSERT, |slot| u32::try_from(slot).unwrap_or(NO_INSERT));
        }
        for insert in inserts.iter_mut().flatten() {
            let linked = self.nodes.iter().any(|n| n.key == insert.key);
            if linked && !insert.linked {
                insert.chain.reset();
            }
            insert.linked = linked;
        }
    }

    /// The insert slot node `index` runs, if any.
    #[must_use]
    pub fn insert_of(&self, index: usize) -> Option<usize> {
        self.inserts
            .get(index)
            .filter(|&&slot| slot != NO_INSERT)
            .map(|&slot| slot as usize)
    }

    /// Generation (1 for the first graph of an engine).
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Nodes, in render order.
    #[must_use]
    pub fn nodes(&self) -> &[NodeRt] {
        &self.nodes
    }

    /// Connections, ghosts included.
    #[must_use]
    pub fn connections(&self) -> &[ConnRt] {
        &self.connections
    }

    /// Bytes allocated for this graph.
    #[must_use]
    pub fn bytes(&self) -> usize {
        std::mem::size_of_val(&*self.nodes)
            + std::mem::size_of_val(&*self.connections)
            + std::mem::size_of_val(&*self.routes)
            + std::mem::size_of_val(&*self.fresh)
            + std::mem::size_of_val(&*self.arena)
            + std::mem::size_of_val(&*self.inserts)
            + std::mem::size_of_val(&*self.padded)
            + std::mem::size_of_val(&*self.padded_at)
            + self
                .connection_lines
                .iter()
                .chain(self.node_lines.iter())
                .flatten()
                .map(DelayLine::bytes)
                .sum::<usize>()
    }

    /// Index of the node `key`. Linear; real-time safe.
    #[must_use]
    pub fn find(&self, key: NodeKey) -> Option<usize> {
        self.nodes.iter().position(|n| n.key == key)
    }

    /// Index of the node a tap reads.
    #[must_use]
    pub fn tap_node(&self, tap: TapId) -> Option<usize> {
        match tap {
            TapId::Master => self.master,
            TapId::Track(id) => self.find(NodeKey::Track(id)),
            TapId::Bus(id) => self.find(NodeKey::Bus(id)),
            TapId::Destination(id) => self.find(NodeKey::Destination(id)),
            TapId::Input(key) => self.find(NodeKey::Input(key)),
            _ => None,
        }
    }

    /// Index of the Master bus.
    #[must_use]
    pub fn master(&self) -> Option<usize> {
        self.master
    }

    /// What node `index` delivered in the last block: its post-fader
    /// signal, delayed by its padding when it is an output lined up with
    /// the others. Planar, [`BLOCK_FRAMES`] samples per channel.
    #[must_use]
    pub fn post(&self, index: usize) -> &[f32] {
        let node = &self.nodes[index];
        let len = usize::from(node.out_channels) * B;
        match self.padded_at.get(index) {
            Some(&at) if at != NO_LINE => &self.padded[at as usize..at as usize + len],
            _ => &self.arena[node.post as usize..node.post as usize + len],
        }
    }

    /// Pre-fader signal of node `index` in the last block.
    #[must_use]
    pub fn pre(&self, index: usize) -> &[f32] {
        let node = &self.nodes[index];
        let start = node.pre as usize;
        &self.arena[start..start + usize::from(node.in_channels) * B]
    }

    /// Set the starting value of every new parameter slot (mixer thread,
    /// at the swap).
    pub fn start_fresh(&self, current: &mut [f32]) {
        for &(slot, value) in &self.fresh {
            if let Some(c) = current.get_mut(slot as usize) {
                *c = value;
            }
        }
    }

    /// Render one block. Real time: no allocation, lock or blocking call.
    /// `current` holds, per parameter slot, the value reached at the end
    /// of the previous block; it is updated to this block's targets.
    /// `inserts` are the effect chains [`link_inserts`](Self::link_inserts)
    /// last linked.
    pub fn render(
        &mut self,
        sources: &[Option<Box<SourceRuntime>>],
        params: &ParamBank,
        current: &mut [f32],
        meters: &MeterBank,
        inserts: &mut [Option<Insert>],
    ) {
        let lines = self.node_lines.iter_mut().zip(self.padded_at.iter());
        for ((node, &link), (node_line, &at)) in
            self.nodes.iter().zip(self.inserts.iter()).zip(lines)
        {
            let (before, rest) = self.arena.split_at_mut(node.pre as usize);
            let in_len = usize::from(node.in_channels) * B;
            let out_len = usize::from(node.out_channels) * B;
            let (pre, rest) = rest.split_at_mut(in_len);
            let (post, rest) = rest.split_at_mut(out_len);

            take_source(pre, node.op, sources);
            let feeding = range(node.connections);
            let feeding_lines = self.connection_lines[feeding.clone()].iter_mut();
            for (connection, line) in self.connections[feeding].iter().zip(feeding_lines) {
                let slot = connection.slot as usize;
                let g0 = current.get(slot).copied().unwrap_or(0.0);
                let g1 = if connection.ghost {
                    0.0
                } else {
                    params.get(connection.slot)
                };
                if let Some(c) = current.get_mut(slot) {
                    *c = g1;
                }
                let start = connection.source as usize;
                let source = &before[start..start + usize::from(connection.source_channels) * B];
                let routes = &self.routes[range(connection.routes)];
                mix_connection(pre, source, routes, line.as_mut(), g0, g1);
            }

            if node.dry.is_some() {
                rest[..in_len].copy_from_slice(pre);
            }
            key_insert(inserts, link, node.sidechain, before);
            run_insert(inserts, link, pre, node.in_channels);

            let fader = node.fader as usize;
            let f0 = current.get(fader).copied().unwrap_or(0.0);
            let f1 = params.get(node.fader);
            if let Some(c) = current.get_mut(fader) {
                *c = f1;
            }
            match node.op {
                NodeOp::Input { .. } | NodeOp::Fader => {
                    for (out, input) in post
                        .as_chunks_mut::<B>()
                        .0
                        .iter_mut()
                        .zip(pre.as_chunks::<B>().0)
                    {
                        scale_ramp(out, input, f0, f1);
                    }
                    if let Some(pan) = node.pan {
                        apply_pan(post, pan, params, current);
                    }
                }
                NodeOp::Balance { aux } => {
                    let b0 = current.get(aux as usize).copied().unwrap_or(0.0);
                    let b1 = params.get(aux);
                    if let Some(c) = current.get_mut(aux as usize) {
                        *c = b1;
                    }
                    let (left_out, right_out) = post.split_at_mut(B);
                    let (left_in, right_in) = pre.split_at(B);
                    for n in 0..B {
                        let gain = ramp_at(f0, f1, n, B);
                        let balance = ramp_at(b0, b1, n, B);
                        left_out[n] = left_in[n] * gain * (1.0 - balance.max(0.0));
                        right_out[n] = right_in[n] * gain * (1.0 + balance.min(0.0));
                    }
                }
                NodeOp::Map { routes } => {
                    post.fill(0.0);
                    for route in &self.routes[range(routes)] {
                        let input = usize::from(route.input) * B;
                        let output = usize::from(route.output) * B;
                        mix_ramp(
                            &mut post[output..output + B],
                            &pre[input..input + B],
                            f0 * route.gain,
                            f1 * route.gain,
                        );
                    }
                }
                NodeOp::Conditional { aux } => {
                    let a0 = current.get(aux as usize).copied().unwrap_or(0.0);
                    let a1 = params.get(aux);
                    if let Some(c) = current.get_mut(aux as usize) {
                        *c = a1;
                    }
                    gate_ramp(post, pre, (f0, f1), (a0, a1));
                }
            }
            if let Some(meter) = node.meter {
                meters.write(meter as usize, post, usize::from(node.out_channels), B);
            }
            if let Some(line) = node_line {
                let at = at as usize;
                delay_into(line, post, &mut self.padded[at..at + out_len]);
            }
        }
    }
}
