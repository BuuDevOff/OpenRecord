//! Effect chains on routing graph nodes, through the engine (ADR-0071).
//!
//! Two engines over the same simulated devices render the same blocks,
//! one with a chain and one without; their node outputs are compared bit
//! for bit. A chain runs on its node's pre-fader signal, keeps its state
//! across graph swaps, follows its node to a new layout, and its bypass
//! and latency behave as in the chain's own tests.

mod support;

use openrecord_application::ports::audio_engine::{
    AudioEnginePort, ConnectionPlan, GraphPlan, NodeKey, NodeKind, NodePlan, SourceKey, SourcePlan,
};
use openrecord_audio::effects::chain::{ChainEdit, ChainSpec, EffectConfig, EffectParams};
use openrecord_audio::effects::delay::DelayParams;
use openrecord_audio::effects::denoise::DenoiseParams;
use openrecord_audio::effects::limiter::LimiterParams;
use openrecord_audio::effects::reverb::ReverbParams;
use openrecord_audio::effects::Effect;
use openrecord_domain::audio_routing::{BusId, BusKind, TapPoint};
use openrecord_domain::ids::AudioTrackId;
use openrecord_media_core::ChannelLayout;
use support::rig::{source, Rig};

const A: SourceKey = SourceKey(1);
const B: SourceKey = SourceKey(2);
const TONES: [support::rig::Tone; 2] = [("a", 440.0, 0.5), ("b", 1000.0, 0.3)];

