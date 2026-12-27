//! Latency compensation between paths of the mix graph (ADR-0156,
//! proposed).
//!
//! An effect chain delays what its node sends by its latency (ADR-0071):
//! a lookahead limiter by its lookahead, the noise suppressor by one
//! frame, and a plugin hosted out of process by its own latency plus the
//! block it works behind (ADR-0064). Where two paths with different
//! latencies meet, at a bus that sums them or at two tracks recorded
//! side by side, the faster path must wait for the slower one, or the
//! sum comb-filters and the tracks drift apart by a constant offset.
//!
//! [`plan_latency_compensation`] computes, off the real-time thread, the
//! delay line each connection needs:
//!
//! - an input node's signal has latency 0: the sources are already
//!   aligned with one another on the media clock by their capture
//!   timestamps (ADR-0020);
//! - a node's **arrival** latency is the largest **output** latency among
//!   the nodes that feed it (0 for a node fed by none), and its output
//!   latency is its arrival plus its own (its effect chain's);
//! - each connection is delayed by its target's arrival minus the
//!   latency of what it reads, so every path into a node arrives together.
//!
//! Every path from a node with no input to a node then has the same
//! latency, that node's output latency; the tests check this against an
//! enumeration of every path.
//!
//! Choices:
//!
//! - **Muted connections count.** Mute is a gain the engine changes in
//!   place; if a muted path were left out, unmuting it would move the
//!   delays of its neighbours while they play. The monitoring latency of
//!   ADR-0113 leaves muted connections out because it reports what is
//!   heard now; this plans what may be heard without a new graph.
//! - **Only a pre-effects tap leaves the node's latency out** (ADR-0352).
//!   A chain runs on the node's pre-fader signal once its connections are
//!   summed, so its pre-fader and post-fader sends both carry its latency;
//!   a connection that reads the node before its effects carries what
//!   arrived, and waits for the processed one where the two meet.
//! - **Outputs read side by side** (the tracks of one recording, the
//!   tracks of one stream) are aligned by [`LatencyPlan::align`], which
//!   pads each to the slowest of them and reports that common latency;
//!   the timestamps of what they carry are moved back by it, so audio
//!   stays on the video (ADR-0020). The Monitor bus is not aligned with
//!   anything: it should hear as early as it can.
//! - **Bounded delays.** No connection and no output is padded by more
//!   than [`MAX_COMPENSATION_FRAMES`], so the engine can size its delay
//!   lines before a graph reaches the mixer; a plan that needs more is
//!   refused with the connection named.
//!
//! The engine runs these delays (ADR-0200): it plans them before every
//! graph it compiles and turns each into a delay line on its connection,
//! and the padding of its outputs into a delay line on the output.

use std::collections::HashMap;

use openrecord_domain::audio_routing::TapPoint;
use thiserror::Error;

use crate::ports::audio_engine::{GraphPlan, NodeKey, ENGINE_SAMPLE_RATE};

/// The longest delay given to one connection or one output: one second
/// at 48 kHz.
pub const MAX_COMPENSATION_FRAMES: usize = ENGINE_SAMPLE_RATE as usize;

/// The latency of one node's signal, in samples at 48 kHz.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeLatency {
    /// The node.
    pub key: NodeKey,
    /// Latency of the signal summed at its input, after the delays of
    /// its connections.
    pub arrival: usize,
    /// Latency of what it sends: its arrival plus its own latency.
    pub output: usize,
}

/// The delay line a connection needs, in samples at 48 kHz.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectionDelay {
    /// Source node.
    pub from: NodeKey,
    /// Target node.
    pub to: NodeKey,
    /// The point of the source it reads: two connections may join two
    /// nodes, one per point.
    pub tap: TapPoint,
    /// Delay to add on the connection; 0 on the slowest path into `to`.
    pub frames: usize,
}

/// Latencies and compensating delays of a graph.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LatencyPlan {
    /// Every node, in the graph's node order.
    pub nodes: Vec<NodeLatency>,
    /// Every connection, in the graph's connection order.
    pub connections: Vec<ConnectionDelay>,
}

/// Outputs padded to one latency.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputAlignment {
    /// The latency every output leaves with: the slowest one's.
    pub latency: usize,
    /// The delay to add after each output, in the order asked.
    pub padding: Vec<(NodeKey, usize)>,
}

/// Why a graph cannot be compensated.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LatencyPlanError {
    /// The graph is not valid ([`GraphPlan::validate`]).
    #[error("the graph is not valid: {0}")]
    InvalidGraph(String),
    /// A connection would need a delay line longer than the limit.
    #[error(
        "{from} -> {to} would need a delay of {frames} samples, \
         at most {MAX_COMPENSATION_FRAMES} are compensated"
    )]
    DelayTooLong {
        /// Source node.
        from: NodeKey,
        /// Target node.
        to: NodeKey,
        /// The delay it would need.
        frames: usize,
    },
    /// An output would need padding longer than the limit.
    #[error(
        "{node} would need a delay of {frames} samples to line up with \
         the other outputs, at most {MAX_COMPENSATION_FRAMES} are compensated"
    )]
    OutputTooEarly {
        /// The output.
        node: NodeKey,
        /// The padding it would need.
        frames: usize,
    },
    /// An output asked to be aligned is not in the graph.
    #[error("node {0} is not in the graph")]
    UnknownNode(NodeKey),
}

