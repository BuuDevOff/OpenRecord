//! From a validated routing document to the engine's [`MixPlan`]
//! (ADR-0021).
//!
//! - Each input with a device kind becomes a source (key = the input's
//!   identifier) and an input node. So does each media file input: its
//!   source reads the file's pseudo-endpoint in capture mode, and
//!   [`audio_files`] lists the files behind those endpoints for the
//!   engine (ADR-0173). An application input's source reads its
//!   application's pseudo-endpoint (ADR-0323). Inputs of the other kinds
//!   (scene source, plugin) get an input node without a source here.
//! - Inputs, buses and tracks keep their fader and mute in their node;
//!   an input's trim (ADR-0110) and sync offset (ADR-0155) become its
//!   source's trim and sync offset.
//! - Each destination with its own mix becomes a stereo destination node,
//!   fed by the bus or track it follows (post-fader) or by its custom
//!   per-input entries.
//! - **Solo** is after-fader listen: while any input, bus or track is
//!   soloed, every Monitor bus hears only the soloed nodes, post-fader,
//!   at unity (a soloed node downstream of that Monitor bus is left out:
//!   it would loop). Tracks, recording and streaming do not change.
//! - **Monitoring** of each input (ADR-0154): a monitored input gets a
//!   post-fader send at unity into the monitoring bus of the routes,
//!   unless it already reaches that bus through connections that carry
//!   it (the send would double it), the document flags it as a loopback
//!   of the monitoring device, or that bus feeds a recorded or streamed
//!   output (`separation_issues`): monitored audio then has nowhere safe
//!   to go. An input monitored *only* keeps no other connection (pre- or
//!   post-fader) but those into Monitor buses that feed no such output,
//!   and no entry in a custom destination mix: its audio reaches no
//!   recording and no stream. The
//!   sends come before solo, which replaces what Monitor buses hear.
//! - The effect chain of each node (ADR-0071) becomes a [`ChainPlan`]
//!   on the node's key; the plan lists them all, so a chain removed
//!   from the document is removed from the engine.
//!
//! [`outputs`] names the tap each output reads (monitoring, recording,
//! streaming, VOD and each destination) and the tracks a stream carries.
//!
//! [`live_split`] splits the mix of a destination that keeps sources live
//! past Instant Delay in the two parts it carries (ADR-0243).
//!
//! [`monitoring`] then checks the plan against the monitor device: buffer
//! sizes, the latency of each path to the Monitor bus, and the
//! connections into it muted to prevent feedback (ADR-0113).
//!
//! [`latency`] plans the delays that align paths with different effect
//! latencies where they meet, and the tracks read side by side
//! (ADR-0156, proposed).

use std::collections::BTreeSet;

use openrecord_domain::audio_routing::{
    monitor_feedback, separation_issues, BusKind, Connection, DestinationMix, InputId, InputKind,
    MixRef, MonitorMode, NodeRef, Processor, ProcessorKind, RoutingDocument, RoutingIssue,
    TapPoint, ValidatedRouting,
};
use openrecord_domain::ids::DestinationId;
use openrecord_media_core::ChannelLayout;

use crate::ports::audio::{
    application_device, network_device, plugin_device, AudioEndpointId, AudioFlow, DeviceRef,
    EndpointSelector, StreamMode,
};
use crate::ports::audio_engine::{
    audio_file_endpoint, AudioFileSource, ChainPlan, ConnectionPlan, GraphPlan, MixPlan, NodeKey,
    NodeKind, NodePlan, SourceKey, SourcePlan, TapId,
};

pub mod heard;
pub mod latency;
pub mod live_split;
pub mod monitoring;
pub mod opus_outputs;
pub mod outputs;

/// The engine key of a document node.
#[must_use]
pub fn node_key(node: NodeRef) -> NodeKey {
    match node {
        NodeRef::Input(id) => NodeKey::Input(SourceKey(id.get())),
        NodeRef::Bus(id) => NodeKey::Bus(id),
        NodeRef::Track(id) => NodeKey::Track(id),
        NodeRef::Processor(id) => NodeKey::Processor(id),
    }
}

/// The tap carrying a mix reference.
#[must_use]
pub fn mix_tap(mix: MixRef) -> TapId {
    match mix {
        MixRef::Bus(id) => TapId::Bus(id),
        MixRef::Track(id) => TapId::Track(id),
    }
}

/// The tap a streaming destination should encode: its own mix if it has
/// one, otherwise the streaming mix. `None` when neither exists.
#[must_use]
pub fn destination_tap(document: &RoutingDocument, destination: DestinationId) -> Option<TapId> {
    if document.routes.destination_mix(destination).is_some() {
        Some(TapId::Destination(destination))
    } else {
        document.routes.streaming.map(mix_tap)
    }
}

fn source_of(input: &openrecord_domain::audio_routing::Input) -> Option<SourcePlan> {
    let device = |flow, device: &openrecord_domain::audio_routing::DeviceRef| {
        EndpointSelector::Device(DeviceRef {
            flow,
            id: AudioEndpointId::new(device.endpoint_id.clone()),
            name_hint: device.name_hint.clone(),
        })
    };
    let (endpoint, mode) = match &input.kind {
        InputKind::DefaultLoopback => (
            EndpointSelector::Default(AudioFlow::Render),
            StreamMode::Loopback,
        ),
        InputKind::Loopback(d) => (device(AudioFlow::Render, d), StreamMode::Loopback),
        InputKind::DefaultCapture => (
            EndpointSelector::Default(AudioFlow::Capture),
            StreamMode::Capture,
        ),
        InputKind::Capture(d) => (device(AudioFlow::Capture, d), StreamMode::Capture),
        InputKind::MediaFile { path, .. } => (
            EndpointSelector::Device(DeviceRef {
                flow: AudioFlow::Capture,
                id: audio_file_endpoint(SourceKey(input.id.get()), path),
                name_hint: None,
            }),
            StreamMode::Capture,
        ),
        InputKind::Application { executable } => (
            EndpointSelector::Device(application_device(executable)),
            StreamMode::Capture,
        ),
        InputKind::Network(source) => (
            EndpointSelector::Device(network_device(source)),
            StreamMode::Capture,
        ),
        kind => (
            EndpointSelector::Device(plugin_device(&kind.played_plugin()?)),
            StreamMode::Capture,
        ),
    };
    Some(SourcePlan {
        key: SourceKey(input.id.get()),
        label: input.name.clone(),
        endpoint,
        mode,
        gain: input.trim,
        muted: false,
        sync_offset: std::time::Duration::from_millis(u64::from(input.sync_offset_ms)),
    })
}

