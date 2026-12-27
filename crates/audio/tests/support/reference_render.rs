//! An offline reference renderer of a graph plan (ADR-0021), written
//! from the documented semantics and sharing no code with the engine:
//! recursion instead of a topological sort, `f64` instead of `f32`,
//! dense conversion matrices written out by hand.
//!
//! Semantics reproduced:
//!
//! - a node's pre-fader signal is the sum of its connections (an input
//!   node takes its source's block); its post-fader signal is the
//!   pre-fader signal times the fader, then balance, pan (a stereo input,
//!   bus or track, with the balance law) or channel matrix;
//! - a change takes effect at the next block: a gain that stays ramps
//!   linearly over that block, `g(n) = g0 + (g1 - g0)(n + 1)/480`; a new
//!   connection ramps up from 0; a removed connection between two
//!   remaining nodes ramps down to 0; a new node starts at its target;
//! - a plan that drops a node fed by an input (or an input) while that
//!   node feeds a node the plan keeps, or replaces such a node by one of
//!   another kind or channel count, first renders the previous plan for
//!   one more block (ADR-0112): the connections out of the dropped nodes
//!   into the kept ones, and into the replaced ones, ramp to 0, and every
//!   node and connection the new plan keeps already ramps to its new
//!   value; the new plan follows from the next block.

use std::collections::{BTreeMap, HashMap};

use openrecord_application::ports::audio_engine::{
    ConnectionPlan, GraphPlan, NodeKey, NodeKind, NodePlan, SourceKey,
};
use openrecord_domain::audio_routing::TapPoint;

const N: usize = 480;
const C: f64 = std::f64::consts::FRAC_1_SQRT_2;

/// Planar `f64` block.
pub type Block = Vec<Vec<f64>>;

/// Identity of a connection between two graphs.
#[derive(Debug, Clone, PartialEq)]
struct ConnId {
    from: NodeKey,
    to: NodeKey,
    tap: TapPoint,
    from_channels: usize,
    to_channels: usize,
    map: Option<Vec<(u8, u8, u32)>>,
}

/// Identity of a node between two graphs.
#[derive(Debug, Clone, Copy, PartialEq)]
struct NodeId {
    key: NodeKey,
    class: u8,
    in_channels: usize,
    out_channels: usize,
}

fn class(kind: &NodeKind) -> u8 {
    match kind {
        NodeKind::Input => 0,
        NodeKind::Balance(_) => 2,
        NodeKind::ChannelMap { .. } => 3,
        _ => 1,
    }
}

fn node_id(node: &NodePlan) -> NodeId {
    NodeId {
        key: node.key,
        class: class(&node.kind),
        in_channels: usize::from(node.layout.channel_count()),
        out_channels: usize::from(node.output_layout().channel_count()),
    }
}

/// The default conversion matrix, `to` rows of `from` columns.
pub fn default_matrix(from: usize, to: usize) -> Vec<Vec<f64>> {
    let mut m = vec![vec![0.0; from]; to];
    if from == to {
        for (i, row) in m.iter_mut().enumerate() {
            row[i] = 1.0;
        }
        return m;
    }
    let stereo_from = |from: usize| -> Vec<Vec<f64>> {
        let mut s = vec![vec![0.0; from]; 2];
        match from {
            1 => {
                s[0][0] = 1.0;
                s[1][0] = 1.0;
            }
            6 | 8 => {
                // FL FR FC LFE BL BR (SL SR)
                s[0][0] = 1.0;
                s[1][1] = 1.0;
                s[0][2] = C;
                s[1][2] = C;
                s[0][4] = C;
                s[1][5] = C;
                if from == 8 {
                    s[0][6] = C;
                    s[1][7] = C;
                }
            }
            _ => {
                s[0][0] = 1.0;
                s[1][1] = 1.0;
            }
        }
        s
    };
    match (from, to) {
        (_, 2) => stereo_from(from),
        (_, 1) => {
            let s = stereo_from(from);
            m[0] = (0..from).map(|i| 0.5 * s[0][i] + 0.5 * s[1][i]).collect();
            m
        }
        (1, _) => {
            m[2][0] = 1.0;
            m
        }
        (2, _) => {
            m[0][0] = 1.0;
            m[1][1] = 1.0;
            m
        }
        (6, 8) => {
            for (i, row) in m.iter_mut().take(6).enumerate() {
                row[i] = 1.0;
            }
            m
        }
        (8, 6) => {
            for (i, row) in m.iter_mut().take(6).enumerate() {
                row[i] = 1.0;
            }
            m[4][6] = C;
            m[5][7] = C;
            m
        }
        _ => panic!("no conversion from {from} to {to} channels"),
    }
}

