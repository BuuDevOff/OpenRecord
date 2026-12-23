//! The two mixes of a destination that keeps sources live past Instant
//! Delay (`TASK.md` 17.9b; ADR-0243, ADR-0302): the graph of the engine's
//! plan split in a *delayed part*, the destination's mix without the kept
//! inputs, encoded and stored with the video, and a *live part*, its mix
//! of the kept inputs only, read as samples by the mixing lane
//! ([`crate::services::delay_live_audio`]).
//!
//! Both parts go through the destination's own path: the buses, tracks
//! and processors between the inputs and the destination that carry a
//! kept input are copied, faders, connections and effect chains included,
//! once for the delayed part without the kept inputs and once for the live
//! part with them alone. A node no kept input reaches is not copied: the
//! delayed part reads the original. Nothing of the routing itself changes,
//! the destination's own mix included: the two parts are nodes of their
//! own ([`delayed_tap`], [`live_tap`]), so a recording, the monitoring and
//! a destination that streams without a delay hear what they heard.
//!
//! Two limits follow from copying. An effect that is not linear (a
//! compressor on a bus) works on each part alone, so the sum differs from
//! the original where it acted on both. And a compressor keyed by a
//! sidechain keeps its whole key in the delayed part, but in the live part
//! only the kept inputs of it: a delayed source never moves a live level,
//! which would tell when it plays.
//!
//! [`split`] is a pure function of a plan, applied again to every plan of
//! a routing that changes while the stream runs.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use openrecord_domain::audio_routing::{
    BusId, BusKind, DestinationMix, InputId, MixRef, ProcessorId, TapPoint,
};
use openrecord_domain::ids::{AudioTrackId, DestinationId};
use openrecord_media_core::ChannelLayout;

use crate::ports::audio_engine::{
    ChainPlan, ConnectionPlan, GraphPlan, MixPlan, NodeKey, NodeKind, NodePlan, TapId,
};
use crate::services::delay_live_audio::LiveSplit;

/// Marks the identifiers of the copies: no document has one this high.
const COPY: u64 = 1 << 63;
/// Marks the copies of the live part among them.
const LIVE: u64 = 1 << 62;
/// Where the number of the split starts in the identifier of a copy.
const SPLIT_SHIFT: u32 = 48;
/// The most destinations split: their number fits the bits left for it.
pub const MAX_SPLITS: usize = 64;

/// What one destination keeps live.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptByDestination {
    /// The destination.
    pub destination: DestinationId,
    /// The node its mix follows when it has none of its own (the streaming
    /// mix); not read when the plan holds a mix of the destination.
    pub follows: Option<NodeKey>,
    /// The inputs it hears live.
    pub inputs: BTreeSet<InputId>,
}

impl KeptByDestination {
    /// What `split` keeps live for `destination`.
    #[must_use]
    pub fn of(destination: DestinationId, split: &LiveSplit) -> Self {
        Self {
            destination,
            follows: match split.mix {
                DestinationMix::Follow(MixRef::Bus(id)) => Some(NodeKey::Bus(id)),
                DestinationMix::Follow(MixRef::Track(id)) => Some(NodeKey::Track(id)),
                DestinationMix::Custom(_) => None,
            },
            inputs: split.live_inputs().clone(),
        }
    }
}

/// The destination node that carries the delayed part of `destination`.
const fn delayed_node(destination: DestinationId) -> DestinationId {
    DestinationId::from_raw(destination.get() | COPY)
}

/// The tap of the delayed part of `destination` once split.
#[must_use]
pub const fn delayed_tap(destination: DestinationId) -> TapId {
    TapId::Destination(delayed_node(destination))
}

/// The destination node that carries the live part of `destination`.
const fn live_node(destination: DestinationId) -> DestinationId {
    DestinationId::from_raw(destination.get() | COPY | LIVE)
}

/// The tap of the live part of `destination` once split.
#[must_use]
pub const fn live_tap(destination: DestinationId) -> TapId {
    TapId::Destination(live_node(destination))
}

/// Which part a copy belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Delayed,
    Live,
}