fn post(from: NodeKey, to: NodeKey) -> ConnectionPlan {
    ConnectionPlan {
        from,
        to,
        tap: TapPoint::PostFader,
        gain: 1.0,
        muted: false,
        map: None,
    }
}

/// The pan of a node of `layout`: only a stereo node is panned; any other
/// keeps its stored pan without effect.
fn stereo_pan(layout: ChannelLayout, pan: f32) -> f32 {
    if layout == ChannelLayout::Stereo {
        pan
    } else {
        0.0
    }
}

fn connection_plan(connection: &Connection) -> ConnectionPlan {
    ConnectionPlan {
        from: node_key(connection.from),
        to: node_key(connection.to),
        tap: connection.tap,
        gain: connection.gain,
        muted: connection.muted,
        map: connection.map.clone(),
    }
}

/// The node of `processor`: no strip, so unity, unmuted and centred.
fn processor_plan(processor: &Processor) -> NodePlan {
    let (kind, gain) = match &processor.kind {
        ProcessorKind::Gain { gain } => (NodeKind::Gain, *gain),
        ProcessorKind::Balance { balance } => (NodeKind::Balance(*balance), 1.0),
        ProcessorKind::ChannelMap(map) => (
            NodeKind::ChannelMap {
                output: map.output,
                routes: map.routes.clone(),
            },
            1.0,
        ),
        ProcessorKind::Sidechain {
            target: Some(target),
        } => {
            let target = node_key(*target);
            (NodeKind::Sidechain { target }, 1.0)
        }
        // It keys nothing yet and feeds nothing: a stage nobody hears.
        ProcessorKind::Sidechain { target: None } => (NodeKind::Gain, 1.0),
        ProcessorKind::Conditional {
            condition,
            pass_when,
        } => (
            NodeKind::Conditional {
                condition: *condition,
                pass_when: *pass_when,
            },
            1.0,
        ),
    };
    NodePlan {
        key: NodeKey::Processor(processor.id),
        kind,
        layout: processor.layout,
        gain,
        muted: false,
        pan: 0.0,
    }
}

/// The audio files the plan of `document` reads: one per media file
/// input, under the pseudo-endpoint its source names, with its loop
/// setting. Hand them to the engine
/// ([`AudioEnginePort::set_audio_files`]) before the plan.
///
/// [`AudioEnginePort::set_audio_files`]: crate::ports::audio_engine::AudioEnginePort::set_audio_files
#[must_use]
pub fn audio_files(document: &RoutingDocument) -> Vec<AudioFileSource> {
    document
        .inputs
        .iter()
        .filter_map(|input| match &input.kind {
            InputKind::MediaFile { path, looping } => Some(AudioFileSource::new(
                SourceKey(input.id.get()),
                path.clone(),
                *looping,
            )),
            _ => None,
        })
        .collect()
}

/// The plan of `routing`.
#[must_use]
pub fn build_plan(routing: &ValidatedRouting) -> MixPlan {
    let document = routing.document();
    let sources = document.inputs.iter().filter_map(source_of).collect();
    let mut nodes =
        Vec::with_capacity(document.nodes().count() + document.routes.destination_mixes.len());
    for input in &document.inputs {
        nodes.push(NodePlan {
            key: node_key(NodeRef::Input(input.id)),
            kind: NodeKind::Input,
            layout: ChannelLayout::Stereo,
            gain: input.strip.gain,
            muted: input.strip.muted,
            pan: input.strip.pan,
        });
    }
    for bus in &document.buses {
        nodes.push(NodePlan {
            key: NodeKey::Bus(bus.id),
            kind: NodeKind::Bus(bus.kind),
            layout: bus.layout,
            gain: bus.strip.gain,
            muted: bus.strip.muted,
            pan: stereo_pan(bus.layout, bus.strip.pan),
        });
    }
    for track in &document.tracks {
        nodes.push(NodePlan {
            key: NodeKey::Track(track.id),
            kind: NodeKind::Track,
            layout: track.layout,
            gain: track.strip.gain,
            muted: track.strip.muted,
            pan: stereo_pan(track.layout, track.strip.pan),
        });
    }
    nodes.extend(document.processors.iter().map(processor_plan));
    let mut connections: Vec<ConnectionPlan> =
        document.connections.iter().map(connection_plan).collect();
    apply_monitoring(document, &mut connections);
    apply_solo(document, &mut connections);
    for (destination, mix) in &document.routes.destination_mixes {
        let key = NodeKey::Destination(*destination);
        nodes.push(NodePlan {
            key,
            kind: NodeKind::Destination,
            layout: ChannelLayout::Stereo,
            gain: 1.0,
            muted: false,
            pan: 0.0,
        });
        match mix {
            DestinationMix::Follow(MixRef::Bus(bus)) => {
                connections.push(post(NodeKey::Bus(*bus), key));
            }
            DestinationMix::Follow(MixRef::Track(track)) => {
                connections.push(post(NodeKey::Track(*track), key));
            }
            DestinationMix::Custom(entries) => {
                let reaches_outputs = |input: InputId| {
                    document
                        .input(input)
                        .is_none_or(|i| i.monitor.reaches_outputs())
                };
                let entries = entries.iter().filter(|e| reaches_outputs(e.input));
                connections.extend(entries.map(|entry| ConnectionPlan {
                    from: node_key(NodeRef::Input(entry.input)),
                    to: key,
                    tap: entry.tap,
                    gain: entry.gain,
                    muted: entry.muted,
                    map: None,
                }));
            }
        }
    }
    let effects = document
        .effects
        .iter()
        .filter(|(_, chain)| !chain.is_empty())
        .map(|(node, chain)| ChainPlan {
            key: node_key(*node),
            chain: chain.clone(),
        })
        .collect();
    MixPlan {
        sources,
        graph: Some(GraphPlan { nodes, connections }),
        effects: Some(effects),
    }
}

