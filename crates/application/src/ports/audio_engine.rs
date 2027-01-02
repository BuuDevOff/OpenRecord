//! Audio engine port (ADR-0019).
//!
//! The engine mixes device sources on a real-time mixer thread at a fixed
//! internal format: 48 kHz, `f32`, blocks of 480 frames (10 ms). Its
//! output blocks are stamped on the media clock (ADR-0007), so audio and
//! video share one timeline. Application services drive it with a
//! [`MixPlan`] and read its output through taps, which deliver
//! [`CapturedAudioFrame`](crate::ports::capture::CapturedAudioFrame)s on
//! a bounded channel, the input type of the existing audio encode loop.
//!
//! A plan is a set of device sources and a [`GraphPlan`]: input, bus,
//! track, destination and processing nodes joined by pre- or post-fader
//! connections (ADR-0021). Application services build it from a
//! validated routing document; a plan without a graph mixes every source
//! into a master bus that feeds track 1, as the first engine did. A plan
//! may also name the effect chains of its nodes ([`ChainPlan`],
//! ADR-0071).

use std::borrow::Cow;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use openrecord_domain::audio_routing::limits::{MAX_EFFECT_CHAINS, MAX_GAIN};
use openrecord_domain::audio_routing::{
    BusId, BusKind, ChannelRoute, EffectChain, ProcessorId, TapPoint,
};
use openrecord_domain::ids::{AudioTrackId, DestinationId};
use openrecord_media_core::ChannelLayout;
use thiserror::Error;

use crate::ports::audio::{
    AudioDeviceError, AudioEndpointId, AudioEndpointInfo, AudioFlow, AudioStreamMetrics,
    EndpointSelector, StreamFormat, StreamMode, StreamRequest,
};
use crate::ports::capture::AudioFrameReceiver;

pub mod files;
pub mod monitor_output;
pub mod node_kinds;
pub mod sound_problems;
pub mod sounds;

pub use files::{
    audio_file_endpoint, is_audio_file_endpoint, AudioFileSource, AUDIO_FILE_ENDPOINT_PREFIX,
};
pub use monitor_output::{MonitorOutputHandle, MonitorOutputMetrics, MonitorOutputRequest};
pub use node_kinds::RoutingCondition;
pub use sound_problems::{SoundProblem, SoundTrouble};
pub use sounds::{
    followed_sound_endpoint, AudioFileDecoder, DecodedAudio, FollowedSound, SoundCue, SoundTimeline,
};

/// Sample rate of every block the engine produces.
pub const ENGINE_SAMPLE_RATE: u32 = 48_000;

/// Frames per engine block (10 ms at 48 kHz).
pub const ENGINE_BLOCK_FRAMES: u32 = 480;

/// Most channels a meter reports.
pub const MAX_METER_CHANNELS: usize = 8;

/// Key of a source, stable across plans: a source whose key stays the
/// same keeps its stream open when a new plan is applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SourceKey(pub u64);

/// One device source of a [`MixPlan`].
#[derive(Debug, Clone, PartialEq)]
pub struct SourcePlan {
    /// Stable key.
    pub key: SourceKey,
    /// User-visible label ("Desktop Audio").
    pub label: String,
    /// Endpoint to read.
    pub endpoint: EndpointSelector,
    /// Loopback of a render endpoint or capture of an input endpoint.
    pub mode: StreamMode,
    /// Linear trim (1.0 = unity), ramped over one block. It is applied
    /// before the source's input node, so the node's pre-fader sends
    /// include it. Plans built from a routing document carry the input's
    /// trim here (ADR-0110).
    pub gain: f32,
    /// Whether the trim silences the source (pre-fader sends included).
    pub muted: bool,
    /// How much later than its capture time the source's audio is mixed
    /// (ADR-0155), in `0..=MixPlan::MAX_SYNC_OFFSET`: a block at media
    /// time `t` carries what the device captured at `t - sync_offset`. It
    /// lines a source up with video that reaches the canvas late (a
    /// capture card, a network camera). Zero for every plan that does not
    /// set it; an engine changes it between two blocks and realigns the
    /// source at once.
    pub sync_offset: Duration,
}

/// The effect chain of one node of a plan (ADR-0071). It runs on the
/// node's pre-fader signal.
#[derive(Debug, Clone, PartialEq)]
pub struct ChainPlan {
    /// The node.
    pub key: NodeKey,
    /// Its effects; an empty chain is the same as none.
    pub chain: EffectChain,
}

/// What the engine should mix.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MixPlan {
    /// Device sources. Each one has an input node in the graph.
    pub sources: Vec<SourcePlan>,
    /// The mix graph. `None`: every source into a stereo master bus that
    /// feeds track 1 ([`GraphPlan::default_for`]).
    pub graph: Option<GraphPlan>,
    /// The effect chains of the graph's nodes. `Some`: exactly these
    /// chains run and every other one is removed. `None`: the engine
    /// keeps the chains it runs (set through its own interface, if it has
    /// one).
    ///
    /// An engine applies a change of a chain's bypasses, mixes and
    /// parameters to the running chain, smoothly and with its state kept;
    /// any other change (effects added, removed or moved, a limiter's
    /// lookahead, a delay's longest time) replaces the chain between two
    /// blocks, and the new chain starts from silence.
    pub effects: Option<Vec<ChainPlan>>,
}

impl MixPlan {
    /// Most sources a plan may hold.
    pub const MAX_SOURCES: usize = 64;

    /// Highest gain a source may have (+24 dB).
    pub const MAX_GAIN: f32 = MAX_GAIN;

    /// Longest [`SourcePlan::sync_offset`] (ADR-0155).
    pub const MAX_SYNC_OFFSET: Duration = Duration::from_millis(1_000);

    /// The default plan: desktop audio from the default render endpoint,
    /// in loopback. It opens no microphone.
    #[must_use]
    pub fn desktop_audio() -> Self {
        Self {
            sources: vec![SourcePlan {
                key: SourceKey(1),
                label: "Desktop Audio".into(),
                endpoint: EndpointSelector::Default(AudioFlow::Render),
                mode: StreamMode::Loopback,
                gain: 1.0,
                muted: false,
                sync_offset: Duration::ZERO,
            }],
            graph: None,
            effects: None,
        }
    }

