//! Latency compensation run by the engine, and the routing node kinds of
//! ADR-0200, offline on simulated devices.
//!
//! A lookahead limiter delays what its node sends by its lookahead `L`
//! (ADR-0071). The engine plans the delays of every path
//! (ADR-0156) and runs them as delay lines, so the tests measure, in
//! samples, that parallel paths meet aligned: a bus summing a limited
//! and a dry copy of one input hears it twice `L` samples late, and two
//! tracks recorded side by side carry the input at the same sample. A
//! delay line kept by a new graph plays on bit for bit.
//!
//! Channel splitters and mergers move channels bit for bit, a sidechain
//! input keys the compressor of the node it targets, and a conditional
//! node follows a condition without a new graph. Network inputs and
//! device outputs are refused as not available yet.

mod support;

use openrecord_application::ports::audio_engine::{
    AudioEngineError, AudioEnginePort, ConnectionPlan, GraphPlan, MixPlan, NodeKey, NodeKind,
    NodePlan, RoutingCondition, SourceKey, SourcePlan,
};
use openrecord_audio::effects::chain::{ChainSpec, EffectConfig};
use openrecord_audio::effects::compressor::{CompressorParams, Detector};
use openrecord_audio::effects::limiter::LimiterParams;
use openrecord_domain::audio_routing::{BusId, BusKind, ChannelRoute, ProcessorId, TapPoint};
use openrecord_domain::ids::{AudioTrackId, DestinationId};
use openrecord_media_core::ChannelLayout;
use support::rig::{source, Rig, Tone};

const A: SourceKey = SourceKey(1);
const B: SourceKey = SourceKey(2);
const BLOCK: usize = 480;

