//! Live meter levels and solo monitoring through the offline engine
//! (TASK.md 6.1q, 6.5): known levels of synthetic signals on every node
//! kind, the clip latch, the peak hold's schedule in sample time, and a
//! solo that changes what the Monitor bus hears while every recorded,
//! streamed and destination tap stays bit for bit what it was.

mod support;

use openrecord_application::ports::audio_engine::{
    AudioEnginePort, ConnectionPlan, GraphPlan, MeterTarget, MixPlan, NodeKey, NodeKind, NodePlan,
    SourceKey, TapConfig, TapId,
};
use openrecord_application::ports::audio_meters::{
    AudioMeterLevels, MeterLevels, METER_FALL_DB_PER_SECOND,
};
use openrecord_application::services::audio_plan::{build_plan, mix_tap};
use openrecord_domain::audio_routing::{
    default_document, validate, BusId, BusKind, CustomMixEntry, DestinationMix, DeviceRef,
    InputKind, MixRef, NodeRef, RoutingCommand, RoutingDocument, Strip, TapPoint,
};
use openrecord_domain::ids::{AudioTrackId, DestinationId};
use openrecord_media_core::ChannelLayout;
use support::rig::{source, Rig};

const A: SourceKey = SourceKey(1);
const B: SourceKey = SourceKey(2);
const MASTER: BusId = BusId::from_raw(10);
const TRACK_A: AudioTrackId = AudioTrackId::from_raw(1);
const TRACK_B: AudioTrackId = AudioTrackId::from_raw(2);
const STREAM: DestinationId = DestinationId::from_raw(7);

/// What a peak, or an expired hold, falls in one 10 ms block.
const FALL_PER_BLOCK: f32 = METER_FALL_DB_PER_SECOND * 0.01;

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

/// Input A into track A, input B into track B, both into the Master bus,
/// which feeds a destination mix. Input A's fader is `gain_a`.
fn graph(gain_a: f32) -> GraphPlan {
    let (a, b, master) = (NodeKey::Input(A), NodeKey::Input(B), NodeKey::Bus(MASTER));
    GraphPlan {
        nodes: vec![
            node(a, NodeKind::Input, gain_a),
            node(b, NodeKind::Input, 1.0),
            node(master, NodeKind::Bus(BusKind::Master), 1.0),
            node(NodeKey::Track(TRACK_A), NodeKind::Track, 1.0),
            node(NodeKey::Track(TRACK_B), NodeKind::Track, 1.0),
            node(NodeKey::Destination(STREAM), NodeKind::Destination, 1.0),
        ],
        connections: vec![
            link(a, NodeKey::Track(TRACK_A)),
            link(b, NodeKey::Track(TRACK_B)),
            link(a, master),
            link(b, master),
            link(master, NodeKey::Destination(STREAM)),
        ],
    }
}

fn levels(meters: &dyn AudioMeterLevels, target: MeterTarget) -> MeterLevels {
    let mut out = Vec::new();
    meters.levels(&mut out);
    out.into_iter()
        .find(|l| l.target == target)
        .unwrap_or_else(|| panic!("no meter for {target:?}"))
}

fn db(linear: f32) -> f32 {
    20.0 * linear.log10()
}

/// Highest magnitude of a planar block.
fn block_peak(block: &[Vec<f32>]) -> f32 {
    block.iter().flatten().fold(0.0, |m, s| m.max(s.abs()))
}

fn close(actual: f32, expected: f32, tolerance: f32) -> bool {
    (actual - expected).abs() <= tolerance
}

#[test]
fn every_node_kind_reads_the_levels_of_its_signal() {
    // Both endpoints play the same 1 kHz sine: A at −6 dBFS, B at −12.
    let mut rig = Rig::new(&[("a", 1000.0, 0.5), ("b", 1000.0, 0.25)]);
    rig.apply(&[source(1, "a"), source(2, "b")], &graph(1.0));
    rig.warm_up();
    let meters = rig.engine.meter_levels();
    // 3 s: ten time constants of the RMS window.
    rig.run(300);

    let half = db(0.5);
    let quarter = db(0.25);
    for (target, peak) in [
        (MeterTarget::Source(A), half),
        (MeterTarget::Track(TRACK_A), half),
        (MeterTarget::Source(B), quarter),
        (MeterTarget::Track(TRACK_B), quarter),
    ] {
        let l = levels(meters.as_ref(), target);
        println!("{target:?}: {l:?}");
        assert_eq!(l.channels, 2);
        for channel in 0..2 {
            assert!(close(l.peak_dbfs[channel], peak, 0.01), "{l:?}");
            assert!(close(l.hold_dbfs[channel], peak, 0.01), "{l:?}");
            assert!(close(l.rms_dbfs[channel], peak - 3.0103, 0.01), "{l:?}");
        }
        assert!(!l.clipped(), "{l:?}");
    }
    // The Master bus and the destination it feeds read the sum, whatever
    // the phase between the two devices: its own peak and an RMS 3 dB
    // under it.
    let sum = db(block_peak(&rig.output(NodeKey::Bus(MASTER))));
    for target in [MeterTarget::Master, MeterTarget::Destination(STREAM)] {
        let l = levels(meters.as_ref(), target);
        println!("{target:?}: {l:?}");
        assert!(close(l.peak_dbfs[0], sum, 0.01), "{l:?} against {sum}");
        assert!(close(l.rms_dbfs[1], sum - 3.0103, 0.05), "{l:?}");
    }
}

