use openrecord_domain::audio_routing::{BusId, BusKind, ProcessorId, TapPoint};
use openrecord_domain::ids::AudioTrackId;
use openrecord_media_core::ChannelLayout;

use super::*;
use crate::ports::audio_engine::{ConnectionPlan, NodeKind, NodePlan, SourceKey};

const MIC: NodeKey = NodeKey::Input(SourceKey(1));
const DESKTOP: NodeKey = NodeKey::Input(SourceKey(2));
const MASTER: NodeKey = NodeKey::Bus(BusId::from_raw(10));
const MONITOR: NodeKey = NodeKey::Bus(BusId::from_raw(11));
const VOICE: NodeKey = NodeKey::Bus(BusId::from_raw(12));
const TRACK_1: NodeKey = NodeKey::Track(AudioTrackId::from_raw(1));
const TRACK_2: NodeKey = NodeKey::Track(AudioTrackId::from_raw(2));

fn node(key: NodeKey) -> NodePlan {
    let kind = match key {
        NodeKey::Input(_) => NodeKind::Input,
        NodeKey::Bus(id) if NodeKey::Bus(id) == MASTER => NodeKind::Bus(BusKind::Master),
        NodeKey::Bus(id) if NodeKey::Bus(id) == MONITOR => NodeKind::Bus(BusKind::Monitor),
        NodeKey::Bus(_) => NodeKind::Bus(BusKind::Submix),
        NodeKey::Track(_) => NodeKind::Track,
        NodeKey::Destination(_) => NodeKind::Destination,
        NodeKey::Processor(_) => NodeKind::Gain,
    };
    NodePlan {
        key,
        kind,
        layout: ChannelLayout::Stereo,
        gain: 1.0,
        muted: false,
        pan: 0.0,
    }
}

fn link(from: NodeKey, to: NodeKey) -> ConnectionPlan {
    ConnectionPlan {
        from,
        to,
        tap: TapPoint::PostFader,
        gain: 1.0,
        muted: false,
        map: None,
    }
}

fn graph(nodes: &[NodeKey], links: &[(NodeKey, NodeKey)]) -> GraphPlan {
    GraphPlan {
        nodes: nodes.iter().copied().map(node).collect(),
        connections: links.iter().map(|&(from, to)| link(from, to)).collect(),
    }
}

/// Own latencies from a table; every other node has none.
fn chains(table: &[(NodeKey, usize)]) -> impl Fn(NodeKey) -> usize + '_ {
    move |key| {
        table
            .iter()
            .find(|(k, _)| *k == key)
            .map_or(0, |&(_, frames)| frames)
    }
}

/// The latency of every path from a node fed by none to `target`'s
/// output: the own latency of each node on it plus the planned delay of
/// each connection, found by walking every path.
fn path_latencies(
    graph: &GraphPlan,
    plan: &LatencyPlan,
    own: &dyn Fn(NodeKey) -> usize,
    target: NodeKey,
) -> Vec<usize> {
    fn walk(
        graph: &GraphPlan,
        plan: &LatencyPlan,
        own: &dyn Fn(NodeKey) -> usize,
        at: NodeKey,
        so_far: usize,
        target: NodeKey,
        found: &mut Vec<usize>,
    ) {
        let here = so_far + own(at);
        if at == target {
            found.push(here);
        }
        for c in graph.connections.iter().filter(|c| c.from == at) {
            let delay = plan.link_delay(c.from, c.to, c.tap).unwrap();
            let read = match c.tap {
                TapPoint::PreEffects => so_far,
                TapPoint::PreFader | TapPoint::PostFader => here,
            };
            walk(graph, plan, own, c.to, read + delay, target, found);
        }
    }
    let mut found = Vec::new();
    for root in graph
        .nodes
        .iter()
        .map(|n| n.key)
        .filter(|&k| !graph.connections.iter().any(|c| c.to == k))
    {
        walk(graph, plan, own, root, 0, target, &mut found);
    }
    found
}