    /// The graph the engine runs: [`Self::graph`], or the default one.
    #[must_use]
    pub fn effective_graph(&self) -> Cow<'_, GraphPlan> {
        match &self.graph {
            Some(graph) => Cow::Borrowed(graph),
            None => Cow::Owned(GraphPlan::default_for(&self.sources)),
        }
    }

    /// Check the plan before it reaches the engine: unique keys, at most
    /// [`Self::MAX_SOURCES`], finite gains in `0..=MAX_GAIN`, sync offsets
    /// up to [`Self::MAX_SYNC_OFFSET`], an endpoint flow that matches the
    /// mode, a valid graph
    /// ([`GraphPlan::validate`]), and effect chains on nodes of that
    /// graph, at most one per node and [`MAX_EFFECT_CHAINS`] in all, with
    /// every value in range.
    pub fn validate(&self) -> Result<(), AudioEngineError> {
        self.validate_sources()?;
        let graph = self.effective_graph();
        graph.validate(&self.sources)?;
        self.validate_effects(&graph)
    }

    fn validate_effects(&self, graph: &GraphPlan) -> Result<(), AudioEngineError> {
        let Some(effects) = &self.effects else {
            return Ok(());
        };
        if effects.len() > MAX_EFFECT_CHAINS {
            return Err(invalid(format!(
                "{} effect chains, at most {MAX_EFFECT_CHAINS} are allowed",
                effects.len()
            )));
        }
        let mut keys = HashSet::with_capacity(effects.len());
        for plan in effects {
            let key = plan.key;
            if !keys.insert(key) {
                return Err(invalid(format!("node {key} has two effect chains")));
            }
            if graph.node(key).is_none() {
                return Err(invalid(format!(
                    "an effect chain is on node {key}, which is not in the graph"
                )));
            }
            if let Err((index, error)) = plan.chain.check() {
                let at = index.map_or_else(String::new, |i| format!(", effect {}", i + 1));
                return Err(invalid(format!("effects of node {key}{at}: {error}")));
            }
        }
        Ok(())
    }

    fn validate_sources(&self) -> Result<(), AudioEngineError> {
        if self.sources.len() > Self::MAX_SOURCES {
            return Err(AudioEngineError::InvalidPlan(format!(
                "{} sources, at most {} are allowed",
                self.sources.len(),
                Self::MAX_SOURCES
            )));
        }
        let mut keys = HashSet::with_capacity(self.sources.len());
        for source in &self.sources {
            if !keys.insert(source.key) {
                return Err(AudioEngineError::InvalidPlan(format!(
                    "duplicate source key {}",
                    source.key.0
                )));
            }
            if !(0.0..=Self::MAX_GAIN).contains(&source.gain) {
                return Err(AudioEngineError::InvalidPlan(format!(
                    "source {} gain {} is outside 0..={}",
                    source.key.0,
                    source.gain,
                    Self::MAX_GAIN
                )));
            }
            if source.sync_offset > Self::MAX_SYNC_OFFSET {
                return Err(AudioEngineError::InvalidPlan(format!(
                    "source {} sync offset {:?} is beyond {:?}",
                    source.key.0,
                    source.sync_offset,
                    Self::MAX_SYNC_OFFSET
                )));
            }
            let flow = match &source.endpoint {
                EndpointSelector::Default(flow) => *flow,
                EndpointSelector::Device(device) => device.flow,
            };
            if flow != source.mode.flow() {
                return Err(AudioEngineError::InvalidPlan(format!(
                    "source {} reads a {flow:?} endpoint in {:?} mode",
                    source.key.0, source.mode
                )));
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Mix graph (ADR-0021)
// ---------------------------------------------------------------------------

/// Master bus of a plan without a graph. Routing documents never
/// allocate identifier 0.
pub const DEFAULT_MASTER_BUS: BusId = BusId::from_raw(0);

/// Track fed by the master bus in a plan without a graph.
pub const DEFAULT_TRACK: AudioTrackId = AudioTrackId::from_raw(1);

/// Stable key of a graph node. Between two plans, a node that keeps its
/// key keeps its fader position, and a connection between two kept
/// nodes with the same tap point and channel routes keeps its gain
/// position: only real changes ramp.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum NodeKey {
    /// The input node of a source.
    Input(SourceKey),
    /// A bus.
    Bus(BusId),
    /// A track.
    Track(AudioTrackId),
    /// The mix of a streaming destination.
    Destination(DestinationId),
    /// A processing node.
    Processor(ProcessorId),
}

impl fmt::Display for NodeKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Input(key) => write!(f, "input-{}", key.0),
            Self::Bus(id) => write!(f, "bus-{}", id.get()),
            Self::Track(id) => write!(f, "track-{}", id.get()),
            Self::Destination(id) => write!(f, "destination-{}", id.get()),
            Self::Processor(id) => write!(f, "processor-{}", id.get()),
        }
    }
}

/// What a node does.
///
/// Every node sums its connections into its *pre-fader* signal, in its
/// input layout (an input node takes its source's signal instead), which
/// its effect chain then processes in place; a connection may read the
/// signal as it was before the chain (*pre-effects*, ADR-0352). Its
/// *post-fader* signal is the pre-fader signal times the fader
/// (`gain`, or silence when `muted`), then the node's own processing.
#[derive(Debug, Clone, PartialEq)]
pub enum NodeKind {
    /// The signal of the source with the same key, after its trim. Its
    /// layout is stereo.
    Input,
    /// A summing bus.
    Bus(BusKind),
    /// An output track.
    Track,
    /// The mix of a streaming destination.
    Destination,
    /// A gain stage: the fader only.
    Gain,
    /// Stereo balance in `-1.0..=1.0` after the fader: the quieter side
    /// is scaled by `1 - |balance|`, the louder side stays at unity.
    Balance(f32),
    /// A channel matrix after the fader.
    ChannelMap {
        /// Layout of the output.
        output: ChannelLayout,
        /// Non-zero coefficients, from input to output channels.
        routes: Vec<ChannelRoute>,
    },
    /// A channel splitter (ADR-0200): the fader only, and every
    /// connection out of it names the channels it reads with an explicit
    /// map, no two of them reading the same channel (left to one node,
    /// right to another).
    Splitter,
    /// A channel merger (ADR-0200): the fader only, and every connection
    /// into it names the channels it writes with an explicit map, no two
    /// of them writing the same channel (one microphone on the left, one
    /// on the right).
    Merger,
    /// A sidechain input (ADR-0200): what is connected to it, after its
    /// fader, is the key the compressors of `target`'s effect chain
    /// detect, in place of `target`'s own signal. It feeds no other node
    /// and is rendered before `target`.
    Sidechain {
        /// The node whose compressors it keys.
        target: NodeKey,
    },
    /// A conditional routing node (ADR-0200): the fader, then a gate
    /// that passes the signal while `condition` is `pass_when` and
    /// silences it otherwise, ramped over one block. The engine is told
    /// the conditions ([`AudioEnginePort::set_condition`]); every
    /// condition starts false.
    Conditional {
        /// What it follows.
        condition: RoutingCondition,
        /// The value of the condition for which the signal passes.
        pass_when: bool,
    },
}

