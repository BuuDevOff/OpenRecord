//! Meters of every node kind (ADR-0021): peak, RMS and clipped samples
//! as lock-free snapshots. The engine never clips; the meters say where
//! an encoder would.

mod support;

use openrecord_application::ports::audio_engine::{
    AudioEnginePort, ConnectionPlan, GraphPlan, MeterReading, MeterTarget, NodeKey, NodeKind,
    NodePlan, SourceKey,
};
use openrecord_domain::audio_routing::{BusId, BusKind, TapPoint};
use openrecord_domain::ids::{AudioTrackId, DestinationId};
use openrecord_media_core::ChannelLayout;
use support::rig::{source, Rig};

const A: SourceKey = SourceKey(1);
const B: SourceKey = SourceKey(2);
const MASTER: BusId = BusId::from_raw(10);
const LOUD: AudioTrackId = AudioTrackId::from_raw(1);
const PLAIN: AudioTrackId = AudioTrackId::from_raw(2);
const STREAM: DestinationId = DestinationId::from_raw(7);

fn node(key: NodeKey, kind: NodeKind, gain: f32) -> NodePlan {
    NodePlan {
        key,
        kind,
        layout: ChannelLayout::Stereo,
        gain,
        muted: false,
        pan: 0.0,
    }
}

fn link(from: NodeKey, to: NodeKey, gain: f32) -> ConnectionPlan {
    ConnectionPlan {
        from,
        to,
        tap: TapPoint::PostFader,
        gain,
        muted: false,
        map: None,
    }
}

/// Input A (full-scale 1 kHz) at +6 dB into the loud track; input B
/// (full-scale 1 kHz) at unity into the plain track; both into the
/// Master bus, which feeds a destination at half gain.
fn graph() -> GraphPlan {
    let (a, b) = (NodeKey::Input(A), NodeKey::Input(B));
    let master = NodeKey::Bus(MASTER);
    GraphPlan {
        nodes: vec![
            node(a, NodeKind::Input, 2.0),
            node(b, NodeKind::Input, 1.0),
            node(master, NodeKind::Bus(BusKind::Master), 1.0),
            node(NodeKey::Track(LOUD), NodeKind::Track, 1.0),
            node(NodeKey::Track(PLAIN), NodeKind::Track, 1.0),
            node(NodeKey::Destination(STREAM), NodeKind::Destination, 1.0),
        ],
        connections: vec![
            link(a, NodeKey::Track(LOUD), 1.0),
            link(b, NodeKey::Track(PLAIN), 1.0),
            link(a, master, 1.0),
            link(b, master, 1.0),
            link(master, NodeKey::Destination(STREAM), 0.5),
        ],
    }
}

fn reading(readings: &[MeterReading], target: MeterTarget) -> MeterReading {
    *readings
        .iter()
        .find(|r| r.target == target)
        .unwrap_or_else(|| panic!("no meter for {target:?}"))
}

fn clipped(block: &[Vec<f32>]) -> u64 {
    block.iter().flatten().filter(|s| s.abs() >= 1.0).count() as u64
}

fn peak(block: &[Vec<f32>]) -> f32 {
    block.iter().flatten().fold(0.0, |m, s| m.max(s.abs()))
}