fn ramp(g0: f64, g1: f64, n: usize) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    let t = (n + 1) as f64 / N as f64;
    g0 + (g1 - g0) * t
}

fn target(gain: f32, muted: bool) -> f64 {
    if muted {
        0.0
    } else {
        f64::from(gain)
    }
}

/// The reference renderer.
#[derive(Debug, Default)]
pub struct Reference {
    plan: GraphPlan,
    /// Fader (and balance) values reached at the end of the last block.
    nodes: Vec<(NodeId, f64, f64)>,
    /// Connection gains reached at the end of the last block.
    connections: Vec<(ConnId, f64)>,
    /// The plan that follows the fade block `plan` describes.
    pending: Option<GraphPlan>,
}

struct Frame<'a> {
    plan: &'a GraphPlan,
    sources: &'a BTreeMap<SourceKey, Block>,
    pre: HashMap<NodeKey, Block>,
    post: HashMap<NodeKey, Block>,
    node_gains: Vec<(NodeId, f64, f64)>,
    conn_gains: Vec<(ConnId, f64)>,
    previous_nodes: &'a [(NodeId, f64, f64)],
    previous_conns: &'a [(ConnId, f64)],
}

impl Reference {
    /// A renderer that starts with `plan` (every node at its target,
    /// every connection already at its gain).
    pub fn new(plan: &GraphPlan) -> Self {
        let mut reference = Self {
            plan: plan.clone(),
            ..Self::default()
        };
        reference.nodes = plan
            .nodes
            .iter()
            .map(|n| {
                let balance = match n.kind {
                    NodeKind::Balance(b) => f64::from(b),
                    _ if n.pannable() => f64::from(n.pan),
                    _ => 0.0,
                };
                (node_id(n), target(n.gain, n.muted), balance)
            })
            .collect();
        reference.connections = plan
            .connections
            .iter()
            .map(|c| (reference.conn_id(c), target(c.gain, c.muted)))
            .collect();
        reference
    }

    /// Use `plan` from the next block on, or from the block after when
    /// the change needs a fade block first.
    pub fn set_plan(&mut self, plan: &GraphPlan) {
        if let Some(pending) = self.pending.take() {
            self.plan = pending;
        }
        match fade_plan(&self.plan, plan) {
            Some(fade) => {
                self.plan = fade;
                self.pending = Some(plan.clone());
            }
            None => self.plan = plan.clone(),
        }
    }

    /// The plan the next block renders.
    pub fn plan(&self) -> &GraphPlan {
        &self.plan
    }

    fn conn_id(&self, c: &ConnectionPlan) -> ConnId {
        conn_id_in(&self.plan, c)
    }

    /// Render one block from the sources' blocks; returns every node's
    /// post-fader signal.
    pub fn render(&mut self, sources: &BTreeMap<SourceKey, Block>) -> HashMap<NodeKey, Block> {
        let mut frame = Frame {
            plan: &self.plan,
            sources,
            pre: HashMap::new(),
            post: HashMap::new(),
            node_gains: Vec::new(),
            conn_gains: Vec::new(),
            previous_nodes: &self.nodes,
            previous_conns: &self.connections,
        };
        for node in &self.plan.nodes {
            frame.post_of(node.key);
        }
        let Frame {
            post,
            node_gains,
            conn_gains,
            ..
        } = frame;
        self.nodes = node_gains;
        self.connections = conn_gains;
        if let Some(next) = self.pending.take() {
            self.plan = next;
        }
        post
    }
}

/// Nodes of `plan` that are inputs or fed by one, directly or not.
fn audible_nodes(plan: &GraphPlan) -> Vec<NodeKey> {
    let mut audible: Vec<NodeKey> = plan
        .nodes
        .iter()
        .filter(|n| n.kind == NodeKind::Input)
        .map(|n| n.key)
        .collect();
    loop {
        let more: Vec<NodeKey> = plan
            .connections
            .iter()
            .filter(|c| audible.contains(&c.from) && !audible.contains(&c.to))
            .map(|c| c.to)
            .collect();
        if more.is_empty() {
            return audible;
        }
        audible.extend(more);
    }
}

