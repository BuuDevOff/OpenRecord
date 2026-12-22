//! Routing node kinds beyond buses and gain stages (ADR-0200): channel
//! splitters and mergers, sidechain inputs, conditional routing nodes,
//! and the kinds modelled but not available yet (network inputs,
//! physical and virtual outputs).
//!
//! The rules here are the part of [`GraphPlan::validate`] that concerns
//! these kinds; a plan that breaks one never reaches the engine.

use std::collections::{HashMap, HashSet};
use std::fmt;

use super::{invalid, AudioEngineError, GraphPlan, NodeKey, NodeKind, NodePlan};

/// A state of the application that a [`NodeKind::Conditional`] node
/// follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RoutingCondition {
    /// A recording is running.
    Recording,
    /// The program is live on at least one destination.
    Live,
}

impl RoutingCondition {
    /// Every condition, in a fixed order.
    pub const ALL: [Self; 2] = [Self::Recording, Self::Live];

    /// Position of the condition in [`Self::ALL`].
    #[must_use]
    pub fn index(self) -> usize {
        match self {
            Self::Recording => 0,
            Self::Live => 1,
        }
    }
}

impl fmt::Display for RoutingCondition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Recording => "recording",
            Self::Live => "live",
        })
    }
}

/// Refuse the kinds that are modelled but not available yet.
pub(super) fn check_available(node: &NodePlan) -> Result<(), AudioEngineError> {
    let what = match node.kind {
        NodeKind::NetworkInput => "network input",
        NodeKind::PhysicalOutput => "physical output",
        NodeKind::VirtualOutput => "virtual output",
        _ => return Ok(()),
    };
    Err(invalid(format!(
        "node {}: {what} nodes are not available yet",
        node.key
    )))
}

impl GraphPlan {
    /// Each sidechain input and the node it keys, in node order. The
    /// sidechain renders first: the render order and loop detection count
    /// these pairs as edges besides the connections. Latency planning
    /// carries no latency along them: the key path is not compensated.
    pub fn sidechain_edges(&self) -> impl Iterator<Item = (NodeKey, NodeKey)> + '_ {
        self.nodes.iter().filter_map(|node| match node.kind {
            NodeKind::Sidechain { target } => Some((node.key, target)),
            _ => None,
        })
    }

    /// Check the rules of splitters, mergers and sidechain inputs; every
    /// connection has been checked on its own already.
    pub(super) fn check_node_kinds(
        &self,
        index: &HashMap<NodeKey, usize>,
    ) -> Result<(), AudioEngineError> {
        let mut keyed = HashSet::new();
        for node in &self.nodes {
            let NodeKind::Sidechain { target } = node.kind else {
                continue;
            };
            let key = node.key;
            if target == key || !index.contains_key(&target) {
                return Err(invalid(format!(
                    "sidechain input {key} keys {target}, which is not another node of the graph"
                )));
            }
            if !keyed.insert(target) {
                return Err(invalid(format!("node {target} has two sidechain inputs")));
            }
        }
        // Channels already read out of each splitter, and already written
        // into each merger.
        let mut read: HashMap<NodeKey, u8> = HashMap::new();
        let mut written: HashMap<NodeKey, u8> = HashMap::new();
        for connection in &self.connections {
            let from = &self.nodes[index[&connection.from]];
            let to = &self.nodes[index[&connection.to]];
            if let NodeKind::Sidechain { target } = from.kind {
                return Err(invalid(format!(
                    "sidechain input {} feeds {}: it only keys {target}",
                    from.key, to.key
                )));
            }
            if from.kind == NodeKind::Splitter {
                let channels = mask(connection.map.as_deref(), |r| r.from).ok_or_else(|| {
                    invalid(format!(
                        "{} -> {}: a connection out of a splitter names the channels it reads",
                        from.key, to.key
                    ))
                })?;
                let seen = read.entry(from.key).or_default();
                if *seen & channels != 0 {
                    return Err(invalid(format!(
                        "{} -> {}: another connection out of the splitter reads the same channel",
                        from.key, to.key
                    )));
                }
                *seen |= channels;
            }
            if to.kind == NodeKind::Merger {
                let channels = mask(connection.map.as_deref(), |r| r.to).ok_or_else(|| {
                    invalid(format!(
                        "{} -> {}: a connection into a merger names the channels it writes",
                        from.key, to.key
                    ))
                })?;
                let seen = written.entry(to.key).or_default();
                if *seen & channels != 0 {
                    return Err(invalid(format!(
                        "{} -> {}: another connection into the merger writes the same channel",
                        from.key, to.key
                    )));
                }
                *seen |= channels;
            }
        }
        Ok(())
    }
}

/// The channels a map names on one side, as bits; `None` without an
/// explicit, non-empty map. Channels were checked to be below 8.
fn mask(
    map: Option<&[openrecord_domain::audio_routing::ChannelRoute]>,
    side: impl Fn(&openrecord_domain::audio_routing::ChannelRoute) -> u8,
) -> Option<u8> {
    let map = map.filter(|m| !m.is_empty())?;
    Some(map.iter().fold(0_u8, |bits, route| {
        bits | 1_u8.checked_shl(u32::from(side(route))).unwrap_or(0)
    }))
}

#[cfg(test)]
mod tests;