/// Whether `node` is a Monitor bus of `document`.
fn is_monitor_bus(document: &RoutingDocument, node: NodeKey) -> bool {
    matches!(node, NodeKey::Bus(id) if document.bus(id).is_some_and(|b| b.kind == BusKind::Monitor))
}

/// Whether `from` already reaches `target` through `connections` that
/// carry its signal: unmuted, and not reading the post-fader signal of
/// a muted node on the way (`from`'s own mute aside, which silences a
/// send as much as any path).
fn already_reaches(
    document: &RoutingDocument,
    connections: &[ConnectionPlan],
    from: NodeKey,
    target: NodeKey,
) -> bool {
    let muted_node = |key: NodeKey| -> bool {
        let node = match key {
            NodeKey::Input(source) => NodeRef::Input(InputId::from_raw(source.0)),
            NodeKey::Bus(id) => NodeRef::Bus(id),
            NodeKey::Track(id) => NodeRef::Track(id),
            _ => return false,
        };
        document.strip(node).is_some_and(|s| s.muted)
    };
    let mut seen = BTreeSet::from([from]);
    let mut stack = vec![from];
    while let Some(node) = stack.pop() {
        if node == target {
            return true;
        }
        let silenced_here = node != from && muted_node(node);
        for connection in connections.iter().filter(|c| c.from == node && !c.muted) {
            if silenced_here && connection.tap == TapPoint::PostFader {
                continue;
            }
            if seen.insert(connection.to) {
                stack.push(connection.to);
            }
        }
    }
    false
}

/// Monitor buses that feed a recorded or streamed output: monitored
/// audio must not go through them.
fn leaking_monitors(document: &RoutingDocument) -> BTreeSet<NodeKey> {
    separation_issues(document)
        .iter()
        .filter_map(|issue| match issue {
            RoutingIssue::MonitorFeedsOutput { bus, .. } => Some(NodeKey::Bus(*bus)),
            _ => None,
        })
        .collect()
}

/// The per-input monitoring of ADR-0154: sends into the monitoring bus,
/// and the routes of inputs monitored only left out.
fn apply_monitoring(document: &RoutingDocument, connections: &mut Vec<ConnectionPlan>) {
    let monitored: Vec<_> = document
        .inputs
        .iter()
        .filter(|input| input.monitor.is_monitored())
        .collect();
    if monitored.is_empty() {
        return;
    }
    let leaking = leaking_monitors(document);
    for input in &monitored {
        if input.monitor == MonitorMode::MonitorOnly {
            let key = node_key(NodeRef::Input(input.id));
            connections.retain(|c| {
                c.from != key || (is_monitor_bus(document, c.to) && !leaking.contains(&c.to))
            });
        }
    }
    let Some(bus) = document.monitoring_bus().map(|b| b.id) else {
        return;
    };
    if leaking.contains(&NodeKey::Bus(bus)) {
        return;
    }
    let target = NodeKey::Bus(bus);
    for input in monitored {
        let key = node_key(NodeRef::Input(input.id));
        if monitor_feedback(document, input).is_some()
            || already_reaches(document, connections, key, target)
        {
            continue;
        }
        // The user's own link, muted, reads the same point: the engine
        // takes one per point.
        let heard = post(key, target);
        connections.retain(|c| (c.from, c.to, c.tap) != (heard.from, heard.to, heard.tap));
        connections.push(heard);
    }
}

/// Replace what each Monitor bus hears with the soloed nodes (AFL),
/// except one that the bus feeds itself, which would be a loop. A loop
/// can go through what solo gives another Monitor bus, so each bus is
/// checked against the connections as they are by then.
///
/// A Monitor bus that feeds a recorded or streamed output does not hear a
/// soloed node that may carry an input monitored only (ADR-0154): the
/// input itself, a Monitor bus, or what a Monitor bus feeds.
fn apply_solo(document: &RoutingDocument, connections: &mut Vec<ConnectionPlan>) {
    let soloed: Vec<NodeKey> = document
        .nodes()
        .filter(|node| document.strip(*node).is_some_and(|s| s.solo))
        .map(node_key)
        .collect();
    if soloed.is_empty() {
        return;
    }
    let mut monitors: Vec<NodeKey> = document
        .buses
        .iter()
        .filter(|b| b.kind == BusKind::Monitor)
        .map(|b| NodeKey::Bus(b.id))
        .collect();
    // The bus the user listens to comes first: of two soloed Monitor
    // buses, which cannot hear each other, it is the one that hears.
    let route = document.monitoring_bus().map(|b| NodeKey::Bus(b.id));
    monitors.sort_by_key(|monitor| Some(*monitor) != route);
    connections.retain(|c| !monitors.contains(&c.to));
    let leaking = leaking_monitors(document);
    let mut monitored_only: BTreeSet<NodeKey> = document
        .inputs
        .iter()
        .filter(|input| input.monitor == MonitorMode::MonitorOnly)
        .map(|input| node_key(NodeRef::Input(input.id)))
        .collect();
    if !monitored_only.is_empty() {
        for monitor in &monitors {
            monitored_only.extend(fed_by(connections, *monitor));
        }
    }
    for monitor in monitors {
        let fed = fed_by(connections, monitor);
        let leaks = leaking.contains(&monitor);
        connections.extend(
            soloed
                .iter()
                .filter(|node| !fed.contains(node))
                .filter(|node| !(leaks && monitored_only.contains(node)))
                .map(|node| post(*node, monitor)),
        );
    }
}