/// One node of a [`GraphPlan`].
#[derive(Debug, Clone, PartialEq)]
pub struct NodePlan {
    /// Stable key.
    pub key: NodeKey,
    /// What it does.
    pub kind: NodeKind,
    /// Layout of the signal it receives.
    pub layout: ChannelLayout,
    /// Linear fader gain, in `0..=MAX_GAIN`.
    pub gain: f32,
    /// Silences the post-fader signal; pre-fader sends are unaffected.
    pub muted: bool,
    /// Stereo pan after the fader, in `-1.0..=1.0`, with the law of
    /// [`NodeKind::Balance`]. Only stereo inputs, buses and tracks are
    /// panned; every other node has 0.
    pub pan: f32,
}

impl NodePlan {
    /// Whether the node can be panned: a stereo input, bus or track.
    #[must_use]
    pub fn pannable(&self) -> bool {
        matches!(
            self.kind,
            NodeKind::Input | NodeKind::Bus(_) | NodeKind::Track
        ) && self.layout == ChannelLayout::Stereo
    }

    /// Layout of the post-fader signal.
    #[must_use]
    pub fn output_layout(&self) -> ChannelLayout {
        match &self.kind {
            NodeKind::ChannelMap { output, .. } => *output,
            _ => self.layout,
        }
    }
}

/// One connection of a [`GraphPlan`].
#[derive(Debug, Clone, PartialEq)]
pub struct ConnectionPlan {
    /// Source node.
    pub from: NodeKey,
    /// Destination node; never an input.
    pub to: NodeKey,
    /// Signal read from the source node.
    pub tap: TapPoint,
    /// Linear gain, in `0..=MAX_GAIN`.
    pub gain: f32,
    /// Silences this connection.
    pub muted: bool,
    /// Explicit channel routes. `None`: the default conversion between
    /// the two layouts (ADR-0021).
    pub map: Option<Vec<ChannelRoute>>,
}

/// The mix graph of a [`MixPlan`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GraphPlan {
    /// Nodes, in any order.
    pub nodes: Vec<NodePlan>,
    /// Connections, at most one per pair of nodes and tap point.
    pub connections: Vec<ConnectionPlan>,
}

fn invalid(message: impl Into<String>) -> AudioEngineError {
    AudioEngineError::InvalidPlan(message.into())
}

fn is_gain(gain: f32) -> bool {
    (0.0..=MAX_GAIN).contains(&gain)
}

fn check_channel_routes(
    subject: &dyn fmt::Display,
    routes: &[ChannelRoute],
    inputs: u8,
    outputs: u8,
) -> Result<(), AudioEngineError> {
    for route in routes {
        if route.from >= inputs
            || route.to >= outputs
            || !route.gain.is_finite()
            || route.gain.abs() > MAX_GAIN
        {
            return Err(invalid(format!(
                "{subject}: channel route {} -> {} does not fit {inputs} -> {outputs} channels",
                route.from, route.to
            )));
        }
    }
    Ok(())
}

/// A connection as messages name it: `connection a -> b`, marked when
/// it reads the source node before its fader or its effects.
fn connection_subject(connection: &ConnectionPlan) -> String {
    match connection.tap {
        TapPoint::PreEffects => format!(
            "connection {} -> {} (pre-effects)",
            connection.from, connection.to
        ),
        TapPoint::PreFader => format!(
            "connection {} -> {} (pre-fader)",
            connection.from, connection.to
        ),
        TapPoint::PostFader => format!("connection {} -> {}", connection.from, connection.to),
    }
}

impl GraphPlan {
    /// Most nodes of a plan: the routing document's nodes plus one per
    /// destination mix, with room to spare.
    pub const MAX_NODES: usize = 512;

    /// Most connections of a plan.
    pub const MAX_CONNECTIONS: usize = 8192;

    /// The graph of a plan without one: each source's input node into a
    /// stereo master bus ([`DEFAULT_MASTER_BUS`]), the master into track
    /// 1 ([`DEFAULT_TRACK`]), all post-fader at unity.
    #[must_use]
    pub fn default_for(sources: &[SourcePlan]) -> Self {
        let master = NodeKey::Bus(DEFAULT_MASTER_BUS);
        let track = NodeKey::Track(DEFAULT_TRACK);
        let node = |key, kind| NodePlan {
            key,
            kind,
            layout: ChannelLayout::Stereo,
            gain: 1.0,
            muted: false,
            pan: 0.0,
        };
        let connection = |from, to| ConnectionPlan {
            from,
            to,
            tap: TapPoint::PostFader,
            gain: 1.0,
            muted: false,
            map: None,
        };
        let mut nodes: Vec<NodePlan> = sources
            .iter()
            .map(|s| node(NodeKey::Input(s.key), NodeKind::Input))
            .collect();
        nodes.push(node(master, NodeKind::Bus(BusKind::Master)));
        nodes.push(node(track, NodeKind::Track));
        let mut connections: Vec<ConnectionPlan> = sources
            .iter()
            .map(|s| connection(NodeKey::Input(s.key), master))
            .collect();
        connections.push(connection(master, track));
        Self { nodes, connections }
    }

    /// The node `key`.
    #[must_use]
    pub fn node(&self, key: NodeKey) -> Option<&NodePlan> {
        self.nodes.iter().find(|n| n.key == key)
    }

    /// The node a tap reads: [`TapId::Master`] is the Master bus.
    #[must_use]
    pub fn tap_node(&self, tap: TapId) -> Option<&NodePlan> {
        match tap {
            TapId::Master => self
                .nodes
                .iter()
                .find(|n| n.kind == NodeKind::Bus(BusKind::Master)),
            TapId::Track(id) => self.node(NodeKey::Track(id)),
            TapId::Bus(id) => self.node(NodeKey::Bus(id)),
            TapId::Destination(id) => self.node(NodeKey::Destination(id)),
            TapId::Input(key) => self.node(NodeKey::Input(key)),
        }
    }

