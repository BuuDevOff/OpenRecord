//! Monitoring: the device the Monitor bus plays on, buffer sizes, the
//! latency of each path to the monitor and feedback prevention
//! (ADR-0113).
//!
//! - **Buffer sizes** (device periods, not the capacity of a shared
//!   buffer) are checked against the range the endpoint reports
//!   ([`validate_buffer_size`]). An input period must also fit in the
//!   engine's fixed latency, or the mixer renders its blocks before the
//!   input's packets arrive.
//! - **Latency** of a path from a source to the Monitor bus
//!   ([`monitor_path_latencies`]) is the input's device period, the rest
//!   of the engine's fixed wait, one engine block, the effect chains on
//!   the longest route, and the output buffer. Blocks are stamped with
//!   their capture time and rendered once their end is `latency` old,
//!   so the engine's wait already covers the input period: the two are
//!   not added, the larger counts.
//! - **Feedback**: a source that records the monitor's own output
//!   (loopback of the monitor device), or a microphone of the physical
//!   device the monitor plays on, must not reach the Monitor bus
//!   ([`feedback_risks`]). [`guard_monitor_bus`] mutes every connection
//!   into the Monitor bus that carries such a source. A connection from a
//!   bus that mixes it with other sources is muted too, and those
//!   sources are named: one source cannot be taken out of a mixed bus.
//!   Recording and streaming are never changed. The check runs on
//!   resolved endpoints, so it must run again when a default device
//!   changes, and on the endpoints the engine still records when a
//!   switch to another failed ([`feedback_risks_recording`]).

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::time::Duration;

use openrecord_domain::audio_routing::{BusId, RoutingDocument, TapPoint};
use thiserror::Error;

use crate::ports::audio::endpoint_details::frames_to_duration;
use crate::ports::audio::{
    resolve_endpoint, AudioDeviceBackend, AudioDeviceError, AudioEndpointId, AudioEndpointInfo,
    AudioFlow, BufferSize, BufferSizeError, BufferSizeRange, DeviceRef, EndpointSelector,
    PhysicalDeviceId, StreamMode,
};
use crate::ports::audio_engine::{
    GraphPlan, MixPlan, MonitorOutputRequest, NodeKey, NodeKind, SourceKey, SourcePlan,
    ENGINE_BLOCK_FRAMES, ENGINE_SAMPLE_RATE,
};

// ---------------------------------------------------------------------------
// Buffer sizes
// ---------------------------------------------------------------------------

/// Which side of the mixer a buffer is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BufferRole {
    /// A device the engine reads (a microphone, a loopback).
    Input,
    /// A device the engine plays on (the monitor).
    Output,
}

/// Check a buffer size setting against the range an endpoint reports.
///
/// `frames` is the size asked for, `None` for the device's default.
/// Returns `None` when the device reports no range and none was asked:
/// the size is then unknown.
///
/// # Errors
///
/// What [`BufferSizeRange::check`] refuses;
/// [`BufferSizeError::RangeUnknown`] for an explicit size on a device
/// that reports no range; [`BufferSizeError::LongerThanEngineLatency`]
/// for an input period, default included, longer than `engine_latency`.
pub fn validate_buffer_size(
    range: Option<&BufferSizeRange>,
    role: BufferRole,
    frames: Option<u32>,
    engine_latency: Duration,
) -> Result<Option<BufferSize>, BufferSizeError> {
    let size = match (range, frames) {
        (None, None) => return Ok(None),
        (None, Some(_)) => return Err(BufferSizeError::RangeUnknown),
        (Some(range), None) => {
            if !range.is_well_formed() {
                return Err(BufferSizeError::InvalidRange);
            }
            range.default_size()
        }
        (Some(range), Some(frames)) => range.check(frames)?,
    };
    if role == BufferRole::Input && size.duration() > engine_latency {
        return Err(BufferSizeError::LongerThanEngineLatency {
            period: size.duration(),
            latency: engine_latency,
        });
    }
    Ok(Some(size))
}

// ---------------------------------------------------------------------------
// The monitor output
// ---------------------------------------------------------------------------

