//! The latency of each path to the Monitor bus counts the delays of
//! latency compensation (ADR-0200, ADR-0285): a dry input summed on the
//! Monitor bus with a limited one is delayed to meet it, so it is heard
//! one lookahead late too, and the report says so.

mod support;

use std::time::Duration;

use openrecord_application::ports::audio_engine::{
    ConnectionPlan, GraphPlan, NodeKey, NodeKind, NodePlan, SourceKey,
};
use openrecord_audio::effects::chain::{ChainSpec, EffectConfig};
use openrecord_audio::effects::limiter::LimiterParams;
use openrecord_domain::audio_routing::{BusId, BusKind, ProcessorId, TapPoint};
use openrecord_domain::ids::AudioTrackId;
use openrecord_media_core::ChannelLayout;
use support::rig::{source, Rig};

const LIMITED: SourceKey = SourceKey(1);
const DRY: SourceKey = SourceKey(2);
const MONITOR: BusId = BusId::from_raw(20);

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

/// The limited input through a limiter, and the dry one, both on the
/// Monitor bus; the Master bus records both on one track.
fn graph() -> GraphPlan {
    let limiter = NodeKey::Processor(ProcessorId::from_raw(5));
    let monitor = NodeKey::Bus(MONITOR);
    let master = NodeKey::Bus(BusId::from_raw(10));
    let track = NodeKey::Track(AudioTrackId::from_raw(1));
    GraphPlan {
        nodes: vec![
            node(NodeKey::Input(LIMITED), NodeKind::Input),
            node(NodeKey::Input(DRY), NodeKind::Input),
            node(limiter, NodeKind::Gain),
            node(monitor, NodeKind::Bus(BusKind::Monitor)),
            node(master, NodeKind::Bus(BusKind::Master)),
            node(track, NodeKind::Track),
        ],
        connections: vec![
            link(NodeKey::Input(LIMITED), limiter),
            link(limiter, monitor),
            link(NodeKey::Input(DRY), monitor),
            link(NodeKey::Input(LIMITED), master),
            link(NodeKey::Input(DRY), master),
            link(master, track),
        ],
    }
}

/// A 5 ms lookahead limiter: 240 samples at 48 kHz.
fn limiter() -> ChainSpec {
    ChainSpec::of(&[EffectConfig::Limiter {
        lookahead_ms: 5.0,
        params: LimiterParams {
            ceiling_db: 0.0,
            release_ms: 100.0,
        },
    }])
}

#[test]
fn a_dry_input_beside_a_limited_one_is_reported_one_lookahead_late() {
    let mut rig = Rig::new(&[("a", 440.0, 0.5), ("b", 660.0, 0.5)]);
    let graph = graph();
    rig.apply(&[source(1, "a"), source(2, "b")], &graph);
    let before = rig.engine.monitor_latencies(&graph, MONITOR, None);
    assert_eq!(before.len(), 2);
    for path in &before {
        assert_eq!(path.effects, Duration::ZERO, "{path:?}");
    }

    rig.engine
        .set_effect_chain(
            NodeKey::Processor(ProcessorId::from_raw(5)),
            Some(limiter()),
        )
        .unwrap();
    rig.warm_up();
    rig.run(5);
    let lookahead = Duration::from_millis(5);
    let after = rig.engine.monitor_latencies(&graph, MONITOR, None);
    let of = |key| after.iter().find(|path| path.source == key).unwrap();
    assert_eq!(of(LIMITED).effects, lookahead);
    assert_eq!(
        of(DRY).effects,
        lookahead,
        "delayed to meet the limited path"
    );
    for key in [LIMITED, DRY] {
        let base = before.iter().find(|path| path.source == key).unwrap();
        assert_eq!(of(key).processing, base.processing + lookahead);
    }
}