    /// Check the graph and return its node indices in an order where
    /// every node follows the nodes that feed it (Kahn's algorithm,
    /// ties in list order). Checked: limits, unique keys, kinds that
    /// match their keys, stereo input nodes, one input node per source,
    /// gains, balance, pan only on stereo inputs, buses and tracks and
    /// within `-1..=1`, channel routes within the layouts (a connection's
    /// routes within the signal it taps: the node's input layout before
    /// its fader, its output layout after), connections between existing
    /// nodes (never into an input or a node itself, at most one per
    /// pair and tap point), at most one Master bus, no cycle. A missing node is named,
    /// and a cycle is reported as the loop itself, in signal order.
    pub fn validate(&self, sources: &[SourcePlan]) -> Result<Vec<usize>, AudioEngineError> {
        if self.nodes.len() > Self::MAX_NODES || self.connections.len() > Self::MAX_CONNECTIONS {
            return Err(invalid(format!(
                "{} nodes and {} connections, at most {} and {} are allowed",
                self.nodes.len(),
                self.connections.len(),
                Self::MAX_NODES,
                Self::MAX_CONNECTIONS
            )));
        }
        let mut index = HashMap::with_capacity(self.nodes.len());
        let mut masters = 0;
        for (i, node) in self.nodes.iter().enumerate() {
            if index.insert(node.key, i).is_some() {
                return Err(invalid(format!("node {} appears twice", node.key)));
            }
            Self::check_node(node)?;
            if node.kind == NodeKind::Bus(BusKind::Master) {
                masters += 1;
            }
        }
        if masters > 1 {
            return Err(invalid("more than one Master bus"));
        }
        for source in sources {
            if !index.contains_key(&NodeKey::Input(source.key)) {
                return Err(invalid(format!(
                    "source {} has no input node",
                    source.key.0
                )));
            }
        }
        let mut joined = HashSet::with_capacity(self.connections.len());
        let mut indegree = vec![0_usize; self.nodes.len()];
        let mut outgoing: Vec<Vec<usize>> = vec![Vec::new(); self.nodes.len()];
        for connection in &self.connections {
            let (from, to) = self.check_connection(connection, &index)?;
            if !joined.insert((from, to, connection.tap)) {
                return Err(invalid(format!(
                    "{} appears twice",
                    connection_subject(connection)
                )));
            }
            indegree[to] += 1;
            outgoing[from].push(to);
        }
        self.check_node_kinds(&index)?;
        // A sidechain input renders before the node it keys.
        for (from, to) in self.sidechain_edges() {
            let (from, to) = (index[&from], index[&to]);
            indegree[to] += 1;
            outgoing[from].push(to);
        }
        let mut ready: VecDeque<usize> = (0..self.nodes.len())
            .filter(|&n| indegree[n] == 0)
            .collect();
        let mut order = Vec::with_capacity(self.nodes.len());
        while let Some(node) = ready.pop_front() {
            order.push(node);
            for &next in &outgoing[node] {
                indegree[next] -= 1;
                if indegree[next] == 0 {
                    ready.push_back(next);
                }
            }
        }
        if order.len() < self.nodes.len() {
            let left: Vec<bool> = indegree.iter().map(|&d| d > 0).collect();
            let mut names: Vec<String> = self
                .find_loop(&index, &left)
                .into_iter()
                .map(|n| self.nodes[n].key.to_string())
                .collect();
            if let Some(first) = names.first().cloned() {
                names.push(first);
            }
            return Err(invalid(format!("feedback loop: {}", names.join(" -> "))));
        }
        Ok(order)
    }

    /// Check one connection on its own and return the indices of its
    /// two nodes.
    fn check_connection(
        &self,
        connection: &ConnectionPlan,
        index: &HashMap<NodeKey, usize>,
    ) -> Result<(usize, usize), AudioEngineError> {
        let subject = connection_subject(connection);
        let (Some(&from), Some(&to)) = (index.get(&connection.from), index.get(&connection.to))
        else {
            let missing = if index.contains_key(&connection.from) {
                connection.to
            } else {
                connection.from
            };
            return Err(invalid(format!("{subject}: node {missing} does not exist")));
        };
        if from == to || matches!(connection.to, NodeKey::Input(_)) {
            return Err(invalid(format!(
                "{subject} feeds an input or the node itself"
            )));
        }
        if !is_gain(connection.gain) {
            return Err(invalid(format!("{subject} gain is outside 0..={MAX_GAIN}")));
        }
        if let Some(map) = &connection.map {
            // The engine reads the source node's input layout before its
            // fader and its output layout after.
            let tapped = match connection.tap {
                TapPoint::PreEffects | TapPoint::PreFader => self.nodes[from].layout,
                TapPoint::PostFader => self.nodes[from].output_layout(),
            };
            check_channel_routes(
                &subject,
                map,
                tapped.channel_count(),
                self.nodes[to].layout.channel_count(),
            )?;
        }
        Ok((from, to))
    }

    /// A loop among the nodes Kahn's algorithm left (`left`), in signal
    /// order, starting from its node listed first. Every node left has a
    /// connection from another node left, so walking back along those
    /// connections must meet a node twice; the nodes between the two
    /// visits are the loop. Nodes only fed by a loop are not on it.
    fn find_loop(&self, index: &HashMap<NodeKey, usize>, left: &[bool]) -> Vec<usize> {
        let mut feeder: Vec<Option<usize>> = vec![None; self.nodes.len()];
        let edges = self
            .connections
            .iter()
            .map(|c| (c.from, c.to))
            .chain(self.sidechain_edges());
        for (from, to) in edges {
            if let (Some(&from), Some(&to)) = (index.get(&from), index.get(&to)) {
                if left[from] && left[to] && feeder[to].is_none() {
                    feeder[to] = Some(from);
                }
            }
        }
        let Some(start) = left.iter().position(|&l| l) else {
            return Vec::new();
        };
        let mut seen: Vec<Option<usize>> = vec![None; self.nodes.len()];
        let mut walk = Vec::new();
        let mut at = start;
        loop {
            if let Some(step) = seen[at] {
                // `walk[step..]` runs backwards along the loop.
                let mut cycle = walk[step..].to_vec();
                cycle.reverse();
                let first = (0..cycle.len()).min_by_key(|&i| cycle[i]).unwrap_or(0);
                cycle.rotate_left(first);
                return cycle;
            }
            seen[at] = Some(walk.len());
            walk.push(at);
            match feeder[at] {
                Some(previous) => at = previous,
                None => return walk,
            }
        }
    }