/// `node` and every node it feeds through `connections`, muted ones
/// included: the engine counts them in a loop.
fn fed_by(connections: &[ConnectionPlan], node: NodeKey) -> BTreeSet<NodeKey> {
    let mut fed = BTreeSet::from([node]);
    let mut stack = vec![node];
    while let Some(node) = stack.pop() {
        for connection in connections.iter().filter(|c| c.from == node) {
            if fed.insert(connection.to) {
                stack.push(connection.to);
            }
        }
    }
    fed
}

#[cfg(test)]
mod tests {
    use openrecord_domain::audio_routing::{
        default_document, validate, BusId, CustomMixEntry, RoutingCommand, Strip,
    };
    use openrecord_domain::ids::DestinationId;

    use super::*;

    fn plan_of(document: &RoutingDocument) -> MixPlan {
        let plan = build_plan(&validate(document).unwrap());
        plan.validate().unwrap();
        plan
    }

    #[test]
    fn the_default_document_reproduces_the_default_graph() {
        let document = default_document();
        let plan = plan_of(&document);
        assert_eq!(plan.sources.len(), 1);
        assert_eq!(plan.sources[0].key.0, document.inputs[0].id.get());
        assert_eq!(
            plan.sources[0].endpoint,
            EndpointSelector::Default(AudioFlow::Render)
        );
        assert_eq!(plan.sources[0].mode, StreamMode::Loopback);
        let graph = plan.graph.unwrap();
        // One input, the Master bus, six tracks.
        assert_eq!(graph.nodes.len(), 8);
        assert_eq!(graph.connections.len(), 2);
        let master = document.master().unwrap().id;
        assert_eq!(
            graph.tap_node(TapId::Master).map(|n| n.key),
            Some(NodeKey::Bus(master))
        );
    }

    #[test]
    fn an_input_trim_is_its_source_trim_and_the_fader_stays_on_the_node() {
        let mut document = default_document();
        let plan = plan_of(&document);
        assert_eq!(plan.sources[0].gain.to_bits(), 1.0_f32.to_bits());

        document.inputs[0].trim = 2.0;
        document.inputs[0].strip.gain = 0.5;
        let plan = plan_of(&document);
        assert_eq!(plan.sources[0].gain.to_bits(), 2.0_f32.to_bits());
        assert!(!plan.sources[0].muted);
        let graph = plan.graph.unwrap();
        let node = graph
            .nodes
            .iter()
            .find(|node| node.key == node_key(NodeRef::Input(document.inputs[0].id)))
            .unwrap();
        assert_eq!(node.gain.to_bits(), 0.5_f32.to_bits());
    }

    #[test]
    fn an_input_sync_offset_is_its_source_sync_offset() {
        use std::time::Duration;

        use openrecord_domain::audio_routing::limits::MAX_SYNC_OFFSET_MS;

        let mut document = default_document();
        assert_eq!(plan_of(&document).sources[0].sync_offset, Duration::ZERO);
        document.inputs[0].sync_offset_ms = 120;
        let plan = plan_of(&document);
        assert_eq!(plan.sources[0].sync_offset, Duration::from_millis(120));
        document.inputs[0].sync_offset_ms = MAX_SYNC_OFFSET_MS;
        let plan = plan_of(&document);
        // The document's longest offset is the engine's.
        assert_eq!(plan.sources[0].sync_offset, MixPlan::MAX_SYNC_OFFSET);
        assert!(plan.validate().is_ok());
    }

    #[test]
    fn effect_chains_are_planned_on_their_node_keys() {
        use openrecord_domain::audio_routing::{Effect, EffectChain, EffectKind};

        let mut document = default_document();
        let desktop = document.inputs[0].id;
        let master = document.master().unwrap().id;
        let gate = EffectChain::of(&[Effect::default_of(EffectKind::Gate)]);
        let reverb = EffectChain::of(&[Effect::default_of(EffectKind::Reverb)]);
        document
            .effects
            .insert(NodeRef::Input(desktop), gate.clone());
        document
            .effects
            .insert(NodeRef::Bus(master), reverb.clone());
        let effects = plan_of(&document).effects.unwrap();
        assert_eq!(
            effects,
            vec![
                ChainPlan {
                    key: NodeKey::Input(SourceKey(desktop.get())),
                    chain: gate,
                },
                ChainPlan {
                    key: NodeKey::Bus(master),
                    chain: reverb,
                },
            ]
        );
    }