/// The key of the copy of `key` for `part` of the split number `index`;
/// inputs and destinations are never copied.
fn copy_key(key: NodeKey, part: Part, index: usize) -> NodeKey {
    let tag = COPY
        | if part == Part::Live { LIVE } else { 0 }
        | ((index as u64) & (MAX_SPLITS as u64 - 1)) << SPLIT_SHIFT;
    match key {
        NodeKey::Bus(id) => NodeKey::Bus(BusId::from_raw(id.get() | tag)),
        NodeKey::Track(id) => NodeKey::Track(AudioTrackId::from_raw(id.get() | tag)),
        NodeKey::Processor(id) => NodeKey::Processor(ProcessorId::from_raw(id.get() | tag)),
        NodeKey::Input(_) | NodeKey::Destination(_) => key,
    }
}

/// The input a node is, if it is one.
fn input_of(key: NodeKey) -> Option<InputId> {
    match key {
        NodeKey::Input(source) => Some(InputId::from_raw(source.0)),
        _ => None,
    }
}

/// Whether a connection of `part` may start at `from`, a node that is not
/// copied: an input belongs to one part, and any other node carries nothing
/// kept live.
fn belongs(from: NodeKey, part: Part, kept: &BTreeSet<InputId>) -> bool {
    match input_of(from) {
        Some(input) => kept.contains(&input) == (part == Part::Live),
        None => part == Part::Delayed,
    }
}

/// What feeds each node of `graph`, over its connections, muted ones
/// included: they can be unmuted while live.
fn feeds(graph: &GraphPlan) -> HashMap<NodeKey, Vec<NodeKey>> {
    let mut feeds: HashMap<NodeKey, Vec<NodeKey>> = HashMap::new();
    for connection in &graph.connections {
        feeds
            .entry(connection.to)
            .or_default()
            .push(connection.from);
    }
    feeds
}

/// Every node `roots` hear, themselves included, sidechain inputs apart:
/// a key is not heard.
fn heard(roots: &[NodeKey], feeds: &HashMap<NodeKey, Vec<NodeKey>>) -> BTreeSet<NodeKey> {
    let mut seen: BTreeSet<NodeKey> = roots.iter().copied().collect();
    let mut stack: Vec<NodeKey> = roots.to_vec();
    while let Some(node) = stack.pop() {
        for from in feeds.get(&node).into_iter().flatten() {
            if seen.insert(*from) {
                stack.push(*from);
            }
        }
    }
    seen
}

/// Split each destination of `splits` in `plan`: [`delayed_tap`] then
/// carries its mix without the inputs it keeps live, and [`live_tap`] its
/// mix of them alone. A destination the plan has no mix for and that
/// follows none gets neither: its taps are silent. Splits past
/// [`MAX_SPLITS`] are left out the same way.
///
/// The plan must still be validated: the copies count in its limits.
pub fn split(plan: &mut MixPlan, splits: &[KeptByDestination]) {
    let MixPlan { graph, effects, .. } = plan;
    let Some(graph) = graph.as_mut() else {
        return;
    };
    for (index, kept) in splits.iter().take(MAX_SPLITS).enumerate() {
        split_one(graph, effects.get_or_insert_with(Vec::new), index, kept);
    }
}

fn destination_node(id: DestinationId) -> NodePlan {
    NodePlan {
        key: NodeKey::Destination(id),
        kind: NodeKind::Destination,
        layout: ChannelLayout::Stereo,
        gain: 1.0,
        muted: false,
        pan: 0.0,
    }
}

/// What lies between the inputs of a destination and its two parts.
struct Way<'a> {
    /// The destination's own node, whose mix is split.
    own: NodeKey,
    /// The number of the split.
    index: usize,
    /// The nodes copied for each part.
    copied: &'a BTreeSet<NodeKey>,
    /// The sidechain inputs copied with them, and what each keys.
    keyed: &'a BTreeMap<NodeKey, NodeKey>,
    /// The inputs kept live.
    kept: &'a BTreeSet<InputId>,
}

