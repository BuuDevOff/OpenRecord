//! Routing changes while the engine runs (ADR-0021): every block of
//! every node is compared with an offline reference render, a tone moved
//! between tracks does not click, and the default graph is bit-exact.

mod support;

use openrecord_application::ports::audio_engine::AudioEnginePort;
use openrecord_application::ports::audio_engine::{
    ConnectionPlan, GraphPlan, MixPlan, NodeKey, NodeKind, NodePlan, SourceKey, SourcePlan,
    DEFAULT_MASTER_BUS, DEFAULT_TRACK,
};
use openrecord_domain::audio_routing::{BusId, BusKind, ChannelRoute, ProcessorId, TapPoint};
use openrecord_domain::ids::AudioTrackId;
use openrecord_media_core::ChannelLayout;
use support::reference_render::{blocks, max_difference, Reference};
use support::rig::{source, Rig};

const A: SourceKey = SourceKey(1);
const B: SourceKey = SourceKey(2);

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

fn node(key: NodeKey, kind: NodeKind, layout: ChannelLayout, gain: f32) -> NodePlan {
    NodePlan {
        key,
        kind,
        layout,
        gain,
        muted: false,
        pan: 0.0,
    }
}

fn link(from: NodeKey, to: NodeKey, tap: TapPoint, gain: f32) -> ConnectionPlan {
    ConnectionPlan {
        from,
        to,
        tap,
        gain,
        muted: false,
        map: None,
    }
}

fn find_node(graph: &mut GraphPlan, key: NodeKey) -> &mut NodePlan {
    graph.nodes.iter_mut().find(|n| n.key == key).unwrap()
}

fn find_link(graph: &mut GraphPlan, from: NodeKey, to: NodeKey) -> &mut ConnectionPlan {
    graph
        .connections
        .iter_mut()
        .find(|c| c.from == from && c.to == to)
        .unwrap()
}

fn sources() -> Vec<SourcePlan> {
    vec![source(1, "a"), source(2, "b")]
}

/// Two inputs, the Master bus into track 1, a post-fader send of A to
/// track 2 and a pre-fader send of B to an aux bus.
fn first_graph() -> GraphPlan {
    let stereo = ChannelLayout::Stereo;
    GraphPlan {
        nodes: vec![
            node(input(A), NodeKind::Input, stereo, 1.0),
            node(input(B), NodeKind::Input, stereo, 0.8),
            node(bus(10), NodeKind::Bus(BusKind::Master), stereo, 1.0),
            node(bus(11), NodeKind::Bus(BusKind::Aux), stereo, 0.9),
            node(track(1), NodeKind::Track, stereo, 1.0),
            node(track(2), NodeKind::Track, stereo, 1.0),
        ],
        connections: vec![
            link(input(A), bus(10), TapPoint::PostFader, 1.0),
            link(input(B), bus(10), TapPoint::PostFader, 1.0),
            link(bus(10), track(1), TapPoint::PostFader, 1.0),
            link(input(A), track(2), TapPoint::PostFader, 0.8),
            link(input(B), bus(11), TapPoint::PreFader, 0.5),
        ],
    }
}

struct Session {
    rig: Rig,
    reference: Reference,
    graph: GraphPlan,
    worst: f64,
    compared: usize,
    stage: usize,
    block: usize,
}

impl Session {
    fn start(graph: GraphPlan) -> Self {
        let mut rig = Rig::new(&[("a", 1000.0, 0.5), ("b", 440.0, 0.25)]);
        rig.apply(&sources(), &graph);
        rig.warm_up();
        // Every ramp of the first graph is over: start the reference here.
        let reference = Reference::new(&graph);
        Self {
            rig,
            reference,
            graph,
            worst: 0.0,
            compared: 0,
            stage: 0,
            block: 0,
        }
    }

    fn apply(&mut self, graph: GraphPlan) {
        self.rig.apply(&sources(), &graph);
        self.reference.set_plan(&graph);
        self.graph = graph;
        self.stage += 1;
        self.block = 0;
    }