fn input(key: SourceKey) -> NodeKey {
    NodeKey::Input(key)
}
fn bus(id: u64) -> NodeKey {
    NodeKey::Bus(BusId::from_raw(id))
}
fn track(id: u64) -> NodeKey {
    NodeKey::Track(AudioTrackId::from_raw(id))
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

fn sources() -> Vec<SourcePlan> {
    vec![source(1, "a"), source(2, "b")]
}

/// Input A into the Master bus (into track 1), and a pre-fader send of
/// A to an aux bus; input B into track 2.
fn graph() -> GraphPlan {
    let stereo = ChannelLayout::Stereo;
    GraphPlan {
        nodes: vec![
            node(input(A), NodeKind::Input, stereo, 0.8),
            node(input(B), NodeKind::Input, stereo, 1.0),
            node(bus(10), NodeKind::Bus(BusKind::Master), stereo, 1.0),
            node(bus(11), NodeKind::Bus(BusKind::Aux), stereo, 1.0),
            node(track(1), NodeKind::Track, stereo, 1.0),
            node(track(2), NodeKind::Track, stereo, 1.0),
        ],
        connections: vec![
            link(input(A), bus(10), TapPoint::PostFader, 1.0),
            link(bus(10), track(1), TapPoint::PostFader, 1.0),
            link(input(A), bus(11), TapPoint::PreFader, 1.0),
            link(input(B), track(2), TapPoint::PostFader, 1.0),
        ],
    }
}

fn rig_with(chains: &[(NodeKey, ChainSpec)]) -> Rig {
    let mut rig = Rig::new(&TONES);
    rig.apply(&sources(), &graph());
    for (key, spec) in chains {
        rig.engine
            .set_effect_chain(*key, Some(spec.clone()))
            .unwrap();
    }
    rig.warm_up();
    rig
}

/// Render `blocks` blocks and return the post-fader output of each of
/// `keys`, channel after channel, each channel as one signal.
fn record(rig: &mut Rig, keys: &[NodeKey], blocks: usize) -> Vec<Vec<Vec<f32>>> {
    let mut out: Vec<Vec<Vec<f32>>> = keys.iter().map(|_| vec![Vec::new(); 2]).collect();
    for _ in 0..blocks {
        rig.step();
        for (k, key) in keys.iter().enumerate() {
            for (c, channel) in rig.output(*key).into_iter().enumerate() {
                out[k][c].extend(channel);
            }
        }
    }
    out
}

fn delay_10ms() -> ChainSpec {
    ChainSpec::of(&[EffectConfig::Delay {
        max_time_ms: 100.0,
        params: DelayParams {
            time_ms: 10.0,
            feedback: 0.0,
            mix: 1.0,
        },
    }])
}

/// Whether `delayed` is `reference` `by` samples late, bit for bit, past
/// the first `by` samples.
fn is_delayed_copy(delayed: &[f32], reference: &[f32], by: usize) -> bool {
    delayed.len() == reference.len()
        && delayed[by..]
            .iter()
            .zip(reference)
            .all(|(a, b)| a.to_bits() == b.to_bits())
}

#[test]
fn a_delay_on_the_master_bus_delays_what_it_feeds() {
    let keys = [bus(10), track(1), track(2)];
    let mut plain = rig_with(&[]);
    let mut chained = rig_with(&[(bus(10), delay_10ms())]);
    assert_eq!(chained.engine.effect_chain_latency(bus(10)), Some(0));
    let reference = record(&mut plain, &keys, 100);
    let output = record(&mut chained, &keys, 100);
    for c in 0..2 {
        // The bus and the track it feeds: 480 samples late, bit for bit.
        assert!(is_delayed_copy(&output[0][c], &reference[0][c], 480));
        assert!(is_delayed_copy(&output[1][c], &reference[1][c], 480));
        // Track 2 does not go through the bus.
        assert_eq!(output[2][c], reference[2][c]);
    }
    let peak = reference[0][0].iter().fold(0.0_f32, |a, &x| a.max(x.abs()));
    println!(
        "master bus with a 10 ms delay: bus and track 1 bit-exact 480 samples late over 100 \
         blocks (peak {peak:.3}), track 2 unchanged"
    );
    assert!(peak > 0.1);
}

#[test]
fn a_chain_on_an_input_strip_feeds_its_fader_and_its_pre_fader_send() {
    let keys = [bus(10), bus(11), track(2)];
    let mut plain = rig_with(&[]);
    let mut chained = rig_with(&[(input(A), delay_10ms())]);
    let reference = record(&mut plain, &keys, 100);
    let output = record(&mut chained, &keys, 100);
    for c in 0..2 {
        // Post-fader into Master, pre-fader into the aux bus: both late.
        assert!(is_delayed_copy(&output[0][c], &reference[0][c], 480));
        assert!(is_delayed_copy(&output[1][c], &reference[1][c], 480));
        assert_eq!(output[2][c], reference[2][c]);
    }
    println!(
        "input strip with a 10 ms delay: post-fader (Master) and pre-fader (aux) sends bit-exact \
         480 samples late over 100 blocks, input B unchanged"
    );
}

#[test]
fn a_chain_keeps_its_state_across_graph_swaps() {
    let reverb = ChainSpec::of(&[EffectConfig::Reverb(ReverbParams {
        room_size: 0.9,
        damping: 0.3,
        mix: 0.5,
    })]);
    let keys = [bus(10)];
    let mut steady = rig_with(&[(bus(10), reverb.clone())]);
    let mut swapped = rig_with(&[(bus(10), reverb)]);
    let mut a = record(&mut steady, &keys, 30);
    let mut b = record(&mut swapped, &keys, 30);
    // A routing change elsewhere: a new track fed by input B. It builds
    // a new graph, in which the Master bus moves to another index.
    let mut changed = graph();
    changed.nodes.insert(
        0,
        node(track(3), NodeKind::Track, ChannelLayout::Stereo, 1.0),
    );
    changed
        .connections
        .push(link(input(B), track(3), TapPoint::PostFader, 0.5));
    let swaps = swapped.engine.metrics().graph.swaps;
    swapped.apply(&sources(), &changed);
    for (all, more) in [
        (&mut a, record(&mut steady, &keys, 200)),
        (&mut b, record(&mut swapped, &keys, 200)),
    ] {
        for c in 0..2 {
            all[0][c].extend(&more[0][c]);
        }
    }
    let after = swapped.engine.metrics().graph.swaps;
    assert_eq!(after, swaps + 1);
    for c in 0..2 {
        assert!(a[0][c]
            .iter()
            .zip(&b[0][c])
            .all(|(x, y)| x.to_bits() == y.to_bits()));
    }
    println!(
        "reverb on the Master bus: {} samples per channel bit-identical with and without a graph \
         swap after block 30 (swaps {swaps} -> {after})",
        a[0][0].len()
    );
}

#[test]
fn bypass_and_latency_through_the_engine() {
    let chain = ChainSpec::of(&[
        EffectConfig::Limiter {
            lookahead_ms: 5.0,
            params: LimiterParams {
                ceiling_db: -12.0,
                ..LimiterParams::default()
            },
        },
        EffectConfig::Denoise(DenoiseParams::default()),
    ]);
    let keys = [bus(10)];
    let mut plain = rig_with(&[]);
    let mut chained = rig_with(&[(bus(10), chain)]);
    let latency = chained.engine.effect_chain_latency(bus(10)).unwrap();
    assert_eq!(latency, 240 + 512);
    let chain_latency = chained.driver.effect_chain(bus(10)).unwrap().latency();
    assert_eq!(chain_latency, latency);

    // Edits that do not fit are refused.
    assert!(chained
        .engine
        .edit_effect_chain(
            bus(10),
            ChainEdit::Params {
                slot: 0,
                params: EffectParams::Reverb(ReverbParams::default()),
            },
        )
        .is_err());
    assert!(chained
        .engine
        .edit_effect_chain(
            bus(10),
            ChainEdit::Bypass {
                slot: 2,
                bypass: true
            }
        )
        .is_err());
    assert!(chained
        .engine
        .edit_effect_chain(
            bus(11),
            ChainEdit::Bypass {
                slot: 0,
                bypass: true
            }
        )
        .is_err());

    // Run, then bypass both: after the 20 ms fade (two blocks), the bus
    // is its plain self one latency late, bit for bit.
    let _ = record(&mut plain, &keys, 20);
    let limited = record(&mut chained, &keys, 20);
    let limited_peak = limited[0][0][2400..]
        .iter()
        .fold(0.0_f32, |a, &x| a.max(x.abs()));
    for slot in 0..2 {
        chained
            .engine
            .edit_effect_chain(bus(10), ChainEdit::Bypass { slot, bypass: true })
            .unwrap();
    }
    let reference = record(&mut plain, &keys, 60);
    let output = record(&mut chained, &keys, 60);
    // Blocks 0 and 1 fade. What the limiter's slot gave during its fade
    // is still in the suppressor's 512-sample dry line for 512 more
    // samples; from then on the output is exact. The reference of those
    // samples is `latency` earlier.
    let start = 2 * 480 + 512;
    for c in 0..2 {
        assert!(output[0][c][start..]
            .iter()
            .zip(&reference[0][c][start - latency..])
            .all(|(a, b)| a.to_bits() == b.to_bits()));
    }
    let plain_peak = reference[0][0].iter().fold(0.0_f32, |a, &x| a.max(x.abs()));
    println!(
        "Master bus, limiter (-12 dB) and suppressor: latency {latency} samples; peak {limited_peak:.4} \
         limited, {plain_peak:.4} plain; bypassed, bit-exact {latency} samples late from 20 ms \
         plus 512 samples on"
    );
    assert!(f64::from(limited_peak) <= 10.0_f64.powf(-12.0 / 20.0) + 1e-6);
}

#[test]
fn a_chain_follows_its_node_to_a_new_layout() {
    let mut rig = rig_with(&[(track(1), delay_10ms()), (track(7), delay_10ms())]);
    let channels = |rig: &Rig, key| {
        rig.driver
            .effect_chain(key)
            .and_then(openrecord_audio::effects::chain::EffectChain::process_spec)
            .map(|spec| spec.channels)
    };
    assert_eq!(channels(&rig, track(1)), Some(2));
    // Track 7 is not in the graph yet: its chain waits, stereo.
    assert_eq!(channels(&rig, track(7)), Some(2));
    let mut wide = graph();
    wide.nodes
        .iter_mut()
        .find(|n| n.key == track(1))
        .unwrap()
        .layout = ChannelLayout::FivePointOne;
    wide.nodes
        .push(node(track(7), NodeKind::Track, ChannelLayout::Mono, 1.0));
    wide.connections
        .push(link(input(B), track(7), TapPoint::PostFader, 1.0));
    rig.apply(&sources(), &wide);
    rig.run(2);
    assert_eq!(channels(&rig, track(1)), Some(6));
    assert_eq!(channels(&rig, track(7)), Some(1));
    let output = rig.output(track(1));
    assert_eq!(output.len(), 6);
    // Removing the chain leaves the node running without it.
    assert_eq!(rig.engine.set_effect_chain(track(7), None).unwrap(), 0);
    rig.run(1);
    assert!(rig.driver.effect_chain(track(7)).is_none());
    assert_eq!(rig.engine.effect_chain_latency(track(7)), None);
}

#[test]
fn a_chain_whose_node_comes_back_starts_from_silence() {
    // A 100 ms delay with long feedback, only the echoes: the first
    // 100 ms after a reset are silent.
    let echoes = ChainSpec::of(&[EffectConfig::Delay {
        max_time_ms: 200.0,
        params: DelayParams {
            time_ms: 100.0,
            feedback: 0.9,
            mix: 1.0,
        },
    }]);
    let mut rig = rig_with(&[(track(2), echoes)]);
    let before = record(&mut rig, &[track(2)], 50);
    let held = before[0][0][before[0][0].len() - 480..]
        .iter()
        .fold(0.0_f32, |a, &x| a.max(x.abs()));
    assert!(held > 0.1);
    // Track 2 leaves the graph, then comes back.
    let mut without = graph();
    without.nodes.retain(|n| n.key != track(2));
    without.connections.retain(|c| c.to != track(2));
    rig.apply(&sources(), &without);
    rig.run(10);
    rig.apply(&sources(), &graph());
    let after = record(&mut rig, &[track(2)], 12);
    let first_100ms = after[0][0][..4800]
        .iter()
        .chain(&after[0][1][..4800])
        .fold(0.0_f32, |a, &x| a.max(x.abs()));
    let later = after[0][0][4800..]
        .iter()
        .fold(0.0_f32, |a, &x| a.max(x.abs()));
    println!(
        "track 2 with 100 ms echoes: peak {held:.3} before it left; back in the graph, peak \
         {first_100ms:.3} over the first 100 ms (reset), {later:.3} after"
    );
    assert_eq!(first_100ms.to_bits(), 0);
    assert!(later > 0.1);
}

fn largest_step(signal: &[f32]) -> f32 {
    signal
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max)
}

