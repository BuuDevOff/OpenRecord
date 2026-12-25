//! Validation of a routing document (ADR-0021, TASK.md 6.1x).
//!
//! Only a document that passes [`validate`] may reach the engine: the
//! application layer builds the engine's mix plan from a
//! [`ValidatedRouting`] and nothing else. Every problem is reported, not
//! only the first, so an editor can mark them all.
//!
//! The graph check is Kahn's topological sort over the connections. When
//! nodes are left over, they sit on or after a cycle; walking back from
//! one of them along its incoming connections must meet a node twice,
//! and the nodes between the two visits are reported as the loop.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt::Write as _;

use openrecord_media_core::ChannelLayout;
use thiserror::Error;

use super::effects::EffectError;
use super::ids::{BusId, ConnectionId, InputId};
use super::limits::{
    is_valid_gain, is_valid_name, is_valid_pan, MAX_CONNECTIONS, MAX_DESTINATION_MIXES,
    MAX_DEVICE_OUTPUTS, MAX_EFFECT_CHAINS, MAX_GAIN, MAX_GROUPS, MAX_INPUTS, MAX_METADATA,
    MAX_METADATA_VALUE_CHARS, MAX_MONITOR_DEVICES, MAX_NODES, MAX_SYNC_OFFSET_MS, MAX_TRACKS,
};
use super::model::{
    BusKind, ChannelRoute, EditorLayout, NodeRef, ProcessorKind, RoutingDocument, Strip, TapPoint,
};
use super::outputs::Output;
use super::routes::{AudioCodecChoice, DestinationMix, MixRef};
use crate::ids::{AudioTrackId, DestinationId};

/// One reason a document cannot run.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum RoutingIssue {
    /// Two things share an identifier.
    #[error("identifier {0} is used more than once")]
    DuplicateId(u64),
    /// The identifier counter would hand out an identifier in use.
    #[error("the identifier counter ({next_id}) is not above identifier {used}")]
    CounterBehind {
        /// The counter.
        next_id: u64,
        /// The highest identifier in use.
        used: u64,
    },
    /// A limit is exceeded.
    #[error("{count} {what}, at most {max} are allowed")]
    TooMany {
        /// What is counted.
        what: &'static str,
        /// How many there are.
        count: usize,
        /// The limit.
        max: usize,
    },
    /// A name is blank, too long or holds a control character.
    #[error("{subject} has an invalid name")]
    InvalidName {
        /// What is named.
        subject: String,
    },
    /// A gain is not finite or outside its range.
    #[error("{subject} has a gain outside 0..={MAX_GAIN}")]
    InvalidGain {
        /// What has the gain.
        subject: String,
    },
    /// Another value is out of range.
    #[error("{subject}: {reason}")]
    InvalidValue {
        /// What has the value.
        subject: String,
        /// What is wrong.
        reason: &'static str,
    },
    /// A connection that can never be valid (into an input, or a node
    /// into itself).
    #[error("{connection}: {reason}")]
    InvalidConnection {
        /// The connection.
        connection: ConnectionId,
        /// What is wrong.
        reason: &'static str,
    },
    /// A connection names a node that does not exist.
    #[error("{connection} refers to {node}, which does not exist")]
    UnknownNode {
        /// The connection.
        connection: ConnectionId,
        /// The missing node.
        node: NodeRef,
    },
    /// Two connections join the same two nodes.
    #[error("{connection} joins the same nodes as {other}")]
    DuplicateConnection {
        /// The later connection.
        connection: ConnectionId,
        /// The earlier one.
        other: ConnectionId,
    },
    /// The connections form a loop: feedback.
    #[error("feedback loop: {}", cycle_text(.path))]
    Cycle {
        /// The nodes of the loop, in signal order; the last one feeds the
        /// first.
        path: Vec<NodeRef>,
    },
    /// A channel route names a channel the layout does not have.
    #[error("{subject}: route {index} uses a channel outside the layouts")]
    ChannelOutOfRange {
        /// The connection or processor.
        subject: String,
        /// Index of the route.
        index: usize,
    },
    /// No track is recorded.
    #[error("no track is recorded")]
    NoRecordingTrack,
    /// The default playback track is missing or not recorded.
    #[error("the default playback track must be one of the recorded tracks")]
    DefaultPlaybackNotRecorded,
    /// A route names a track that does not exist.
    #[error("the {route} route refers to track {}, which does not exist", .track.get())]
    UnknownTrack {
        /// Which route.
        route: &'static str,
        /// The missing track.
        track: AudioTrackId,
    },
    /// A track is recorded twice.
    #[error("track {} is recorded twice", .0.get())]
    DuplicateRecordingTrack(AudioTrackId),
    /// A route names a bus that does not exist.
    #[error("the {route} route refers to {bus}, which does not exist")]
    UnknownBus {
        /// Which route.
        route: &'static str,
        /// The missing bus.
        bus: BusId,
    },
    /// The monitoring route names a bus that is not a monitoring bus.
    #[error("{0} is not a monitoring bus")]
    NotAMonitorBus(BusId),
    /// A device output names a bus of another kind.
    #[error("{0} is not a device output")]
    NotADeviceOutput(BusId),
    /// More than one Master bus.
    #[error("there is more than one Master bus")]
    MoreThanOneMaster,
    /// A destination mix names an input that does not exist.
    #[error("the mix of destination {} refers to {input}, which does not exist", .destination.get())]
    UnknownInput {
        /// The destination.
        destination: DestinationId,
        /// The missing input.
        input: InputId,
    },
    /// A destination has two mixes.
    #[error("destination {} has more than one mix", .0.get())]
    DuplicateDestinationMix(DestinationId),
    /// A monitoring bus feeds an output that leaves the program, which
    /// solo and the monitor's own fader would then change (TASK.md 6.1i,
    /// ADR-0136). Reported by
    /// [`separation_issues`](super::outputs::separation_issues), not by
    /// [`validate`], so a saved routing that has one still loads.
    #[error("{bus} is a monitoring bus and feeds {output}")]
    MonitorFeedsOutput {
        /// The monitoring bus.
        bus: BusId,
        /// The output it feeds.
        output: Output,
    },
    /// The editor layout names a node that does not exist.
    #[error("the editor layout refers to {0}, which does not exist")]
    UnknownEditorNode(NodeRef),
    /// An effect chain is on a node that does not exist.
    #[error("an effect chain is on {0}, which does not exist")]
    UnknownEffectNode(NodeRef),
    /// An effect chain is too long, or one of its effects has a value
    /// out of range.
    #[error("effects of {node}{}: {error}", effect_text(*.index))]
    InvalidEffect {
        /// The node.
        node: NodeRef,
        /// Position of the effect, when one effect is at fault.
        index: Option<usize>,
        /// What is wrong.
        error: EffectError,
    },
    /// A recorded track has a layout its codec cannot encode. Reported
    /// by [`encoding_issues`](super::encoding::encoding_issues), not by
    /// [`validate`].
    #[error("track {} is {}, which {} cannot encode", .track.get(), layout_name(*.layout), .codec.name())]
    LayoutNotEncodable {
        /// The track.
        track: AudioTrackId,
        /// Its layout.
        layout: ChannelLayout,
        /// Its codec.
        codec: AudioCodecChoice,
    },
    /// A recorded track has a bitrate its codec does not accept for its
    /// layout. Reported by
    /// [`encoding_issues`](super::encoding::encoding_issues), not by
    /// [`validate`].
    #[error(
        "track {} is recorded at {bitrate_kbps} kbit/s, which {} does not accept for {}",
        .track.get(),
        .codec.name(),
        layout_name(*.layout)
    )]
    BitrateNotEncodable {
        /// The track.
        track: AudioTrackId,
        /// Its layout.
        layout: ChannelLayout,
        /// Its codec.
        codec: AudioCodecChoice,
        /// The bitrate, in kbit/s.
        bitrate_kbps: u32,
    },
}