    /// The service stores a document before it sends its plan, so a
    /// chain the document accepts must never make the plan invalid: every
    /// node of the document, silent inputs, unconnected buses and
    /// processors included, is a node of the plan's graph.
    #[test]
    fn a_chain_on_any_node_gives_a_valid_plan() {
        use openrecord_domain::audio_routing::{Effect, EffectChain, EffectKind};

        let mut document = default_document();
        for add in [
            document.add_input_command(
                "Game",
                InputKind::Application {
                    executable: "game.exe".into(),
                },
            ),
            document.add_bus_command("Aux", BusKind::Aux, ChannelLayout::Mono),
            document.add_processor_command(
                "Gain",
                ChannelLayout::Stereo,
                ProcessorKind::Gain { gain: 0.5 },
            ),
        ] {
            add.apply(&mut document).unwrap();
        }
        let chain = EffectChain::of(&[Effect::default_of(EffectKind::Compressor)]);
        let nodes: Vec<NodeRef> = document.nodes().collect();
        assert_eq!(nodes.len(), 11);
        for node in &nodes {
            document.effects.insert(*node, chain.clone());
        }
        let plan = plan_of(&document);
        let effects = plan.effects.unwrap();
        assert_eq!(effects.len(), nodes.len());
        let graph = plan.graph.unwrap();
        assert!(effects.iter().all(|c| graph.node(c.key).is_some()));
    }

    #[test]
    fn a_plugin_input_is_a_source_of_its_own() {
        let plugin = openrecord_domain::plugin::PluginId::parse("org.example.tone").unwrap();
        let mut document = default_document();
        let add = document.add_input_command("Tone", InputKind::of_plugin(&plugin));
        add.apply(&mut document).unwrap();
        let plan = plan_of(&document);
        assert_eq!(plan.sources[1].mode, StreamMode::Capture);
        assert_eq!(
            plan.sources[1].endpoint,
            EndpointSelector::Device(plugin_device(&plugin))
        );
    }

    #[test]
    fn silent_inputs_have_a_node_but_no_source() {
        let mut document = default_document();
        let add = document.add_input_command(
            "Synth",
            InputKind::Plugin {
                plugin: "synth".into(),
                source: "a later sound".into(),
            },
        );
        add.apply(&mut document).unwrap();
        let plan = plan_of(&document);
        assert_eq!(plan.sources.len(), 1);
        let synth = document.inputs[1].id;
        assert!(plan
            .graph
            .unwrap()
            .node(NodeKey::Input(SourceKey(synth.get())))
            .is_some());
    }

    #[test]
    fn an_application_input_reads_its_application_in_capture_mode() {
        let mut document = default_document();
        let add = document.add_input_command(
            "Game",
            InputKind::Application {
                executable: "Game.exe".into(),
            },
        );
        add.apply(&mut document).unwrap();
        let plan = plan_of(&document);
        assert_eq!(plan.sources.len(), 2);
        let source = &plan.sources[1];
        assert_eq!(source.key, SourceKey(document.inputs[1].id.get()));
        assert_eq!(
            source.endpoint,
            EndpointSelector::Device(application_device("Game.exe"))
        );
        assert_eq!(source.mode, StreamMode::Capture);
    }

    #[test]
    fn a_network_input_is_a_source_that_does_not_say_its_address() {
        use openrecord_domain::audio_routing::NetworkSource;

        let mut document = default_document();
        let source = NetworkSource::parse("http://192.0.2.7:8000/live.wav").unwrap();
        let add = document.add_input_command("Console", InputKind::Network(source.clone()));
        add.apply(&mut document).unwrap();
        let plan = plan_of(&document);
        let planned = &plan.sources[1];
        assert_eq!(planned.mode, StreamMode::Capture);
        let EndpointSelector::Device(device) = &planned.endpoint else {
            panic!("a device of its own");
        };
        assert_eq!(network_device(&source), *device);
        assert!(!device.id.as_str().contains("192.0"));
    }

    #[test]
    fn sidechain_and_conditional_nodes_reach_the_engines_plan() {
        use openrecord_domain::audio_routing::RoutingCondition;

        let mut document = default_document();
        let desktop = NodeRef::Input(document.inputs[0].id);
        let master = NodeRef::Bus(document.master().unwrap().id);
        for kind in [
            ProcessorKind::Sidechain { target: None },
            ProcessorKind::Conditional {
                condition: RoutingCondition::Live,
                pass_when: false,
            },
        ] {
            let add = document.add_processor_command("Node", ChannelLayout::Stereo, kind);
            add.apply(&mut document).unwrap();
        }
        let (key, gate) = (document.processors[0].id, document.processors[1].id);
        let kind_of = |document: &RoutingDocument, id| {
            let graph = plan_of(document).graph.unwrap();
            let node = graph.node(NodeKey::Processor(id)).unwrap();
            node.kind.clone()
        };
        assert_eq!(kind_of(&document, key), NodeKind::Gain);
        assert_eq!(
            kind_of(&document, gate),
            NodeKind::Conditional {
                condition: RoutingCondition::Live,
                pass_when: false,
            }
        );
        // `plan_of` checks the plan as the engine does.
        document.processors[0].kind = ProcessorKind::Sidechain {
            target: Some(master),
        };
        let link = document.connect_command(desktop, NodeRef::Processor(key), TapPoint::PostFader);
        link.apply(&mut document).unwrap();
        assert_eq!(
            kind_of(&document, key),
            NodeKind::Sidechain {
                target: node_key(master)
            }
        );
    }

