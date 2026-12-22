use openrecord_domain::audio_routing::{BusId, BusKind, ChannelRoute, ProcessorId, TapPoint};
use openrecord_domain::ids::AudioTrackId;
use openrecord_media_core::ChannelLayout;

use super::*;
use crate::ports::audio_engine::{ConnectionPlan, SourceKey};

const MIC: NodeKey = NodeKey::Input(SourceKey(1));
const MUSIC: NodeKey = NodeKey::Input(SourceKey(2));
const MASTER: NodeKey = NodeKey::Bus(BusId::from_raw(1));
const LEFT: NodeKey = NodeKey::Track(AudioTrackId::from_raw(1));
const RIGHT: NodeKey = NodeKey::Track(AudioTrackId::from_raw(2));
const NODE: NodeKey = NodeKey::Processor(ProcessorId::from_raw(1));
const OTHER: NodeKey = NodeKey::Processor(ProcessorId::from_raw(2));

fn node(key: NodeKey, kind: NodeKind, layout: ChannelLayout) -> NodePlan {
    NodePlan {
        key,
        kind,
        layout,
        gain: 1.0,
        muted: false,
        pan: 0.0,
    }
}

fn link(from: NodeKey, to: NodeKey, map: Option<Vec<(u8, u8)>>) -> ConnectionPlan {
    ConnectionPlan {
        from,
        to,
        tap: TapPoint::PostFader,
        gain: 1.0,
        muted: false,
        map: map.map(|routes| {
            routes
                .into_iter()
                .map(|(from, to)| ChannelRoute {
                    from,
                    to,
                    gain: 1.0,
                })
                .collect()
        }),
    }
}

fn stereo(key: NodeKey, kind: NodeKind) -> NodePlan {
    node(key, kind, ChannelLayout::Stereo)
}

fn mono(key: NodeKey, kind: NodeKind) -> NodePlan {
    node(key, kind, ChannelLayout::Mono)
}