/// The device the routing's monitoring bus plays on: the device its
/// monitoring route names, the default playback device when it names
/// none (as [`monitor_feedback`](openrecord_domain::audio_routing::monitor_feedback)
/// assumes).
#[must_use]
pub fn monitoring_device(document: &RoutingDocument) -> EndpointSelector {
    let device = document.routes.monitoring.device.as_ref();
    device.map_or(
        EndpointSelector::Default(AudioFlow::Render),
        playback_selector,
    )
}

/// The playback device `device` remembers.
#[must_use]
pub fn playback_selector(device: &openrecord_domain::audio_routing::DeviceRef) -> EndpointSelector {
    EndpointSelector::Device(DeviceRef {
        flow: AudioFlow::Render,
        id: AudioEndpointId::new(device.endpoint_id.clone()),
        name_hint: device.name_hint.clone(),
    })
}

/// Every bus the routing plays on a device: the monitoring bus
/// ([`monitor_output_request`]) first, once for each of its devices
/// (ADR-0361), then each device output whose device was chosen
/// (ADR-0323). A bus on several devices has as many requests, each with
/// another device. The same rules hold for all: what would
/// feed back is kept off the bus before its device opens.
#[must_use]
pub fn output_requests(document: &RoutingDocument) -> Vec<MonitorOutputRequest> {
    let outputs = document.routes.device_outputs.iter();
    let monitor = document.monitoring_bus().map(|bus| bus.id);
    let also = document.routes.monitoring.also.iter();
    monitor_output_request(document)
        .into_iter()
        .chain(monitor.into_iter().flat_map(|bus| {
            also.clone()
                .map(move |device| MonitorOutputRequest::new(bus, playback_selector(device)))
        }))
        .chain(
            outputs.map(|output| {
                MonitorOutputRequest::new(output.bus, playback_selector(&output.device))
            }),
        )
        .collect()
}

/// The monitor output the routing asks for (ADR-0199): its monitoring
/// bus played on [`monitoring_device`], with the default buffering.
/// `None` when the routing names no monitoring bus.
///
/// Before the output is opened, [`resolve_monitor_output`] on its device
/// and [`guard_monitoring`] keep what would feed back off the bus.
#[must_use]
pub fn monitor_output_request(document: &RoutingDocument) -> Option<MonitorOutputRequest> {
    let bus = document.monitoring_bus()?.id;
    Some(MonitorOutputRequest::new(bus, monitoring_device(document)))
}

/// The device the Monitor bus plays on, resolved, with its buffer.
///
/// What latency and feedback are computed against, and what a monitor
/// output opens ([`AudioEnginePort::open_monitor_output`](crate::ports::audio_engine::AudioEnginePort::open_monitor_output),
/// ADR-0199).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorOutput {
    /// The render endpoint.
    pub endpoint: AudioEndpointInfo,
    /// Whether a remembered device was found by its name only.
    pub matched_by_name: bool,
    /// The output buffer; `None` when the device reports no range and
    /// none was asked for.
    pub buffer: Option<BufferSize>,
    /// The physical device the endpoint belongs to, when known.
    pub physical_device: Option<PhysicalDeviceId>,
}

/// Why a monitor output was refused.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MonitorError {
    /// The device cannot be used.
    #[error(transparent)]
    Device(#[from] AudioDeviceError),
    /// The buffer size cannot be used.
    #[error(transparent)]
    Buffer(#[from] BufferSizeError),
}

/// Resolve the monitor device `device` and check `buffer_frames` (`None`
/// for the device's default) against the sizes it accepts.
///
/// # Errors
///
/// [`MonitorError::Device`] when the selector resolves to nothing or to
/// a capture endpoint ([`AudioDeviceError::WrongFlow`]), or the backend
/// fails; [`MonitorError::Buffer`] when the size is refused.
pub fn resolve_monitor_output(
    backend: &dyn AudioDeviceBackend,
    device: &EndpointSelector,
    buffer_frames: Option<u32>,
) -> Result<MonitorOutput, MonitorError> {
    let resolved = backend.resolve(device)?;
    if resolved.info.flow != AudioFlow::Render {
        return Err(AudioDeviceError::WrongFlow {
            expected: AudioFlow::Render,
            actual: resolved.info.flow,
        }
        .into());
    }
    let details = backend.endpoint_details(&resolved.info.id)?;
    let buffer = validate_buffer_size(
        details.buffer.as_ref(),
        BufferRole::Output,
        buffer_frames,
        Duration::MAX,
    )?;
    Ok(MonitorOutput {
        endpoint: resolved.info,
        matched_by_name: resolved.matched_by_name,
        buffer,
        physical_device: details.physical_device,
    })
}

// ---------------------------------------------------------------------------
// Feedback
// ---------------------------------------------------------------------------

/// Why a source must not be monitored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FeedbackReason {
    /// The source records what the monitor device plays: the monitor
    /// would hear itself again on every pass, louder each time.
    LoopbackOfMonitorOutput,
    /// The source is a microphone of the physical device the monitor
    /// plays on: what the monitor plays reaches the microphone.
    SamePhysicalDevice,
}

