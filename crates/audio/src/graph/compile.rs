//! Compile a graph plan into a [`CompiledGraph`] (control thread,
//! ADR-0021).
//!
//! The compiler remembers the previous graph to decide, for every node
//! and connection, whether it is *the same* one:
//!
//! - a node is the same if its key, its operation kind and its channel
//!   counts are; it keeps its fader slot, and its balance or pan slot;
//! - a connection is the same if its two nodes, its tap point, its
//!   channel counts and its channel routes are; it keeps its gain slot.
//!
//! New slots start at their target for nodes and at 0 for connections
//! (they ramp in). A connection that disappears while both its nodes
//! remain with the same channel counts stays one more graph as a ghost
//! ramping to 0.
//!
//! When nothing but gains, mutes, balances and pans changed, no graph is
//! built: the targets are written to the [`ParamBank`] and the running
//! graph ramps to them at the next block.
//!
//! Slots (parameter and meter) are reused only once the mixer runs a
//! graph that no longer refers to them: a slot released by generation
//! `g` becomes free when the applied generation reaches `g`.
//!
//! The latency compensation delays ([`Delays`], planned by the control
//! thread from ADR-0156's planner) are part of a connection's identity:
//! a connection whose delay changes is a new connection, which ramps in
//! while the old one, with its own line, ramps out. A node's output
//! padding is not: its fader is kept, and its line is new.
//!
//! A conditional node's gate is a parameter slot whose target follows
//! the conditions the compiler is told ([`GraphCompiler::set_condition`]),
//! so a condition that changes moves gains, not the graph.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use openrecord_application::ports::audio_engine::{
    AudioEngineError, ConnectionPlan, GraphPlan, MeterTarget, NodeKey, NodeKind, NodePlan,
    RoutingCondition, SourceKey,
};
use openrecord_domain::audio_routing::{BusKind, TapPoint};

use super::check::Layout;
use super::compiled::{
    Adoption, CompiledGraph, ConnRt, NodeOp, NodeRt, RouteRt, SidechainRt, NO_LINE, NO_SOURCE,
};
use super::convert::{default_routes, Route};
use crate::config::BLOCK_FRAMES;
use crate::meters::MeterBank;
use crate::rt::params::ParamBank;

/// Free slots, and slots waiting for the mixer to drop the last graph
/// that used them.
#[derive(Debug)]
struct GatedSlots {
    free: Vec<u32>,
    pending: Vec<(u64, u32)>,
}

impl GatedSlots {
    fn new(capacity: usize) -> Self {
        Self {
            free: (0..u32::try_from(capacity).unwrap_or(u32::MAX))
                .rev()
                .collect(),
            pending: Vec::new(),
        }
    }

    fn reclaim(&mut self, applied: u64) {
        let mut i = 0;
        while i < self.pending.len() {
            if self.pending[i].0 <= applied {
                let (_, slot) = self.pending.swap_remove(i);
                self.free.push(slot);
            } else {
                i += 1;
            }
        }
    }

    fn alloc(&mut self) -> Option<u32> {
        self.free.pop()
    }