    #[test]
    fn a_media_file_input_reads_its_file_endpoint_in_capture_mode() {
        let mut document = default_document();
        let add = document.add_input_command(
            "Intro",
            InputKind::MediaFile {
                path: "music/intro.wav".into(),
                looping: false,
            },
        );
        add.apply(&mut document).unwrap();
        let input = &mut document.inputs[1];
        input.trim = 0.5;
        input.sync_offset_ms = 40;
        let intro = input.id;
        let key = SourceKey(intro.get());
        let plan = plan_of(&document);
        assert_eq!(plan.sources.len(), 2);
        let source = plan.sources.iter().find(|s| s.key == key).unwrap();
        let endpoint = audio_file_endpoint(key, "music/intro.wav");
        assert_eq!(
            source.endpoint,
            EndpointSelector::Device(DeviceRef {
                flow: AudioFlow::Capture,
                id: endpoint.clone(),
                name_hint: None,
            })
        );
        assert_eq!(source.mode, StreamMode::Capture);
        assert!((source.gain - 0.5).abs() < f32::EPSILON);
        assert_eq!(source.sync_offset, std::time::Duration::from_millis(40));
        assert!(plan.graph.unwrap().node(NodeKey::Input(key)).is_some());

        let files = audio_files(&document);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].key, key);
        assert_eq!(files[0].endpoint, endpoint);
        assert_eq!(files[0].path, "music/intro.wav");
        assert!(!files[0].looping);
        assert_eq!(audio_files(&default_document()), Vec::new());
    }

    #[test]
    fn destination_mixes_become_destination_nodes() {
        let mut document = default_document();
        let desktop = document.inputs[0].id;
        let track = document.tracks[1].id;
        document.routes.destination_mixes = vec![
            (
                DestinationId::from_raw(1),
                DestinationMix::Follow(MixRef::Track(track)),
            ),
            (
                DestinationId::from_raw(2),
                DestinationMix::Custom(vec![CustomMixEntry {
                    input: desktop,
                    gain: 0.5,
                    muted: false,
                    tap: TapPoint::PreFader,
                }]),
            ),
        ];
        let plan = plan_of(&document);
        let graph = plan.graph.unwrap();
        let first = NodeKey::Destination(DestinationId::from_raw(1));
        let second = NodeKey::Destination(DestinationId::from_raw(2));
        assert!(graph
            .connections
            .iter()
            .any(|c| c.from == NodeKey::Track(track) && c.to == first));
        let custom = graph.connections.iter().find(|c| c.to == second).unwrap();
        assert_eq!(custom.from, NodeKey::Input(SourceKey(desktop.get())));
        assert_eq!(custom.tap, TapPoint::PreFader);
        assert!((custom.gain - 0.5).abs() < f32::EPSILON);
        assert_eq!(
            destination_tap(&document, DestinationId::from_raw(2)),
            Some(TapId::Destination(DestinationId::from_raw(2)))
        );
        assert_eq!(
            destination_tap(&document, DestinationId::from_raw(3)),
            Some(TapId::Bus(document.master().unwrap().id))
        );
    }

    #[test]
    fn solo_changes_only_what_monitor_buses_hear() {
        let mut document = default_document();
        let master = NodeRef::Bus(document.master().unwrap().id);
        let desktop = NodeRef::Input(document.inputs[0].id);
        let add = document.add_bus_command("Monitor", BusKind::Monitor, ChannelLayout::Stereo);
        add.apply(&mut document).unwrap();
        let monitor = NodeRef::Bus(document.buses[1].id);
        let feed = document.connect_command(master, monitor, TapPoint::PostFader);
        feed.apply(&mut document).unwrap();
        let without = plan_of(&document).graph.unwrap();

        RoutingCommand::SetStrip {
            node: desktop,
            strip: Strip {
                gain: 0.5,
                muted: false,
                solo: true,
                pan: 0.0,
            },
        }
        .apply(&mut document)
        .unwrap();
        let with = plan_of(&document).graph.unwrap();
        let into_monitor = |graph: &GraphPlan| -> Vec<NodeKey> {
            graph
                .connections
                .iter()
                .filter(|c| c.to == node_key(monitor))
                .map(|c| c.from)
                .collect()
        };
        assert_eq!(into_monitor(&without), [node_key(master)]);
        assert_eq!(into_monitor(&with), [node_key(desktop)]);
        let others = |graph: &GraphPlan| -> Vec<ConnectionPlan> {
            graph
                .connections
                .iter()
                .filter(|c| c.to != node_key(monitor))
                .cloned()
                .collect()
        };
        assert_eq!(others(&without), others(&with));
    }

    /// A default document with a microphone feeding Master, a pre-fader
    /// send to track 2, a custom destination mix, and a monitoring bus
    /// that nothing feeds.
    fn monitored_document() -> (RoutingDocument, InputId, NodeRef) {
        let mut document = default_document();
        let master = NodeRef::Bus(document.master().unwrap().id);
        let add = document.add_input_command("Microphone", InputKind::DefaultCapture);
        add.apply(&mut document).unwrap();
        let mic = document.inputs[1].id;
        let second = NodeRef::Track(document.tracks[1].id);
        for (to, tap) in [(master, TapPoint::PostFader), (second, TapPoint::PreFader)] {
            let connect = document.connect_command(NodeRef::Input(mic), to, tap);
            connect.apply(&mut document).unwrap();
        }
        document.routes.destination_mixes = vec![(
            DestinationId::from_raw(1),
            DestinationMix::Custom(vec![CustomMixEntry {
                input: mic,
                gain: 1.0,
                muted: false,
                tap: TapPoint::PreFader,
            }]),
        )];
        let add = document.add_bus_command("Monitor", BusKind::Monitor, ChannelLayout::Stereo);
        add.apply(&mut document).unwrap();
        let monitor = NodeRef::Bus(document.buses.last().unwrap().id);
        let NodeRef::Bus(bus) = monitor else {
            unreachable!()
        };
        document.routes.monitoring.bus = Some(bus);
        (document, mic, monitor)
    }

    fn sends_from(graph: &GraphPlan, from: NodeRef) -> Vec<(NodeKey, TapPoint)> {
        graph
            .connections
            .iter()
            .filter(|c| c.from == node_key(from))
            .map(|c| (c.to, c.tap))
            .collect()
    }

    #[test]
    fn an_input_monitored_only_reaches_the_monitoring_bus_and_nothing_else() {
        let (mut document, mic, monitor) = monitored_document();
        let off = plan_of(&document).graph.unwrap();
        document.inputs[1].monitor = MonitorMode::Off;
        assert_eq!(plan_of(&document).graph.unwrap(), off);
        let master = node_key(NodeRef::Bus(document.master().unwrap().id));
        let second = node_key(NodeRef::Track(document.tracks[1].id));
        let destination = NodeKey::Destination(DestinationId::from_raw(1));
        assert_eq!(
            sends_from(&off, NodeRef::Input(mic)),
            [
                (master, TapPoint::PostFader),
                (second, TapPoint::PreFader),
                (destination, TapPoint::PreFader),
            ]
        );

        document.inputs[1].monitor = MonitorMode::MonitorOnly;
        let only = plan_of(&document).graph.unwrap();
        assert_eq!(
            sends_from(&only, NodeRef::Input(mic)),
            [(node_key(monitor), TapPoint::PostFader)]
        );
        let send = only
            .connections
            .iter()
            .find(|c| c.to == node_key(monitor))
            .unwrap();
        assert_eq!(send.gain.to_bits(), 1.0_f32.to_bits());
        assert!(!send.muted && send.map.is_none());
        // Every other connection is as it was.
        let others = |graph: &GraphPlan| -> Vec<ConnectionPlan> {
            graph
                .connections
                .iter()
                .filter(|c| c.from != node_key(NodeRef::Input(mic)))
                .cloned()
                .collect()
        };
        assert_eq!(others(&only), others(&off));

        // An input of its own into the Monitor bus is kept, and no send
        // doubles it.
        let direct = document.connect_command(NodeRef::Input(mic), monitor, TapPoint::PreFader);
        direct.apply(&mut document).unwrap();
        let graph = plan_of(&document).graph.unwrap();
        assert_eq!(
            sends_from(&graph, NodeRef::Input(mic)),
            [(node_key(monitor), TapPoint::PreFader)]
        );
    }

    #[test]
    fn an_input_monitored_and_output_keeps_its_routes_and_is_never_heard_twice() {
        let (mut document, mic, monitor) = monitored_document();
        let off = plan_of(&document).graph.unwrap();
        document.inputs[1].monitor = MonitorMode::MonitorAndOutput;
        let both = plan_of(&document).graph.unwrap();
        // The send comes after the input's connections, before the
        // destination mixes.
        let mut expected = sends_from(&off, NodeRef::Input(mic));
        expected.insert(2, (node_key(monitor), TapPoint::PostFader));
        assert_eq!(sends_from(&both, NodeRef::Input(mic)), expected);
        assert_eq!(both.connections.len(), off.connections.len() + 1);

        // Master already feeds the Monitor bus: the microphone is heard
        // there through Master, so no send of its own.
        let master = NodeRef::Bus(document.master().unwrap().id);
        let feed = document.connect_command(master, monitor, TapPoint::PostFader);
        feed.apply(&mut document).unwrap();
        let through_master = plan_of(&document).graph.unwrap();
        assert!(!through_master
            .connections
            .iter()
            .any(|c| c.from == node_key(NodeRef::Input(mic)) && c.to == node_key(monitor)));
        // ...unless that path is silenced: Master muted, or its feed.
        let mut muted = document.clone();
        muted.buses[0].strip.muted = true;
        let graph = plan_of(&muted).graph.unwrap();
        assert!(graph
            .connections
            .iter()
            .any(|c| c.from == node_key(NodeRef::Input(mic)) && c.to == node_key(monitor)));
        let mut cut = document.clone();
        cut.connections.last_mut().unwrap().muted = true;
        let graph = plan_of(&cut).graph.unwrap();
        assert!(graph
            .connections
            .iter()
            .any(|c| c.from == node_key(NodeRef::Input(mic)) && c.to == node_key(monitor)));
        // The microphone's own mute silences any path and the send alike:
        // it does not bring a send.
        let mut own = document;
        own.inputs[1].strip.muted = true;
        let graph = plan_of(&own).graph.unwrap();
        assert!(!graph
            .connections
            .iter()
            .any(|c| c.from == node_key(NodeRef::Input(mic)) && c.to == node_key(monitor)));
    }

    #[test]
    fn a_monitored_input_is_heard_over_its_own_muted_link() {
        let (mut document, mic, monitor) = monitored_document();
        document.inputs[1].monitor = MonitorMode::MonitorAndOutput;
        let from = NodeRef::Input(mic);
        for tap in [TapPoint::PostFader, TapPoint::PreEffects] {
            let link = document.connect_command(from, monitor, tap);
            link.apply(&mut document).unwrap();
            document.connections.last_mut().unwrap().muted = true;
        }
        let plan = plan_of(&document);
        plan.validate().expect("one link per point");
        let graph = plan.graph.unwrap();
        let heard: Vec<(TapPoint, bool)> = graph
            .connections
            .iter()
            .filter(|c| (c.from, c.to) == (node_key(from), node_key(monitor)))
            .map(|c| (c.tap, c.muted))
            .collect();
        assert_eq!(
            heard,
            [(TapPoint::PreEffects, true), (TapPoint::PostFader, false)]
        );
    }

    #[test]
    fn no_send_goes_where_monitored_audio_could_leak_or_feed_back() {
        // A Monitor bus that feeds a recorded track would carry the send
        // into the recording: no send, and an input monitored only is
        // then heard nowhere.
        let (mut document, mic, monitor) = monitored_document();
        let third = NodeRef::Track(document.tracks[2].id);
        let leak = document.connect_command(monitor, third, TapPoint::PostFader);
        leak.apply(&mut document).unwrap();
        assert_eq!(separation_issues(&document).len(), 1);
        document.inputs[1].monitor = MonitorMode::MonitorOnly;
        let graph = plan_of(&document).graph.unwrap();
        assert_eq!(sends_from(&graph, NodeRef::Input(mic)).len(), 0);
        // A connection of the user's into that bus is left out too: it
        // would carry the microphone into track 3.
        let drawn = document.connect_command(NodeRef::Input(mic), monitor, TapPoint::PostFader);
        drawn.apply(&mut document).unwrap();
        let graph = plan_of(&document).graph.unwrap();
        assert_eq!(sends_from(&graph, NodeRef::Input(mic)).len(), 0);
        // Off, the microphone keeps it, as drawn.
        document.inputs[1].monitor = MonitorMode::Off;
        let graph = plan_of(&document).graph.unwrap();
        assert!(sends_from(&graph, NodeRef::Input(mic))
            .contains(&(node_key(monitor), TapPoint::PostFader)));

        // No monitoring route: nothing to send to.
        let (mut document, mic, _) = monitored_document();
        document.routes.monitoring.bus = None;
        document.inputs[1].monitor = MonitorMode::MonitorAndOutput;
        let graph = plan_of(&document).graph.unwrap();
        assert!(!sends_from(&graph, NodeRef::Input(mic))
            .iter()
            .any(|(to, _)| matches!(to, NodeKey::Bus(id) if document.bus(*id).is_some_and(|b| b.kind == BusKind::Monitor))));

        // Desktop Audio monitored on the default speakers (a document
        // saved by hand or by another build): no send.
        let (mut document, _, monitor) = monitored_document();
        let desktop = document.inputs[0].id;
        document.inputs[0].monitor = MonitorMode::MonitorAndOutput;
        let graph = plan_of(&document).graph.unwrap();
        assert!(!sends_from(&graph, NodeRef::Input(desktop))
            .contains(&(node_key(monitor), TapPoint::PostFader)));
    }

    #[test]
    fn solo_replaces_the_monitor_sends_too() {
        let (mut document, mic, monitor) = monitored_document();
        document.inputs[1].monitor = MonitorMode::MonitorOnly;
        let track = NodeRef::Track(document.tracks[0].id);
        document.tracks[0].strip.solo = true;
        let graph = plan_of(&document).graph.unwrap();
        let into_monitor: Vec<NodeKey> = graph
            .connections
            .iter()
            .filter(|c| c.to == node_key(monitor))
            .map(|c| c.from)
            .collect();
        assert_eq!(into_monitor, [node_key(track)]);
        // The microphone still reaches no output.
        assert_eq!(sends_from(&graph, NodeRef::Input(mic)).len(), 0);
    }

    #[test]
    fn soloing_every_monitor_bus_gives_a_plan_the_engine_takes() {
        let mut document = default_document();
        let desktop = NodeRef::Input(document.inputs[0].id);
        for name in ["Speakers", "Phones"] {
            let add = document.add_bus_command(name, BusKind::Monitor, ChannelLayout::Stereo);
            add.apply(&mut document).unwrap();
        }
        let (speakers, phones) = (document.buses[1].id, document.buses[2].id);
        document.routes.monitoring.bus = Some(phones);
        document.buses[1].strip.solo = true;
        document.buses[2].strip.solo = true;
        let into = |graph: &GraphPlan, bus: BusId| -> Vec<NodeKey> {
            graph
                .connections
                .iter()
                .filter(|c| c.to == NodeKey::Bus(bus))
                .map(|c| c.from)
                .collect()
        };
        // `plan_of` checks the plan as the engine does: each hearing the
        // other would be a loop. The bus the user listens to hears both.
        let graph = plan_of(&document).graph.unwrap();
        assert_eq!(into(&graph, phones), [NodeKey::Bus(speakers)]);
        assert_eq!(into(&graph, speakers), Vec::<NodeKey>::new());

        // Whatever else is soloed is still heard on each of them.
        document.inputs[0].strip.solo = true;
        let graph = plan_of(&document).graph.unwrap();
        assert_eq!(
            into(&graph, phones),
            [node_key(desktop), NodeKey::Bus(speakers)]
        );
        assert_eq!(into(&graph, speakers), [node_key(desktop)]);
    }

    #[test]
    fn solo_never_carries_an_input_monitored_only_into_an_output() {
        // The Monitor bus feeds recorded track 3.
        let (mut document, mic, monitor) = monitored_document();
        let third = NodeRef::Track(document.tracks[2].id);
        let leak = document.connect_command(monitor, third, TapPoint::PostFader);
        leak.apply(&mut document).unwrap();
        document.inputs[1].monitor = MonitorMode::MonitorOnly;
        document.inputs[1].strip.solo = true;
        let graph = plan_of(&document).graph.unwrap();
        assert_eq!(sends_from(&graph, NodeRef::Input(mic)), []);

        // Another Monitor bus, which feeds nothing, plays it; soloed too,
        // that bus does not carry it into the first one.
        let add = document.add_bus_command("Phones", BusKind::Monitor, ChannelLayout::Stereo);
        add.apply(&mut document).unwrap();
        let bus = document.buses.last().unwrap().id;
        let phones = NodeRef::Bus(bus);
        document.routes.monitoring.bus = Some(bus);
        document.buses.last_mut().unwrap().strip.solo = true;
        let graph = plan_of(&document).graph.unwrap();
        assert_eq!(
            sends_from(&graph, NodeRef::Input(mic)),
            [(node_key(phones), TapPoint::PostFader)]
        );
        assert_eq!(sends_from(&graph, phones), []);

        // An input that may reach outputs is soloed as ever.
        document.inputs[1].monitor = MonitorMode::Off;
        let graph = plan_of(&document).graph.unwrap();
        assert!(sends_from(&graph, NodeRef::Input(mic))
            .contains(&(node_key(monitor), TapPoint::PostFader)));
    }
}
