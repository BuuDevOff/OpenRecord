//! A graph is checked before it replaces the running one (ADR-0021,
//! TASK.md 6.1x): every refused graph is refused with the reason that
//! names what is wrong, nothing reaches the mixer, and the running graph
//! keeps playing sample for sample as if nothing had been sent.

mod support;

use openrecord_application::ports::audio_engine::{
    AudioEngineError, AudioEnginePort, ConnectionPlan, GraphPlan, MixPlan, NodeKey, NodeKind,
    NodePlan, SourceKey, SourcePlan,
};
use openrecord_domain::audio_routing::{BusId, BusKind, ChannelRoute, ProcessorId, TapPoint};
use openrecord_domain::ids::AudioTrackId;
use openrecord_media_core::ChannelLayout;
use support::rig::{source, Rig};

const A: SourceKey = SourceKey(1);

fn input(key: SourceKey) -> NodeKey {
    NodeKey::Input(key)
}
fn bus(id: u64) -> NodeKey {
    NodeKey::Bus(BusId::from_raw(id))
}
fn track(id: u64) -> NodeKey {
    NodeKey::Track(AudioTrackId::from_raw(id))
}
fn processor(id: u64) -> NodeKey {
    NodeKey::Processor(ProcessorId::from_raw(id))
}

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

fn link(from: NodeKey, to: NodeKey, tap: TapPoint) -> ConnectionPlan {
    ConnectionPlan {
        from,
        to,
        tap,
        gain: 1.0,
        muted: false,
        map: None,
    }
}

fn route(from: u8, to: u8) -> ChannelRoute {
    ChannelRoute {
        from,
        to,
        gain: 1.0,
    }
}

fn sources() -> Vec<SourcePlan> {
    vec![source(1, "a")]
}

/// Input A into the Master bus, the Master bus into track 1.
fn running_graph() -> GraphPlan {
    let stereo = ChannelLayout::Stereo;
    GraphPlan {
        nodes: vec![
            node(input(A), NodeKind::Input, stereo),
            node(bus(10), NodeKind::Bus(BusKind::Master), stereo),
            node(track(1), NodeKind::Track, stereo),
        ],
        connections: vec![
            link(input(A), bus(10), TapPoint::PostFader),
            link(bus(10), track(1), TapPoint::PostFader),
        ],
    }
}

/// A stereo-to-5.1 channel map after the Master bus, read before its
/// fader (two channels) by track 2.
fn upmix_graph(map: Vec<ChannelRoute>) -> GraphPlan {
    let mut graph = running_graph();
    graph.nodes.push(node(
        processor(20),
        NodeKind::ChannelMap {
            output: ChannelLayout::FivePointOne,
            routes: vec![route(0, 0), route(1, 1)],
        },
        ChannelLayout::Stereo,
    ));
    graph
        .nodes
        .push(node(track(2), NodeKind::Track, ChannelLayout::Stereo));
    graph
        .connections
        .push(link(bus(10), processor(20), TapPoint::PostFader));
    let mut send = link(processor(20), track(2), TapPoint::PreFader);
    send.map = Some(map);
    graph.connections.push(send);
    graph
}

/// An engine running [`running_graph`] with its ramps settled.
fn running() -> Rig {
    let mut rig = Rig::new(&[("a", 1000.0, 0.5)]);
    rig.apply(&sources(), &running_graph());
    rig.warm_up();
    rig
}

fn refuse(rig: &Rig, graph: GraphPlan) -> String {
    let before = rig.engine.metrics().graph;
    let error = rig
        .engine
        .apply(MixPlan {
            sources: sources(),
            graph: Some(graph),
            effects: None,
        })
        .expect_err("the graph must be refused");
    let after = rig.engine.metrics().graph;
    assert_eq!(after.generation_sent, before.generation_sent, "{error}");
    assert_eq!(after.parameter_updates, before.parameter_updates, "{error}");
    match error {
        AudioEngineError::InvalidPlan(reason) => reason,
        other => panic!("expected InvalidPlan, got {other:?}"),
    }
}

#[test]
fn a_pre_fader_map_is_checked_against_the_signal_it_reads() {
    let mut rig = running();
    // Channel 4 (back left) exists after the upmix, not before its fader.
    let reason = refuse(&rig, upmix_graph(vec![route(0, 0), route(4, 1)]));
    assert!(
        reason.contains("connection processor-20 -> track-2")
            && reason.contains("channel route 4 -> 1 does not fit 2 -> 2 channels"),
        "{reason}"
    );
    rig.run(3);

    // Within the two pre-fader channels, the same graph runs.
    rig.apply(&sources(), &upmix_graph(vec![route(0, 0), route(1, 1)]));
    rig.run(3);
    let master = rig.output(bus(10));
    let send = rig.output(track(2));
    assert_eq!(send, master, "the pre-fader send is the Master bus signal");
}