    fn check_node(node: &NodePlan) -> Result<(), AudioEngineError> {
        let key = node.key;
        let matches = matches!(
            (key, &node.kind),
            (NodeKey::Input(_), NodeKind::Input)
                | (NodeKey::Bus(_), NodeKind::Bus(_))
                | (NodeKey::Track(_), NodeKind::Track)
                | (NodeKey::Destination(_), NodeKind::Destination)
                | (
                    NodeKey::Processor(_),
                    NodeKind::Gain
                        | NodeKind::Balance(_)
                        | NodeKind::ChannelMap { .. }
                        | NodeKind::Splitter
                        | NodeKind::Merger
                        | NodeKind::Sidechain { .. }
                        | NodeKind::Conditional { .. }
                )
        );
        if !matches {
            return Err(invalid(format!("node {key} has a kind of another key")));
        }
        if node.kind == NodeKind::Input && node.layout != ChannelLayout::Stereo {
            return Err(invalid(format!("input node {key} is not stereo")));
        }
        if !is_gain(node.gain) {
            return Err(invalid(format!(
                "node {key} gain is outside 0..={MAX_GAIN}"
            )));
        }
        if !(-1.0..=1.0).contains(&node.pan) || (node.pan != 0.0 && !node.pannable()) {
            return Err(invalid(format!(
                "node {key} pan is outside -1..=1 or on a node that is not a stereo input, bus or track"
            )));
        }
        match &node.kind {
            NodeKind::Balance(balance) => {
                if !(-1.0..=1.0).contains(balance) || node.layout != ChannelLayout::Stereo {
                    return Err(invalid(format!(
                        "balance node {key} needs a stereo input and a balance in -1..=1"
                    )));
                }
            }
            NodeKind::ChannelMap { output, routes } => check_channel_routes(
                &key,
                routes,
                node.layout.channel_count(),
                output.channel_count(),
            )?,
            _ => {}
        }
        Ok(())
    }
}

/// A point of the mix that can be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TapId {
    /// The Master bus.
    Master,
    /// An output track.
    Track(AudioTrackId),
    /// A bus.
    Bus(BusId),
    /// The mix of a streaming destination.
    Destination(DestinationId),
    /// A source (ADR-0459).
    Input(SourceKey),
}

impl fmt::Display for TapId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Master => f.write_str("master"),
            Self::Track(id) => write!(f, "track-{}", id.get()),
            Self::Bus(id) => write!(f, "bus-{}", id.get()),
            Self::Destination(id) => write!(f, "destination-{}", id.get()),
            Self::Input(key) => write!(f, "input-{}", key.0),
        }
    }
}

/// Options of a tap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TapConfig {
    /// Capacity of the frame channel, in engine blocks. The tap never
    /// drops a frame because this channel is full; it holds back and its
    /// lock-free ring absorbs the delay, then overflows (counted).
    pub queue_blocks: usize,
}

impl Default for TapConfig {
    fn default() -> Self {
        Self { queue_blocks: 50 }
    }
}

/// An open tap. Dropping `frames` closes it.
///
/// A tap reads the post-fader signal of its node. Its layout is fixed
/// when it opens: if a later plan changes the node's layout, the tap
/// keeps its own (extra channels are dropped, missing ones are silent),
/// and if the node disappears the tap delivers silence, so a recording
/// keeps its timeline.
#[derive(Debug)]
pub struct AudioTapStream {
    /// The tapped point.
    pub tap: TapId,
    /// Sample rate of the frames ([`ENGINE_SAMPLE_RATE`]).
    pub sample_rate: u32,
    /// Channel layout of the frames: the node's layout when the tap
    /// opened.
    pub layout: ChannelLayout,
    /// One frame per engine block, interleaved `f32`, stamped in the
    /// 1/48000 time base on the media clock. Blocks lost to a tap
    /// overflow are replaced by silence so the timeline has no holes.
    pub frames: AudioFrameReceiver,
}

/// What a meter measures. Every meter reads a node's post-fader signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MeterTarget {
    /// The input node of a source: after its trim and fader.
    Source(SourceKey),
    /// The Master bus.
    Master,
    /// Another bus.
    Bus(BusId),
    /// A track.
    Track(AudioTrackId),
    /// The mix of a streaming destination.
    Destination(DestinationId),
    /// A processor node (gain, balance or channel map), after its effect
    /// chain and its own processing: what the links leaving it carry
    /// before their own gain.
    Processor(ProcessorId),
}

/// Levels of one meter since the previous read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeterReading {
    /// What is measured.
    pub target: MeterTarget,
    /// Channels in use in the arrays below.
    pub channels: u8,
    /// Highest absolute sample per channel, in dBFS (negative infinity
    /// for digital silence).
    pub peak_dbfs: [f32; MAX_METER_CHANNELS],
    /// RMS level per channel, in dBFS.
    pub rms_dbfs: [f32; MAX_METER_CHANNELS],
    /// Samples at or above full scale since the previous read. The
    /// engine never clips; this only reports where an encoder would.
    pub clipped_samples: u64,
    /// Blocks measured since the previous read.
    pub blocks: u64,
}

/// Lock-free reader of the engine meters. The engine writes them on the
/// mixer thread; reading never blocks it.
pub trait AudioMeterSource: Send + Sync + fmt::Debug {
    /// Replace the content of `out` with one reading per meter. Reuse
    /// `out` between calls to avoid allocating.
    fn read(&self, out: &mut Vec<MeterReading>);
}

/// State of a source as the control thread sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourceStatus {
    /// Not opened yet.
    Starting,
    /// Streaming.
    Running,
    /// Lost; a reopen is scheduled.
    Reconnecting,
}

