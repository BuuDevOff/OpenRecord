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
}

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
}

/// One connection, stored with the node it feeds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnRt {
    /// Arena offset of the signal read (pre- or post-fader of a node
    /// earlier in the order).
    pub source: u32,
    /// Channels of that signal.
    pub source_channels: u8,
    /// Parameter slot of the gain.
    pub slot: u32,
    /// Range of [`CompiledGraph::routes`].
    pub routes: (u32, u32),
    /// A removed connection ramping out: its target is 0.
    pub ghost: bool,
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
        Self {
            generation,
            nodes: nodes.into_boxed_slice(),
            connections: connections.into_boxed_slice(),
            routes: routes.into_boxed_slice(),
            fresh: fresh.into_boxed_slice(),
            arena: vec![0.0; arena_len].into_boxed_slice(),
            master,
            inserts,
        }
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
            _ => None,
        }
    }

    /// Index of the Master bus.
    #[must_use]
    pub fn master(&self) -> Option<usize> {
        self.master
    }

    /// Post-fader signal of node `index` in the last block: planar,
    /// [`BLOCK_FRAMES`] samples per channel.
    #[must_use]
    pub fn post(&self, index: usize) -> &[f32] {
        let node = &self.nodes[index];
        let start = node.post as usize;
        &self.arena[start..start + usize::from(node.out_channels) * B]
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
        for (node, &link) in self.nodes.iter().zip(self.inserts.iter()) {
            let (before, rest) = self.arena.split_at_mut(node.pre as usize);
            let in_len = usize::from(node.in_channels) * B;
            let out_len = usize::from(node.out_channels) * B;
            let (pre, rest) = rest.split_at_mut(in_len);
            let post = &mut rest[..out_len];

            pre.fill(0.0);
            if let NodeOp::Input { slot, key } = node.op {
                if let Some(Some(source)) = sources.get(slot) {
                    if source.key() == key {
                        for (out, channel) in
                            pre.as_chunks_mut::<B>().0.iter_mut().zip(source.output())
                        {
                            out.copy_from_slice(&channel[..B]);
                        }
                    }
                }
            }
            for connection in &self.connections[range(node.connections)] {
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
                #[allow(clippy::float_cmp)]
                if g0 == 0.0 && g1 == 0.0 {
                    continue;
                }
                let start = connection.source as usize;
                let source = &before[start..start + usize::from(connection.source_channels) * B];
                for route in &self.routes[range(connection.routes)] {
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
            }
            if let Some(meter) = node.meter {
                meters.write(meter as usize, post, usize::from(node.out_channels), B);
            }
        }
    }
}
