//! Monitoring latency of the running engine (ADR-0113).
//!
//! The output term is the monitor device's buffer, as checked by
//! [`resolve_monitor_output`](openrecord_application::services::audio_plan::monitoring::resolve_monitor_output).
//! A [`MonitorOutput`](crate::MonitorOutput) (ADR-0199) adds the priming
//! of its ring,
//! [`MonitorOutputRequest::ring_latency`](openrecord_application::ports::audio_engine::MonitorOutputRequest::ring_latency),
//! which is not counted here. Everything else comes from what the
//! engine runs.

use std::collections::HashMap;
use std::time::Duration;

use openrecord_application::ports::audio::BufferSize;
use openrecord_application::ports::audio_engine::{AudioEnginePort, GraphPlan, SourceKey};
use openrecord_application::services::audio_plan::monitoring::{
    monitor_path_latencies, PathLatency,
};
use openrecord_domain::audio_routing::BusId;

use crate::engine::AudioEngine;

impl AudioEngine {
    /// The latency of every path from a source to the Monitor bus
    /// `monitor` of `graph`: each source's device period as its stream
    /// reports it, the engine's fixed latency, one block, the effect
    /// chains the engine runs on the slowest route, and `output`, the
    /// monitor's buffer. `graph` is the graph of the plan last applied.
    /// Called off the real-time thread; it reads the engine's counters.
    #[must_use]
    pub fn monitor_latencies(
        &self,
        graph: &GraphPlan,
        monitor: BusId,
        output: Option<BufferSize>,
    ) -> Vec<PathLatency> {
        let metrics = self.metrics();
        let periods: HashMap<SourceKey, Duration> = metrics
            .sources
            .iter()
            .filter_map(|s| s.format.map(|f| (s.key, f.device_period)))
            .collect();
        monitor_path_latencies(
            graph,
            monitor,
            &|source| periods.get(&source).copied(),
            &|node| self.effect_chain_latency(node).unwrap_or(0),
            metrics.latency,
            output,
        )
    }
}
