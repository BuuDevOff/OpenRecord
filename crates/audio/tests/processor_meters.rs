//! Meters of processor nodes through the offline engine (ADR-0109,
//! ADR-0170): a gain processor and a processor running an EQ read the
//! known levels of a synthetic sine, with the same ballistics as every
//! other node, and their clip latch is their own.

mod support;

use openrecord_application::ports::audio_engine::{
    AudioEnginePort, ChainPlan, ConnectionPlan, GraphPlan, MeterTarget, MixPlan, NodeKey, NodeKind,
    NodePlan, SourceKey, SourcePlan,
};
use openrecord_application::ports::audio_meters::{AudioMeterLevels, MeterLevels};
use openrecord_domain::audio_routing::{
    BusId, BusKind, Effect, EffectChain, EqBand, EqSettings, FilterKind, ProcessorId, TapPoint,
    EQ_BANDS,
};
use openrecord_media_core::ChannelLayout;
use support::rig::{source, Rig};

const A: SourceKey = SourceKey(1);
const MASTER: BusId = BusId::from_raw(10);
const GAIN: ProcessorId = ProcessorId::from_raw(20);
const EQ: ProcessorId = ProcessorId::from_raw(21);

/// The EQ's single band: a +6 dB bell centred on the tone.
const BELL_DB: f32 = 6.0;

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

/// Input A into two processors, both into the Master bus: a gain
/// processor at `gain`, and a unity gain processor that runs the EQ.
fn graph(gain: f32) -> GraphPlan {
    let (a, master) = (NodeKey::Input(A), NodeKey::Bus(MASTER));
    let (gain_node, eq_node) = (NodeKey::Processor(GAIN), NodeKey::Processor(EQ));
    GraphPlan {
        nodes: vec![
            node(a, NodeKind::Input, 1.0),
            node(gain_node, NodeKind::Gain, gain),
            node(eq_node, NodeKind::Gain, 1.0),
            node(master, NodeKind::Bus(BusKind::Master), 1.0),
        ],
        connections: vec![
            link(a, gain_node),
            link(a, eq_node),
            link(gain_node, master),
            link(eq_node, master),
        ],
    }
}

fn bell() -> EffectChain {
    let mut bands = [None; EQ_BANDS];
    bands[0] = Some(EqBand {
        kind: FilterKind::Peaking,
        frequency_hz: 1000.0,
        q: 1.0,
        gain_db: BELL_DB,
    });
    EffectChain::of(&[Effect::Eq(EqSettings { bands })])
}