#[test]
fn a_pre_fader_map_may_use_every_channel_a_downmix_reads() {
    // A 5.1-to-stereo map read before its fader carries six channels:
    // channel 4 is there, though the map's output has two.
    let mut rig = running();
    let mut graph = running_graph();
    graph.nodes.push(node(
        bus(30),
        NodeKind::Bus(BusKind::Submix),
        ChannelLayout::FivePointOne,
    ));
    graph.nodes.push(node(
        processor(31),
        NodeKind::ChannelMap {
            output: ChannelLayout::Stereo,
            routes: vec![route(0, 0), route(1, 1)],
        },
        ChannelLayout::FivePointOne,
    ));
    graph
        .nodes
        .push(node(track(3), NodeKind::Track, ChannelLayout::Stereo));
    graph
        .connections
        .push(link(input(A), bus(30), TapPoint::PostFader));
    graph
        .connections
        .push(link(bus(30), processor(31), TapPoint::PostFader));
    let mut send = link(processor(31), track(3), TapPoint::PreFader);
    send.map = Some(vec![route(0, 0), route(4, 1)]);
    graph.connections.push(send);
    rig.apply(&sources(), &graph);
    rig.run(3);
    // Stereo into 5.1 lands on the fronts: the back left channel (4) is
    // silent, the front left (0) carries the left side of A.
    let master = rig.output(bus(10));
    let third = rig.output(track(3));
    assert_eq!(third[0], master[0]);
    assert!(third[1].iter().all(|s| *s == 0.0));
}

#[test]
fn a_feedback_loop_is_named_by_its_own_nodes_in_signal_order() {
    let mut rig = running();
    let stereo = ChannelLayout::Stereo;
    let mut graph = running_graph();
    // bus-2 -> bus-3 -> processor-4 -> bus-2, fed by the Master bus and
    // feeding track 5, which is after the loop but not on it.
    graph.nodes.extend([
        node(track(5), NodeKind::Track, stereo),
        node(bus(3), NodeKind::Bus(BusKind::Submix), stereo),
        node(processor(4), NodeKind::Gain, stereo),
        node(bus(2), NodeKind::Bus(BusKind::Submix), stereo),
    ]);
    graph.connections.extend([
        link(bus(10), bus(2), TapPoint::PostFader),
        link(bus(3), processor(4), TapPoint::PostFader),
        link(processor(4), track(5), TapPoint::PostFader),
        link(bus(2), bus(3), TapPoint::PostFader),
        link(processor(4), bus(2), TapPoint::PreFader),
    ]);
    let reason = refuse(&rig, graph);
    assert_eq!(
        reason, "feedback loop: bus-3 -> processor-4 -> bus-2 -> bus-3",
        "the loop starts at its node listed first"
    );
    rig.run(3);
}

#[test]
fn a_track_fed_back_into_the_master_is_a_two_node_loop() {
    let rig = running();
    let mut graph = running_graph();
    graph
        .connections
        .push(link(track(1), bus(10), TapPoint::PreFader));
    assert_eq!(
        refuse(&rig, graph),
        "feedback loop: bus-10 -> track-1 -> bus-10"
    );
}

#[test]
fn a_connection_to_a_missing_node_names_it() {
    let rig = running();
    let mut graph = running_graph();
    graph
        .connections
        .push(link(bus(10), track(9), TapPoint::PostFader));
    assert_eq!(
        refuse(&rig, graph),
        "connection bus-10 -> track-9: node track-9 does not exist"
    );
    let mut graph = running_graph();
    graph
        .connections
        .push(link(processor(8), track(1), TapPoint::PreFader));
    assert_eq!(
        refuse(&rig, graph),
        "connection processor-8 -> track-1 (pre-fader): node processor-8 does not exist"
    );
}

#[test]
fn layouts_a_node_cannot_take_are_refused() {
    let rig = running();
    let mut graph = running_graph();
    graph.nodes[0].layout = ChannelLayout::Mono;
    assert_eq!(refuse(&rig, graph), "input node input-1 is not stereo");

    let mut graph = running_graph();
    graph.nodes.push(node(
        processor(6),
        NodeKind::Balance(0.5),
        ChannelLayout::FivePointOne,
    ));
    graph
        .connections
        .push(link(bus(10), processor(6), TapPoint::PostFader));
    assert_eq!(
        refuse(&rig, graph),
        "balance node processor-6 needs a stereo input and a balance in -1..=1"
    );

    // A map's routes must fit its own input and output layouts.
    let mut graph = running_graph();
    graph.nodes.push(node(
        processor(7),
        NodeKind::ChannelMap {
            output: ChannelLayout::Mono,
            routes: vec![route(0, 0), route(1, 1)],
        },
        ChannelLayout::Stereo,
    ));
    assert_eq!(
        refuse(&rig, graph),
        "processor-7: channel route 1 -> 1 does not fit 2 -> 1 channels"
    );

    // A connection's explicit routes must fit the node it feeds.
    let mut graph = running_graph();
    graph.nodes[2].layout = ChannelLayout::Mono;
    graph.connections[1].map = Some(vec![route(0, 0), route(1, 1)]);
    assert_eq!(
        refuse(&rig, graph),
        "connection bus-10 -> track-1: channel route 1 -> 1 does not fit 2 -> 1 channels"
    );
}

#[test]
fn a_refused_graph_leaves_the_running_one_playing_sample_for_sample() {
    // Two engines over the same tone: one is sent every invalid graph
    // above between its blocks, the other nothing. They render the same.
    let mut quiet = running();
    let mut busy = running();
    let mut looped = running_graph();
    looped
        .connections
        .push(link(track(1), bus(10), TapPoint::PreFader));
    let invalid = [looped, upmix_graph(vec![route(4, 0)]), {
        let mut graph = running_graph();
        graph
            .connections
            .push(link(bus(10), track(9), TapPoint::PostFader));
        graph
    }];
    for block in 0..12 {
        refuse(&busy, invalid[block % invalid.len()].clone());
        quiet.step();
        busy.step();
        assert_eq!(busy.output(track(1)), quiet.output(track(1)), "{block}");
        assert_eq!(busy.output(bus(10)), quiet.output(bus(10)), "{block}");
    }
}
