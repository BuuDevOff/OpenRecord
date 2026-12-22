//! A node removed, or replaced by one of another layout, while it sounds
//! fades out instead of stopping at the block boundary (ADR-0112,
//! proposed; TASK.md 6.1x): its connections into the nodes that remain
//! ramp to silence over one block before the new graph is swapped in,
//! and the new graph's connections ramp in over the next.
//!
//! The signal is a −6 dBFS 925 Hz tone: the largest step between two of
//! its own samples is 0.501 × 2π × 925 / 48000 ≈ 0.0607, so a largest
//! step at or under 0.07 at the node that remains means no click. A
//! block holds 9.25 of its periods, so block boundaries do not all fall
//! where the tone crosses zero (at 1 kHz they all would, and a step
//! there would go unseen).

mod support;

use openrecord_application::ports::audio_engine::{
    AudioEnginePort, ConnectionPlan, GraphPlan, NodeKey, NodeKind, NodePlan, SourceKey, SourcePlan,
};
use openrecord_domain::audio_routing::{BusId, BusKind, ChannelRoute, ProcessorId, TapPoint};
use openrecord_domain::ids::AudioTrackId;
use openrecord_media_core::ChannelLayout;
use support::rig::{source, Rig};

const A: SourceKey = SourceKey(1);
const BLOCK: usize = 480;
const FREQUENCY: f64 = 925.0;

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

fn sources() -> Vec<SourcePlan> {
    vec![source(1, "a")]
}

fn amplitude() -> f64 {
    10_f64.powf(-6.0 / 20.0)
}

/// A through `middle` (a node of `layout`) into track 1.
fn through(middle: NodePlan) -> GraphPlan {
    let stereo = ChannelLayout::Stereo;
    let key = middle.key;
    GraphPlan {
        nodes: vec![
            node(input(A), NodeKind::Input, stereo),
            middle,
            node(track(1), NodeKind::Track, stereo),
        ],
        connections: vec![link(input(A), key), link(key, track(1))],
    }
}

/// A straight into track 1.
fn direct() -> GraphPlan {
    let stereo = ChannelLayout::Stereo;
    GraphPlan {
        nodes: vec![
            node(input(A), NodeKind::Input, stereo),
            node(track(1), NodeKind::Track, stereo),
        ],
        connections: vec![link(input(A), track(1))],
    }
}

fn largest_step(samples: &[f32]) -> f32 {
    samples
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0_f32, f32::max)
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0_f32, |m, s| m.max(s.abs()))
}

/// Blocks rendered per run.
const BLOCKS: usize = 12;

/// Run `from`, switch to `to` before block `at` of [`BLOCKS`], and
/// return track 1's left channel over them.
fn switch_at(from: &GraphPlan, to: &GraphPlan, at: usize) -> Vec<f32> {
    let mut rig = Rig::new(&[("a", FREQUENCY, amplitude())]);
    rig.apply(&sources(), from);
    rig.warm_up();
    let mut left = Vec::new();
    for block in 0..BLOCKS {
        if block == at {
            rig.apply(&sources(), to);
        }
        rig.step();
        left.extend_from_slice(&rig.output(track(1))[0]);
    }
    left
}

/// Switch from `from` to `to` at four block boundaries, one for each
/// quarter of the tone's period, so one of them falls near its peak.
/// The change must neither click nor change the level outside the two
/// blocks after it: the fade out of the old path and the fade in of the
/// new one.
fn assert_smooth(name: &str, from: &GraphPlan, to: &GraphPlan) {
    #[allow(clippy::cast_possible_truncation)]
    let expected = amplitude() as f32;
    for at in 4..8 {
        let left = switch_at(from, to, at);
        let step = largest_step(&left);
        println!("{name}, at block {at}: largest step {step:.4}");
        assert!(step <= 0.07, "{name}, at block {at}: a step of {step}");
        assert!(
            (peak(&left[..at * BLOCK]) - expected).abs() < 0.01,
            "{name}, at block {at}"
        );
        assert!(
            (peak(&left[(at + 2) * BLOCK..]) - expected).abs() < 0.01,
            "{name}, at block {at}"
        );
    }
}

#[test]
fn removing_a_sounding_bus_fades_it_out() {
    let stereo = ChannelLayout::Stereo;
    assert_smooth(
        "bus removed",
        &through(node(bus(2), NodeKind::Bus(BusKind::Submix), stereo)),
        &direct(),
    );
}

#[test]
fn removing_a_sounding_processor_fades_it_out() {
    let stereo = ChannelLayout::Stereo;
    let swap = NodeKind::ChannelMap {
        output: stereo,
        routes: vec![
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
        ],
    };
    assert_smooth(
        "channel map removed",
        &through(node(processor(3), swap, stereo)),
        &direct(),
    );
}

#[test]
fn a_sounding_bus_that_changes_layout_fades_over() {
    let stereo = through(node(
        bus(2),
        NodeKind::Bus(BusKind::Submix),
        ChannelLayout::Stereo,
    ));
    let mono = through(node(
        bus(2),
        NodeKind::Bus(BusKind::Submix),
        ChannelLayout::Mono,
    ));
    // Stereo to mono is 0.5 of each side and back is the channel on both:
    // the same tone on both sides comes back at the same level.
    assert_smooth("stereo to mono", &stereo, &mono);
    assert_smooth("mono to stereo", &mono, &stereo);
}

