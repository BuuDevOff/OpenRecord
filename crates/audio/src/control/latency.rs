//! The latency compensation the engine runs (ADR-0156, ADR-0200).
//!
//! Before a graph is compiled, the control thread plans its delays with
//! the application's planner
//! ([`plan_latency_compensation`]), from the latency of every effect
//! chain the engine runs:
//!
//! - each connection is delayed so that every path into a node arrives
//!   with the same latency (a bus summing a voice through a lookahead
//!   limiter and music without one does not comb-filter);
//! - the **outputs**, every track and destination mix, are padded to the
//!   latency of the slowest of them, so tracks recorded or streamed side
//!   by side stay aligned to the sample. The padding delays what the
//!   output delivers to its taps only: a track that feeds a destination
//!   mix (a destination following a track) feeds it unpadded, so the
//!   padding moves no other path and the plan's figures hold. The Monitor
//!   bus and every other bus are never padded: they should be heard as
//!   early as they can.
//!
//! The compiler turns these figures into delay lines
//! ([`crate::graph::compiled::DelayLine`]). What is not done: the
//! timestamps of what the taps deliver are not moved back by the common
//! latency, so the outputs share one latency against the video instead
//! of none.

use std::collections::HashMap;

use openrecord_application::ports::audio_engine::{AudioEngineError, GraphPlan, NodeKey, NodeKind};
use openrecord_application::services::audio_plan::latency::{
    plan_latency_compensation, LatencyPlan,
};

use crate::graph::compile::Delays;

/// The delays of one graph and the latencies they give.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Compensation {
    /// What the compiler turns into delay lines.
    pub delays: Delays,
    /// The planner's figures, before the outputs are padded.
    pub plan: LatencyPlan,
    /// The latency every padded output leaves with.
    pub output_latency: usize,
}

impl Compensation {
    /// The latency of what node `key` delivers to its taps, its padding
    /// included, in samples at 48 kHz.
    #[must_use]
    pub fn latency(&self, key: NodeKey) -> Option<usize> {
        let node = self.plan.node(key)?;
        let padding = self.delays.outputs.get(&key).copied().unwrap_or(0);
        Some(node.output + padding)
    }
}

/// The outputs of `graph` lined up with one another: its tracks and
/// destination mixes, in node order.
#[must_use]
pub fn aligned_outputs(graph: &GraphPlan) -> Vec<NodeKey> {
    graph
        .nodes
        .iter()
        .filter(|n| matches!(n.kind, NodeKind::Track | NodeKind::Destination))
        .map(|n| n.key)
        .collect()
}

/// Plan the delays of `graph`, whose node `key` has latency `own(key)`
/// (its effect chain's).
///
/// # Errors
///
/// [`AudioEngineError::InvalidPlan`] when the graph would need a delay
/// longer than the planner's limit: the plan is refused and the running
/// graph keeps playing.
pub fn compensate(
    graph: &GraphPlan,
    own: &dyn Fn(NodeKey) -> usize,
) -> Result<Compensation, AudioEngineError> {
    let refuse =
        |error: openrecord_application::services::audio_plan::latency::LatencyPlanError| {
            AudioEngineError::InvalidPlan(format!("latency compensation: {error}"))
        };
    let plan = plan_latency_compensation(graph, own).map_err(refuse)?;
    let alignment = plan.align(&aligned_outputs(graph)).map_err(refuse)?;
    let connections: HashMap<(NodeKey, NodeKey), usize> = plan
        .connections
        .iter()
        .filter(|c| c.frames > 0)
        .map(|c| ((c.from, c.to), c.frames))
        .collect();
    let outputs: HashMap<NodeKey, usize> = alignment
        .padding
        .iter()
        .copied()
        .filter(|&(_, frames)| frames > 0)
        .collect();
    Ok(Compensation {
        delays: Delays {
            connections,
            outputs,
        },
        plan,
        output_latency: alignment.latency,
    })
}