fn apply(rig: &Rig, sources: &[SourcePlan], gain: f32) {
    rig.engine
        .apply(MixPlan {
            sources: sources.to_vec(),
            graph: Some(graph(gain)),
            effects: Some(vec![ChainPlan {
                key: NodeKey::Processor(EQ),
                chain: bell(),
            }]),
        })
        .unwrap();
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
fn a_gain_processor_and_an_eq_read_the_levels_they_pass_on() {
    // A 1 kHz sine at −6 dBFS.
    let mut rig = Rig::new(&[("a", 1000.0, 0.5)]);
    let sources = [source(1, "a")];
    apply(&rig, &sources, 0.5);
    rig.warm_up();
    let meters = rig.engine.meter_levels();
    // 3 s: ten time constants of the RMS window, and twice the hold.
    rig.run(300);

    // The gain processor: −6 dB more.
    let tone = db(0.5);
    let gain = levels(meters.as_ref(), MeterTarget::Processor(GAIN));
    println!("gain: {gain:?}");
    assert_eq!(gain.channels, 2);
    for channel in 0..2 {
        assert!(
            close(gain.peak_dbfs[channel], tone + db(0.5), 0.01),
            "{gain:?}"
        );
        assert!(
            close(gain.hold_dbfs[channel], tone + db(0.5), 0.01),
            "{gain:?}"
        );
        assert!(
            close(gain.rms_dbfs[channel], tone + db(0.5) - 3.0103, 0.01),
            "{gain:?}"
        );
    }
    assert!(!gain.clipped(), "{gain:?}");
    assert!(gain.blocks >= 300, "{gain:?}");

    // The EQ: a bell lifts its own centre frequency by its full gain. The
    // RMS does not depend on where the samples fall on the sine; the peak
    // is the highest sample the processor wrote.
    let eq = levels(meters.as_ref(), MeterTarget::Processor(EQ));
    println!("eq: {eq:?}");
    let written = db(block_peak(&rig.output(NodeKey::Processor(EQ))));
    assert!(close(written, tone + BELL_DB, 0.05), "{written}");
    for channel in 0..2 {
        assert!(close(eq.peak_dbfs[channel], written, 0.02), "{eq:?}");
        assert!(eq.hold_dbfs[channel] >= eq.peak_dbfs[channel], "{eq:?}");
        assert!(
            close(eq.rms_dbfs[channel], tone + BELL_DB - 3.0103, 0.05),
            "{eq:?}"
        );
    }
    assert!(!eq.clipped(), "{eq:?}");

    // The input is unchanged by either.
    let input = levels(meters.as_ref(), MeterTarget::Source(A));
    assert!(close(input.peak_dbfs[0], tone, 0.01), "{input:?}");
}

#[test]
fn a_processor_latches_its_own_clip_and_follows_its_fader() {
    let mut rig = Rig::new(&[("a", 1000.0, 0.5)]);
    let sources = [source(1, "a")];
    apply(&rig, &sources, 0.5);
    rig.warm_up();
    let meters = rig.engine.meter_levels();
    rig.run(10);
    // The EQ lifts the −6 dBFS tone to 0 dBFS: within a hair of full
    // scale. Push the gain processor over it instead: +8 dB.
    apply(&rig, &sources, 2.5);
    rig.run(20);
    let loud = levels(meters.as_ref(), MeterTarget::Processor(GAIN));
    assert_eq!(loud.clip_mask, 0b11, "{loud:?}");
    assert!(close(loud.peak_dbfs[0], db(1.25), 0.05), "{loud:?}");

    // Back under full scale: the peak falls, the latch stays until it is
    // cleared, and clearing it touches no other meter.
    apply(&rig, &sources, 0.5);
    rig.run(300);
    let quiet = levels(meters.as_ref(), MeterTarget::Processor(GAIN));
    assert!(close(quiet.peak_dbfs[0], db(0.25), 0.01), "{quiet:?}");
    assert!(quiet.clipped(), "{quiet:?}");
    let master_clipped = levels(meters.as_ref(), MeterTarget::Master).clipped();
    assert!(meters.clear_clip(MeterTarget::Processor(GAIN)));
    assert!(!levels(meters.as_ref(), MeterTarget::Processor(GAIN)).clipped());
    assert_eq!(
        levels(meters.as_ref(), MeterTarget::Master).clipped(),
        master_clipped
    );
}

#[test]
fn a_processor_dropped_from_the_graph_stops_being_reported() {
    let mut rig = Rig::new(&[("a", 1000.0, 0.5)]);
    let sources = [source(1, "a")];
    apply(&rig, &sources, 0.5);
    rig.warm_up();
    let meters = rig.engine.meter_levels();
    rig.run(5);

    let (a, master) = (NodeKey::Input(A), NodeKey::Bus(MASTER));
    rig.engine
        .apply(MixPlan {
            sources: sources.to_vec(),
            graph: Some(GraphPlan {
                nodes: vec![
                    node(a, NodeKind::Input, 1.0),
                    node(master, NodeKind::Bus(BusKind::Master), 1.0),
                ],
                connections: vec![link(a, master)],
            }),
            effects: Some(Vec::new()),
        })
        .unwrap();
    rig.run(5);
    let mut out = Vec::new();
    meters.levels(&mut out);
    let targets: Vec<MeterTarget> = out.iter().map(|l| l.target).collect();
    assert!(
        !targets
            .iter()
            .any(|t| matches!(t, MeterTarget::Processor(_))),
        "{targets:?}"
    );
    assert!(targets.contains(&MeterTarget::Master), "{targets:?}");
}