/// Counters of one source.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceMetrics {
    /// The source.
    pub key: SourceKey,
    /// Current state.
    pub status: SourceStatus,
    /// Endpoint being read.
    pub endpoint: Option<AudioEndpointId>,
    /// Whether the endpoint was found by friendly name.
    pub matched_by_name: bool,
    /// Format of the current stream.
    pub format: Option<StreamFormat>,
    /// Backend counters of the current stream.
    pub device: AudioStreamMetrics,
    /// Packets that reached the engine, over every stream of the source.
    pub packets: u64,
    /// Frames that reached the engine.
    pub frames: u64,
    /// Frames dropped at the device thread because the ring was full.
    pub overrun_frames: u64,
    /// Blocks where a capture source had too little data (filled with
    /// silence).
    pub underrun_blocks: u64,
    /// Blocks of silence while a loopback source rendered nothing.
    pub idle_blocks: u64,
    /// Times a source re-anchored after being idle.
    pub idle_resumes: u64,
    /// Frames of silence inserted for device position jumps.
    pub gap_frames: u64,
    /// Packets flagged as a discontinuity.
    pub discontinuities: u64,
    /// Packets with an invalid timestamp.
    pub timestamp_errors: u64,
    /// Hard re-alignments (input skipped or silence inserted).
    pub resyncs: u64,
    /// Streams opened again after a loss, a default change or a format
    /// change.
    pub reopens: u64,
    /// Open attempts that failed.
    pub open_failures: u64,
    /// Drift correction of the current stream (ADR-0020).
    pub sync: SourceSyncMetrics,
}

/// How a source is kept on the media clock (ADR-0020).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SourceSyncMetrics {
    /// Whether the read rate of the current stream follows the media
    /// clock. When it does not (drift correction off and a 48 kHz
    /// device), the source is read at its nominal rate.
    pub corrected: bool,
    /// Estimated drift of the device clock against the media clock, in
    /// parts per million (positive: the device runs fast). `None` until
    /// about one second of timestamps has been seen.
    pub drift_ppm: Option<f64>,
    /// Read rate applied at the last block, relative to the nominal rate,
    /// in parts per million.
    pub correction_ppm: f64,
    /// Phase error at the last block, in microseconds: how far the audio
    /// rendered lags the capture time its pts claims (negative: ahead).
    pub phase_error_us: f64,
    /// The same for sound the computer plays, while it plays some and is
    /// corrected; `None` for a microphone, whose own delay nobody knows.
    pub desktop_lag_us: Option<f64>,
    /// RMS distance of the averaged device timestamps from the fitted
    /// clock line, in microseconds.
    pub fit_residual_us: Option<f64>,
    /// Blocks rendered with the read rate at its ±0.5 % limit.
    pub clamped_blocks: u64,
    /// Device timestamps left out as outliers.
    pub timing_outliers: u64,
    /// Restarts of the clock estimation window (device timeline moved).
    pub estimator_restarts: u64,
}

/// Counters of the mixer thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MixerMetrics {
    /// Blocks produced.
    pub blocks: u64,
    /// Blocks produced after their deadline (caught up back to back).
    pub late_blocks: u64,
    /// Worst lateness seen, in microseconds.
    pub max_late_us: u64,
    /// Whether the mixer thread got real-time priority.
    pub realtime: bool,
    /// Commands applied at block boundaries.
    pub commands: u64,
    /// Retired objects kept back because the return ring was full.
    pub garbage_deferred: u64,
    /// Retired objects leaked rather than freed on the mixer thread
    /// (should stay 0).
    pub garbage_leaked: u64,
}

/// Counters of one tap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TapMetrics {
    /// The tap.
    pub tap: TapId,
    /// Frames delivered on the channel.
    pub frames_delivered: u64,
    /// Blocks the mixer could not write because the tap ring was full.
    pub overflow_blocks: u64,
    /// Blocks the mixer wrote to the part of the ring that is only used
    /// while the tap's reader is late. None is lost by it.
    pub spilled_blocks: u64,
    /// Blocks of silence the tap inserted to cover overflows.
    pub filled_blocks: u64,
}

/// Counters of the mix graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GraphMetrics {
    /// Generation of the last graph compiled and sent to the mixer.
    pub generation_sent: u64,
    /// Generation of the graph the mixer runs.
    pub generation_applied: u64,
    /// First sample (1/48000 time base) rendered with that graph.
    pub applied_pts: i64,
    /// Graphs swapped in by the mixer.
    pub swaps: u64,
    /// Plans whose changes were all gains and mutes: written to the
    /// parameter bank without a new graph.
    pub parameter_updates: u64,
    /// Nodes of the running graph.
    pub nodes: u32,
    /// Connections of the running graph.
    pub connections: u32,
    /// Bytes allocated for the running graph (buffers and tables).
    pub bytes: u64,
}

/// Snapshot of every engine counter.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AudioEngineMetrics {
    /// Mixer thread.
    pub mixer: MixerMetrics,
    /// Mix graph.
    pub graph: GraphMetrics,
    /// Bytes the engine allocated before the mixer started: rings,
    /// source slots (resamplers included), meters and taps.
    pub preallocated_bytes: u64,
    /// One entry per source of the current plan.
    pub sources: Vec<SourceMetrics>,
    /// One entry per open tap.
    pub taps: Vec<TapMetrics>,
    /// Device events received.
    pub device_events: u64,
    /// Times device events were lost and a rescan ran instead.
    pub device_rescans: u64,
    /// Fixed latency between capture time and block time.
    pub latency: Duration,
}

/// The real-time audio engine, as application services see it.
pub trait AudioEnginePort: Send + Sync {
    /// Replace the plan. The plan is validated first; an invalid plan
    /// never reaches the mixer and the previous one keeps running.
    fn apply(&self, plan: MixPlan) -> Result<(), AudioEngineError>;

    /// Start reading a point of the mix.
    fn open_tap(&self, tap: TapId, config: TapConfig) -> Result<AudioTapStream, AudioEngineError>;

    /// Meter reader.
    fn meters(&self) -> Arc<dyn AudioMeterSource>;

    /// Counter snapshot.
    fn metrics(&self) -> AudioEngineMetrics;

    /// Endpoints of the device backend.
    fn endpoints(&self) -> Result<Vec<AudioEndpointInfo>, AudioDeviceError>;

    /// The audio files behind the file pseudo-endpoints of the plans to
    /// come (ADR-0173): exactly these, every other one is forgotten. Set
    /// them before applying a plan that reads them; a stream already
    /// open on a file that stays listed takes its new loop setting. The
    /// default, for an engine that plays no file, ignores them.
    fn set_audio_files(&self, files: Vec<AudioFileSource>) {
        let _ = files;
    }