#[test]
fn adding_a_bus_on_the_way_fades_it_in() {
    let stereo = ChannelLayout::Stereo;
    assert_smooth(
        "bus added",
        &direct(),
        &through(node(bus(2), NodeKind::Bus(BusKind::Submix), stereo)),
    );
}

#[test]
fn a_sounding_track_that_changes_layout_fades_over() {
    let track_of = |layout| {
        let stereo = ChannelLayout::Stereo;
        GraphPlan {
            nodes: vec![
                node(input(A), NodeKind::Input, stereo),
                node(track(1), NodeKind::Track, layout),
            ],
            connections: vec![link(input(A), track(1))],
        }
    };
    let stereo = track_of(ChannelLayout::Stereo);
    let mono = track_of(ChannelLayout::Mono);
    // The tone is the same on both sides: half of each side is the tone.
    assert_smooth("track stereo to mono", &stereo, &mono);
    assert_smooth("track mono to stereo", &mono, &stereo);
}

#[test]
fn a_chain_rebuilt_for_a_new_layout_waits_for_the_new_graph() {
    use openrecord_audio::effects::chain::{ChainSpec, EffectChain, EffectConfig};
    use openrecord_audio::effects::delay::DelayParams;

    let submix = |layout| through(node(bus(2), NodeKind::Bus(BusKind::Submix), layout));
    let mut rig = Rig::new(&[("a", FREQUENCY, amplitude())]);
    rig.apply(&sources(), &submix(ChannelLayout::Stereo));
    let delay = ChainSpec::of(&[EffectConfig::Delay {
        max_time_ms: 100.0,
        params: DelayParams {
            time_ms: 10.0,
            feedback: 0.0,
            mix: 0.5,
        },
    }]);
    rig.engine.set_effect_chain(bus(2), Some(delay)).unwrap();
    rig.warm_up();
    let channels = |rig: &Rig| {
        rig.driver
            .effect_chain(bus(2))
            .and_then(EffectChain::process_spec)
            .map(|spec| spec.channels)
    };
    assert_eq!(channels(&rig), Some(2));
    let swaps = rig.engine.metrics().graph.swaps;

    rig.apply(&sources(), &submix(ChannelLayout::Mono));
    // The fade block runs the stereo bus with its stereo chain.
    rig.step();
    assert_eq!(rig.engine.metrics().graph.swaps, swaps + 1);
    assert_eq!(rig.output(bus(2)).len(), 2);
    assert_eq!(channels(&rig), Some(2));
    // The new graph runs the mono bus with the chain rebuilt for it.
    rig.step();
    assert_eq!(rig.engine.metrics().graph.swaps, swaps + 2);
    assert_eq!(rig.output(bus(2)).len(), 1);
    assert_eq!(channels(&rig), Some(1));
    rig.run(5);
    let left = &rig.output(track(1))[0];
    assert!(left.iter().all(|s| s.is_finite()) && peak(left) > 0.1);
}

/// Track 1's left channel over [`BLOCKS`] blocks, input A (and the
/// source behind it) removed before block `at` while a silent input B
/// stays.
fn remove_input_at(at: usize) -> Vec<f32> {
    let stereo = ChannelLayout::Stereo;
    let b = SourceKey(2);
    let track_1 = || node(track(1), NodeKind::Track, stereo);
    let both = GraphPlan {
        nodes: vec![
            node(input(A), NodeKind::Input, stereo),
            node(input(b), NodeKind::Input, stereo),
            track_1(),
        ],
        connections: vec![link(input(A), track(1)), link(input(b), track(1))],
    };
    let alone = GraphPlan {
        nodes: vec![node(input(b), NodeKind::Input, stereo), track_1()],
        connections: vec![link(input(b), track(1))],
    };
    let mut rig = Rig::new(&[("a", FREQUENCY, amplitude()), ("b", FREQUENCY, 0.0)]);
    rig.apply(&[source(1, "a"), source(2, "b")], &both);
    rig.warm_up();
    let mut left = Vec::new();
    for block in 0..BLOCKS {
        if block == at {
            rig.apply(&[source(2, "b")], &alone);
            assert_eq!(rig.backend.running_streams().len(), 1, "a's stream stops");
        }
        rig.step();
        left.extend_from_slice(&rig.output(track(1))[0]);
    }
    left
}

#[test]
fn a_removed_input_and_its_source_fade_out_together() {
    for at in 4..8 {
        let left = remove_input_at(at);
        let step = largest_step(&left);
        assert!(step <= 0.07, "at block {at}: a step of {step}");
        assert!(peak(&left[..at * BLOCK]) > 0.49, "it sounded before");
        assert!(
            peak(&left[at * BLOCK..(at + 1) * BLOCK]) > 0.1,
            "at block {at}: it still sounds while it fades"
        );
        assert!(peak(&left[(at + 1) * BLOCK..]) < 1e-6, "then it is silent");
    }
}
