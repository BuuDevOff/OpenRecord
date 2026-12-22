//! From a validated routing document to the engine's [`MixPlan`]
//! (ADR-0021).
//!
//! - Each input with a device kind becomes a source (key = the input's
//!   identifier) and an input node. Inputs of the reserved kinds
//!   (application, scene source, media file, plugin) get an input node
//!   without a source: they are silent until their capture exists.
//! - Inputs, buses and tracks keep their fader and mute in their node;
//!   source trims stay at unity.
//! - Each destination with its own mix becomes a stereo destination node,
//!   fed by the bus or track it follows (post-fader) or by its custom
//!   per-input entries.
//! - **Solo** is after-fader listen: while any input, bus or track is
//!   soloed, every Monitor bus hears only the soloed nodes, post-fader,
//!   at unity (a soloed node downstream of that Monitor bus is left out:
//!   it would loop). Tracks, recording and streaming do not change.
//! - The effect chain of each node (ADR-0071) becomes a [`ChainPlan`]
//!   on the node's key; the plan lists them all, so a chain removed
//!   from the document is removed from the engine.
//!
//! [`outputs`] names the tap each output reads (monitoring, recording,
//! streaming, VOD and each destination) and the tracks a stream carries.
//!
//! [`monitoring`] then checks the plan against the monitor device: buffer
//! sizes, the latency of each path to the Monitor bus, and the
//! connections into it muted to prevent feedback (ADR-0113).

use std::collections::{BTreeMap, BTreeSet};

use openrecord_domain::audio_routing::{
    BusKind, Connection, DestinationMix, InputKind, MixRef, NodeRef, Processor, ProcessorKind,
    RoutingDocument, TapPoint, ValidatedRouting,
};
use openrecord_domain::ids::DestinationId;
use openrecord_media_core::ChannelLayout;

use crate::ports::audio::{AudioEndpointId, AudioFlow, DeviceRef, EndpointSelector, StreamMode};
use crate::ports::audio_engine::{
    ChainPlan, ConnectionPlan, GraphPlan, MixPlan, NodeKey, NodeKind, NodePlan, SourceKey,
    SourcePlan, TapId,
};

pub mod monitoring;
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
        _ => return None,
    };
    Some(SourcePlan {
        key: SourceKey(input.id.get()),
        label: input.name.clone(),
        endpoint,
        mode,
        gain: input.trim,
        muted: false,
        sync_offset: std::time::Duration::ZERO,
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
                connections.extend(entries.iter().map(|entry| ConnectionPlan {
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

/// Replace what each Monitor bus hears with the soloed nodes (AFL).
fn apply_solo(document: &RoutingDocument, connections: &mut Vec<ConnectionPlan>) {
    let soloed: Vec<NodeRef> = document
        .nodes()
        .filter(|node| document.strip(*node).is_some_and(|s| s.solo))
        .collect();
    if soloed.is_empty() {
        return;
    }
    let monitors: Vec<NodeRef> = document
        .buses
        .iter()
        .filter(|b| b.kind == BusKind::Monitor)
        .map(|b| NodeRef::Bus(b.id))
        .collect();
    let mut outgoing: BTreeMap<NodeRef, Vec<NodeRef>> = BTreeMap::new();
    for connection in &document.connections {
        outgoing
            .entry(connection.from)
            .or_default()
            .push(connection.to);
    }
    for monitor in monitors {
        let mut downstream = BTreeSet::new();
        let mut stack = vec![monitor];
        while let Some(node) = stack.pop() {
            for next in outgoing.get(&node).into_iter().flatten() {
                if downstream.insert(*next) {
                    stack.push(*next);
                }
            }
        }
        let key = node_key(monitor);
        connections.retain(|c| c.to != key);
        connections.extend(
            soloed
                .iter()
                .filter(|s| **s != monitor && !downstream.contains(s))
                .map(|s| post(node_key(*s), key)),
        );
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::audio_routing::{
        default_document, validate, CustomMixEntry, RoutingCommand, Strip,
    };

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
    /// node of the document, reserved inputs, unconnected buses and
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
    fn reserved_inputs_have_a_node_but_no_source() {
        let mut document = default_document();
        let add = document.add_input_command(
            "Game",
            InputKind::Application {
                executable: "game.exe".into(),
            },
        );
        add.apply(&mut document).unwrap();
        let plan = plan_of(&document);
        assert_eq!(plan.sources.len(), 1);
        let game = document.inputs[1].id;
        assert!(plan
            .graph
            .unwrap()
            .node(NodeKey::Input(SourceKey(game.get())))
            .is_some());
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
}