impl fmt::Display for FeedbackReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::LoopbackOfMonitorOutput => {
                "it records the device the monitor plays on, so the monitor would hear itself over and over"
            }
            Self::SamePhysicalDevice => {
                "its microphone is on the device the monitor plays on, so the sound would feed back"
            }
        })
    }
}

/// A source that must not reach the Monitor bus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedbackRisk {
    /// The source.
    pub source: SourceKey,
    /// Its label.
    pub label: String,
    /// The endpoint it reads.
    pub endpoint: AudioEndpointId,
    /// Why.
    pub reason: FeedbackReason,
}

impl fmt::Display for FeedbackRisk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} is not monitored: {}", self.label, self.reason)
    }
}

/// The sources of `sources` that would feed back into `output`.
///
/// Each source's endpoint is resolved the way the engine resolves it, so
/// a default selector counts as the current default device. A source
/// whose endpoint does not resolve plays nothing and is left out; a
/// microphone counts as the monitor's device only when both endpoints
/// report the same physical device.
///
/// # Errors
///
/// The backend's error when it cannot list its endpoints.
pub fn feedback_risks(
    backend: &dyn AudioDeviceBackend,
    sources: &[SourcePlan],
    output: &MonitorOutput,
) -> Result<Vec<FeedbackRisk>, AudioDeviceError> {
    feedback_risks_recording(backend, sources, &[], output)
}

/// [`feedback_risks`], counting also the endpoint each source records
/// now, as the engine's metrics give it in `recording`. The engine keeps
/// a stream whose replacement cannot open, so a source may still record
/// another device than the one its selector names.
///
/// # Errors
///
/// The backend's error when it cannot list its endpoints.
pub fn feedback_risks_recording(
    backend: &dyn AudioDeviceBackend,
    sources: &[SourcePlan],
    recording: &[(SourceKey, AudioEndpointId)],
    output: &MonitorOutput,
) -> Result<Vec<FeedbackRisk>, AudioDeviceError> {
    let endpoints = backend.enumerate()?;
    let reason_of = |id: &AudioEndpointId, mode: StreamMode| match mode {
        StreamMode::Loopback => {
            (*id == output.endpoint.id).then_some(FeedbackReason::LoopbackOfMonitorOutput)
        }
        StreamMode::Capture => output.physical_device.as_ref().and_then(|monitor| {
            let details = backend.endpoint_details(id).ok()?;
            (details.physical_device.as_ref() == Some(monitor))
                .then_some(FeedbackReason::SamePhysicalDevice)
        }),
    };
    let mut risks = Vec::new();
    for source in sources {
        let wanted = resolve_endpoint(&endpoints, &source.endpoint)
            .ok()
            .map(|resolved| (resolved.info.id, source.mode));
        let running = recording
            .iter()
            .find(|(key, _)| *key == source.key)
            .map(|(_, id)| {
                // A stream kept from an earlier plan may be of the other
                // mode: the endpoint tells which.
                let mode = endpoints
                    .iter()
                    .find(|e| e.id == *id)
                    .map_or(source.mode, |endpoint| match endpoint.flow {
                        AudioFlow::Render => StreamMode::Loopback,
                        AudioFlow::Capture => StreamMode::Capture,
                    });
                (id.clone(), mode)
            });
        let risk = wanted
            .into_iter()
            .chain(running)
            .find_map(|(id, mode)| reason_of(&id, mode).map(|reason| (id, reason)));
        if let Some((endpoint, reason)) = risk {
            risks.push(FeedbackRisk {
                source: source.key,
                label: source.label.clone(),
                endpoint,
                reason,
            });
        }
    }
    Ok(risks)
}