fn input(key: SourceKey) -> NodeKey {
    NodeKey::Input(key)
}
fn master() -> NodeKey {
    NodeKey::Bus(BusId::from_raw(10))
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

fn stereo(key: NodeKey, kind: NodeKind) -> NodePlan {
    node(key, kind, ChannelLayout::Stereo)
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

fn mapped(from: NodeKey, to: NodeKey, routes: &[(u8, u8)]) -> ConnectionPlan {
    ConnectionPlan {
        map: Some(
            routes
                .iter()
                .map(|&(from, to)| ChannelRoute {
                    from,
                    to,
                    gain: 1.0,
                })
                .collect(),
        ),
        ..link(from, to)
    }
}

fn sources() -> Vec<SourcePlan> {
    vec![source(1, "a"), source(2, "b")]
}

/// A limiter that leaves a signal below 0 dBFS as it is, one lookahead
/// late.
fn limiter() -> ChainSpec {
    ChainSpec::of(&[EffectConfig::Limiter {
        lookahead_ms: 5.0,
        params: LimiterParams {
            ceiling_db: 0.0,
            release_ms: 100.0,
        },
    }])
}

/// The engine over `tones`, running `graph`, with the limiter on the
/// processor `processor(1)` when `limited`, past every fade-in.
fn rig(tones: &[Tone], graph: &GraphPlan, limited: bool) -> Rig {
    let mut rig = Rig::new(tones);
    rig.apply(&sources(), graph);
    if limited {
        rig.engine
            .set_effect_chain(processor(1), Some(limiter()))
            .unwrap();
    }
    rig.warm_up();
    rig.run(10);
    rig
}

/// Render `blocks` blocks and return each of `keys`'s post-fader
/// signal, channel after channel.
fn record(rig: &mut Rig, keys: &[NodeKey], blocks: usize) -> Vec<Vec<Vec<f32>>> {
    let mut out: Vec<Vec<Vec<f32>>> = keys.iter().map(|_| Vec::new()).collect();
    for _ in 0..blocks {
        rig.step();
        for (k, key) in keys.iter().enumerate() {
            let block = rig.output(*key);
            out[k].resize(block.len(), Vec::new());
            for (c, channel) in block.into_iter().enumerate() {
                out[k][c].extend(channel);
            }
        }
    }
    out
}

/// The largest difference between `signal` and `scale · reference`
/// delayed by `lag` samples, past the first `lag`.
fn error_at(signal: &[f32], reference: &[f32], lag: usize, scale: f32) -> f32 {
    signal[lag..]
        .iter()
        .zip(reference)
        .map(|(s, r)| (s - scale * r).abs())
        .fold(0.0, f32::max)
}

/// The lag, among `0..max`, at which `signal` best matches
/// `scale · reference`.
fn best_lag(signal: &[f32], reference: &[f32], max: usize, scale: f32) -> usize {
    (0..max)
        .min_by(|&a, &b| {
            error_at(signal, reference, a, scale).total_cmp(&error_at(signal, reference, b, scale))
        })
        .unwrap()
}

const TONES: [Tone; 2] = [("a", 440.0, 0.5), ("b", 1000.0, 0.3)];

/// Input A into the Master bus twice: through the limiting processor
/// and straight. The Master bus feeds track 1; input B feeds nothing.
fn parallel() -> GraphPlan {
    GraphPlan {
        nodes: vec![
            stereo(input(A), NodeKind::Input),
            stereo(input(B), NodeKind::Input),
            stereo(processor(1), NodeKind::Gain),
            stereo(master(), NodeKind::Bus(BusKind::Master)),
            stereo(track(1), NodeKind::Track),
        ],
        connections: vec![
            link(input(A), processor(1)),
            link(processor(1), master()),
            link(input(A), master()),
            link(master(), track(1)),
        ],
    }
}

/// Input A to track 1 through the limiting processor and to track 2
/// straight; input B to track 3.
fn side_by_side() -> GraphPlan {
    GraphPlan {
        nodes: vec![
            stereo(input(A), NodeKind::Input),
            stereo(input(B), NodeKind::Input),
            stereo(processor(1), NodeKind::Gain),
            stereo(track(1), NodeKind::Track),
            stereo(track(2), NodeKind::Track),
        ],
        connections: vec![
            link(input(A), processor(1)),
            link(processor(1), track(1)),
            link(input(A), track(2)),
        ],
    }
}

#[test]
fn parallel_paths_into_a_bus_meet_aligned_to_the_sample() {
    let mut rig = rig(&TONES, &parallel(), true);
    let latency = rig.engine.effect_chain_latency(processor(1)).unwrap();
    assert_eq!(latency, 240, "5 ms at 48 kHz");
    assert_eq!(rig.engine.path_latency(input(A)), Some(0));
    assert_eq!(rig.engine.path_latency(master()), Some(latency));
    assert_eq!(rig.engine.output_latency(), latency);

    let out = record(&mut rig, &[input(A), master()], 40);
    let (dry, bus) = (&out[0], &out[1]);
    for c in 0..2 {
        // The bus is the input twice, `latency` samples late: the dry
        // path waited for the limited one.
        let lag = best_lag(&bus[c], &dry[c], 2 * latency, 2.0);
        assert_eq!(lag, latency, "channel {c}");
        let error = error_at(&bus[c], &dry[c], latency, 2.0);
        assert!(error < 1e-5, "channel {c}: {error}");
        // One sample off already shows: the paths are aligned exactly.
        assert!(error_at(&bus[c], &dry[c], latency - 1, 2.0) > 1e-2);
        assert!(error_at(&bus[c], &dry[c], latency + 1, 2.0) > 1e-2);
    }
}

#[test]
fn tracks_side_by_side_are_padded_to_the_slowest_one() {
    let mut rig = rig(&TONES, &side_by_side(), true);
    let latency = rig.engine.effect_chain_latency(processor(1)).unwrap();
    assert_eq!(rig.engine.path_latency(track(1)), Some(latency));
    assert_eq!(rig.engine.path_latency(track(2)), Some(latency));

    let out = record(&mut rig, &[input(A), track(1), track(2)], 40);
    let (dry, limited, padded) = (&out[0], &out[1], &out[2]);
    for c in 0..2 {
        // The padded track is the input `latency` samples late, bit for
        // bit.
        let late = &padded[c][latency..];
        assert!(late
            .iter()
            .zip(&dry[c])
            .all(|(a, b)| a.to_bits() == b.to_bits()));
        // Both tracks carry the input at the same sample.
        assert_eq!(best_lag(&limited[c], &padded[c], latency, 1.0), 0);
        let error = error_at(&limited[c], &padded[c], 0, 1.0);
        assert!(error < 1e-5, "channel {c}: {error}");
    }
}

#[test]
fn a_track_a_destination_follows_is_padded_for_its_taps_only() {
    // A destination mix following track 2, as a routing document makes
    // it: track 2 feeds it.
    let destination = NodeKey::Destination(DestinationId::from_raw(7));
    let mut graph = side_by_side();
    graph.nodes.push(stereo(destination, NodeKind::Destination));
    graph.connections.push(link(track(2), destination));
    let mut rig = rig(&TONES, &graph, true);
    let latency = rig.engine.effect_chain_latency(processor(1)).unwrap();
    for output in [track(1), track(2), destination] {
        assert_eq!(rig.engine.path_latency(output), Some(latency), "{output}");
    }

    let out = record(&mut rig, &[input(A), track(2), destination], 40);
    for c in 0..2 {
        for (k, name) in [(1, "track 2"), (2, "the destination")] {
            // Each is the input one latency late, bit for bit: the
            // destination was fed the track before its padding, then
            // padded once itself.
            let late = &out[k][c][latency..];
            assert!(
                late.iter()
                    .zip(&out[0][c])
                    .all(|(a, b)| a.to_bits() == b.to_bits()),
                "{name}, channel {c}"
            );
        }
    }
}

#[test]
fn a_chain_set_or_removed_later_moves_the_delays() {
    let mut rig = rig(&TONES, &side_by_side(), false);
    assert_eq!(rig.engine.path_latency(track(2)), Some(0));
    assert_eq!(rig.engine.output_latency(), 0);

    let latency = rig
        .engine
        .set_effect_chain(processor(1), Some(limiter()))
        .unwrap();
    assert_eq!(rig.engine.path_latency(track(2)), Some(latency));
    assert_eq!(rig.engine.output_latency(), latency);
    rig.run(10);
    let out = record(&mut rig, &[input(A), track(2)], 20);
    for c in 0..2 {
        assert_eq!(error_at(&out[1][c], &out[0][c], latency, 1.0), 0.0);
    }

    rig.engine.set_effect_chain(processor(1), None).unwrap();
    assert_eq!(rig.engine.path_latency(track(2)), Some(0));
    rig.run(10);
    let out = record(&mut rig, &[input(A), track(2)], 20);
    for c in 0..2 {
        assert_eq!(error_at(&out[1][c], &out[0][c], 0, 1.0), 0.0);
    }
}

#[test]
fn a_delay_line_kept_by_a_new_graph_plays_on_bit_for_bit() {
    let mut rig = rig(&TONES, &side_by_side(), true);
    let latency = rig.engine.effect_chain_latency(processor(1)).unwrap();
    let swaps = rig.engine.metrics().graph.swaps;
    let mut before = record(&mut rig, &[input(A), track(2)], 10);

    // A new track for input B: a new graph, with track 2 padded as
    // before.
    let mut grown = side_by_side();
    grown.nodes.push(stereo(track(3), NodeKind::Track));
    grown.connections.push(link(input(B), track(3)));
    rig.apply(&sources(), &grown);
    let after = record(&mut rig, &[input(A), track(2)], 10);
    assert!(rig.engine.metrics().graph.swaps > swaps, "a new graph ran");
    assert_eq!(rig.engine.path_latency(track(3)), Some(latency));

    for (k, recorded) in after.into_iter().enumerate() {
        for (c, channel) in recorded.into_iter().enumerate() {
            before[k][c].extend(channel);
        }
    }
    for c in 0..2 {
        // No gap of silence where the graphs changed: the padded track
        // is the input, one latency late, from end to end.
        let late = &before[1][c][latency..];
        assert!(late
            .iter()
            .zip(&before[0][c])
            .all(|(a, b)| a.to_bits() == b.to_bits()));
    }
}

#[test]
fn a_merger_and_a_splitter_move_channels_bit_for_bit() {
    // A's left channel and B's left channel side by side in the merger,
    // then split to two mono tracks.
    let graph = GraphPlan {
        nodes: vec![
            stereo(input(A), NodeKind::Input),
            stereo(input(B), NodeKind::Input),
            stereo(processor(2), NodeKind::Merger),
            stereo(processor(3), NodeKind::Splitter),
            node(track(1), NodeKind::Track, ChannelLayout::Mono),
            node(track(2), NodeKind::Track, ChannelLayout::Mono),
        ],
        connections: vec![
            mapped(input(A), processor(2), &[(0, 0)]),
            mapped(input(B), processor(2), &[(0, 1)]),
            link(processor(2), processor(3)),
            mapped(processor(3), track(1), &[(0, 0)]),
            mapped(processor(3), track(2), &[(1, 0)]),
        ],
    };
    let mut rig = rig(&TONES, &graph, false);
    let out = record(
        &mut rig,
        &[input(A), input(B), processor(2), track(1), track(2)],
        10,
    );
    let same = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits());
    assert!(same(&out[2][0], &out[0][0]), "merger left is A's left");
    assert!(same(&out[2][1], &out[1][0]), "merger right is B's left");
    assert!(same(&out[3][0], &out[0][0]), "track 1 is A's left");
    assert!(same(&out[4][0], &out[1][0]), "track 2 is B's left");
    assert!(out[3][0].iter().any(|s| s.abs() > 0.1));
}

/// Music into the Master bus, which runs `compressor`; when
/// `keyed`, the voice keys it through a sidechain input whose fader is
/// `key_gain`. The Master bus feeds track 1.
fn ducking(keyed: bool, key_gain: f32) -> GraphPlan {
    let mut graph = GraphPlan {
        nodes: vec![
            stereo(input(A), NodeKind::Input),
            stereo(input(B), NodeKind::Input),
            stereo(master(), NodeKind::Bus(BusKind::Master)),
            stereo(track(1), NodeKind::Track),
        ],
        connections: vec![link(input(B), master()), link(master(), track(1))],
    };
    if keyed {
        let mut sidechain = stereo(processor(4), NodeKind::Sidechain { target: master() });
        sidechain.gain = key_gain;
        graph.nodes.push(sidechain);
        graph.connections.push(link(input(A), processor(4)));
    }
    graph
}

/// Threshold -12 dBFS, ratio 20, no knee, no makeup.
fn compressor() -> ChainSpec {
    ChainSpec::of(&[EffectConfig::Compressor(CompressorParams {
        detector: Detector::Peak,
        threshold_db: -12.0,
        ratio: 20.0,
        knee_db: 0.0,
        attack_ms: 1.0,
        release_ms: 200.0,
        makeup_db: 0.0,
    })])
}

/// The level of the Master bus against the music it carries, over 20
/// blocks, with the compressor on the Master bus.
fn ducked_level(music: f64, graph: &GraphPlan) -> f64 {
    let tones: [Tone; 2] = [("a", 440.0, 0.5), ("b", 1000.0, music)];
    let mut rig = Rig::new(&tones);
    rig.engine
        .apply(MixPlan {
            sources: sources(),
            graph: Some(graph.clone()),
            effects: None,
        })
        .unwrap();
    rig.engine
        .set_effect_chain(master(), Some(compressor()))
        .unwrap();
    rig.warm_up();
    rig.run(30);
    let out = record(&mut rig, &[input(B), master()], 20);
    let energy = |s: &[f32]| s.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>();
    (energy(&out[1][0]) / energy(&out[0][0])).sqrt()
}

#[test]
fn a_sidechain_input_keys_the_compressor_of_its_target() {
    // Quiet music (-20 dBFS) alone stays under the threshold.
    let alone = ducked_level(0.1, &ducking(false, 1.0));
    assert!((alone - 1.0).abs() < 1e-6, "{alone}");
    // The voice (-6 dBFS) keys it: about 5.7 dB less music, and none of
    // the voice in the mix.
    let ducked = ducked_level(0.1, &ducking(true, 1.0));
    assert!((0.45..0.6).contains(&ducked), "{ducked}");
    // Loud music (-6 dBFS) compresses itself, unless a silent key
    // replaces it in the detector.
    let loud = ducked_level(0.5, &ducking(false, 1.0));
    assert!((0.45..0.6).contains(&loud), "{loud}");
    let silent_key = ducked_level(0.5, &ducking(true, 0.0));
    assert!((silent_key - 1.0).abs() < 1e-6, "{silent_key}");
}

#[test]
fn a_conditional_node_follows_its_condition_without_a_new_graph() {
    let graph = GraphPlan {
        nodes: vec![
            stereo(input(A), NodeKind::Input),
            stereo(input(B), NodeKind::Input),
            stereo(
                processor(5),
                NodeKind::Conditional {
                    condition: RoutingCondition::Live,
                    pass_when: true,
                },
            ),
            stereo(master(), NodeKind::Bus(BusKind::Master)),
            stereo(track(1), NodeKind::Track),
        ],
        connections: vec![
            link(input(A), processor(5)),
            link(processor(5), master()),
            link(master(), track(1)),
        ],
    };
    let mut rig = rig(&TONES, &graph, false);
    let swaps = rig.engine.metrics().graph.swaps;
    // Not live: closed.
    let closed = record(&mut rig, &[master()], 5);
    assert!(closed[0][0].iter().all(|s| *s == 0.0));

    rig.engine.set_condition(RoutingCondition::Live, true);
    let opening = record(&mut rig, &[input(A), master()], 3);
    let (dry, out) = (&opening[0][0], &opening[1][0]);
    // One block of ramp, then the signal as it is.
    for n in 0..BLOCK {
        #[allow(clippy::cast_precision_loss)]
        let gain = (n + 1) as f32 / BLOCK as f32;
        assert!((out[n] - dry[n] * gain).abs() < 1e-6, "sample {n}");
    }
    assert!(out[BLOCK..]
        .iter()
        .zip(&dry[BLOCK..])
        .all(|(a, b)| a.to_bits() == b.to_bits()));

    rig.engine.set_condition(RoutingCondition::Recording, true);
    rig.engine.set_condition(RoutingCondition::Live, false);
    rig.run(1);
    let closed = record(&mut rig, &[master()], 3);
    assert!(closed[0][0].iter().all(|s| *s == 0.0));
    assert_eq!(rig.engine.metrics().graph.swaps, swaps, "no new graph");

    // The same node passing while not live: open now.
    let mut inverted = graph.clone();
    inverted.nodes[2].kind = NodeKind::Conditional {
        condition: RoutingCondition::Live,
        pass_when: false,
    };
    rig.apply(&sources(), &inverted);
    rig.run(2);
    let open = record(&mut rig, &[input(A), master()], 3);
    assert!(open[1][0]
        .iter()
        .zip(&open[0][0])
        .all(|(a, b)| a.to_bits() == b.to_bits()));
}

#[test]
fn network_inputs_and_device_outputs_are_refused_and_the_mix_plays_on() {
    let mut rig = rig(&TONES, &parallel(), false);
    for kind in [
        NodeKind::NetworkInput,
        NodeKind::PhysicalOutput,
        NodeKind::VirtualOutput,
    ] {
        let mut graph = parallel();
        graph.nodes.push(stereo(processor(9), kind));
        let refused = rig.engine.apply(MixPlan {
            sources: sources(),
            graph: Some(graph),
            effects: None,
        });
        let Err(AudioEngineError::InvalidPlan(message)) = refused else {
            panic!("expected a refusal, got {refused:?}");
        };
        assert!(message.contains("not available yet"), "{message}");
    }
    let out = record(&mut rig, &[input(A), master()], 2);
    let error = error_at(&out[1][0], &out[0][0], 0, 2.0);
    assert!(error < 1e-6, "the running graph still sums both paths");
}