/// Name of a layout in messages.
pub(super) const fn layout_name(layout: ChannelLayout) -> &'static str {
    match layout {
        ChannelLayout::Mono => "mono",
        ChannelLayout::Stereo => "stereo",
        ChannelLayout::FivePointOne => "5.1",
        ChannelLayout::SevenPointOne => "7.1",
    }
}

fn effect_text(index: Option<usize>) -> String {
    index.map_or_else(String::new, |i| format!(", effect {}", i + 1))
}

fn cycle_text(path: &[NodeRef]) -> String {
    let mut text = String::new();
    for node in path {
        let _ = write!(text, "{node} → ");
    }
    if let Some(first) = path.first() {
        let _ = write!(text, "{first}");
    }
    text
}

/// A document that passed [`validate`], with its nodes in an order where
/// every node comes after all the nodes that feed it.
#[derive(Debug, Clone, PartialEq)]
pub struct ValidatedRouting {
    document: RoutingDocument,
    order: Vec<NodeRef>,
}

impl ValidatedRouting {
    /// The document.
    #[must_use]
    pub fn document(&self) -> &RoutingDocument {
        &self.document
    }

    /// Every node in topological order.
    #[must_use]
    pub fn order(&self) -> &[NodeRef] {
        &self.order
    }

    /// The document, giving up the proof that it is valid.
    #[must_use]
    pub fn into_document(self) -> RoutingDocument {
        self.document
    }
}

/// Check `document`. Returns it with its topological order, or every
/// problem found.
pub fn validate(document: &RoutingDocument) -> Result<ValidatedRouting, Vec<RoutingIssue>> {
    let mut issues = Vec::new();
    check_limits(document, &mut issues);
    check_ids(document, &mut issues);
    check_nodes(document, &mut issues);
    check_connections(document, &mut issues);
    let order = topological_order(document, &mut issues);
    check_routes(document, &mut issues);
    check_editor(document, &document.editor, &mut issues);
    check_effects(document, &mut issues);
    if issues.is_empty() {
        Ok(ValidatedRouting {
            document: document.clone(),
            order,
        })
    } else {
        Err(issues)
    }
}

fn too_many(issues: &mut Vec<RoutingIssue>, what: &'static str, count: usize, max: usize) {
    if count > max {
        issues.push(RoutingIssue::TooMany { what, count, max });
    }
}

fn check_limits(document: &RoutingDocument, issues: &mut Vec<RoutingIssue>) {
    too_many(issues, "tracks", document.tracks.len(), MAX_TRACKS);
    too_many(issues, "inputs", document.inputs.len(), MAX_INPUTS);
    too_many(issues, "nodes", document.nodes().count(), MAX_NODES);
    too_many(
        issues,
        "connections",
        document.connections.len(),
        MAX_CONNECTIONS,
    );
    too_many(
        issues,
        "destination mixes",
        document.routes.destination_mixes.len(),
        MAX_DESTINATION_MIXES,
    );
    too_many(
        issues,
        "device outputs",
        document.routes.device_outputs.len(),
        MAX_DEVICE_OUTPUTS,
    );
    too_many(
        issues,
        "monitoring devices",
        document.routes.monitoring.devices().count(),
        MAX_MONITOR_DEVICES,
    );
    too_many(issues, "groups", document.editor.groups.len(), MAX_GROUPS);
}