#[test]
fn a_first_chain_fades_in_and_a_removed_one_fades_out() {
    let keys = [bus(10)];
    let mut plain = rig_with(&[]);
    let mut chained = rig_with(&[]);
    let mut reference = record(&mut plain, &keys, 10);
    let mut output = record(&mut chained, &keys, 10);
    let start = output[0][0].len();

    // A 10 ms delay set on the Master bus, which had no chain: it fades
    // in over the dry signal during two blocks, then the bus is the plain
    // one 480 samples late, bit for bit.
    chained
        .engine
        .set_effect_chain(bus(10), Some(delay_10ms()))
        .unwrap();
    for (all, more) in [
        (&mut reference, record(&mut plain, &keys, 10)),
        (&mut output, record(&mut chained, &keys, 10)),
    ] {
        for c in 0..2 {
            all[0][c].extend(&more[0][c]);
        }
    }
    let removed = output[0][0].len();
    for c in 0..2 {
        assert!(output[0][c][start + 960..]
            .iter()
            .zip(&reference[0][c][start + 480..])
            .all(|(a, b)| a.to_bits() == b.to_bits()));
    }

    // Removed: it fades out to the dry signal during two blocks, then the
    // bus is the plain one again, bit for bit. The driver no longer
    // reports the chain once it is removed, while it fades out.
    assert_eq!(chained.engine.set_effect_chain(bus(10), None).unwrap(), 0);
    for (all, more) in [
        (&mut reference, record(&mut plain, &keys, 1)),
        (&mut output, record(&mut chained, &keys, 1)),
    ] {
        for c in 0..2 {
            all[0][c].extend(&more[0][c]);
        }
    }
    assert!(chained.driver.effect_chain(bus(10)).is_none());
    for (all, more) in [
        (&mut reference, record(&mut plain, &keys, 9)),
        (&mut output, record(&mut chained, &keys, 9)),
    ] {
        for c in 0..2 {
            all[0][c].extend(&more[0][c]);
        }
    }
    for c in 0..2 {
        assert_eq!(
            output[0][c][removed + 960..]
                .iter()
                .map(|x| x.to_bits())
                .collect::<Vec<_>>(),
            reference[0][c][removed + 960..]
                .iter()
                .map(|x| x.to_bits())
                .collect::<Vec<_>>()
        );
    }

    // Both fades are linear over 960 samples between the dry signal and
    // the delay's output: silence for its first 480 samples (its latency
    // is 0, so nothing holds the fade), then the signal 480 samples late.
    let mut worst = 0.0_f32;
    for c in 0..2 {
        let signal = &reference[0][c];
        for step in 0..960_u16 {
            let k = usize::from(step);
            let share = f32::from(step) / 960.0;
            let wet = if k < 480 {
                0.0
            } else {
                signal[start + k - 480]
            };
            let expected = signal[start + k] * (1.0 - share) + wet * share;
            worst = worst.max((output[0][c][start + k] - expected).abs());
            let wet = signal[removed + k - 480];
            let expected = wet * (1.0 - share) + signal[removed + k] * share;
            worst = worst.max((output[0][c][removed + k] - expected).abs());
        }
    }
    // Fading out of a running delay, nothing starts mid-wave: no click.
    let tone = largest_step(&reference[0][0]);
    let fade_out = largest_step(&output[0][0][removed - 1..removed + 960]);
    println!(
        "Master bus, 10 ms delay set then removed: both fades within {worst:.2e} of a linear \
         blend; largest step fading out {fade_out:.5} (the tone {tone:.5}); bit-exact before and \
         after"
    );
    assert!(worst < 1e-6, "{worst}");
    assert!(fade_out <= 1.5 * tone, "{fade_out} against {tone}");
    let mixer = chained.engine.metrics().mixer;
    assert_eq!(mixer.garbage_leaked, 0);
}