/// The risks of `risks` whose source reaches the bus `monitor` of
/// `graph` through unmuted connections: what would feed back if the bus
/// played on their device now. Muted faders are not looked at, so a
/// source behind one counts (ADR-0199).
#[must_use]
pub fn feedback_reaching(
    graph: &GraphPlan,
    monitor: BusId,
    risks: &[FeedbackRisk],
) -> Vec<FeedbackRisk> {
    let target = NodeKey::Bus(monitor);
    let mut outgoing: HashMap<NodeKey, Vec<NodeKey>> = HashMap::new();
    for connection in graph.connections.iter().filter(|c| !c.muted) {
        outgoing
            .entry(connection.from)
            .or_default()
            .push(connection.to);
    }
    risks
        .iter()
        .filter(|risk| {
            let start = NodeKey::Input(risk.source);
            let mut seen = HashSet::from([start]);
            let mut queue = VecDeque::from([start]);
            while let Some(node) = queue.pop_front() {
                if node == target {
                    return true;
                }
                for next in outgoing.get(&node).into_iter().flatten() {
                    if seen.insert(*next) {
                        queue.push_back(*next);
                    }
                }
            }
            false
        })
        .cloned()
        .collect()
}

/// A connection into the Monitor bus muted because it carries a source
/// that would feed back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MutedMonitorFeed {
    /// The node the muted connection comes from.
    pub from: NodeKey,
    /// The sources that make it a feedback path, with why.
    pub causes: Vec<FeedbackRisk>,
    /// Other sources this connection carried: they are no longer heard
    /// on the monitor through it, because one source cannot be taken
    /// out of a mixed bus.
    pub also_silenced: Vec<SourceKey>,
}

impl fmt::Display for MutedMonitorFeed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let causes: Vec<String> = self.causes.iter().map(ToString::to_string).collect();
        write!(f, "{}", causes.join("; "))?;
        if !self.also_silenced.is_empty() {
            write!(
                f,
                " ({} other source(s) mixed with it in {} are not monitored either)",
                self.also_silenced.len(),
                self.from
            )?;
        }
        Ok(())
    }
}

/// What to mute so that no bus played on a device hears itself, directly
/// or through the other ones.
///
/// `risks` gives, for each bus, the sources that record the device it
/// plays on ([`feedback_risks`]). A bus must not hear those of its own;
/// and when one bus is recorded by a source the next one hears, and so on
/// back to the first, that is the same loop through several devices
/// (ADR-0323). For each bus: the sources to keep off it.
#[must_use]
pub fn feedback_loops(
    graph: &GraphPlan,
    risks: &[(BusId, Vec<FeedbackRisk>)],
) -> Vec<(BusId, Vec<FeedbackRisk>)> {
    // `next[a][b]`: what `b` hears of what `a` plays.
    let next: Vec<Vec<Vec<FeedbackRisk>>> = risks
        .iter()
        .map(|(_, played)| {
            risks
                .iter()
                .map(|(bus, _)| feedback_reaching(graph, *bus, played))
                .collect()
        })
        .collect();
    let mut leads: Vec<Vec<bool>> = next
        .iter()
        .map(|to| to.iter().map(|heard| !heard.is_empty()).collect())
        .collect();
    // Warshall's closure, over at most a handful of buses.
    let buses = risks.len();
    for through in 0..buses {
        for from in 0..buses {
            if leads[from][through] {
                let further = leads[through].clone();
                for (known, more) in leads[from].iter_mut().zip(further) {
                    *known |= more;
                }
            }
        }
    }
    let mut keep_off: Vec<(BusId, Vec<FeedbackRisk>)> = Vec::new();
    for (at, (bus, own)) in risks.iter().enumerate() {
        // Its own sources whether they reach it now or not: a mute lifted
        // later must not open the loop.
        let mut sources = own.clone();
        for (from, heard) in next.iter().map(|to| &to[at]).enumerate() {
            if from != at && leads[at][from] {
                sources.extend(heard.iter().cloned());
            }
        }
        sources.sort_by_key(|risk| risk.source);
        sources.dedup_by_key(|risk| risk.source);
        if !sources.is_empty() {
            keep_off.push((*bus, sources));
        }
    }
    keep_off
}