fn check_ids(document: &RoutingDocument, issues: &mut Vec<RoutingIssue>) {
    let mut seen = BTreeSet::new();
    let mut reported = BTreeSet::new();
    let mut highest = 0;
    for id in document.used_ids() {
        highest = highest.max(id);
        if !seen.insert(id) && reported.insert(id) {
            issues.push(RoutingIssue::DuplicateId(id));
        }
    }
    if !seen.is_empty() && document.next_id() <= highest {
        issues.push(RoutingIssue::CounterBehind {
            next_id: document.next_id(),
            used: highest,
        });
    }
}

fn check_strip(
    subject: impl Fn() -> String,
    name: &str,
    strip: Strip,
    issues: &mut Vec<RoutingIssue>,
) {
    if !is_valid_name(name) {
        issues.push(RoutingIssue::InvalidName { subject: subject() });
    }
    if !is_valid_gain(strip.gain) {
        issues.push(RoutingIssue::InvalidGain { subject: subject() });
    }
    if !is_valid_pan(strip.pan) {
        issues.push(RoutingIssue::InvalidValue {
            subject: subject(),
            reason: "pan is outside -1..=1",
        });
    }
}

fn check_nodes(document: &RoutingDocument, issues: &mut Vec<RoutingIssue>) {
    for input in &document.inputs {
        check_strip(|| input.id.to_string(), &input.name, input.strip, issues);
        if !is_valid_gain(input.trim) {
            issues.push(RoutingIssue::InvalidValue {
                subject: input.id.to_string(),
                reason: "trim is not a gain from silence to +24 dB",
            });
        }
        if input.sync_offset_ms > MAX_SYNC_OFFSET_MS {
            issues.push(RoutingIssue::InvalidValue {
                subject: input.id.to_string(),
                reason: "sync offset is longer than one second",
            });
        }
    }
    for track in &document.tracks {
        let subject = || format!("track {}", track.id.get());
        check_strip(subject, &track.name, track.strip, issues);
        if track.metadata.len() > MAX_METADATA {
            issues.push(RoutingIssue::TooMany {
                what: "metadata entries",
                count: track.metadata.len(),
                max: MAX_METADATA,
            });
        }
        let bad_entry = track.metadata.iter().any(|(key, value)| {
            !is_valid_name(key)
                || value.chars().count() > MAX_METADATA_VALUE_CHARS
                || value.chars().any(char::is_control)
        });
        if bad_entry {
            issues.push(RoutingIssue::InvalidValue {
                subject: subject(),
                reason: "a metadata key or value is invalid",
            });
        }
    }
    let mut masters = 0;
    for bus in &document.buses {
        check_strip(|| bus.id.to_string(), &bus.name, bus.strip, issues);
        if bus.kind == BusKind::Master {
            masters += 1;
        }
    }
    if masters > 1 {
        issues.push(RoutingIssue::MoreThanOneMaster);
    }
    let mut keyed = BTreeSet::new();
    for processor in &document.processors {
        let subject = || processor.id.to_string();
        if !is_valid_name(&processor.name) {
            issues.push(RoutingIssue::InvalidName { subject: subject() });
        }
        match &processor.kind {
            ProcessorKind::Gain { gain } => {
                if !is_valid_gain(*gain) {
                    issues.push(RoutingIssue::InvalidGain { subject: subject() });
                }
            }
            ProcessorKind::Balance { balance } => {
                if !(-1.0..=1.0).contains(balance) {
                    issues.push(RoutingIssue::InvalidValue {
                        subject: subject(),
                        reason: "balance is outside -1..=1",
                    });
                }
                if processor.layout.channel_count() != 2 {
                    issues.push(RoutingIssue::InvalidValue {
                        subject: subject(),
                        reason: "balance needs a stereo input",
                    });
                }
            }
            ProcessorKind::ChannelMap(map) => check_routes_in(
                &subject(),
                &map.routes,
                processor.layout.channel_count(),
                map.output.channel_count(),
                issues,
            ),
            ProcessorKind::Sidechain { target: None } | ProcessorKind::Conditional { .. } => {}
            ProcessorKind::Sidechain {
                target: Some(target),
            } => {
                let reason = if !document.contains(*target) {
                    Some("it keys a node that does not exist")
                } else if is_sidechain(document, *target) {
                    Some("a sidechain input cannot key a sidechain input")
                } else if !keyed.insert(*target) {
                    Some("another sidechain input keys the same node")
                } else {
                    None
                };
                issues.extend(reason.map(|reason| RoutingIssue::InvalidValue {
                    subject: subject(),
                    reason,
                }));
            }
        }
    }
}

/// Whether `node` is a sidechain input.
fn is_sidechain(document: &RoutingDocument, node: NodeRef) -> bool {
    let NodeRef::Processor(id) = node else {
        return false;
    };
    document
        .processor(id)
        .is_some_and(|p| matches!(p.kind, ProcessorKind::Sidechain { .. }))
}

/// A channel route may invert the phase: its gain is finite and within
/// `-MAX_GAIN..=MAX_GAIN`.
fn is_valid_route_gain(gain: f32) -> bool {
    gain.is_finite() && gain.abs() <= MAX_GAIN
}

fn check_routes_in(
    subject: &str,
    routes: &[ChannelRoute],
    inputs: u8,
    outputs: u8,
    issues: &mut Vec<RoutingIssue>,
) {
    for (index, route) in routes.iter().enumerate() {
        if route.from >= inputs || route.to >= outputs || !is_valid_route_gain(route.gain) {
            issues.push(RoutingIssue::ChannelOutOfRange {
                subject: subject.to_owned(),
                index,
            });
        }
    }
}