    fn release(&mut self, slot: u32, generation: u64) {
        self.pending.push((generation, slot));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum OpKind {
    Input,
    Fader,
    Balance,
    Map,
    Conditional,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct NodeIdent {
    key: NodeKey,
    op: OpKind,
    in_channels: u8,
    out_channels: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct NodeSlots {
    fader: u32,
    aux: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct ConnIdent {
    from: NodeKey,
    to: NodeKey,
    tap: TapPoint,
    from_channels: u8,
    to_channels: u8,
    /// `(output, input, gain bits)`.
    routes: Vec<(u8, u8, u32)>,
    /// Delay of its line, in samples.
    delay: u32,
}

/// The latency compensation of a graph, in samples at 48 kHz.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Delays {
    /// The delay of each connection, by its two nodes and its tap point;
    /// absent is 0.
    pub connections: HashMap<(NodeKey, NodeKey, TapPoint), usize>,
    /// The padding of each output lined up with the others; absent is 0.
    pub outputs: HashMap<NodeKey, usize>,
}

impl Delays {
    fn connection(&self, connection: &ConnectionPlan) -> u32 {
        let key = (connection.from, connection.to, connection.tap);
        frames_u32(self.connections.get(&key).copied().unwrap_or(0))
    }

    fn output(&self, key: NodeKey) -> u32 {
        frames_u32(self.outputs.get(&key).copied().unwrap_or(0))
    }
}

fn frames_u32(frames: usize) -> u32 {
    u32::try_from(frames).unwrap_or(u32::MAX)
}

/// The gate target of a conditional node while `conditions` hold.
fn gate(conditions: [bool; 2], condition: RoutingCondition, pass_when: bool) -> f32 {
    if conditions[condition.index()] == pass_when {
        1.0
    } else {
        0.0
    }
}

/// Nodes, connections and routes of a graph, as compared between two
/// plans.
type Structure = (Vec<NodeRt>, Vec<ConnRt>, Vec<RouteRt>);

/// What a plan compiled to.
#[derive(Debug)]
pub enum Compiled {
    /// Only targets changed; they are already written.
    Parameters,
    /// A new graph to swap in.
    Graph(Box<CompiledGraph>),
    /// A new graph that drops (or replaces) nodes feeding nodes it
    /// keeps: `fade` first, for one block, then `graph`.
    Faded {
        /// The running graph again, with every connection out of a
        /// dropped node into a kept one ramping to 0.
        fade: Box<CompiledGraph>,
        /// The new graph.
        graph: Box<CompiledGraph>,
    },
}

fn op_of(op: NodeOp) -> OpKind {
    match op {
        NodeOp::Input { .. } => OpKind::Input,
        NodeOp::Fader => OpKind::Fader,
        NodeOp::Balance { .. } => OpKind::Balance,
        NodeOp::Map { .. } => OpKind::Map,
        NodeOp::Conditional { .. } => OpKind::Conditional,
    }
}

/// Everything the previous graph held.
#[derive(Debug, Default)]
struct Previous {
    nodes: HashMap<NodeIdent, NodeSlots>,
    connections: HashMap<ConnIdent, u32>,
    ghosts: HashMap<ConnIdent, u32>,
    meters: HashMap<(MeterTarget, u8), u32>,
    structure: Option<Structure>,
    /// Index of each connection of the structure, ghosts included.
    connection_index: HashMap<ConnIdent, u32>,
    /// Index of each node of the structure with a padded output, by key,
    /// padding and channels.
    line_index: HashMap<(NodeKey, u32, u8), u32>,
    /// Gate slot, condition and passing value of each conditional node.
    conditionals: Vec<(u32, RoutingCondition, bool)>,
    /// Generation of the graph built from the structure.
    generation: u64,
}

/// The graph compiler of one engine.
#[derive(Debug)]
pub struct GraphCompiler {
    params: Arc<ParamBank>,
    meters: Arc<MeterBank>,
    param_slots: GatedSlots,
    meter_slots: GatedSlots,
    generation: u64,
    previous: Previous,
    parameter_updates: u64,
    conditions: [bool; 2],
}

fn channels(layout: openrecord_media_core::ChannelLayout) -> u8 {
    layout.channel_count()
}

fn op_kind(kind: &NodeKind) -> OpKind {
    match kind {
        NodeKind::Input => OpKind::Input,
        NodeKind::Balance(_) => OpKind::Balance,
        NodeKind::ChannelMap { .. } => OpKind::Map,
        NodeKind::Conditional { .. } => OpKind::Conditional,
        _ => OpKind::Fader,
    }
}

/// What the meter of `node` measures. Every node is metered, processors
/// included, so that every link of the patchbay can show its activity.
fn meter_target(node: &NodePlan) -> MeterTarget {
    match (node.key, &node.kind) {
        (NodeKey::Input(key), _) => MeterTarget::Source(key),
        (NodeKey::Bus(_), NodeKind::Bus(BusKind::Master)) => MeterTarget::Master,
        (NodeKey::Bus(id), _) => MeterTarget::Bus(id),
        (NodeKey::Track(id), _) => MeterTarget::Track(id),
        (NodeKey::Destination(id), _) => MeterTarget::Destination(id),
        (NodeKey::Processor(id), _) => MeterTarget::Processor(id),
    }
}

fn target(gain: f32, muted: bool) -> f32 {
    if muted {
        0.0
    } else {
        gain
    }
}

fn routes_of(connection: &ConnectionPlan, from: u8, to: u8) -> Vec<(u8, u8, u32)> {
    let routes: Vec<Route> = match &connection.map {
        Some(map) => map.iter().map(|r| (r.to, r.from, r.gain)).collect(),
        None => default_routes(usize::from(from), usize::from(to)),
    };
    routes
        .into_iter()
        .map(|(output, input, gain)| (output, input, gain.to_bits()))
        .collect()
}

/// Work in progress of one compilation; dropped (and its slots given
/// back) if the compilation fails.
struct Build {
    nodes: HashMap<NodeIdent, NodeSlots>,
    connections: HashMap<ConnIdent, u32>,
    ghosts: HashMap<ConnIdent, u32>,
    meters: HashMap<(MeterTarget, u8), u32>,
    new_meters: Vec<(u32, MeterTarget, u8)>,
    fresh: Vec<(u32, f32)>,
    targets: Vec<(u32, f32)>,
    allocated: Vec<u32>,
    connection_index: HashMap<ConnIdent, u32>,
    line_index: HashMap<(NodeKey, u32, u8), u32>,
    conditionals: Vec<(u32, RoutingCondition, bool)>,
    /// For each connection and node of the new graph, the index of the
    /// same one in the previous structure, or [`NO_LINE`].
    adopt_connections: Vec<u32>,
    adopt_nodes: Vec<u32>,
}

impl GraphCompiler {
    /// A compiler writing to `params` and `meters`.
    #[must_use]
    pub fn new(params: Arc<ParamBank>, meters: Arc<MeterBank>) -> Self {
        Self {
            param_slots: GatedSlots::new(params.capacity()),
            meter_slots: GatedSlots::new(meters.capacity()),
            params,
            meters,
            generation: 0,
            previous: Previous::default(),
            parameter_updates: 0,
            conditions: [false; 2],
        }
    }

    /// Record whether `condition` holds, and move the gate of every
    /// conditional node of the last graph that follows it; the running
    /// graph ramps there at its next block. Control thread.
    pub fn set_condition(&mut self, condition: RoutingCondition, active: bool) {
        self.conditions[condition.index()] = active;
        for &(slot, follows, pass_when) in &self.previous.conditionals {
            if follows == condition {
                self.params
                    .set(slot, gate(self.conditions, follows, pass_when));
            }
        }
    }

    /// Whether `condition` holds, as last set.
    #[must_use]
    pub fn condition(&self, condition: RoutingCondition) -> bool {
        self.conditions[condition.index()]
    }

    /// Generation of the last graph built.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Plans applied without a new graph.
    #[must_use]
    pub fn parameter_updates(&self) -> u64 {
        self.parameter_updates
    }

    fn alloc(&mut self, build: &mut Build) -> Result<u32, AudioEngineError> {
        let slot = self.param_slots.alloc().ok_or_else(|| {
            AudioEngineError::InvalidPlan(
                "no free gain slot: the mixer has not applied the previous graphs yet".into(),
            )
        })?;
        build.allocated.push(slot);
        Ok(slot)
    }

    /// Compile `plan`, whose nodes in `order` are topologically sorted
    /// ([`GraphPlan::validate`]), with the latency compensation `delays`.
    /// `source_slot` gives the processor slot of a source key. `applied`
    /// is the generation the mixer runs.
    pub fn compile(
        &mut self,
        plan: &GraphPlan,
        order: &[usize],
        source_slot: &dyn Fn(SourceKey) -> Option<usize>,
        applied: u64,
        delays: &Delays,
    ) -> Result<Compiled, AudioEngineError> {
        self.param_slots.reclaim(applied);
        self.meter_slots.reclaim(applied);
        let mut build = Build {
            nodes: HashMap::new(),
            connections: HashMap::new(),
            ghosts: HashMap::new(),
            meters: HashMap::new(),
            new_meters: Vec::new(),
            fresh: Vec::new(),
            targets: Vec::new(),
            allocated: Vec::new(),
            connection_index: HashMap::new(),
            line_index: HashMap::new(),
            conditionals: Vec::new(),
            adopt_connections: Vec::new(),
            adopt_nodes: Vec::new(),
        };
        let order = self
            .order_with_ghosts(plan)
            .unwrap_or_else(|| order.to_vec());
        let checked = self
            .build(plan, &order, source_slot, delays, &mut build)
            .and_then(|structure| self.check(&structure).map(|()| structure));
        match checked {
            Ok(structure) => Ok(self.commit(build, structure)),
            Err(error) => {
                self.param_slots.free.extend(build.allocated);
                for (slot, _, _) in build.new_meters {
                    self.meter_slots.free.push(slot);
                }
                Err(error)
            }
        }
    }

    /// Refuse a structure the mixer could not render within its arena
    /// ([`check`](super::check)); it never reaches the mixer.
    fn check(&self, (nodes, connections, routes): &Structure) -> Result<(), AudioEngineError> {
        super::check::check(&Layout {
            nodes,
            connections,
            routes,
            arena_len: arena_len(nodes),
            params: self.params.capacity(),
            meters: self.meters.capacity(),
        })
        .map_err(|fault| AudioEngineError::InvalidPlan(format!("compiled graph refused: {fault}")))
    }

    /// A render order where, besides every connection of `plan`, each
    /// connection of the previous graph between two nodes that remain
    /// goes from an earlier to a later node, so it can ramp out as a
    /// ghost. `None` if those extra edges would make a loop (the plan
    /// alone has none): such a connection is then cut instead.
    fn order_with_ghosts(&self, plan: &GraphPlan) -> Option<Vec<usize>> {
        let index: HashMap<NodeKey, usize> = plan
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.key, i))
            .collect();
        let mut edges: BTreeSet<(usize, usize)> = BTreeSet::new();
        let plan_edges = plan.connections.iter().map(|c| (c.from, c.to));
        let ghost_edges = self.previous.connections.keys().map(|c| (c.from, c.to));
        let edges_out = plan_edges.chain(plan.sidechain_edges()).chain(ghost_edges);
        for (from, to) in edges_out {
            if let (Some(&from), Some(&to)) = (index.get(&from), index.get(&to)) {
                edges.insert((from, to));
            }
        }
        let mut indegree = vec![0_usize; plan.nodes.len()];
        let mut outgoing = vec![Vec::new(); plan.nodes.len()];
        for &(from, to) in &edges {
            indegree[to] += 1;
            outgoing[from].push(to);
        }
        let mut ready: BTreeSet<usize> = (0..plan.nodes.len())
            .filter(|&n| indegree[n] == 0)
            .collect();
        let mut order = Vec::with_capacity(plan.nodes.len());
        while let Some(node) = ready.pop_first() {
            order.push(node);
            for &next in &outgoing[node] {
                indegree[next] -= 1;
                if indegree[next] == 0 {
                    ready.insert(next);
                }
            }
        }
        (order.len() == plan.nodes.len()).then_some(order)
    }

    #[allow(clippy::too_many_lines)]
    fn build(
        &mut self,
        plan: &GraphPlan,
        order: &[usize],
        source_slot: &dyn Fn(SourceKey) -> Option<usize>,
        delays: &Delays,
        build: &mut Build,
    ) -> Result<Structure, AudioEngineError> {
        let mut incoming: HashMap<NodeKey, Vec<&ConnectionPlan>> = HashMap::new();
        for connection in &plan.connections {
            incoming.entry(connection.to).or_default().push(connection);
        }
        let keyed_by: HashMap<NodeKey, NodeKey> = plan
            .sidechain_edges()
            .map(|(sidechain, target)| (target, sidechain))
            .collect();
        // The nodes a connection reads before their effects, those that
        // may still ramp out included.
        let ghosts = self.previous.connections.keys().map(|c| (c.from, c.tap));
        let read_dry: HashSet<NodeKey> = plan
            .connections
            .iter()
            .map(|c| (c.from, c.tap))
            .chain(ghosts)
            .filter(|(_, tap)| *tap == TapPoint::PreEffects)
            .map(|(from, _)| from)
            .collect();
        let mut position: HashMap<NodeKey, usize> = HashMap::with_capacity(order.len());
        let mut nodes: Vec<NodeRt> = Vec::with_capacity(order.len());
        let mut connections: Vec<ConnRt> = Vec::new();
        let mut routes: Vec<RouteRt> = Vec::new();
        let mut offset = 0_usize;

        for &index in order {
            let node = &plan.nodes[index];
            let own = NodeIdent {
                key: node.key,
                op: op_kind(&node.kind),
                in_channels: channels(node.layout),
                out_channels: channels(node.output_layout()),
            };
            let fader_target = target(node.gain, node.muted);
            let slots = if let Some(slots) = self.previous.nodes.get(&own) {
                *slots
            } else {
                let fader = self.alloc(build)?;
                build.fresh.push((fader, fader_target));
                // A balance node's balance, or a stereo strip's pan.
                let aux = match node.kind {
                    NodeKind::Balance(balance) => Some(balance),
                    NodeKind::Conditional {
                        condition,
                        pass_when,
                    } => Some(gate(self.conditions, condition, pass_when)),
                    _ if node.pannable() => Some(node.pan),
                    _ => None,
                };
                let aux = match aux {
                    Some(value) => {
                        let aux = self.alloc(build)?;
                        build.fresh.push((aux, value));
                        Some(aux)
                    }
                    None => None,
                };
                NodeSlots { fader, aux }
            };
            build.nodes.insert(own, slots);
            build.targets.push((slots.fader, fader_target));
            let pan_slot = match slots.aux {
                Some(aux) if node.pannable() => {
                    build.targets.push((aux, node.pan));
                    Some(aux)
                }
                _ => None,
            };

            let meter = {
                let target = meter_target(node);
                let key = (target, own.out_channels);
                let slot = if let Some(&slot) = self.previous.meters.get(&key) {
                    slot
                } else {
                    let slot = self.meter_slots.alloc().ok_or_else(|| {
                        AudioEngineError::InvalidPlan("no free meter slot".into())
                    })?;
                    build.new_meters.push((slot, target, own.out_channels));
                    slot
                };
                build.meters.insert(key, slot);
                Some(slot)
            };

            let op = match &node.kind {
                NodeKind::Input => {
                    let key = match node.key {
                        NodeKey::Input(key) => key,
                        _ => SourceKey(u64::MAX),
                    };
                    NodeOp::Input {
                        slot: source_slot(key).unwrap_or(NO_SOURCE),
                        key,
                    }
                }
                NodeKind::Balance(balance) => {
                    let aux = slots.aux.unwrap_or(u32::MAX);
                    build.targets.push((aux, *balance));
                    NodeOp::Balance { aux }
                }
                NodeKind::Conditional {
                    condition,
                    pass_when,
                } => {
                    let aux = slots.aux.unwrap_or(u32::MAX);
                    build
                        .targets
                        .push((aux, gate(self.conditions, *condition, *pass_when)));
                    build.conditionals.push((aux, *condition, *pass_when));
                    NodeOp::Conditional { aux }
                }
                NodeKind::ChannelMap { routes: map, .. } => {
                    let start = u32::try_from(routes.len()).unwrap_or(u32::MAX);
                    routes.extend(map.iter().map(|r| RouteRt {
                        output: r.to,
                        input: r.from,
                        gain: r.gain,
                    }));
                    let end = u32::try_from(routes.len()).unwrap_or(u32::MAX);
                    NodeOp::Map {
                        routes: (start, end),
                    }
                }
                _ => NodeOp::Fader,
            };

            let pre = offset;
            let post = pre + usize::from(own.in_channels) * BLOCK_FRAMES;
            offset = post + usize::from(own.out_channels) * BLOCK_FRAMES;
            let dry = if read_dry.contains(&node.key) {
                let dry = offset_u32(offset)?;
                offset += usize::from(own.in_channels) * BLOCK_FRAMES;
                Some(dry)
            } else {
                None
            };

            let first = connections.len();
            for connection in incoming.get(&node.key).into_iter().flatten() {
                let from = &nodes[position[&connection.from]];
                let (source, from_channels) = tapped(from, connection.tap)?;
                let ident = ConnIdent {
                    from: connection.from,
                    to: node.key,
                    tap: connection.tap,
                    from_channels,
                    to_channels: own.in_channels,
                    routes: routes_of(connection, from_channels, own.in_channels),
                    delay: delays.connection(connection),
                };
                let gain = target(connection.gain, connection.muted);
                let slot = if let Some(&slot) = self
                    .previous
                    .connections
                    .get(&ident)
                    .or_else(|| self.previous.ghosts.get(&ident))
                {
                    slot
                } else {
                    let slot = self.alloc(build)?;
                    build.fresh.push((slot, 0.0));
                    slot
                };
                build.targets.push((slot, gain));
                self.record_connection(build, &ident, connections.len());
                push_connection(&mut connections, &mut routes, &ident, source, slot, false);
                build.connections.insert(ident, slot);
            }
            // Ghosts: connections of the previous graph into this node
            // that are gone while their source node remains alike, in a
            // fixed order so renders are reproducible.
            let mut ghosts: Vec<(&ConnIdent, u32)> = self
                .previous
                .connections
                .iter()
                .filter(|(ident, _)| {
                    ident.to == node.key
                        && ident.to_channels == own.in_channels
                        && !build.connections.contains_key(*ident)
                })
                .map(|(ident, &slot)| (ident, slot))
                .collect();
            ghosts.sort_by_key(|(ident, _)| (ident.from, ident.tap));
            for (ident, slot) in ghosts {
                let Some(&from_index) = position.get(&ident.from) else {
                    continue;
                };
                let from = &nodes[from_index];
                let (source, from_channels) = tapped(from, ident.tap)?;
                if from_channels != ident.from_channels {
                    continue;
                }
                self.record_connection(build, ident, connections.len());
                push_connection(&mut connections, &mut routes, ident, source, slot, true);
                build.ghosts.insert(ident.clone(), slot);
            }
            let last = connections.len();

            let sidechain = match keyed_by.get(&node.key) {
                Some(key) => {
                    let from = position.get(key).map(|&i| &nodes[i]).ok_or_else(|| {
                        AudioEngineError::InvalidPlan(format!(
                            "sidechain input {key} is not rendered before {}",
                            node.key
                        ))
                    })?;
                    Some(SidechainRt {
                        source: from.post,
                        channels: from.out_channels,
                    })
                }
                None => None,
            };
            let delay = delays.output(node.key);
            let index = offset_u32(nodes.len())?;
            if delay > 0 {
                let line = (node.key, delay, own.out_channels);
                build.adopt_nodes.push(
                    self.previous
                        .line_index
                        .get(&line)
                        .copied()
                        .unwrap_or(NO_LINE),
                );
                build.line_index.insert(line, index);
            } else {
                build.adopt_nodes.push(NO_LINE);
            }
            position.insert(node.key, nodes.len());
            nodes.push(NodeRt {
                key: node.key,
                op,
                in_channels: own.in_channels,
                out_channels: own.out_channels,
                pre: offset_u32(pre)?,
                post: offset_u32(post)?,
                dry,
                fader: slots.fader,
                pan: pan_slot,
                meter,
                connections: (offset_u32(first)?, offset_u32(last)?),
                master: node.kind == NodeKind::Bus(BusKind::Master),
                delay,
                sidechain,
            });
        }
        Ok((nodes, connections, routes))
    }

    /// Note that connection `ident` is at `index` of the new structure,
    /// and which connection of the previous one hands it its line.
    fn record_connection(&self, build: &mut Build, ident: &ConnIdent, index: usize) {
        let index = u32::try_from(index).unwrap_or(NO_LINE);
        let from = if ident.delay > 0 {
            self.previous
                .connection_index
                .get(ident)
                .copied()
                .unwrap_or(NO_LINE)
        } else {
            NO_LINE
        };
        build.adopt_connections.push(from);
        build.connection_index.insert(ident.clone(), index);
    }

    fn commit(&mut self, mut build: Build, (nodes, connections, routes): Structure) -> Compiled {
        // Targets of kept slots move now: the running graph ramps to them
        // at its next block, before the new graph (if any) is swapped in.
        for &(slot, value) in &build.targets {
            self.params.set(slot, value);
        }
        let unchanged = build.fresh.is_empty()
            && build.ghosts.is_empty()
            && build.new_meters.is_empty()
            && self.previous.ghosts.is_empty()
            && self
                .previous
                .structure
                .as_ref()
                .is_some_and(|(n, c, r)| *n == nodes && *c == connections && *r == routes);
        // The gates follow the conditions from this plan on.
        self.previous.conditionals = std::mem::take(&mut build.conditionals);
        if unchanged {
            self.parameter_updates += 1;
            return Compiled::Parameters;
        }
        let fade = self.fade_graph(&build.nodes);
        // The graph the new one follows at the mixer: the fade, or the
        // running one.
        let follows = self.generation;
        self.generation += 1;
        let generation = self.generation;

        // Release what the new graph no longer refers to.
        let mut used: Vec<u32> = build
            .nodes
            .values()
            .flat_map(|s| std::iter::once(s.fader).chain(s.aux))
            .chain(build.connections.values().copied())
            .chain(build.ghosts.values().copied())
            .collect();
        used.sort_unstable();
        let previous: Vec<u32> = self
            .previous
            .nodes
            .values()
            .flat_map(|s| std::iter::once(s.fader).chain(s.aux))
            .chain(self.previous.connections.values().copied())
            .chain(self.previous.ghosts.values().copied())
            .collect();
        for slot in previous {
            if used.binary_search(&slot).is_err() {
                self.param_slots.release(slot, generation);
            }
        }
        let kept_meters: Vec<u32> = build.meters.values().copied().collect();
        for &slot in self.previous.meters.values() {
            if !kept_meters.contains(&slot) {
                self.meters.deactivate(slot as usize);
                self.meter_slots.release(slot, generation);
            }
        }
        for &(slot, target, channels) in &build.new_meters {
            self.meters
                .activate(slot as usize, target, usize::from(channels));
        }

        let graph = CompiledGraph::new(
            generation,
            nodes.clone(),
            connections.clone(),
            routes.clone(),
            std::mem::take(&mut build.fresh),
            arena_len(&nodes),
        )
        .with_adoption(Adoption {
            from_generation: follows,
            connections: build.adopt_connections,
            nodes: build.adopt_nodes,
        });
        self.previous = Previous {
            nodes: build.nodes,
            connections: build.connections,
            ghosts: build.ghosts,
            meters: build.meters,
            structure: Some((nodes, connections, routes)),
            connection_index: build.connection_index,
            line_index: build.line_index,
            conditionals: std::mem::take(&mut self.previous.conditionals),
            generation,
        };
        match fade {
            Some(fade) => Compiled::Faded {
                fade,
                graph: Box::new(graph),
            },
            None => Compiled::Graph(Box::new(graph)),
        }
    }

    /// The running graph once more, for one block before a new graph
    /// that drops nodes, or replaces them by nodes of another operation
    /// or channel count (ADR-0112): every connection out of such a node
    /// into a node the new graph keeps, and every connection into a
    /// replaced node, becomes a ghost ramping to 0, so what the dropped
    /// node sent, and what the replaced node held, fades out instead of
    /// stopping at the block boundary. Only a node fed by an input (or an input) can
    /// sound; `None` when no such connection exists. It uses the running
    /// graph's slots only, which the new graph releases.
    fn fade_graph(&mut self, kept: &HashMap<NodeIdent, NodeSlots>) -> Option<Box<CompiledGraph>> {
        let (nodes, connections, routes) = self.previous.structure.as_ref()?;
        let is_kept: Vec<bool> = nodes
            .iter()
            .map(|n| {
                kept.contains_key(&NodeIdent {
                    key: n.key,
                    op: op_of(n.op),
                    in_channels: n.in_channels,
                    out_channels: n.out_channels,
                })
            })
            .collect();
        // Which node a connection reads, by the offset of the signal.
        let mut reader: HashMap<u32, usize> = HashMap::with_capacity(2 * nodes.len());
        for (index, node) in nodes.iter().enumerate() {
            reader.insert(node.pre, index);
            reader.insert(node.post, index);
            reader.extend(node.dry.map(|dry| (dry, index)));
        }
        // Whether a node can carry sound: an input, or fed by one. A
        // path from no input is silent and needs no fade.
        let mut audible = vec![false; nodes.len()];
        for (index, node) in nodes.iter().enumerate() {
            audible[index] = matches!(node.op, NodeOp::Input { .. })
                || connections[node.connections.0 as usize..node.connections.1 as usize]
                    .iter()
                    .any(|c| !c.ghost && reader.get(&c.source).is_some_and(|&from| audible[from]));
        }
        // Keys of the new graph: a node not kept whose key is there is
        // replaced, and what reads it (taps, meters, the nodes it feeds)
        // reads the replacement next.
        let new_keys: HashSet<NodeKey> = kept.keys().map(|ident| ident.key).collect();
        let mut faded = connections.clone();
        let mut any = false;
        for (index, node) in nodes.iter().enumerate() {
            let replaced = !is_kept[index] && new_keys.contains(&node.key);
            if !is_kept[index] && !replaced {
                continue;
            }
            for connection in &mut faded[node.connections.0 as usize..node.connections.1 as usize] {
                let dropped = reader
                    .get(&connection.source)
                    .is_some_and(|&from| audible[from] && (replaced || !is_kept[from]));
                if dropped && !connection.ghost {
                    connection.ghost = true;
                    any = true;
                }
            }
        }
        if !any {
            return None;
        }
        // The same layout as the running graph: every line carries over.
        let adoption = Adoption {
            from_generation: self.previous.generation,
            connections: (0..faded.len())
                .map(|i| u32::try_from(i).unwrap_or(NO_LINE))
                .collect(),
            nodes: (0..nodes.len())
                .map(|i| u32::try_from(i).unwrap_or(NO_LINE))
                .collect(),
        };
        self.generation += 1;
        Some(Box::new(
            CompiledGraph::new(
                self.generation,
                nodes.clone(),
                faded,
                routes.clone(),
                Vec::new(),
                arena_len(nodes),
            )
            .with_adoption(adoption),
        ))
    }
}

/// Samples of the arena of a graph with `nodes`: up to the end of the
/// last node's signals.
fn arena_len(nodes: &[NodeRt]) -> usize {
    nodes.last().map_or(0, NodeRt::end)
}

/// Where what a connection reads at `tap` of `node` lies in the arena, and
/// its channels.
fn tapped(node: &NodeRt, tap: TapPoint) -> Result<(u32, u8), AudioEngineError> {
    match tap {
        TapPoint::PreEffects => node.dry.map(|dry| (dry, node.in_channels)).ok_or_else(|| {
            AudioEngineError::InvalidPlan(format!(
                "{} keeps no signal from before its effects",
                node.key
            ))
        }),
        TapPoint::PreFader => Ok((node.pre, node.in_channels)),
        TapPoint::PostFader => Ok((node.post, node.out_channels)),
    }
}

fn offset_u32(value: usize) -> Result<u32, AudioEngineError> {
    u32::try_from(value).map_err(|_| AudioEngineError::InvalidPlan("graph too large".into()))
}

fn push_connection(
    connections: &mut Vec<ConnRt>,
    routes: &mut Vec<RouteRt>,
    ident: &ConnIdent,
    source: u32,
    slot: u32,
    ghost: bool,
) {
    let start = u32::try_from(routes.len()).unwrap_or(u32::MAX);
    routes.extend(ident.routes.iter().map(|&(output, input, bits)| RouteRt {
        output,
        input,
        gain: f32::from_bits(bits),
    }));
    let end = u32::try_from(routes.len()).unwrap_or(u32::MAX);
    connections.push(ConnRt {
        source,
        source_channels: ident.from_channels,
        slot,
        routes: (start, end),
        ghost,
        delay: ident.delay,
    });
}