/// Plan the delay of every connection of `graph` so that every path
/// into a node arrives with the same latency.
///
/// `node_frames` gives a node's own latency in samples at 48 kHz: its
/// effect chain's ([`crate::ports::audio_engine::ChainPlan`]), including
/// the block of a plugin that works one block behind.
///
/// # Errors
///
/// [`LatencyPlanError::InvalidGraph`] for a graph that
/// [`GraphPlan::validate`] refuses (a loop, a missing node), and
/// [`LatencyPlanError::DelayTooLong`] when a connection would need more
/// than [`MAX_COMPENSATION_FRAMES`].
pub fn plan_latency_compensation(
    graph: &GraphPlan,
    node_frames: &dyn Fn(NodeKey) -> usize,
) -> Result<LatencyPlan, LatencyPlanError> {
    let order = graph
        .validate(&[])
        .map_err(|error| LatencyPlanError::InvalidGraph(error.to_string()))?;
    let index: HashMap<NodeKey, usize> = graph
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.key, i))
        .collect();
    // Validation checked that both ends of every connection exist.
    let ends: Vec<(usize, usize)> = graph
        .connections
        .iter()
        .map(|c| (index[&c.from], index[&c.to]))
        .collect();
    let mut feeders: Vec<Vec<(usize, TapPoint)>> = vec![Vec::new(); graph.nodes.len()];
    for (connection, &(from, to)) in graph.connections.iter().zip(&ends) {
        feeders[to].push((from, connection.tap));
    }
    let mut arrival = vec![0_usize; graph.nodes.len()];
    let mut output = vec![0_usize; graph.nodes.len()];
    for &node in &order {
        // In topological order every feeder's output is already known.
        arrival[node] = feeders[node]
            .iter()
            .map(|&(from, tap)| tapped(tap, arrival[from], output[from]))
            .max()
            .unwrap_or(0);
        output[node] = arrival[node].saturating_add(node_frames(graph.nodes[node].key));
    }
    let mut connections = Vec::with_capacity(graph.connections.len());
    for (connection, &(from, to)) in graph.connections.iter().zip(&ends) {
        let frames = arrival[to] - tapped(connection.tap, arrival[from], output[from]);
        if frames > MAX_COMPENSATION_FRAMES {
            return Err(LatencyPlanError::DelayTooLong {
                from: connection.from,
                to: connection.to,
                frames,
            });
        }
        connections.push(ConnectionDelay {
            from: connection.from,
            to: connection.to,
            tap: connection.tap,
            frames,
        });
    }
    let nodes = graph
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| NodeLatency {
            key: n.key,
            arrival: arrival[i],
            output: output[i],
        })
        .collect();
    Ok(LatencyPlan { nodes, connections })
}

/// The latency of what a connection reads at `tap` of a node whose signal
/// arrives with latency `arrival` and leaves with `output`.
fn tapped(tap: TapPoint, arrival: usize, output: usize) -> usize {
    match tap {
        TapPoint::PreEffects => arrival,
        TapPoint::PreFader | TapPoint::PostFader => output,
    }
}

impl LatencyPlan {
    /// The latency of node `key`, if it is in the graph.
    #[must_use]
    pub fn node(&self, key: NodeKey) -> Option<NodeLatency> {
        self.nodes.iter().copied().find(|n| n.key == key)
    }

    /// The delay of the connection from `from` to `to` that reads `from`
    /// at `tap`, if there is one.
    #[must_use]
    pub fn link_delay(&self, from: NodeKey, to: NodeKey, tap: TapPoint) -> Option<usize> {
        self.connections
            .iter()
            .find(|c| (c.from, c.to, c.tap) == (from, to, tap))
            .map(|c| c.frames)
    }

    /// The delay of the connection from `from` to `to`, if there is one;
    /// of the first when several join them.
    #[must_use]
    pub fn delay(&self, from: NodeKey, to: NodeKey) -> Option<usize> {
        self.connections
            .iter()
            .find(|c| c.from == from && c.to == to)
            .map(|c| c.frames)
    }

    /// The samples of delay line the plan needs in all, per channel.
    #[must_use]
    pub fn total_delay_frames(&self) -> usize {
        self.connections
            .iter()
            .fold(0, |sum, c| sum.saturating_add(c.frames))
    }

    /// Pad `outputs`, read side by side (the tracks of one recording),
    /// to the latency of the slowest. Nothing to align gives latency 0.
    ///
    /// # Errors
    ///
    /// [`LatencyPlanError::UnknownNode`] for an output not in the
    /// graph, [`LatencyPlanError::OutputTooEarly`] when one would need
    /// more than [`MAX_COMPENSATION_FRAMES`].
    pub fn align(&self, outputs: &[NodeKey]) -> Result<OutputAlignment, LatencyPlanError> {
        let latencies = outputs
            .iter()
            .map(|&key| {
                self.node(key)
                    .map(|n| (key, n.output))
                    .ok_or(LatencyPlanError::UnknownNode(key))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let latency = latencies.iter().map(|&(_, l)| l).max().unwrap_or(0);
        let mut padding = Vec::with_capacity(latencies.len());
        for (node, output) in latencies {
            let frames = latency - output;
            if frames > MAX_COMPENSATION_FRAMES {
                return Err(LatencyPlanError::OutputTooEarly { node, frames });
            }
            padding.push((node, frames));
        }
        Ok(OutputAlignment { latency, padding })
    }
}

#[cfg(test)]
mod tests;