fn check_connections(document: &RoutingDocument, issues: &mut Vec<RoutingIssue>) {
    let mut pairs: BTreeMap<(NodeRef, NodeRef), ConnectionId> = BTreeMap::new();
    for connection in &document.connections {
        let id = connection.id;
        let mut known = true;
        for node in [connection.from, connection.to] {
            if !document.contains(node) {
                issues.push(RoutingIssue::UnknownNode {
                    connection: id,
                    node,
                });
                known = false;
            }
        }
        if matches!(connection.to, NodeRef::Input(_)) {
            issues.push(RoutingIssue::InvalidConnection {
                connection: id,
                reason: "an input cannot receive a connection",
            });
        }
        if is_sidechain(document, connection.from) {
            issues.push(RoutingIssue::InvalidConnection {
                connection: id,
                reason: "a sidechain input feeds no node",
            });
        }
        if connection.from == connection.to {
            issues.push(RoutingIssue::InvalidConnection {
                connection: id,
                reason: "a node cannot feed itself",
            });
        }
        if !is_valid_gain(connection.gain) {
            issues.push(RoutingIssue::InvalidGain {
                subject: id.to_string(),
            });
        }
        if let Some(other) = pairs.insert((connection.from, connection.to), id) {
            issues.push(RoutingIssue::DuplicateConnection {
                connection: id,
                other,
            });
        }
        if let (true, Some(map)) = (known, &connection.map) {
            // The engine reads the source node's input layout before its
            // fader and its output layout after.
            let from = match connection.tap {
                TapPoint::PreFader => document.input_layout(connection.from),
                TapPoint::PostFader => document.output_layout(connection.from),
            }
            .map_or(0, ChannelLayout::channel_count);
            let to = document
                .input_layout(connection.to)
                .map_or(0, ChannelLayout::channel_count);
            check_routes_in(&id.to_string(), map, from, to, issues);
        }
    }
}

/// Kahn's algorithm over the valid edges. Nodes are seeded and visited
/// in document order, so the order is deterministic.
fn topological_order(document: &RoutingDocument, issues: &mut Vec<RoutingIssue>) -> Vec<NodeRef> {
    let nodes: Vec<NodeRef> = document.nodes().collect();
    let index: BTreeMap<NodeRef, usize> = nodes.iter().enumerate().map(|(i, n)| (*n, i)).collect();
    let edges: Vec<(usize, usize)> = document
        .connections
        .iter()
        .filter(|c| c.from != c.to && !matches!(c.to, NodeRef::Input(_)))
        .map(|c| (c.from, c.to))
        // A sidechain input is heard before the node it keys.
        .chain(document.processors.iter().filter_map(|p| match p.kind {
            ProcessorKind::Sidechain { target } => Some((NodeRef::Processor(p.id), target?)),
            _ => None,
        }))
        .filter(|(from, to)| from != to)
        .filter_map(|(from, to)| Some((*index.get(&from)?, *index.get(&to)?)))
        .collect();
    let mut indegree = vec![0_usize; nodes.len()];
    let mut outgoing: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    for &(from, to) in &edges {
        indegree[to] += 1;
        outgoing[from].push(to);
    }
    let mut ready: VecDeque<usize> = (0..nodes.len()).filter(|&n| indegree[n] == 0).collect();
    let mut order = Vec::with_capacity(nodes.len());
    let mut remaining = indegree.clone();
    while let Some(node) = ready.pop_front() {
        order.push(nodes[node]);
        for &next in &outgoing[node] {
            remaining[next] -= 1;
            if remaining[next] == 0 {
                ready.push_back(next);
            }
        }
    }
    if order.len() < nodes.len() {
        let left: Vec<bool> = remaining.iter().map(|&d| d > 0).collect();
        issues.push(RoutingIssue::Cycle {
            path: find_cycle(&nodes, &edges, &left),
        });
    }
    order
}

/// A loop among the nodes left by Kahn's algorithm. Each of them has an
/// incoming edge from another one, so walking backwards must repeat a
/// node.
fn find_cycle(nodes: &[NodeRef], edges: &[(usize, usize)], left: &[bool]) -> Vec<NodeRef> {
    let Some(start) = left.iter().position(|&l| l) else {
        return Vec::new();
    };
    let mut walk = vec![start];
    let mut position = BTreeMap::from([(start, 0_usize)]);
    let mut current = start;
    loop {
        let Some(&(previous, _)) = edges
            .iter()
            .find(|&&(from, to)| to == current && left[from])
        else {
            return Vec::new();
        };
        if let Some(&at) = position.get(&previous) {
            // `walk[at..]` runs backwards along the loop.
            let mut cycle: Vec<usize> = walk[at..].to_vec();
            cycle.reverse();
            // Start at the node listed first in the document.
            let first = (0..cycle.len()).min_by_key(|&i| cycle[i]).unwrap_or(0);
            cycle.rotate_left(first);
            return cycle.into_iter().map(|i| nodes[i]).collect();
        }
        position.insert(previous, walk.len());
        walk.push(previous);
        current = previous;
    }
}

fn check_mix_ref(
    document: &RoutingDocument,
    route: &'static str,
    mix: MixRef,
    issues: &mut Vec<RoutingIssue>,
) {
    match mix {
        MixRef::Bus(bus) if document.bus(bus).is_none() => {
            issues.push(RoutingIssue::UnknownBus { route, bus });
        }
        MixRef::Track(track) if document.track(track).is_none() => {
            issues.push(RoutingIssue::UnknownTrack { route, track });
        }
        _ => {}
    }
}

