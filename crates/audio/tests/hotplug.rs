//! A device that disappears while the graph runs (ADR-0021): its input
//! node goes silent, every other path keeps playing unchanged, the graph
//! is not rebuilt, and the input comes back with the device.

mod support;

use openrecord_application::ports::audio::AudioFlow;
use openrecord_application::ports::audio_engine::{
    AudioEnginePort, ConnectionPlan, GraphPlan, NodeKey, NodeKind, NodePlan, SourceKey,
    SourceStatus, TapConfig, TapId,
};
use openrecord_audio::testing::fake_backend::default_format;
use openrecord_domain::audio_routing::{BusId, BusKind, TapPoint};
use openrecord_domain::ids::AudioTrackId;
use openrecord_media_core::ChannelLayout;
use support::rig::{source, Rig};

const A: SourceKey = SourceKey(1);
const B: SourceKey = SourceKey(2);
const MASTER: NodeKey = NodeKey::Bus(BusId::from_raw(10));
const TRACK: NodeKey = NodeKey::Track(AudioTrackId::from_raw(1));
const ONLY_B: NodeKey = NodeKey::Track(AudioTrackId::from_raw(2));

fn node(key: NodeKey, kind: NodeKind) -> NodePlan {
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

fn graph() -> GraphPlan {
    GraphPlan {
        nodes: vec![
            node(NodeKey::Input(A), NodeKind::Input),
            node(NodeKey::Input(B), NodeKind::Input),
            node(MASTER, NodeKind::Bus(BusKind::Master)),
            node(TRACK, NodeKind::Track),
            node(ONLY_B, NodeKind::Track),
        ],
        connections: vec![
            link(NodeKey::Input(A), MASTER),
            link(NodeKey::Input(B), MASTER),
            link(MASTER, TRACK),
            link(NodeKey::Input(B), ONLY_B),
        ],
    }
}

fn status(rig: &Rig, key: SourceKey) -> SourceStatus {
    rig.engine
        .metrics()
        .sources
        .into_iter()
        .find(|s| s.key == key)
        .unwrap()
        .status
}

fn sum(rig: &Rig) -> Vec<Vec<f32>> {
    let a = rig.driver.source_output(A).unwrap();
    let b = rig.driver.source_output(B).unwrap();
    a.iter()
        .zip(b)
        .map(|(a, b)| a.iter().zip(b).map(|(a, b)| a + b).collect())
        .collect()
}

#[test]
fn a_lost_device_silences_its_input_and_nothing_else() {
    let mut rig = Rig::new(&[("a", 1000.0, 0.5), ("b", 440.0, 0.25)]);
    rig.apply(&[source(1, "a"), source(2, "b")], &graph());
    rig.warm_up();
    let tap = rig
        .engine
        .open_tap(
            TapId::Track(AudioTrackId::from_raw(1)),
            TapConfig::default(),
        )
        .unwrap();
    let mut frames = Vec::new();
    rig.step();
    frames.extend(tap.frames.try_iter());
    assert_eq!(rig.output(TRACK), sum(&rig));
    let generation = rig.engine.metrics().graph.generation_applied;

    rig.backend.remove_endpoint("b");
    let mut draining = 0;
    for block in 0..100 {
        rig.step();
        frames.extend(tap.frames.try_iter());
        // What B captured before the loss still plays out; then B is
        // silent and track 1 carries input A alone, exactly.
        assert_eq!(rig.output(TRACK), sum(&rig));
        if rig.output(ONLY_B).iter().flatten().any(|s| *s != 0.0) {
            assert_eq!(block, draining, "B sounds again after a silent block");
            draining += 1;
        } else {
            assert_eq!(rig.output(TRACK), rig.output(NodeKey::Input(A)));
        }
    }
    println!("blocks of B played after the loss: {draining}");
    assert!(draining < 10);
    assert_eq!(status(&rig, B), SourceStatus::Reconnecting);
    assert_eq!(status(&rig, A), SourceStatus::Running);
    assert_eq!(
        rig.engine.metrics().graph.generation_applied,
        generation,
        "losing a device does not rebuild the graph"
    );

    rig.backend
        .add_endpoint("b", "b", AudioFlow::Render, default_format(48_000, 2));
    for _ in 0..200 {
        rig.step();
        frames.extend(tap.frames.try_iter());
    }
    assert_eq!(status(&rig, B), SourceStatus::Running);
    rig.step();
    frames.extend(tap.frames.try_iter());
    assert!(rig.output(ONLY_B).iter().flatten().any(|s| *s != 0.0));
    assert_eq!(rig.output(TRACK), sum(&rig));

    // The tap of track 1 never missed a block.
    assert_eq!(frames.len(), 302);
    for pair in frames.windows(2) {
        assert_eq!(pair[1].frame.pts.ticks, pair[0].frame.pts.ticks + 480);
    }
}