impl Way<'_> {
    /// The copy of `node` for `part`, when it is copied.
    fn node(&self, node: &NodePlan, part: Part) -> Option<NodePlan> {
        let kind = if let Some(target) = self.keyed.get(&node.key) {
            NodeKind::Sidechain {
                target: copy_key(*target, part, self.index),
            }
        } else if self.copied.contains(&node.key) {
            match &node.kind {
                // A plan has one Master bus.
                NodeKind::Bus(BusKind::Master) => NodeKind::Bus(BusKind::Submix),
                kind => kind.clone(),
            }
        } else {
            return None;
        };
        Some(NodePlan {
            key: copy_key(node.key, part, self.index),
            kind,
            ..node.clone()
        })
    }

    /// `connection` as `part` has it, its mix going into `end`; `None` when
    /// it carries nothing of the part.
    fn connection(
        &self,
        connection: &ConnectionPlan,
        part: Part,
        end: DestinationId,
    ) -> Option<ConnectionPlan> {
        let keys = self.keyed.contains_key(&connection.to);
        let to = if connection.to == self.own {
            NodeKey::Destination(end)
        } else if keys || self.copied.contains(&connection.to) {
            copy_key(connection.to, part, self.index)
        } else {
            return None;
        };
        let from = connection.from;
        let from = if keys && part == Part::Delayed {
            // The whole key, read from the originals.
            from
        } else if self.copied.contains(&from) {
            copy_key(from, part, self.index)
        } else if belongs(from, part, self.kept) {
            from
        } else {
            return None;
        };
        Some(ConnectionPlan {
            from,
            to,
            ..connection.clone()
        })
    }
}

fn split_one(
    graph: &mut GraphPlan,
    effects: &mut Vec<ChainPlan>,
    index: usize,
    kept: &KeptByDestination,
) {
    let own = NodeKey::Destination(kept.destination);
    // What the destination hears: its own mix, or the one it follows.
    let mix: Vec<ConnectionPlan> = if graph.node(own).is_some() {
        graph
            .connections
            .iter()
            .filter(|connection| connection.to == own)
            .cloned()
            .collect()
    } else {
        let Some(followed) = kept.follows.filter(|node| graph.node(*node).is_some()) else {
            return;
        };
        vec![ConnectionPlan {
            from: followed,
            to: own,
            tap: TapPoint::PostFader,
            gain: 1.0,
            muted: false,
            map: None,
        }]
    };
    let feeds = feeds(graph);
    let roots: Vec<NodeKey> = mix.iter().map(|connection| connection.from).collect();
    let heard_here = heard(&roots, &feeds);
    // The nodes on the way that carry a kept input: the only ones copied.
    let copied: BTreeSet<NodeKey> = heard_here
        .iter()
        .copied()
        .filter(|node| input_of(*node).is_none())
        .filter(|node| {
            heard(&[*node], &feeds)
                .into_iter()
                .filter_map(input_of)
                .any(|input| kept.inputs.contains(&input))
        })
        .collect();
    // The sidechain inputs that key a copied node are copied with it, and
    // what feeds them is read from the originals.
    let keyed: BTreeMap<NodeKey, NodeKey> = graph
        .nodes
        .iter()
        .filter_map(|node| match node.kind {
            NodeKind::Sidechain { target } if copied.contains(&target) => Some((node.key, target)),
            _ => None,
        })
        .collect();

    let ends = [
        (Part::Delayed, delayed_node(kept.destination)),
        (Part::Live, live_node(kept.destination)),
    ];
    let way = Way {
        own,
        index,
        copied: &copied,
        keyed: &keyed,
        kept: &kept.inputs,
    };
    let mut nodes: Vec<NodePlan> = ends.iter().map(|(_, id)| destination_node(*id)).collect();
    let mut connections = Vec::new();
    let mut chains = Vec::new();
    for (part, end) in ends {
        nodes.extend(graph.nodes.iter().filter_map(|node| way.node(node, part)));
        let inner = graph
            .connections
            .iter()
            .filter(|connection| connection.to != own);
        connections.extend(
            mix.iter()
                .chain(inner)
                .filter_map(|connection| way.connection(connection, part, end)),
        );
        chains.extend(
            effects
                .iter()
                .filter(|chain| copied.contains(&chain.key))
                .map(|chain| ChainPlan {
                    key: copy_key(chain.key, part, index),
                    chain: chain.chain.clone(),
                }),
        );
    }
    graph.nodes.extend(nodes);
    graph.connections.extend(connections);
    effects.extend(chains);
}

#[cfg(test)]
mod tests;