/// Every path into every node has that node's output latency.
fn assert_aligned(graph: &GraphPlan, plan: &LatencyPlan, own: &dyn Fn(NodeKey) -> usize) {
    for n in &plan.nodes {
        for latency in path_latencies(graph, plan, own, n.key) {
            assert_eq!(latency, n.output, "a path into {} is not aligned", n.key);
        }
    }
}

#[test]
fn a_graph_without_latency_needs_no_delay() {
    let g = graph(
        &[MIC, DESKTOP, MASTER, TRACK_1],
        &[(MIC, MASTER), (DESKTOP, MASTER), (MASTER, TRACK_1)],
    );
    let plan = plan_latency_compensation(&g, &|_| 0).unwrap();
    assert!(plan.connections.iter().all(|c| c.frames == 0));
    assert!(plan.nodes.iter().all(|n| n.arrival == 0 && n.output == 0));
    assert_eq!(plan.total_delay_frames(), 0);
}

#[test]
fn the_faster_branch_of_a_diamond_waits_for_the_slower() {
    // The microphone reaches Master through a voice bus with a 240-sample
    // limiter, and straight as a dry send.
    let g = graph(
        &[MIC, VOICE, MASTER],
        &[(MIC, VOICE), (VOICE, MASTER), (MIC, MASTER)],
    );
    let table = [(VOICE, 240)];
    let own = chains(&table);
    let plan = plan_latency_compensation(&g, &own).unwrap();
    assert_eq!(plan.delay(MIC, VOICE), Some(0));
    assert_eq!(plan.delay(VOICE, MASTER), Some(0));
    assert_eq!(plan.delay(MIC, MASTER), Some(240));
    assert_eq!(
        plan.node(MASTER),
        Some(NodeLatency {
            key: MASTER,
            arrival: 240,
            output: 240
        })
    );
    assert_aligned(&g, &plan, &own);
}

#[test]
fn a_chain_on_the_summing_node_delays_every_path_alike() {
    let g = graph(&[MIC, DESKTOP, MASTER], &[(MIC, MASTER), (DESKTOP, MASTER)]);
    let table = [(MASTER, 96)];
    let own = chains(&table);
    let plan = plan_latency_compensation(&g, &own).unwrap();
    assert_eq!(plan.total_delay_frames(), 0);
    let master = plan.node(MASTER).unwrap();
    assert_eq!((master.arrival, master.output), (0, 96));
}

#[test]
fn inputs_with_their_own_chains_meet_aligned_at_a_bus() {
    let g = graph(
        &[MIC, DESKTOP, MASTER, TRACK_1],
        &[(MIC, MASTER), (DESKTOP, MASTER), (MASTER, TRACK_1)],
    );
    let table = [(MIC, 480), (DESKTOP, 64), (MASTER, 32)];
    let own = chains(&table);
    let plan = plan_latency_compensation(&g, &own).unwrap();
    assert_eq!(plan.delay(MIC, MASTER), Some(0));
    assert_eq!(plan.delay(DESKTOP, MASTER), Some(416));
    assert_eq!(plan.node(TRACK_1).unwrap().output, 512);
    assert_aligned(&g, &plan, &own);
}

#[test]
fn a_link_before_the_effects_waits_for_the_one_after_them() {
    let mut g = graph(
        &[MIC, DESKTOP, MASTER, TRACK_1],
        &[
            (MIC, MASTER),
            (MIC, MASTER),
            (DESKTOP, MASTER),
            (MIC, TRACK_1),
            (MASTER, TRACK_1),
        ],
    );
    g.connections[0].tap = TapPoint::PreEffects;
    g.connections[3].tap = TapPoint::PreEffects;
    let table = [(MIC, 240), (MASTER, 96)];
    let own = chains(&table);
    let plan = plan_latency_compensation(&g, &own).unwrap();
    let delay = |from, to, tap| plan.link_delay(from, to, tap);
    assert_eq!(delay(MIC, MASTER, TapPoint::PreEffects), Some(240));
    assert_eq!(delay(MIC, MASTER, TapPoint::PostFader), Some(0));
    assert_eq!(delay(MIC, MASTER, TapPoint::PreFader), None);
    assert_eq!(delay(DESKTOP, MASTER, TapPoint::PostFader), Some(240));
    assert_eq!(delay(MIC, TRACK_1, TapPoint::PreEffects), Some(336));
    assert_aligned(&g, &plan, &own);
    // Alone, it waits for nothing: the strip's effects are not on its way.
    g.connections.retain(|c| c.tap == TapPoint::PreEffects);
    let plan = plan_latency_compensation(&g, &own).unwrap();
    assert_eq!(plan.total_delay_frames(), 0);
    assert_eq!(plan.node(MASTER).unwrap().arrival, 0);
    assert_eq!(plan.node(MIC).unwrap().output, 240);
    assert_aligned(&g, &plan, &own);
}