/// The fade block between `old` and `new`, if `new` drops a node fed by
/// an input that feeds a node it keeps, or changes the kind or channels
/// of a node fed by an input: `old`'s nodes and connections, each with
/// the values `new` gives it when `new` keeps it, and every connection
/// that fades muted.
fn fade_plan(old: &GraphPlan, new: &GraphPlan) -> Option<GraphPlan> {
    let kept_node = |node: &NodePlan| new.nodes.iter().find(|n| node_id(n) == node_id(node));
    let kept = |key: NodeKey| old.node(key).and_then(kept_node).is_some();
    let replaced = |key: NodeKey| !kept(key) && new.node(key).is_some();
    let audible = audible_nodes(old);
    let fades = |c: &ConnectionPlan| {
        audible.contains(&c.from) && ((!kept(c.from) && kept(c.to)) || replaced(c.to))
    };
    if !old.connections.iter().any(fades) {
        return None;
    }
    let mut fade = old.clone();
    for node in &mut fade.nodes {
        if let Some(next) = kept_node(node) {
            node.gain = next.gain;
            node.muted = next.muted;
            node.pan = next.pan;
            if let (NodeKind::Balance(value), NodeKind::Balance(next)) =
                (&mut node.kind, &next.kind)
            {
                *value = *next;
            }
        }
    }
    for connection in &mut fade.connections {
        if fades(connection) {
            connection.muted = true;
            continue;
        }
        let id = conn_id_in(old, connection);
        let same = new.connections.iter().find(|c| {
            new.node(c.from).is_some() && new.node(c.to).is_some() && conn_id_in(new, c) == id
        });
        if let Some(next) = same {
            connection.gain = next.gain;
            connection.muted = next.muted;
        }
    }
    Some(fade)
}

fn conn_id_in(plan: &GraphPlan, c: &ConnectionPlan) -> ConnId {
    let from = plan.node(c.from).expect("source node");
    let to = plan.node(c.to).expect("destination node");
    let from_channels = match c.tap {
        TapPoint::PreEffects | TapPoint::PreFader => from.layout,
        TapPoint::PostFader => from.output_layout(),
    };
    ConnId {
        from: c.from,
        to: c.to,
        tap: c.tap,
        from_channels: usize::from(from_channels.channel_count()),
        to_channels: usize::from(to.layout.channel_count()),
        map: c.map.as_ref().map(|routes| {
            routes
                .iter()
                .map(|r| (r.to, r.from, r.gain.to_bits()))
                .collect()
        }),
    }
}