fn check_routes(document: &RoutingDocument, issues: &mut Vec<RoutingIssue>) {
    let routes = &document.routes;
    if routes.recording.is_empty() {
        issues.push(RoutingIssue::NoRecordingTrack);
    }
    let mut recorded = BTreeSet::new();
    for entry in &routes.recording {
        if document.track(entry.track).is_none() {
            issues.push(RoutingIssue::UnknownTrack {
                route: "recording",
                track: entry.track,
            });
        }
        if !recorded.insert(entry.track) {
            issues.push(RoutingIssue::DuplicateRecordingTrack(entry.track));
        }
    }
    if !routes.recording.is_empty()
        && !routes
            .default_playback
            .is_some_and(|track| recorded.contains(&track))
    {
        issues.push(RoutingIssue::DefaultPlaybackNotRecorded);
    }
    if let Some(mix) = routes.streaming {
        check_mix_ref(document, "streaming", mix, issues);
    }
    if let Some(track) = routes.vod {
        check_mix_ref(document, "VOD", MixRef::Track(track), issues);
    }
    check_devices(document, issues);
    let mut destinations = BTreeSet::new();
    for (destination, mix) in &routes.destination_mixes {
        if !destinations.insert(*destination) {
            issues.push(RoutingIssue::DuplicateDestinationMix(*destination));
        }
        match mix {
            DestinationMix::Follow(mix) => check_mix_ref(document, "destination", *mix, issues),
            DestinationMix::Custom(entries) => {
                let mut inputs = BTreeSet::new();
                for entry in entries {
                    if document.input(entry.input).is_none() {
                        issues.push(RoutingIssue::UnknownInput {
                            destination: *destination,
                            input: entry.input,
                        });
                    }
                    if !inputs.insert(entry.input) {
                        issues.push(RoutingIssue::InvalidValue {
                            subject: format!("the mix of destination {}", destination.get()),
                            reason: "an input is listed twice",
                        });
                    }
                    if !is_valid_gain(entry.gain) {
                        issues.push(RoutingIssue::InvalidGain {
                            subject: format!(
                                "{} in the mix of destination {}",
                                entry.input,
                                destination.get()
                            ),
                        });
                    }
                }
            }
        }
    }
}

/// The devices the mix plays on: those of the monitoring and the outputs.
fn check_devices(document: &RoutingDocument, issues: &mut Vec<RoutingIssue>) {
    let routes = &document.routes;
    if let Some(bus) = routes.monitoring.bus {
        match document.bus(bus) {
            None => issues.push(RoutingIssue::UnknownBus {
                route: "monitoring",
                bus,
            }),
            Some(found) if found.kind != BusKind::Monitor => {
                issues.push(RoutingIssue::NotAMonitorBus(bus));
            }
            Some(_) => {}
        }
    }
    let mut heard = BTreeSet::new();
    let named = routes.monitoring.devices().flatten();
    if !named.into_iter().all(|d| heard.insert(&d.endpoint_id)) {
        issues.push(RoutingIssue::InvalidValue {
            subject: "monitoring".to_owned(),
            reason: "it plays twice on the same device",
        });
    }
    let mut played = BTreeSet::new();
    for output in &routes.device_outputs {
        match document.bus(output.bus) {
            None => issues.push(RoutingIssue::UnknownBus {
                route: "device output",
                bus: output.bus,
            }),
            Some(found) if found.kind != BusKind::Output => {
                issues.push(RoutingIssue::NotADeviceOutput(output.bus));
            }
            Some(_) => {}
        }
        if !played.insert(output.bus) {
            issues.push(RoutingIssue::InvalidValue {
                subject: output.bus.to_string(),
                reason: "it is played on two devices",
            });
        }
    }
}

fn check_effects(document: &RoutingDocument, issues: &mut Vec<RoutingIssue>) {
    too_many(
        issues,
        "effect chains",
        document.effects.len(),
        MAX_EFFECT_CHAINS,
    );
    for (node, chain) in &document.effects {
        if !document.contains(*node) {
            issues.push(RoutingIssue::UnknownEffectNode(*node));
        }
        if let Err((index, error)) = chain.check() {
            issues.push(RoutingIssue::InvalidEffect {
                node: *node,
                index,
                error,
            });
        }
    }
}