#[test]
fn muted_connections_and_pre_fader_sends_count_like_any_other() {
    let mut g = graph(
        &[MIC, VOICE, MASTER],
        &[(MIC, VOICE), (VOICE, MASTER), (MIC, MASTER)],
    );
    let table = [(VOICE, 100)];
    let own = chains(&table);
    let open = plan_latency_compensation(&g, &own).unwrap();
    // Muting the slow path, or taking it before the fader, keeps the
    // delays: unmuting it later moves nothing that plays.
    g.connections[1].muted = true;
    assert_eq!(plan_latency_compensation(&g, &own).unwrap(), open);
    g.connections[1].muted = false;
    g.connections[1].tap = TapPoint::PreFader;
    let mut before = plan_latency_compensation(&g, &own).unwrap();
    assert_eq!(before.connections[1].tap, TapPoint::PreFader);
    before.connections[1].tap = TapPoint::PostFader;
    assert_eq!(before, open);
    assert_eq!(open.delay(MIC, MASTER), Some(100));
}

#[test]
fn a_node_fed_by_nothing_starts_at_zero() {
    // A submix with nothing routed into it still feeds Master.
    let g = graph(&[MIC, VOICE, MASTER], &[(MIC, MASTER), (VOICE, MASTER)]);
    let table = [(MIC, 50), (VOICE, 20)];
    let own = chains(&table);
    let plan = plan_latency_compensation(&g, &own).unwrap();
    assert_eq!(plan.node(VOICE).unwrap().arrival, 0);
    assert_eq!(plan.delay(VOICE, MASTER), Some(30));
    assert_aligned(&g, &plan, &own);
}

#[test]
fn tracks_with_different_latencies_are_padded_to_the_slowest() {
    // Track 1 records the processed microphone, track 2 the desktop.
    let g = graph(
        &[MIC, DESKTOP, TRACK_1, TRACK_2, MONITOR],
        &[(MIC, TRACK_1), (DESKTOP, TRACK_2), (MIC, MONITOR)],
    );
    let table = [(MIC, 300), (TRACK_2, 20)];
    let own = chains(&table);
    let plan = plan_latency_compensation(&g, &own).unwrap();
    let aligned = plan.align(&[TRACK_1, TRACK_2]).unwrap();
    assert_eq!(aligned.latency, 300);
    assert_eq!(aligned.padding, vec![(TRACK_1, 0), (TRACK_2, 280)]);
    // The monitor is left as early as it is.
    assert_eq!(plan.node(MONITOR).unwrap().output, 300);
    assert_eq!(
        plan.align(&[]).unwrap(),
        OutputAlignment {
            latency: 0,
            padding: Vec::new()
        }
    );
    assert_eq!(
        plan.align(&[TRACK_1, VOICE]),
        Err(LatencyPlanError::UnknownNode(VOICE))
    );
}