#[test]
fn a_clip_stays_latched_and_the_hold_falls_on_schedule_after_it() {
    let mut rig = Rig::new(&[("a", 1000.0, 0.5), ("b", 1000.0, 0.25)]);
    let sources = [source(1, "a"), source(2, "b")];
    rig.apply(&sources, &graph(1.0));
    rig.warm_up();
    let meters = rig.engine.meter_levels();
    rig.run(10);

    // Input A at +8 dB: 1.25 linear, over full scale, for 20 blocks.
    rig.apply(&sources, &graph(2.5));
    let mut peaks = Vec::new();
    for _ in 0..20 {
        rig.step();
        peaks.push(block_peak(&rig.output(NodeKey::Track(TRACK_A))));
    }
    let loud = peaks.iter().copied().fold(0.0, f32::max);
    assert!(close(loud, 1.25, 1e-4), "{loud}");
    rig.apply(&sources, &graph(1.0));
    // The last block at the loud level starts the hold time; the hold
    // stays 1.5 s (150 blocks) after it, then falls at the peak's rate.
    let last_loud = peaks
        .iter()
        .rposition(|p| p.to_bits() == loud.to_bits())
        .unwrap();
    let mut since = peaks.len() - 1 - last_loud;
    for _ in 0..200 {
        rig.step();
        since += 1;
        let l = levels(meters.as_ref(), MeterTarget::Track(TRACK_A));
        #[allow(clippy::cast_precision_loss)]
        let expected = if since <= 150 {
            db(loud)
        } else {
            (db(loud) - FALL_PER_BLOCK * (since - 150) as f32).max(db(0.5))
        };
        assert!(
            close(l.hold_dbfs[0], expected, 0.01),
            "{since} blocks after the peak: hold {}, expected {expected}",
            l.hold_dbfs[0]
        );
        assert!(l.hold_dbfs[0] >= l.peak_dbfs[0]);
        // Back at −6 dBFS, the clip stays latched.
        assert_eq!(l.clip_mask, 0b11, "{l:?}");
    }

    // Only the nodes that went over full scale latched.
    for target in [
        MeterTarget::Source(A),
        MeterTarget::Master,
        MeterTarget::Destination(STREAM),
    ] {
        assert!(levels(meters.as_ref(), target).clipped(), "{target:?}");
    }
    for target in [MeterTarget::Source(B), MeterTarget::Track(TRACK_B)] {
        assert!(!levels(meters.as_ref(), target).clipped(), "{target:?}");
    }

    // Clearing one strip's indicator leaves the others lit, and it stays
    // out while the signal stays under full scale.
    assert!(meters.clear_clip(MeterTarget::Track(TRACK_A)));
    rig.run(10);
    assert!(!levels(meters.as_ref(), MeterTarget::Track(TRACK_A)).clipped());
    assert!(levels(meters.as_ref(), MeterTarget::Source(A)).clipped());
    meters.clear_all_clips();
    assert!(!levels(meters.as_ref(), MeterTarget::Master).clipped());
}

/// The default document with a second input on endpoint `b` feeding
/// track 2, a Monitor bus fed by the Master bus, streaming from the
/// Master bus, and a destination with a custom mix of both inputs.
fn document() -> (RoutingDocument, DestinationId) {
    let mut document = default_document();
    document
        .add_input_command(
            "Game",
            InputKind::Loopback(DeviceRef {
                endpoint_id: "b".into(),
                name_hint: None,
                stable_id: None,
            }),
        )
        .apply(&mut document)
        .unwrap();
    document
        .add_bus_command("Monitor", BusKind::Monitor, ChannelLayout::Stereo)
        .apply(&mut document)
        .unwrap();
    let master = document.master().unwrap().id;
    let monitor = document
        .buses
        .iter()
        .find(|b| b.kind == BusKind::Monitor)
        .unwrap()
        .id;
    let (desktop, game) = (document.inputs[0].id, document.inputs[1].id);
    for (from, to) in [
        (NodeRef::Bus(master), NodeRef::Bus(monitor)),
        (NodeRef::Input(game), NodeRef::Track(document.tracks[1].id)),
        (
            NodeRef::Input(desktop),
            NodeRef::Track(document.tracks[2].id),
        ),
    ] {
        document
            .connect_command(from, to, TapPoint::PostFader)
            .apply(&mut document)
            .unwrap();
    }
    document.routes.streaming = Some(MixRef::Bus(master));
    let destination = DestinationId::from_raw(3);
    document.routes.destination_mixes = vec![(
        destination,
        DestinationMix::Custom(vec![
            CustomMixEntry {
                input: desktop,
                gain: 0.5,
                muted: false,
                tap: TapPoint::PostFader,
            },
            CustomMixEntry {
                input: game,
                gain: 1.0,
                muted: false,
                tap: TapPoint::PreFader,
            },
        ]),
    )];
    (document, destination)
}