impl Frame<'_> {
    fn signal(&mut self, key: NodeKey, tap: TapPoint) -> Block {
        self.post_of(key);
        match tap {
            // No effects here: what is before them is what is after.
            TapPoint::PreEffects | TapPoint::PreFader => self.pre[&key].clone(),
            TapPoint::PostFader => self.post[&key].clone(),
        }
    }

    /// Mix into `pre` the connections into `key` that the plan dropped
    /// since the last block, fading out, while their source still has the
    /// same channels.
    fn add_ghosts(
        &mut self,
        key: NodeKey,
        in_channels: usize,
        incoming: &[ConnectionPlan],
        pre: &mut Block,
    ) {
        // Removed connections into this node whose source remains alike.
        let ghosts: Vec<(ConnId, f64)> = self
            .previous_conns
            .iter()
            .filter(|(p, _)| p.to == key && p.to_channels == in_channels)
            .filter(|(p, _)| !incoming.iter().any(|c| conn_id_in(self.plan, c) == *p))
            .cloned()
            .collect();
        for (cid, g0) in ghosts {
            let Some(from) = self.plan.node(cid.from) else {
                continue;
            };
            let channels = match cid.tap {
                TapPoint::PreEffects | TapPoint::PreFader => from.layout,
                TapPoint::PostFader => from.output_layout(),
            };
            if usize::from(channels.channel_count()) != cid.from_channels {
                continue;
            }
            let source = self.signal(cid.from, cid.tap);
            Self::add(pre, &source, &cid, g0, 0.0);
        }
    }

    fn post_of(&mut self, key: NodeKey) {
        if self.post.contains_key(&key) {
            return;
        }
        let node = self.plan.node(key).expect("node").clone();
        let id = node_id(&node);
        let in_channels = id.in_channels;
        let mut pre = vec![vec![0.0; N]; in_channels];
        if let (NodeKey::Input(source), NodeKind::Input) = (key, &node.kind) {
            if let Some(block) = self.sources.get(&source) {
                for (out, channel) in pre.iter_mut().zip(block) {
                    out.clone_from(channel);
                }
            }
        }
        // Live connections, in plan order.
        let incoming: Vec<ConnectionPlan> = self
            .plan
            .connections
            .iter()
            .filter(|c| c.to == key)
            .cloned()
            .collect();
        for c in &incoming {
            let cid = conn_id_in(self.plan, c);
            let g1 = target(c.gain, c.muted);
            let g0 = self
                .previous_conns
                .iter()
                .find(|(p, _)| *p == cid)
                .map_or(0.0, |(_, g)| *g);
            let source = self.signal(c.from, c.tap);
            Self::add(&mut pre, &source, &cid, g0, g1);
            self.conn_gains.push((cid, g1));
        }
        self.add_ghosts(key, in_channels, &incoming, &mut pre);

        let previous = self.previous_nodes.iter().find(|(p, _, _)| *p == id);
        let f1 = target(node.gain, node.muted);
        let f0 = previous.map_or(f1, |(_, g, _)| *g);
        let mut balance_end = 0.0;
        let post: Block = match &node.kind {
            NodeKind::Balance(b) => {
                let b1 = f64::from(*b);
                let b0 = previous.map_or(b1, |(_, _, b)| *b);
                balance_end = b1;
                let mut out = vec![vec![0.0; N]; 2];
                for n in 0..N {
                    let g = ramp(f0, f1, n);
                    let b = ramp(b0, b1, n);
                    out[0][n] = pre[0][n] * g * (1.0 - b.max(0.0));
                    out[1][n] = pre[1][n] * g * (1.0 + b.min(0.0));
                }
                out
            }
            NodeKind::ChannelMap { output, routes } => {
                let mut out = vec![vec![0.0; N]; usize::from(output.channel_count())];
                for r in routes {
                    for n in 0..N {
                        out[usize::from(r.to)][n] +=
                            pre[usize::from(r.from)][n] * f64::from(r.gain) * ramp(f0, f1, n);
                    }
                }
                out
            }
            _ => {
                let mut out: Block = pre
                    .iter()
                    .map(|channel| {
                        channel
                            .iter()
                            .enumerate()
                            .map(|(n, s)| s * ramp(f0, f1, n))
                            .collect()
                    })
                    .collect();
                // A stereo input, bus or track pans after its fader, with
                // the balance law.
                if node.pannable() {
                    let p1 = f64::from(node.pan);
                    let p0 = previous.map_or(p1, |(_, _, p)| *p);
                    balance_end = p1;
                    for n in 0..N {
                        let p = ramp(p0, p1, n);
                        out[0][n] *= 1.0 - p.max(0.0);
                        out[1][n] *= 1.0 + p.min(0.0);
                    }
                }
                out
            }
        };
        self.node_gains.push((id, f1, balance_end));
        self.pre.insert(key, pre);
        self.post.insert(key, post);
    }

    fn add(pre: &mut Block, source: &Block, cid: &ConnId, g0: f64, g1: f64) {
        let matrix: Vec<(usize, usize, f64)> = if let Some(routes) = &cid.map {
            routes
                .iter()
                .map(|&(o, i, g)| (usize::from(o), usize::from(i), f64::from(f32::from_bits(g))))
                .collect()
        } else {
            let m = default_matrix(cid.from_channels, cid.to_channels);
            let mut out = Vec::new();
            for (o, row) in m.iter().enumerate() {
                for (i, &g) in row.iter().enumerate() {
                    if g != 0.0 {
                        out.push((o, i, g));
                    }
                }
            }
            out
        };
        for (o, i, g) in matrix {
            for n in 0..N {
                pre[o][n] += source[i][n] * g * ramp(g0, g1, n);
            }
        }
    }
}

/// Planar `f32` source blocks as the reference wants them.
pub fn blocks(sources: &[(SourceKey, Vec<Vec<f32>>)]) -> BTreeMap<SourceKey, Block> {
    sources
        .iter()
        .map(|(key, planar)| {
            (
                *key,
                planar
                    .iter()
                    .map(|c| c.iter().map(|s| f64::from(*s)).collect())
                    .collect(),
            )
        })
        .collect()
}

/// Largest absolute difference between an engine block and a reference
/// block.
pub fn max_difference(engine: &[Vec<f32>], reference: &Block) -> f64 {
    assert_eq!(engine.len(), reference.len(), "channel count");
    engine
        .iter()
        .zip(reference)
        .flat_map(|(e, r)| e.iter().zip(r).map(|(e, r)| (f64::from(*e) - r).abs()))
        .fold(0.0, f64::max)
}
