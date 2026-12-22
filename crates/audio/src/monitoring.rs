//! Monitoring latency of the running engine (ADR-0113).
//!
//! The output term is the monitor device's buffer, as checked by
//! [`resolve_monitor_output`](openrecord_application::services::audio_plan::monitoring::resolve_monitor_output).
//! A [`MonitorOutput`](crate::MonitorOutput) (ADR-0199) adds the priming
//! of its ring,
//! [`MonitorOutputRequest::ring_latency`](openrecord_application::ports::audio_engine::MonitorOutputRequest::ring_latency),
//! which is not counted here. Everything else comes from what the
//! engine runs, the delays of latency compensation included (ADR-0200):
//! every path into the Monitor bus reaches it as late as the slowest one,
//! so a dry input is heard as late as a processed one beside it.

use std::collections::HashMap;
use std::time::Duration;

use openrecord_application::ports::audio::endpoint_details::frames_to_duration;
use openrecord_application::ports::audio::BufferSize;
use openrecord_application::ports::audio_engine::{
    AudioEnginePort, GraphPlan, NodeKey, SourceKey, ENGINE_SAMPLE_RATE,
};
use openrecord_application::services::audio_plan::monitoring::{
    monitor_path_latencies, PathLatency,
};
use openrecord_domain::audio_routing::BusId;

use crate::engine::AudioEngine;

impl AudioEngine {
    /// The latency of every path from a source to the Monitor bus
    /// `monitor` of `graph`: each source's device period as its stream
    /// reports it, the engine's fixed latency, one block, the effect
    /// chains the engine runs on the slowest route, raised to the
    /// latency compensation's alignment of every path into the bus, and
    /// `output`, the monitor's buffer. `graph` is the graph of the plan
    /// last applied. Called off the real-time thread; it reads the
    /// engine's counters.
    #[must_use]
    pub fn monitor_latencies(
        &self,
        graph: &GraphPlan,
        monitor: BusId,
        output: Option<BufferSize>,
    ) -> Vec<PathLatency> {
        let aligned = self
            .path_latency(NodeKey::Bus(monitor))
            .and_then(|frames| u32::try_from(frames).ok())
            .map(|frames| frames_to_duration(frames, ENGINE_SAMPLE_RATE));
        let metrics = self.metrics();
        let periods: HashMap<SourceKey, Duration> = metrics
            .sources
            .iter()
            .filter_map(|s| s.format.map(|f| (s.key, f.device_period)))
            .collect();
        let mut paths = monitor_path_latencies(
            graph,
            monitor,
            &|source| periods.get(&source).copied(),
            &|node| self.effect_chain_latency(node).unwrap_or(0),
            metrics.latency,
            output,
        );
        if let Some(aligned) = aligned {
            for path in &mut paths {
                let wait = aligned.saturating_sub(path.effects);
                path.effects += wait;
                path.processing += wait;
            }
        }
        paths
    }
}