fn check_editor(document: &RoutingDocument, editor: &EditorLayout, issues: &mut Vec<RoutingIssue>) {
    let mut placed = BTreeSet::new();
    for (node, point) in &editor.positions {
        if !document.contains(*node) {
            issues.push(RoutingIssue::UnknownEditorNode(*node));
        }
        if !placed.insert(*node) || !point.x.is_finite() || !point.y.is_finite() {
            issues.push(RoutingIssue::InvalidValue {
                subject: node.to_string(),
                reason: "the editor position is duplicated or not finite",
            });
        }
    }
    for group in &editor.groups {
        if !is_valid_name(&group.name) {
            issues.push(RoutingIssue::InvalidName {
                subject: group.id.to_string(),
            });
        }
        for node in &group.nodes {
            if !document.contains(*node) {
                issues.push(RoutingIssue::UnknownEditorNode(*node));
            }
        }
    }
    let viewport = editor.viewport;
    if !(EditorLayout::MIN_ZOOM..=EditorLayout::MAX_ZOOM).contains(&viewport.zoom)
        || !viewport.center.x.is_finite()
        || !viewport.center.y.is_finite()
    {
        issues.push(RoutingIssue::InvalidValue {
            subject: "the editor viewport".into(),
            reason: "zoom outside 0.1..=8 or a coordinate not finite",
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_routing::defaults::default_document;
    use crate::audio_routing::ids::{GroupId, ProcessorId};
    use crate::audio_routing::model::{
        Bus, ChannelMap, Connection, Input, InputKind, NodeGroup, Point, Processor, Rgb, Strip,
    };
    use crate::audio_routing::monitoring::MonitorMode;
    use crate::audio_routing::routes::CustomMixEntry;

    fn connect(document: &mut RoutingDocument, from: NodeRef, to: NodeRef) -> ConnectionId {
        let id = ConnectionId::from_raw(document.allocate_id());
        document.connections.push(Connection {
            id,
            from,
            to,
            gain: 1.0,
            muted: false,
            tap: TapPoint::PostFader,
            map: None,
        });
        id
    }

    fn add_bus(document: &mut RoutingDocument, name: &str, kind: BusKind) -> BusId {
        let id = BusId::from_raw(document.allocate_id());
        document.buses.push(Bus {
            id,
            name: name.into(),
            kind,
            layout: ChannelLayout::Stereo,
            color: Rgb::new(1, 2, 3),
            strip: Strip::default(),
        });
        id
    }

    #[test]
    fn effect_chains_are_checked() {
        use crate::audio_routing::effects::{
            CompressorSettings, Effect, EffectChain, EffectKind, EffectSlot,
        };
        use crate::audio_routing::limits::{MAX_CHAIN_EFFECTS, MAX_EFFECT_CHAINS};

        let mut document = default_document();
        let master = NodeRef::Bus(document.master().unwrap().id);
        let compressor = Effect::default_of(EffectKind::Compressor);
        document
            .effects
            .insert(master, EffectChain::of(&[compressor]));
        validate(&document).unwrap();

        let mut bad = document.clone();
        let settings = CompressorSettings {
            attack_ms: -1.0,
            ..CompressorSettings::default()
        };
        bad.effects
            .get_mut(&master)
            .unwrap()
            .slots
            .push(EffectSlot {
                effect: Effect::Compressor(settings),
                bypass: false,
                mix: 1.0,
            });
        let missing = NodeRef::Bus(BusId::from_raw(999));
        bad.effects.insert(missing, EffectChain::of(&[compressor]));
        let issues = validate(&bad).unwrap_err();
        assert!(issues.contains(&RoutingIssue::UnknownEffectNode(missing)));
        let invalid = issues
            .iter()
            .find(|i| matches!(i, RoutingIssue::InvalidEffect { .. }))
            .unwrap();
        assert_eq!(
            invalid.to_string(),
            format!("effects of {master}, effect 2: compressor attack (ms) -1 is outside 0..=500")
        );

        let mut long = document.clone();
        long.effects.get_mut(&master).unwrap().slots =
            vec![EffectSlot::new(compressor); MAX_CHAIN_EFFECTS + 1];
        assert!(matches!(
            validate(&long).unwrap_err()[0],
            RoutingIssue::InvalidEffect { index: None, .. }
        ));

        let mut many = document.clone();
        for _ in 0..MAX_EFFECT_CHAINS {
            let bus = add_bus(&mut many, "Aux", BusKind::Aux);
            many.effects
                .insert(NodeRef::Bus(bus), EffectChain::of(&[compressor]));
        }
        assert!(validate(&many)
            .unwrap_err()
            .contains(&RoutingIssue::TooMany {
                what: "effect chains",
                count: MAX_EFFECT_CHAINS + 1,
                max: MAX_EFFECT_CHAINS,
            }));
    }

    #[test]
    fn the_default_document_is_valid_and_ordered() {
        let document = default_document();
        let validated = validate(&document).unwrap();
        let order = validated.order();
        assert_eq!(order.len(), document.nodes().count());
        let position = |node: NodeRef| order.iter().position(|n| *n == node).unwrap();
        for connection in &document.connections {
            assert!(position(connection.from) < position(connection.to));
        }
    }

    #[test]
    fn a_cycle_is_reported_with_its_path() {
        let mut document = default_document();
        let master = NodeRef::Bus(document.master().unwrap().id);
        let a = NodeRef::Bus(add_bus(&mut document, "A", BusKind::Submix));
        let b = NodeRef::Bus(add_bus(&mut document, "B", BusKind::Submix));
        connect(&mut document, master, a);
        connect(&mut document, a, b);
        connect(&mut document, b, master);
        let issues = validate(&document).unwrap_err();
        let cycle = issues
            .iter()
            .find_map(|i| match i {
                RoutingIssue::Cycle { path } => Some(path.clone()),
                _ => None,
            })
            .expect("a cycle is reported");
        assert_eq!(cycle, vec![master, a, b]);
        let text = RoutingIssue::Cycle { path: cycle }.to_string();
        assert!(text.contains("→"), "{text}");
        assert_eq!(text.matches("→").count(), 3, "{text}");
    }

    #[test]
    fn a_loop_is_found_from_a_leftover_node_that_is_not_on_it() {
        // `tail` is listed first and fed by the loop, but is not on it.
        let mut document = default_document();
        let tail = NodeRef::Bus(add_bus(&mut document, "Tail", BusKind::Aux));
        let a = NodeRef::Bus(add_bus(&mut document, "A", BusKind::Submix));
        let b = NodeRef::Bus(add_bus(&mut document, "B", BusKind::Submix));
        connect(&mut document, a, b);
        connect(&mut document, b, a);
        connect(&mut document, b, tail);
        let issues = validate(&document).unwrap_err();
        assert_eq!(issues, vec![RoutingIssue::Cycle { path: vec![a, b] }]);
    }

    #[test]
    fn dangling_references_and_bad_connections_are_reported() {
        let mut document = default_document();
        let input = NodeRef::Input(document.inputs[0].id);
        let master = NodeRef::Bus(document.master().unwrap().id);
        let second = NodeRef::Track(document.tracks[1].id);
        let third = NodeRef::Track(document.tracks[2].id);
        let ghost = NodeRef::Bus(BusId::from_raw(999));
        let dangling = connect(&mut document, input, ghost);
        let into_input = connect(&mut document, second, input);
        let self_loop = connect(&mut document, third, third);
        let duplicate = connect(&mut document, input, master);
        let issues = validate(&document).unwrap_err();
        assert!(issues.contains(&RoutingIssue::UnknownNode {
            connection: dangling,
            node: ghost
        }));
        assert!(issues.iter().any(|i| matches!(
            i,
            RoutingIssue::InvalidConnection { connection, .. } if *connection == into_input
        )));
        assert!(issues.iter().any(|i| matches!(
            i,
            RoutingIssue::InvalidConnection { connection, .. } if *connection == self_loop
        )));
        assert!(issues.iter().any(|i| matches!(
            i,
            RoutingIssue::DuplicateConnection { connection, .. } if *connection == duplicate
        )));
    }

    #[test]
    fn channel_routes_must_fit_both_layouts() {
        let mut document = default_document();
        let input = NodeRef::Input(document.inputs[0].id);
        let mono = document.tracks[1].id;
        document.tracks[1].layout = ChannelLayout::Mono;
        let id = connect(&mut document, input, NodeRef::Track(mono));
        let last = document.connections.len() - 1;
        document.connections[last].map = Some(vec![
            ChannelRoute {
                from: 1,
                to: 0,
                gain: 1.0,
            },
            ChannelRoute {
                from: 2,
                to: 0,
                gain: 1.0,
            },
        ]);
        let issues = validate(&document).unwrap_err();
        assert_eq!(
            issues,
            vec![RoutingIssue::ChannelOutOfRange {
                subject: id.to_string(),
                index: 1
            }]
        );

        let mut document = default_document();
        let pid = ProcessorId::from_raw(document.allocate_id());
        document.processors.push(Processor {
            id: pid,
            name: "Split".into(),
            layout: ChannelLayout::Stereo,
            kind: ProcessorKind::ChannelMap(ChannelMap {
                output: ChannelLayout::Mono,
                routes: vec![ChannelRoute {
                    from: 0,
                    to: 1,
                    gain: 1.0,
                }],
            }),
            color: None,
        });
        assert!(validate(&document)
            .unwrap_err()
            .iter()
            .any(|i| matches!(i, RoutingIssue::ChannelOutOfRange { index: 0, .. })));
    }

    #[test]
    fn a_pre_fader_route_fits_the_signal_before_the_fader() {
        // A stereo-to-5.1 map carries two channels before its fader.
        let mut document = default_document();
        let pid = ProcessorId::from_raw(document.allocate_id());
        document.processors.push(Processor {
            id: pid,
            name: "Upmix".into(),
            layout: ChannelLayout::Stereo,
            kind: ProcessorKind::ChannelMap(ChannelMap {
                output: ChannelLayout::FivePointOne,
                routes: vec![
                    ChannelRoute {
                        from: 0,
                        to: 0,
                        gain: 1.0,
                    },
                    ChannelRoute {
                        from: 1,
                        to: 1,
                        gain: 1.0,
                    },
                ],
            }),
            color: None,
        });
        let track = NodeRef::Track(document.tracks[0].id);
        let id = connect(&mut document, NodeRef::Processor(pid), track);
        let last = document.connections.len() - 1;
        document.connections[last].tap = TapPoint::PreFader;
        document.connections[last].map = Some(vec![ChannelRoute {
            from: 4,
            to: 0,
            gain: 1.0,
        }]);
        assert_eq!(
            validate(&document).unwrap_err(),
            vec![RoutingIssue::ChannelOutOfRange {
                subject: id.to_string(),
                index: 0
            }]
        );
        // After its fader the same route reads the back left channel.
        document.connections[last].tap = TapPoint::PostFader;
        validate(&document).unwrap();
    }

    #[test]
    fn limits_are_enforced() {
        let mut document = default_document();
        while document.tracks.len() <= MAX_TRACKS {
            let mut track = document.tracks[0].clone();
            track.id = AudioTrackId::from_raw(document.allocate_id());
            document.tracks.push(track);
        }
        let issues = validate(&document).unwrap_err();
        assert!(issues.contains(&RoutingIssue::TooMany {
            what: "tracks",
            count: MAX_TRACKS + 1,
            max: MAX_TRACKS
        }));

        let mut document = default_document();
        for _ in 0..MAX_INPUTS {
            let id = InputId::from_raw(document.allocate_id());
            document.inputs.push(Input {
                id,
                name: "Extra".into(),
                kind: InputKind::DefaultLoopback,
                trim: Input::UNITY_TRIM,
                strip: Strip::default(),
                monitor: MonitorMode::Off,
                sync_offset_ms: 0,
                color: None,
            });
        }
        assert!(validate(&document)
            .unwrap_err()
            .iter()
            .any(|i| matches!(i, RoutingIssue::TooMany { what: "inputs", .. })));
    }

    #[test]
    fn the_default_playback_track_must_be_recorded() {
        let mut document = default_document();
        document.routes.default_playback = None;
        assert_eq!(
            validate(&document).unwrap_err(),
            vec![RoutingIssue::DefaultPlaybackNotRecorded]
        );
        let mut document = default_document();
        let first = document.routes.recording.remove(0).track;
        assert_eq!(document.routes.default_playback, Some(first));
        assert_eq!(
            validate(&document).unwrap_err(),
            vec![RoutingIssue::DefaultPlaybackNotRecorded]
        );
        let mut document = default_document();
        document.routes.recording.clear();
        assert!(validate(&document)
            .unwrap_err()
            .contains(&RoutingIssue::NoRecordingTrack));
    }

    #[test]
    fn duplicate_identifiers_and_a_stale_counter_are_reported() {
        let mut document = default_document();
        let mut copy = document.inputs[0].clone();
        copy.name = "Copy".into();
        document.inputs.push(copy);
        let issues = validate(&document).unwrap_err();
        assert!(issues.contains(&RoutingIssue::DuplicateId(document.inputs[0].id.get())));

        let document = default_document();
        let mut stale = RoutingDocument::empty();
        stale.inputs.clone_from(&document.inputs);
        stale.tracks.clone_from(&document.tracks);
        stale.routes = document.routes.clone();
        assert!(validate(&stale)
            .unwrap_err()
            .iter()
            .any(|i| matches!(i, RoutingIssue::CounterBehind { .. })));
    }

    #[test]
    fn routes_and_editor_references_are_checked() {
        let mut document = default_document();
        let aux = add_bus(&mut document, "Aux", BusKind::Aux);
        document.routes.monitoring.bus = Some(aux);
        document.routes.vod = Some(AudioTrackId::from_raw(4242));
        document.routes.destination_mixes = vec![
            (
                DestinationId::from_raw(1),
                DestinationMix::Custom(vec![CustomMixEntry {
                    input: InputId::from_raw(777),
                    gain: 1.0,
                    muted: false,
                    tap: TapPoint::PostFader,
                }]),
            ),
            (
                DestinationId::from_raw(1),
                DestinationMix::Follow(MixRef::Bus(BusId::from_raw(555))),
            ),
        ];
        document.editor.positions.push((
            NodeRef::Processor(ProcessorId::from_raw(31)),
            Point { x: 0.0, y: 0.0 },
        ));
        let group = GroupId::from_raw(document.allocate_id());
        document.editor.groups.push(NodeGroup {
            id: group,
            name: String::new(),
            nodes: vec![],
            collapsed: false,
            color: Rgb::new(0, 0, 0),
        });
        let issues = validate(&document).unwrap_err();
        for expected in [
            RoutingIssue::NotAMonitorBus(aux),
            RoutingIssue::UnknownTrack {
                route: "VOD",
                track: AudioTrackId::from_raw(4242),
            },
            RoutingIssue::UnknownInput {
                destination: DestinationId::from_raw(1),
                input: InputId::from_raw(777),
            },
            RoutingIssue::DuplicateDestinationMix(DestinationId::from_raw(1)),
            RoutingIssue::UnknownBus {
                route: "destination",
                bus: BusId::from_raw(555),
            },
            RoutingIssue::UnknownEditorNode(NodeRef::Processor(ProcessorId::from_raw(31))),
        ] {
            assert!(issues.contains(&expected), "{expected:?} in {issues:?}");
        }
        assert!(issues
            .iter()
            .any(|i| matches!(i, RoutingIssue::InvalidName { .. })));
    }

    #[test]
    fn values_out_of_range_are_reported() {
        let mut document = default_document();
        document.inputs[0].strip.gain = f32::NAN;
        document.buses[0].strip.pan = 1.5;
        document.tracks[1].strip.pan = f32::NAN;
        document.tracks[0].name = String::new();
        document.tracks[0].metadata = (0..=MAX_METADATA)
            .map(|i| (format!("key{i}"), "value".to_owned()))
            .collect();
        document.editor.viewport.zoom = 0.0;
        let issues = validate(&document).unwrap_err();
        assert!(issues
            .iter()
            .any(|i| matches!(i, RoutingIssue::InvalidGain { .. })));
        assert!(issues
            .iter()
            .any(|i| matches!(i, RoutingIssue::InvalidName { .. })));
        assert!(issues.iter().any(|i| matches!(
            i,
            RoutingIssue::TooMany {
                what: "metadata entries",
                ..
            }
        )));
        assert!(issues
            .iter()
            .any(|i| matches!(i, RoutingIssue::InvalidValue { .. })));
        let pans = issues
            .iter()
            .filter(|i| {
                matches!(
                    i,
                    RoutingIssue::InvalidValue {
                        reason: "pan is outside -1..=1",
                        ..
                    }
                )
            })
            .count();
        assert_eq!(pans, 2, "{issues:?}");
    }

    #[test]
    fn an_input_trim_outside_its_range_is_reported() {
        let trim_issue = |trim: f32| {
            let mut document = default_document();
            document.inputs[0].trim = trim;
            validate(&document).err().map(|issues| {
                issues.contains(&RoutingIssue::InvalidValue {
                    subject: document.inputs[0].id.to_string(),
                    reason: "trim is not a gain from silence to +24 dB",
                })
            })
        };
        for trim in [0.0, 0.5, 1.0, MAX_GAIN] {
            assert_eq!(trim_issue(trim), None, "{trim}");
        }
        for trim in [-0.1, MAX_GAIN * 1.01, f32::NAN, f32::INFINITY] {
            assert_eq!(trim_issue(trim), Some(true), "{trim}");
        }
    }

    #[test]
    fn a_sync_offset_beyond_one_second_is_reported() {
        let offset_issue = |offset_ms: u32| {
            let mut document = default_document();
            document.inputs[0].sync_offset_ms = offset_ms;
            validate(&document).err().map(|issues| {
                issues.contains(&RoutingIssue::InvalidValue {
                    subject: document.inputs[0].id.to_string(),
                    reason: "sync offset is longer than one second",
                })
            })
        };
        for offset_ms in [0, 1, 120, MAX_SYNC_OFFSET_MS] {
            assert_eq!(offset_issue(offset_ms), None, "{offset_ms}");
        }
        for offset_ms in [MAX_SYNC_OFFSET_MS + 1, u32::MAX] {
            assert_eq!(offset_issue(offset_ms), Some(true), "{offset_ms}");
        }
    }
}