fn plan(document: &RoutingDocument) -> MixPlan {
    build_plan(&validate(document).unwrap())
}

fn solo(document: &RoutingDocument, nodes: &[NodeRef]) -> RoutingDocument {
    let mut soloed = document.clone();
    for node in document.nodes() {
        let Some(strip) = document.strip(node) else {
            continue;
        };
        RoutingCommand::SetStrip {
            node,
            strip: Strip {
                solo: nodes.contains(&node),
                ..strip
            },
        }
        .apply(&mut soloed)
        .unwrap();
    }
    soloed
}

#[test]
fn solo_changes_the_monitor_only_and_leaves_every_output_bit_identical() {
    let (document, destination) = document();
    let monitor = NodeKey::Bus(
        document
            .buses
            .iter()
            .find(|b| b.kind == BusKind::Monitor)
            .unwrap()
            .id,
    );
    let game = NodeRef::Input(document.inputs[1].id);
    let track2 = NodeRef::Track(document.tracks[1].id);
    let master = NodeRef::Bus(document.master().unwrap().id);

    // Every output that leaves the program: the recorded tracks, the
    // streaming mix and the destination's own mix.
    let mut outputs: Vec<TapId> = document
        .routes
        .recording
        .iter()
        .map(|r| TapId::Track(r.track))
        .collect();
    outputs.push(mix_tap(document.routes.streaming.unwrap()));
    outputs.push(TapId::Destination(destination));

    let rig = || Rig::new(&[("a", 1000.0, 0.5), ("b", 440.0, 0.25)]);
    let (mut plain, mut soloing) = (rig(), rig());
    for r in [&mut plain, &mut soloing] {
        r.engine.apply(plan(&document)).unwrap();
        r.warm_up();
    }
    let open = |r: &Rig| {
        outputs
            .iter()
            .map(|tap| r.engine.open_tap(*tap, TapConfig::default()).unwrap())
            .collect::<Vec<_>>()
    };
    let (plain_taps, solo_taps) = (open(&plain), open(&soloing));
    let plain_meters = plain.engine.meter_levels();
    let solo_meters = soloing.engine.meter_levels();

    // The soloing engine solos, changes the solo and lets go, between
    // blocks, while the plain one keeps the document as it is.
    let schedule: [(usize, Vec<NodeRef>); 4] = [
        (40, vec![game]),
        (100, vec![]),
        (140, vec![track2, master]),
        (200, vec![]),
    ];
    let mut frames = 0;
    let mut soloed_blocks = 0;
    for block in 0..260 {
        if let Some((_, nodes)) = schedule.iter().find(|(at, _)| *at == block) {
            soloing.engine.apply(plan(&solo(&document, nodes))).unwrap();
        }
        plain.step();
        soloing.step();

        for (tap, (p, s)) in outputs.iter().zip(plain_taps.iter().zip(&solo_taps)) {
            let p: Vec<_> = p.frames.try_iter().collect();
            let s: Vec<_> = s.frames.try_iter().collect();
            assert_eq!(p.len(), s.len(), "block {block}, {tap}");
            for (p, s) in p.iter().zip(&s) {
                assert_eq!(p.frame.pts, s.frame.pts, "block {block}, {tap}");
                assert_eq!(
                    p.frame.data, s.frame.data,
                    "block {block}, {tap}: not bit-identical"
                );
                frames += 1;
            }
        }
        for track in &document.tracks {
            let target = MeterTarget::Track(track.id);
            assert_eq!(
                levels(plain_meters.as_ref(), target),
                levels(solo_meters.as_ref(), target),
                "block {block}, {target:?}"
            );
        }

        // While a solo holds (after the block that switches it), the
        // Monitor bus hears the soloed nodes only; two blocks after it is
        // let go, it is the plain mix again, bit for bit.
        let (plain_monitor, solo_monitor) = (plain.output(monitor), soloing.output(monitor));
        let soloed_now = (41..100).contains(&block) || (141..200).contains(&block);
        if soloed_now {
            soloed_blocks += 1;
            let expected: Vec<Vec<f32>> = if block < 100 {
                soloing.output(NodeKey::Input(SourceKey(document.inputs[1].id.get())))
            } else {
                let t = soloing.output(NodeKey::Track(document.tracks[1].id));
                let m = soloing.output(NodeKey::Bus(document.master().unwrap().id));
                t.iter()
                    .zip(&m)
                    .map(|(t, m)| t.iter().zip(m).map(|(t, m)| t + m).collect())
                    .collect()
            };
            assert_eq!(solo_monitor, expected, "block {block}");
            assert_ne!(plain_monitor, solo_monitor, "block {block}");
        } else if !(40..42).contains(&block)
            && !(100..102).contains(&block)
            && !(140..142).contains(&block)
            && !(200..202).contains(&block)
        {
            assert_eq!(plain_monitor, solo_monitor, "block {block}");
        }
    }
    assert_eq!(soloed_blocks, 59 + 59);
    // Every tap delivered every block.
    assert!(frames >= 250 * outputs.len(), "{frames}");
}