fn refusal(graph: &GraphPlan) -> String {
    match graph.validate(&[]) {
        Err(AudioEngineError::InvalidPlan(message)) => message,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

/// The microphone through a splitter: its left channel to one mono
/// track, its right channel to another.
fn split(maps: [Option<Vec<(u8, u8)>>; 2]) -> GraphPlan {
    let [left, right] = maps;
    GraphPlan {
        nodes: vec![
            stereo(MIC, NodeKind::Input),
            stereo(NODE, NodeKind::Splitter),
            mono(LEFT, NodeKind::Track),
            mono(RIGHT, NodeKind::Track),
        ],
        connections: vec![
            link(MIC, NODE, None),
            link(NODE, LEFT, left),
            link(NODE, RIGHT, right),
        ],
    }
}

/// Two inputs merged into a stereo merger, then the Master bus.
fn merge(maps: [Option<Vec<(u8, u8)>>; 2]) -> GraphPlan {
    let [mic, music] = maps;
    GraphPlan {
        nodes: vec![
            stereo(MIC, NodeKind::Input),
            stereo(MUSIC, NodeKind::Input),
            stereo(NODE, NodeKind::Merger),
            stereo(MASTER, NodeKind::Bus(BusKind::Master)),
        ],
        connections: vec![
            link(MIC, NODE, mic),
            link(MUSIC, NODE, music),
            link(NODE, MASTER, None),
        ],
    }
}

/// Music into the Master bus, keyed by the microphone through a
/// sidechain input listed after the bus.
fn ducking() -> GraphPlan {
    GraphPlan {
        nodes: vec![
            stereo(MIC, NodeKind::Input),
            stereo(MUSIC, NodeKind::Input),
            stereo(MASTER, NodeKind::Bus(BusKind::Master)),
            stereo(NODE, NodeKind::Sidechain { target: MASTER }),
        ],
        connections: vec![link(MUSIC, MASTER, None), link(MIC, NODE, None)],
    }
}

#[test]
fn a_splitter_sends_each_channel_to_its_own_node() {
    split([Some(vec![(0, 0)]), Some(vec![(1, 0)])])
        .validate(&[])
        .unwrap();
}

#[test]
fn a_splitter_refuses_an_output_without_a_map_or_reading_a_channel_twice() {
    let message = refusal(&split([Some(vec![(0, 0)]), None]));
    assert!(message.contains("names the channels it reads"), "{message}");
    let message = refusal(&split([Some(vec![(0, 0)]), Some(vec![(0, 0), (1, 0)])]));
    assert!(message.contains("reads the same channel"), "{message}");
}

#[test]
fn a_merger_takes_each_input_on_its_own_channels() {
    merge([Some(vec![(0, 0)]), Some(vec![(0, 1)])])
        .validate(&[])
        .unwrap();
}

#[test]
fn a_merger_refuses_an_input_without_a_map_or_writing_a_channel_twice() {
    let message = refusal(&merge([Some(vec![(0, 0)]), None]));
    assert!(
        message.contains("names the channels it writes"),
        "{message}"
    );
    let message = refusal(&merge([Some(vec![(0, 0), (1, 1)]), Some(vec![(0, 1)])]));
    assert!(message.contains("writes the same channel"), "{message}");
}

#[test]
fn a_sidechain_renders_before_the_node_it_keys() {
    let graph = ducking();
    let order = graph.validate(&[]).unwrap();
    let at = |key| {
        let index = graph.nodes.iter().position(|n| n.key == key).unwrap();
        order.iter().position(|&n| n == index).unwrap()
    };
    assert!(at(NODE) < at(MASTER));
    assert_eq!(
        graph.sidechain_edges().collect::<Vec<_>>(),
        [(NODE, MASTER)]
    );
}

#[test]
fn a_sidechain_keys_another_existing_node_once_and_feeds_nothing() {
    let mut graph = ducking();
    graph.nodes[3].kind = NodeKind::Sidechain { target: NODE };
    assert!(refusal(&graph).contains("not another node"));
    graph.nodes[3].kind = NodeKind::Sidechain { target: OTHER };
    assert!(refusal(&graph).contains("not another node"));

    let mut graph = ducking();
    graph
        .nodes
        .push(stereo(OTHER, NodeKind::Sidechain { target: MASTER }));
    assert!(refusal(&graph).contains("two sidechain inputs"));

    let mut graph = ducking();
    graph.nodes.push(stereo(LEFT, NodeKind::Track));
    graph.connections.push(link(NODE, LEFT, None));
    assert!(refusal(&graph).contains("it only keys"));
}

#[test]
fn a_node_keying_itself_through_its_sidechain_is_a_loop() {
    let mut graph = ducking();
    graph.connections.push(link(MASTER, NODE, None));
    let message = refusal(&graph);
    assert!(message.contains("feedback loop"), "{message}");
    assert!(message.contains(&NODE.to_string()), "{message}");
}

#[test]
fn a_conditional_node_is_a_processor() {
    let gate = NodeKind::Conditional {
        condition: RoutingCondition::Live,
        pass_when: true,
    };
    let mut graph = GraphPlan {
        nodes: vec![
            stereo(MIC, NodeKind::Input),
            stereo(NODE, gate.clone()),
            stereo(MASTER, NodeKind::Bus(BusKind::Master)),
        ],
        connections: vec![link(MIC, NODE, None), link(NODE, MASTER, None)],
    };
    graph.validate(&[]).unwrap();
    graph.nodes[2].kind = gate;
    assert!(refusal(&graph).contains("kind of another key"));
}

#[test]
fn network_inputs_and_device_outputs_are_not_available_yet() {
    for (kind, what) in [
        (NodeKind::NetworkInput, "network input"),
        (NodeKind::PhysicalOutput, "physical output"),
        (NodeKind::VirtualOutput, "virtual output"),
    ] {
        let graph = GraphPlan {
            nodes: vec![stereo(NODE, kind)],
            connections: Vec::new(),
        };
        let message = refusal(&graph);
        assert!(message.contains(what), "{message}");
        assert!(message.contains("not available yet"), "{message}");
    }
}

#[test]
fn conditions_have_fixed_positions_and_names() {
    for (i, condition) in RoutingCondition::ALL.into_iter().enumerate() {
        assert_eq!(condition.index(), i);
    }
    assert_eq!(RoutingCondition::Recording.to_string(), "recording");
    assert_eq!(RoutingCondition::Live.to_string(), "live");
}