#[test]
fn meters_report_peak_rms_and_clipping_without_the_engine_clipping() {
    let mut rig = Rig::new(&[("a", 1000.0, 1.0), ("b", 1000.0, 1.0)]);
    rig.apply(&[source(1, "a"), source(2, "b")], &graph());
    rig.warm_up();
    let meters = rig.engine.meters();
    let mut readings = Vec::new();
    meters.read(&mut readings);
    // One meter per input, bus, track and destination node.
    assert_eq!(readings.len(), 6, "{readings:?}");

    let mut expected_clips = 0;
    let mut loudest = 0.0_f32;
    for _ in 0..10 {
        rig.step();
        expected_clips += clipped(&rig.output(NodeKey::Input(A)));
        loudest = loudest.max(peak(&rig.output(NodeKey::Track(LOUD))));
    }
    meters.read(&mut readings);

    // The engine passes +6 dBFS on unchanged.
    assert!((loudest - 2.0).abs() < 1e-6, "{loudest}");
    let loud = reading(&readings, MeterTarget::Source(A));
    println!("input A: {loud:?}");
    assert_eq!(loud.blocks, 10);
    assert_eq!(loud.channels, 2);
    for channel in 0..2 {
        // 2.0 linear: +6.02 dBFS.
        assert!((loud.peak_dbfs[channel] - 6.0206).abs() < 0.01, "{loud:?}");
    }
    assert!(expected_clips > 0);
    assert_eq!(loud.clipped_samples, expected_clips);
    let track = reading(&readings, MeterTarget::Track(LOUD));
    assert_eq!(track.clipped_samples, expected_clips);

    // A full-scale sine: peak 0 dBFS, RMS −3.01 dBFS, and samples at
    // full scale count as clipped.
    let plain = reading(&readings, MeterTarget::Track(PLAIN));
    println!("plain track: {plain:?}");
    for channel in 0..2 {
        assert!(plain.peak_dbfs[channel].abs() < 0.01, "{plain:?}");
        assert!((plain.rms_dbfs[channel] + 3.01).abs() < 0.1, "{plain:?}");
    }
    assert!(reading(&readings, MeterTarget::Master).clipped_samples > 0);
    let stream = reading(&readings, MeterTarget::Destination(STREAM));
    assert_eq!(stream.blocks, 10);
    assert!(stream.peak_dbfs[0] > 0.0, "{stream:?}");

    // The next read only counts what came after.
    rig.step();
    meters.read(&mut readings);
    let loud = reading(&readings, MeterTarget::Source(A));
    assert_eq!(loud.blocks, 1);
    assert_eq!(
        loud.clipped_samples,
        clipped(&rig.output(NodeKey::Input(A)))
    );

    // Turn A down below full scale: no more clips.
    let mut quiet = graph();
    quiet.nodes[0].gain = 0.5;
    rig.apply(&[source(1, "a"), source(2, "b")], &quiet);
    rig.run(3);
    meters.read(&mut readings);
    rig.run(5);
    meters.read(&mut readings);
    let loud = reading(&readings, MeterTarget::Source(A));
    assert_eq!(loud.clipped_samples, 0);
    assert!((loud.peak_dbfs[0] + 6.0206).abs() < 0.01, "{loud:?}");
}

#[test]
fn a_meter_moved_to_another_node_starts_over() {
    let mut rig = Rig::new(&[("a", 1000.0, 1.0), ("b", 1000.0, 1.0)]);
    let sources = [source(1, "a"), source(2, "b")];
    rig.apply(&sources, &graph());
    rig.warm_up();
    let meters = rig.engine.meters();
    let mut readings = Vec::new();
    meters.read(&mut readings);
    rig.run(10);

    // The loud track goes away and a new mono track comes in: no reading
    // of the new node carries blocks measured on the old one.
    let mut changed = graph();
    changed.nodes.retain(|n| n.key != NodeKey::Track(LOUD));
    changed.connections.retain(|c| c.to != NodeKey::Track(LOUD));
    let fresh = AudioTrackId::from_raw(3);
    let mut mono = node(NodeKey::Track(fresh), NodeKind::Track, 1.0);
    mono.layout = ChannelLayout::Mono;
    changed.nodes.push(mono);
    changed
        .connections
        .push(link(NodeKey::Input(B), NodeKey::Track(fresh), 1.0));
    rig.apply(&sources, &changed);
    rig.run(3);
    meters.read(&mut readings);
    assert!(readings
        .iter()
        .all(|r| r.target != MeterTarget::Track(LOUD)));
    let new = reading(&readings, MeterTarget::Track(fresh));
    assert_eq!(new.channels, 1);
    assert_eq!(new.blocks, 3);
    // The plain track kept its meter through the change.
    assert_eq!(reading(&readings, MeterTarget::Track(PLAIN)).blocks, 13);
}