    /// The sounds behind the followed pseudo-endpoints of the plans to
    /// come (ADR-0304): exactly these. Set them before applying a plan
    /// that reads them. The default, for an engine that plays no file,
    /// ignores them.
    fn set_followed_sounds(&self, sounds: Vec<FollowedSound>) {
        let _ = sounds;
    }

    /// Play the audio file of source `key` from its start again, as when
    /// its scene becomes active. Returns whether a file stream of that
    /// source was open. The default plays no file and returns `false`.
    fn restart_audio_file(&self, key: SourceKey) -> bool {
        let _ = key;
        false
    }

    /// Why the file source `key` last tried to play is not heard
    /// (ADR-0333), or `None` once one is, or before any was tried. The
    /// default, for an engine that plays no file, has none.
    fn sound_trouble(&self, key: SourceKey) -> Option<SoundTrouble> {
        let _ = key;
        None
    }

    /// Tell the engine whether `condition` holds now (ADR-0200): every
    /// [`NodeKind::Conditional`] node following it opens or closes over
    /// one block, without a new graph. Every condition starts false. The
    /// default, for an engine without conditional nodes, ignores it.
    fn set_condition(&self, condition: RoutingCondition, active: bool) {
        let _ = (condition, active);
    }

    /// Ask the device of source `key` for `request` (ADR-0285): a stream
    /// of that source already open is closed and opened again with it,
    /// the source silent in between; a source not open yet, or not in
    /// the plan yet, gets it at its next open. [`StreamRequest::DEFAULT`] goes back to the device's own
    /// period. The default, for an engine that opens no device stream,
    /// ignores it.
    fn set_stream_request(&self, key: SourceKey, request: StreamRequest) {
        let _ = (key, request);
    }

    /// Play the Monitor bus `request.bus` on a render device until the
    /// handle is stopped or dropped (ADR-0199). What is recorded and
    /// streamed does not change. The default, for an engine that plays
    /// nothing, fails with [`AudioDeviceError::Unsupported`].
    ///
    /// # Errors
    ///
    /// [`AudioEngineError::UnknownTap`] when the bus is not in the mix,
    /// [`AudioEngineError::TooManyTaps`] when every tap slot is taken,
    /// [`AudioEngineError::Device`] when the device does not resolve to a
    /// render endpoint or cannot be opened.
    fn open_monitor_output(
        &self,
        request: MonitorOutputRequest,
    ) -> Result<Box<dyn MonitorOutputHandle>, AudioEngineError> {
        let _ = request;
        Err(AudioEngineError::Device(AudioDeviceError::Unsupported(
            "this audio engine plays nothing".into(),
        )))
    }
}