#[test]
fn delays_longer_than_a_second_are_refused() {
    let g = graph(
        &[MIC, VOICE, MASTER],
        &[(MIC, VOICE), (VOICE, MASTER), (MIC, MASTER)],
    );
    let at_limit = [(VOICE, MAX_COMPENSATION_FRAMES)];
    let plan = plan_latency_compensation(&g, &chains(&at_limit)).unwrap();
    assert_eq!(plan.delay(MIC, MASTER), Some(MAX_COMPENSATION_FRAMES));

    let over = [(VOICE, MAX_COMPENSATION_FRAMES + 1)];
    let error = plan_latency_compensation(&g, &chains(&over)).unwrap_err();
    assert_eq!(
        error,
        LatencyPlanError::DelayTooLong {
            from: MIC,
            to: MASTER,
            frames: MAX_COMPENSATION_FRAMES + 1
        }
    );
    assert!(error.to_string().contains("at most 48000"));

    let tracks = graph(
        &[MIC, DESKTOP, TRACK_1, TRACK_2],
        &[(MIC, TRACK_1), (DESKTOP, TRACK_2)],
    );
    let slow_mic = [(MIC, MAX_COMPENSATION_FRAMES + 1)];
    let plan = plan_latency_compensation(&tracks, &chains(&slow_mic)).unwrap();
    assert_eq!(
        plan.align(&[TRACK_1, TRACK_2]),
        Err(LatencyPlanError::OutputTooEarly {
            node: TRACK_2,
            frames: MAX_COMPENSATION_FRAMES + 1
        })
    );
}

#[test]
fn an_absurd_latency_saturates_instead_of_overflowing() {
    let g = graph(&[MIC, MASTER, TRACK_1], &[(MIC, MASTER), (MASTER, TRACK_1)]);
    let plan = plan_latency_compensation(&g, &|_| usize::MAX).unwrap();
    assert_eq!(plan.node(TRACK_1).unwrap().output, usize::MAX);
    assert_eq!(plan.total_delay_frames(), 0);
}

#[test]
fn an_invalid_graph_is_refused() {
    let looped = graph(
        &[MIC, VOICE, MASTER],
        &[(MIC, VOICE), (VOICE, MASTER), (MASTER, VOICE)],
    );
    let error = plan_latency_compensation(&looped, &|_| 0).unwrap_err();
    assert!(
        matches!(&error, LatencyPlanError::InvalidGraph(m) if m.contains("feedback loop")),
        "{error}"
    );
    let missing = graph(&[MIC], &[(MIC, MASTER)]);
    assert!(matches!(
        plan_latency_compensation(&missing, &|_| 0),
        Err(LatencyPlanError::InvalidGraph(_))
    ));
}

/// A small deterministic generator, so the random graphs are the same on
/// every run.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self, below: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from((self.0 >> 33) % u64::try_from(below).unwrap()).unwrap()
    }
}

#[test]
fn every_path_of_random_graphs_is_aligned() {
    let mut rng = Lcg(0x5eed);
    for round in 0..200 {
        let inputs = 1 + rng.next(4);
        let others = 1 + rng.next(8);
        let mut keys: Vec<NodeKey> = (0..inputs)
            .map(|i| NodeKey::Input(SourceKey(u64::try_from(i).unwrap() + 1)))
            .collect();
        keys.extend((0..others).map(|i| {
            if i % 3 == 2 {
                NodeKey::Processor(ProcessorId::from_raw(u64::try_from(i).unwrap() + 1))
            } else {
                NodeKey::Bus(BusId::from_raw(u64::try_from(i).unwrap() + 100))
            }
        }));
        // Connections only go forward in this list: no loop, no
        // connection into an input.
        let mut links = Vec::new();
        for (at, &to) in keys.iter().enumerate().skip(inputs) {
            for &from in &keys[..at] {
                if rng.next(3) == 0 {
                    links.push((from, to));
                }
            }
        }
        let table: Vec<(NodeKey, usize)> = keys
            .iter()
            .map(|&k| (k, if rng.next(2) == 0 { 0 } else { rng.next(2_000) }))
            .collect();
        let g = graph(&keys, &links);
        let own = chains(&table);
        let plan =
            plan_latency_compensation(&g, &own).unwrap_or_else(|e| panic!("round {round}: {e}"));
        assert_aligned(&g, &plan, &own);
        // No delay is longer than it must be: the slowest path into each
        // node has none.
        for n in &plan.nodes {
            let into: Vec<usize> = plan
                .connections
                .iter()
                .filter(|c| c.to == n.key)
                .map(|c| c.frames)
                .collect();
            if !into.is_empty() {
                assert_eq!(into.iter().min(), Some(&0), "round {round}: {}", n.key);
            }
        }
    }
}