/// Sources whose input node feeds `node`, through any connection, muted
/// or not.
fn upstream_sources(incoming: &HashMap<NodeKey, Vec<NodeKey>>, node: NodeKey) -> Vec<SourceKey> {
    let mut seen = HashSet::from([node]);
    let mut queue = VecDeque::from([node]);
    let mut sources = Vec::new();
    while let Some(next) = queue.pop_front() {
        if let NodeKey::Input(source) = next {
            sources.push(source);
        }
        for from in incoming.get(&next).into_iter().flatten() {
            if seen.insert(*from) {
                queue.push_back(*from);
            }
        }
    }
    sources.sort_unstable();
    sources
}

/// Mute every connection into the Monitor bus `monitor` that carries a
/// source of `risks`, however many buses lie between, and say which.
///
/// Only connections into the Monitor bus change: what the source feeds
/// elsewhere (tracks, streaming mixes) is untouched. A plan without a
/// graph gets its default graph first if anything is muted.
pub fn guard_monitor_bus(
    plan: &mut MixPlan,
    monitor: BusId,
    risks: &[FeedbackRisk],
) -> Vec<MutedMonitorFeed> {
    if risks.is_empty() {
        return Vec::new();
    }
    let key = NodeKey::Bus(monitor);
    let mut graph = plan.effective_graph().into_owned();
    let mut incoming: HashMap<NodeKey, Vec<NodeKey>> = HashMap::new();
    for connection in &graph.connections {
        incoming
            .entry(connection.to)
            .or_default()
            .push(connection.from);
    }
    let mut muted = Vec::new();
    for connection in graph.connections.iter_mut().filter(|c| c.to == key) {
        let upstream = upstream_sources(&incoming, connection.from);
        let causes: Vec<FeedbackRisk> = risks
            .iter()
            .filter(|risk| upstream.binary_search(&risk.source).is_ok())
            .cloned()
            .collect();
        if causes.is_empty() {
            continue;
        }
        connection.muted = true;
        // A second connection of the same node, reading another point.
        if muted
            .iter()
            .any(|m: &MutedMonitorFeed| m.from == connection.from)
        {
            continue;
        }
        let also_silenced = upstream
            .into_iter()
            .filter(|source| !causes.iter().any(|risk| risk.source == *source))
            .collect();
        muted.push(MutedMonitorFeed {
            from: connection.from,
            causes,
            also_silenced,
        });
    }
    if !muted.is_empty() {
        plan.graph = Some(graph);
    }
    muted
}

/// [`feedback_risks`] then [`guard_monitor_bus`]: what `plan` must not
/// monitor on `output`, muted on the Monitor bus `monitor`.
///
/// # Errors
///
/// The backend's error when it cannot list its endpoints; `plan` is then
/// unchanged.
pub fn guard_monitoring(
    backend: &dyn AudioDeviceBackend,
    plan: &mut MixPlan,
    monitor: BusId,
    output: &MonitorOutput,
) -> Result<Vec<MutedMonitorFeed>, AudioDeviceError> {
    let risks = feedback_risks(backend, &plan.sources, output)?;
    Ok(guard_monitor_bus(plan, monitor, &risks))
}

// ---------------------------------------------------------------------------
// Latency
// ---------------------------------------------------------------------------

/// Latency of the path from one source to the monitor output.
///
/// `input + processing + output` is the delay between a sound reaching
/// the input device and the monitor device playing it, at worst (a
/// sample at the start of an engine block waits for the whole block).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PathLatency {
    /// The source.
    pub source: SourceKey,
    /// The input's device period: how long a packet takes to fill.
    /// `None` while the source has no open stream.
    pub input: Option<Duration>,
    /// What the engine adds after the input: the rest of its fixed wait,
    /// one block, and the effects below.
    pub processing: Duration,
    /// Latency of the effect chains on the slowest route from the source
    /// to the Monitor bus, both ends included. Part of `processing`.
    pub effects: Duration,
    /// The monitor's output buffer; `None` when unknown.
    pub output: Option<Duration>,
    /// The input period is longer than the engine's fixed latency: its
    /// packets arrive after their block is rendered, so the source is
    /// heard as silence until the latency is raised.
    pub input_late: bool,
}