    /// Render `n` blocks and compare every node with the reference.
    fn run(&mut self, n: usize) {
        for _ in 0..n {
            self.rig.step();
            let inputs = blocks(&self.rig.source_blocks(&sources()));
            assert_eq!(inputs.len(), 2, "both sources deliver audio");
            // The nodes of the plan this block renders: the previous one
            // while a dropped node fades out (ADR-0112).
            let keys: Vec<NodeKey> = self.reference.plan().nodes.iter().map(|n| n.key).collect();
            let expected = self.reference.render(&inputs);
            for key in keys {
                let engine = self.rig.output(key);
                let difference = max_difference(&engine, &expected[&key]);
                assert!(
                    difference <= 1e-6,
                    "stage {} block {}: {} differs by {difference:e}",
                    self.stage,
                    self.block,
                    key
                );
                self.worst = self.worst.max(difference);
                self.compared += 1;
            }
            self.block += 1;
        }
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn routing_changes_while_running_match_the_offline_render() {
    let mut session = Session::start(first_graph());
    let swaps = session.rig.engine.metrics().graph.swaps;
    session.run(5);

    // 1. Gains and mutes only: no new graph, ramps over one block.
    let mut graph = session.graph.clone();
    find_node(&mut graph, input(A)).gain = 0.5;
    find_node(&mut graph, input(B)).muted = true;
    find_node(&mut graph, track(2)).gain = 0.7;
    find_link(&mut graph, input(A), track(2)).gain = 0.3;
    session.apply(graph);
    let metrics = session.rig.engine.metrics().graph;
    assert_eq!(metrics.swaps, swaps, "a gain change builds no graph");
    assert_eq!(metrics.parameter_updates, 1);
    session.run(5);

    // 2. Move A from track 2 to track 1 (ghost out, ramp in), add a mono
    //    track fed by the Master bus and a 5.1 track fed by B.
    let mut graph = session.graph.clone();
    graph
        .connections
        .retain(|c| !(c.from == input(A) && c.to == track(2)));
    graph
        .connections
        .push(link(input(A), track(1), TapPoint::PostFader, 0.6));
    graph
        .nodes
        .push(node(track(3), NodeKind::Track, ChannelLayout::Mono, 1.0));
    graph.nodes.push(node(
        track(4),
        NodeKind::Track,
        ChannelLayout::FivePointOne,
        1.0,
    ));
    graph
        .connections
        .push(link(bus(10), track(3), TapPoint::PostFader, 1.0));
    graph
        .connections
        .push(link(input(B), track(4), TapPoint::PreFader, 1.0));
    session.apply(graph);
    let sent = session.rig.engine.metrics().graph.generation_sent;
    session.run(1);
    let metrics = session.rig.engine.metrics().graph;
    assert_eq!(metrics.generation_applied, sent);
    assert_eq!(metrics.applied_pts, session.rig.driver.next_pts() - 480);
    session.run(5);

    // 3. Processors: a balance on A into track 2, a channel map taking
    //    B's left channel into the mono track, the Master bus into track
    //    2 with left and right swapped.
    let mut graph = session.graph.clone();
    graph.nodes.push(node(
        processor(20),
        NodeKind::Balance(-0.5),
        ChannelLayout::Stereo,
        1.0,
    ));
    graph.nodes.push(node(
        processor(21),
        NodeKind::ChannelMap {
            output: ChannelLayout::Mono,
            routes: vec![ChannelRoute {
                from: 0,
                to: 0,
                gain: 1.0,
            }],
        },
        ChannelLayout::Stereo,
        0.9,
    ));
    graph
        .connections
        .push(link(input(A), processor(20), TapPoint::PostFader, 1.0));
    graph
        .connections
        .push(link(processor(20), track(2), TapPoint::PostFader, 1.0));
    graph
        .connections
        .push(link(input(B), processor(21), TapPoint::PreFader, 1.0));
    graph
        .connections
        .push(link(processor(21), track(3), TapPoint::PostFader, 0.5));
    let mut swapped = link(bus(10), track(2), TapPoint::PostFader, 0.5);
    swapped.map = Some(vec![
        ChannelRoute {
            from: 0,
            to: 1,
            gain: 1.0,
        },
        ChannelRoute {
            from: 1,
            to: 0,
            gain: 1.0,
        },
    ]);
    graph.connections.push(swapped);
    session.apply(graph);
    session.run(5);

    // 4. Balance and Master gain only.
    let mut graph = session.graph.clone();
    find_node(&mut graph, processor(20)).kind = NodeKind::Balance(0.25);
    find_node(&mut graph, bus(10)).gain = 1.2;
    find_node(&mut graph, input(B)).muted = false;
    let updates = session.rig.engine.metrics().graph.parameter_updates;
    session.apply(graph);
    assert_eq!(
        session.rig.engine.metrics().graph.parameter_updates,
        updates + 1
    );
    session.run(5);

    // 5. Remove the aux bus (its node stops at the block boundary) and
    //    change the Master send to track 1 from post- to pre-fader
    //    (a cross-fade between the two signals).
    let mut graph = session.graph.clone();
    graph.nodes.retain(|n| n.key != bus(11));
    graph.connections.retain(|c| c.to != bus(11));
    find_link(&mut graph, bus(10), track(1)).tap = TapPoint::PreFader;
    session.apply(graph);
    session.run(5);

    // 6. Back to the first graph. Processor 20 fed track 2, which stays:
    //    it fades out for one block before the first graph is swapped in
    //    (ADR-0112), so two graphs are swapped.
    let swaps = session.rig.engine.metrics().graph.swaps;
    session.apply(first_graph());
    assert_ne!(session.reference.plan(), &first_graph(), "a fade block");
    session.run(5);
    assert_eq!(session.rig.engine.metrics().graph.swaps, swaps + 2);

    println!(
        "compared {} node blocks; largest difference {:e}",
        session.compared, session.worst
    );
}

#[test]
fn moving_a_tone_between_tracks_does_not_click() {
    // −6 dBFS, 1 kHz: the largest step between two samples of the tone
    // itself is 0.501 × 2π × 1000 / 48000 ≈ 0.0656.
    let amplitude = 10_f64.powf(-6.0 / 20.0);
    let mut rig = Rig::new(&[("a", 1000.0, amplitude)]);
    let stereo = ChannelLayout::Stereo;
    let graph = |to: u64| GraphPlan {
        nodes: vec![
            node(input(A), NodeKind::Input, stereo, 1.0),
            node(track(1), NodeKind::Track, stereo, 1.0),
            node(track(2), NodeKind::Track, stereo, 1.0),
        ],
        connections: vec![link(input(A), track(to), TapPoint::PostFader, 1.0)],
    };
    let sources = [source(1, "a")];
    rig.apply(&sources, &graph(1));
    rig.warm_up();
    let mut first = Vec::new();
    let mut second = Vec::new();
    for block in 0..6 {
        if block == 3 {
            rig.apply(&sources, &graph(2));
        }
        rig.step();
        first.extend_from_slice(&rig.output(track(1))[0]);
        second.extend_from_slice(&rig.output(track(2))[0]);
    }
    let largest_step = |samples: &[f32]| {
        samples
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0_f32, f32::max)
    };
    println!(
        "largest step: track 1 {:.4}, track 2 {:.4}",
        largest_step(&first),
        largest_step(&second)
    );
    assert!(largest_step(&first) <= 0.07);
    assert!(largest_step(&second) <= 0.07);
    // Before the move only track 1 sounds; after the ramp block only
    // track 2.
    assert!(second[..3 * 480].iter().all(|s| *s == 0.0));
    assert!(first[4 * 480..].iter().all(|s| *s == 0.0));
    let peak = |s: &[f32]| s.iter().fold(0.0_f32, |m, x| m.max(x.abs()));
    #[allow(clippy::cast_possible_truncation)]
    let expected = amplitude as f32;
    assert!((peak(&second[4 * 480..]) - expected).abs() < 0.01);
}

#[test]
fn pan_changes_while_running_match_the_offline_render() {
    let mut session = Session::start(first_graph());
    let swaps = session.rig.engine.metrics().graph.swaps;
    session.run(3);

    // A pan alone builds no graph: the running one ramps over one block.
    let mut graph = session.graph.clone();
    find_node(&mut graph, input(A)).pan = -0.6;
    find_node(&mut graph, bus(10)).pan = 0.4;
    find_node(&mut graph, track(2)).pan = 1.0;
    let updates = session.rig.engine.metrics().graph.parameter_updates;
    session.apply(graph);
    let metrics = session.rig.engine.metrics().graph;
    assert_eq!(metrics.swaps, swaps, "a pan change builds no graph");
    assert_eq!(metrics.parameter_updates, updates + 1);
    session.run(4);

    // Hard right leaves nothing on the left side of track 2.
    let right = session.rig.output(track(2));
    assert!(right[0].iter().all(|s| *s == 0.0));
    assert!(right[1].iter().any(|s| *s != 0.0));

    // Across to the other side, then back to the centre.
    let mut graph = session.graph.clone();
    find_node(&mut graph, input(A)).pan = 0.5;
    find_node(&mut graph, track(2)).pan = -1.0;
    session.apply(graph);
    session.run(4);
    session.apply(first_graph());
    session.run(4);
}

#[test]
fn the_default_graph_mixes_bit_exactly() {
    let mut rig = Rig::new(&[("a", 1000.0, 0.5), ("b", 440.0, 0.25)]);
    rig.engine
        .apply(MixPlan {
            sources: sources(),
            graph: None,
            effects: None,
        })
        .unwrap();
    rig.warm_up();
    for _ in 0..10 {
        rig.step();
        let inputs = rig.source_blocks(&sources());
        let master = rig.output(NodeKey::Bus(DEFAULT_MASTER_BUS));
        let track = rig.output(NodeKey::Track(DEFAULT_TRACK));
        for c in 0..2 {
            let sum: Vec<f32> = inputs[0].1[c]
                .iter()
                .zip(&inputs[1].1[c])
                .map(|(a, b)| a + b)
                .collect();
            assert_eq!(master[c], sum);
            assert_eq!(track[c], sum);
        }
    }
}

#[test]
fn an_invalid_plan_is_refused_before_it_reaches_the_mixer() {
    let mut session = Session::start(first_graph());
    session.run(3);
    let before = session.rig.engine.metrics().graph;
    let mut looped = session.graph.clone();
    looped
        .connections
        .push(link(track(1), bus(10), TapPoint::PreFader, 1.0));
    let error = session
        .rig
        .engine
        .apply(MixPlan {
            sources: sources(),
            graph: Some(looped),
            effects: None,
        })
        .unwrap_err();
    assert!(error.to_string().contains("feedback loop"), "{error}");
    let after = session.rig.engine.metrics().graph;
    assert_eq!(after.generation_sent, before.generation_sent);
    assert_eq!(after.parameter_updates, before.parameter_updates);
    // The running graph keeps playing exactly as before.
    session.run(5);
}

#[test]
fn two_graphs_sent_together_are_swapped_one_block_apart() {
    let amplitude = 10_f64.powf(-6.0 / 20.0);
    let mut rig = Rig::new(&[("a", 1000.0, amplitude)]);
    let stereo = ChannelLayout::Stereo;
    let graph = |to: u64| GraphPlan {
        nodes: vec![
            node(input(A), NodeKind::Input, stereo, 1.0),
            node(track(1), NodeKind::Track, stereo, 1.0),
            node(track(2), NodeKind::Track, stereo, 1.0),
        ],
        connections: vec![link(input(A), track(to), TapPoint::PostFader, 1.0)],
    };
    let sources = [source(1, "a")];
    rig.apply(&sources, &graph(1));
    rig.warm_up();
    let before = rig.engine.metrics().graph;

    // Two structural changes before the mixer runs: to track 2 and back.
    rig.apply(&sources, &graph(2));
    rig.apply(&sources, &graph(1));
    let sent = rig.engine.metrics().graph.generation_sent;
    assert_eq!(sent, before.generation_sent + 2);

    let mut first = Vec::new();
    let mut second = Vec::new();
    rig.step();
    first.extend_from_slice(&rig.output(track(1))[0]);
    second.extend_from_slice(&rig.output(track(2))[0]);
    let metrics = rig.engine.metrics().graph;
    assert_eq!(metrics.swaps, before.swaps + 1, "one swap per block");
    assert_eq!(metrics.generation_applied, sent - 1);

    for _ in 0..3 {
        rig.step();
        first.extend_from_slice(&rig.output(track(1))[0]);
        second.extend_from_slice(&rig.output(track(2))[0]);
    }
    let metrics = rig.engine.metrics().graph;
    assert_eq!(metrics.swaps, before.swaps + 2);
    assert_eq!(metrics.generation_applied, sent);

    let largest_step = |samples: &[f32]| {
        samples
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0_f32, f32::max)
    };
    println!(
        "back-to-back swaps, largest step: track 1 {:.4}, track 2 {:.4}",
        largest_step(&first),
        largest_step(&second)
    );
    assert!(largest_step(&first) <= 0.07);
    assert!(largest_step(&second) <= 0.07);
    // Track 2 sounded only during the two ramp blocks.
    assert!(second[..480].iter().any(|s| *s != 0.0));
    assert!(second[2 * 480..].iter().all(|s| *s == 0.0));
}