/// Errors of the audio engine.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum AudioEngineError {
    /// The plan was rejected; the previous plan keeps running.
    #[error("invalid mix plan: {0}")]
    InvalidPlan(String),
    /// The tap does not exist in the current mix.
    #[error("unknown tap {0}")]
    UnknownTap(TapId),
    /// Too many taps are open.
    #[error("too many audio taps (at most {0})")]
    TooManyTaps(usize),
    /// The engine has stopped.
    #[error("audio engine stopped")]
    Stopped,
    /// A monitor output would feed back: a source its bus hears records
    /// the device it would play on (ADR-0199). Names each source and why.
    #[error("the monitor would feed back: {0}")]
    Feedback(String),
    /// A device error.
    #[error(transparent)]
    Device(#[from] AudioDeviceError),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::audio::{AudioEndpointId, DeviceRef};

    #[test]
    fn the_default_plan_is_desktop_audio_only() {
        let plan = MixPlan::desktop_audio();
        plan.validate().unwrap();
        assert_eq!(plan.sources.len(), 1);
        assert_eq!(plan.sources[0].mode, StreamMode::Loopback);
        assert_eq!(
            plan.sources[0].endpoint,
            EndpointSelector::Default(AudioFlow::Render)
        );
    }

    #[test]
    fn validation_rejects_bad_plans() {
        let mut plan = MixPlan::desktop_audio();
        plan.sources.push(plan.sources[0].clone());
        assert!(matches!(
            plan.validate(),
            Err(AudioEngineError::InvalidPlan(_))
        ));

        let mut plan = MixPlan::desktop_audio();
        plan.sources[0].gain = f32::NAN;
        assert!(plan.validate().is_err());
        plan.sources[0].gain = 100.0;
        assert!(plan.validate().is_err());

        let mut plan = MixPlan::desktop_audio();
        plan.sources[0].sync_offset = MixPlan::MAX_SYNC_OFFSET;
        assert!(plan.validate().is_ok());
        plan.sources[0].sync_offset = MixPlan::MAX_SYNC_OFFSET + Duration::from_nanos(1);
        assert!(plan.validate().is_err());

        let mut plan = MixPlan::desktop_audio();
        plan.sources[0].endpoint = EndpointSelector::Device(DeviceRef {
            flow: AudioFlow::Capture,
            id: AudioEndpointId::new("mic"),
            name_hint: None,
        });
        assert!(plan.validate().is_err());

        let mut plan = MixPlan::default();
        for key in 0..=MixPlan::MAX_SOURCES as u64 {
            let mut source = MixPlan::desktop_audio().sources.remove(0);
            source.key = SourceKey(key);
            plan.sources.push(source);
        }
        assert!(plan.validate().is_err());
        plan.sources.pop();
        plan.validate().unwrap();
    }

    #[test]
    fn effect_chains_must_sit_on_graph_nodes_with_values_in_range() {
        use openrecord_domain::audio_routing::{Effect, EffectKind, LimiterSettings};

        let limiter = Effect::default_of(EffectKind::Limiter);
        let master = NodeKey::Bus(DEFAULT_MASTER_BUS);
        let chain = |key| ChainPlan {
            key,
            chain: EffectChain::of(&[limiter]),
        };
        let mut plan = MixPlan::desktop_audio();
        plan.effects = Some(vec![chain(master), chain(NodeKey::Input(SourceKey(1)))]);
        plan.validate().unwrap();

        let error = |plan: &MixPlan| match plan.validate() {
            Err(AudioEngineError::InvalidPlan(message)) => message,
            other => panic!("{other:?}"),
        };
        let mut twice = plan.clone();
        twice.effects = Some(vec![chain(master), chain(master)]);
        assert_eq!(error(&twice), "node bus-0 has two effect chains");
        let mut missing = plan.clone();
        missing.effects = Some(vec![chain(NodeKey::Bus(BusId::from_raw(9)))]);
        assert_eq!(
            error(&missing),
            "an effect chain is on node bus-9, which is not in the graph"
        );
        let mut loud = plan.clone();
        loud.effects = Some(vec![ChainPlan {
            key: master,
            chain: EffectChain::of(&[Effect::Limiter(LimiterSettings {
                ceiling_db: 3.0,
                ..LimiterSettings::default()
            })]),
        }]);
        assert_eq!(
            error(&loud),
            "effects of node bus-0, effect 1: limiter ceiling (dB) 3 is outside -60..=0"
        );
    }

    #[test]
    fn taps_print_their_name() {
        assert_eq!(TapId::Master.to_string(), "master");
        assert_eq!(
            TapId::Track(AudioTrackId::from_raw(1)).to_string(),
            "track-1"
        );
        assert_eq!(TapId::Bus(BusId::from_raw(4)).to_string(), "bus-4");
        assert_eq!(
            TapId::Destination(DestinationId::from_raw(2)).to_string(),
            "destination-2"
        );
    }

    #[test]
    fn a_plan_without_graph_runs_the_default_graph() {
        let plan = MixPlan::desktop_audio();
        let graph = plan.effective_graph();
        assert_eq!(graph.nodes.len(), 3);
        assert_eq!(graph.connections.len(), 2);
        assert_eq!(
            graph.tap_node(TapId::Master).map(|n| n.key),
            Some(NodeKey::Bus(DEFAULT_MASTER_BUS))
        );
        assert_eq!(
            graph.tap_node(TapId::Track(DEFAULT_TRACK)).map(|n| n.key),
            Some(NodeKey::Track(DEFAULT_TRACK))
        );
        let order = graph.validate(&plan.sources).unwrap();
        let keys: Vec<NodeKey> = order.iter().map(|&i| graph.nodes[i].key).collect();
        assert_eq!(
            keys,
            [
                NodeKey::Input(SourceKey(1)),
                NodeKey::Bus(DEFAULT_MASTER_BUS),
                NodeKey::Track(DEFAULT_TRACK)
            ]
        );
    }

    fn graph_error(plan: &MixPlan) -> String {
        match plan.validate() {
            Err(AudioEngineError::InvalidPlan(message)) => message,
            other => panic!("expected an invalid plan, got {other:?}"),
        }
    }

    #[test]
    fn graph_validation_rejects_cycles_and_bad_references() {
        let base = MixPlan::desktop_audio();
        let graph = base.effective_graph().into_owned();
        let master = NodeKey::Bus(DEFAULT_MASTER_BUS);
        let track = NodeKey::Track(DEFAULT_TRACK);
        let with = |edit: &dyn Fn(&mut GraphPlan)| {
            let mut plan = base.clone();
            let mut graph = graph.clone();
            edit(&mut graph);
            plan.graph = Some(graph);
            plan
        };

        let looped = with(&|g| {
            g.connections.push(ConnectionPlan {
                from: track,
                to: master,
                tap: TapPoint::PreFader,
                gain: 1.0,
                muted: false,
                map: None,
            });
        });
        let message = graph_error(&looped);
        assert!(message.contains("feedback loop"), "{message}");
        assert!(message.contains("bus-0") && message.contains("track-1"));

        let dangling = with(&|g| g.connections[1].to = NodeKey::Track(AudioTrackId::from_raw(9)));
        assert!(graph_error(&dangling).contains("does not exist"));
        let into_input = with(&|g| {
            g.connections[1].to = NodeKey::Input(SourceKey(1));
        });
        assert!(graph_error(&into_input).contains("feeds an input"));
        let twice = with(&|g| g.connections.push(g.connections[0].clone()));
        assert!(graph_error(&twice).contains("appears twice"));
        let no_input = with(&|g| {
            g.nodes.remove(0);
            g.connections.remove(0);
        });
        assert!(graph_error(&no_input).contains("no input node"));
        let mono_input = with(&|g| g.nodes[0].layout = ChannelLayout::Mono);
        assert!(graph_error(&mono_input).contains("not stereo"));
        let two_masters = with(&|g| {
            let mut extra = g.nodes[1].clone();
            extra.key = NodeKey::Bus(BusId::from_raw(50));
            g.nodes.push(extra);
        });
        assert!(graph_error(&two_masters).contains("Master"));
        let route = with(&|g| {
            g.connections[1].map = Some(vec![ChannelRoute {
                from: 2,
                to: 0,
                gain: 1.0,
            }]);
        });
        assert!(graph_error(&route).contains("channel route"));
        let gain = with(&|g| g.connections[0].gain = f32::INFINITY);
        assert!(graph_error(&gain).contains("gain"));
        let balance = with(&|g| {
            g.nodes.push(NodePlan {
                key: NodeKey::Processor(ProcessorId::from_raw(70)),
                kind: NodeKind::Balance(2.0),
                layout: ChannelLayout::Stereo,
                gain: 1.0,
                muted: false,
                pan: 0.0,
            });
        });
        assert!(graph_error(&balance).contains("balance"));
        let wide_pan = with(&|g| {
            if let Some(node) = g.nodes.iter_mut().find(|n| n.key == track) {
                node.pan = 1.5;
            }
        });
        assert!(graph_error(&wide_pan).contains("pan"));
        let no_pan = with(&|g| {
            if let Some(node) = g.nodes.iter_mut().find(|n| n.key == track) {
                node.pan = f32::NAN;
            }
        });
        assert!(graph_error(&no_pan).contains("pan"));
        let mono_pan = with(&|g| {
            if let Some(node) = g.nodes.iter_mut().find(|n| n.key == track) {
                node.layout = ChannelLayout::Mono;
                node.pan = 0.5;
            }
        });
        assert!(graph_error(&mono_pan).contains("pan"));
        let processor_pan = with(&|g| {
            g.nodes.push(NodePlan {
                key: NodeKey::Processor(ProcessorId::from_raw(71)),
                kind: NodeKind::Balance(0.0),
                layout: ChannelLayout::Stereo,
                gain: 1.0,
                muted: false,
                pan: 0.5,
            });
        });
        assert!(graph_error(&processor_pan).contains("pan"));
        let wrong_kind = with(&|g| g.nodes[2].kind = NodeKind::Destination);
        assert!(graph_error(&wrong_kind).contains("kind"));
    }
}