impl PathLatency {
    /// The whole delay, or `None` while the output buffer is unknown.
    #[must_use]
    pub fn total(&self) -> Option<Duration> {
        Some(self.input.unwrap_or_default() + self.processing + self.output?)
    }
}

/// Duration of one engine block (10 ms).
#[must_use]
pub fn engine_block() -> Duration {
    frames_to_duration(ENGINE_BLOCK_FRAMES, ENGINE_SAMPLE_RATE)
}

fn engine_frames(frames: u64) -> Duration {
    Duration::from_nanos(frames.saturating_mul(1_000_000_000) / u64::from(ENGINE_SAMPLE_RATE))
}

/// The latency of every source that reaches the Monitor bus `monitor`
/// of `graph` through unmuted connections, in node order.
///
/// `input` gives a source's device period (`None` while it has no open
/// stream), `chain_frames` the latency of a node's effect chain in
/// samples at 48 kHz, `engine_latency` the engine's fixed latency and
/// `output` the monitor's buffer. Returns nothing for a graph that is
/// not valid or has no such bus.
#[must_use]
pub fn monitor_path_latencies(
    graph: &GraphPlan,
    monitor: BusId,
    input: &dyn Fn(SourceKey) -> Option<Duration>,
    chain_frames: &dyn Fn(NodeKey) -> usize,
    engine_latency: Duration,
    output: Option<BufferSize>,
) -> Vec<PathLatency> {
    let Ok(order) = graph.validate(&[]) else {
        return Vec::new();
    };
    let Some(target) = graph
        .nodes
        .iter()
        .position(|n| n.key == NodeKey::Bus(monitor))
    else {
        return Vec::new();
    };
    let index: HashMap<NodeKey, usize> = graph
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.key, i))
        .collect();
    // Where each node leads, and whether through its own effects: a
    // connection that reads it before them leaves their latency out.
    let mut outgoing: Vec<Vec<(usize, bool)>> = vec![Vec::new(); graph.nodes.len()];
    for connection in graph.connections.iter().filter(|c| !c.muted) {
        if let (Some(&from), Some(&to)) = (index.get(&connection.from), index.get(&connection.to)) {
            outgoing[from].push((to, connection.tap != TapPoint::PreEffects));
        }
    }
    let chains: Vec<u64> = graph
        .nodes
        .iter()
        .map(|n| u64::try_from(chain_frames(n.key)).unwrap_or(u64::MAX))
        .collect();
    let block = engine_block();
    let mut paths = Vec::new();
    for (start, node) in graph.nodes.iter().enumerate() {
        let (NodeKey::Input(source), NodeKind::Input) = (node.key, &node.kind) else {
            continue;
        };
        // Longest route, in effect latency, from the input to where every
        // node it reaches starts its own effects.
        let mut longest: Vec<Option<u64>> = vec![None; graph.nodes.len()];
        longest[start] = Some(0);
        for &from in &order {
            let Some(reached) = longest[from] else {
                continue;
            };
            for &(to, processed) in &outgoing[from] {
                let own = if processed { chains[from] } else { 0 };
                let through = reached.saturating_add(own);
                longest[to] = Some(longest[to].map_or(through, |known| known.max(through)));
            }
        }
        let Some(effect_frames) = longest[target].map(|l| l.saturating_add(chains[target])) else {
            continue;
        };
        let effects = engine_frames(effect_frames);
        let input = input(source);
        let wait = engine_latency.saturating_sub(input.unwrap_or_default());
        paths.push(PathLatency {
            source,
            input,
            processing: wait + block + effects,
            effects,
            output: output.map(|b| b.duration()),
            input_late: input.is_some_and(|i| i > engine_latency),
        });
    }
    paths
}

#[cfg(test)]
mod tests;
