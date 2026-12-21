//! Every output gets exactly its own mix (TASK.md 6.1g, 6.1i, 6.1j;
//! ADR-0136), through the offline engine.
//!
//! One routing document feeds every kind of output at once: monitoring
//! (a Monitor bus), six recorded tracks, the streaming mix, a VOD track
//! without the game, a destination that follows an Aux bus and a
//! destination with a mix of its own. Each output is read from the tap
//! the application names for it ([`output_taps`]), as an encoder reads
//! it, and checked three ways:
//!
//! - against the plan reduced to what that output hears (the nodes
//!   upstream of its mix and nothing else) rendered by a second engine
//!   over the same simulated devices: bit for bit, every block, so no
//!   other output's mix reaches it;
//! - against the offline `f64` reference renderer of the whole plan
//!   (`support::reference_render`), which shares no code with the engine;
//! - a bus's gain, mute and effect chain change that bus and what it
//!   feeds, and leave every other output bit for bit as it was.

mod support;

use std::collections::BTreeSet;

use openrecord_application::ports::audio_engine::{
    AudioEnginePort, AudioTapStream, GraphPlan, MixPlan, NodeKey, TapConfig, TapId,
};
use openrecord_application::services::audio_plan::build_plan;
use openrecord_application::services::audio_plan::outputs::output_taps;
use openrecord_domain::audio_routing::{
    default_document, validate, BusId, BusKind, ChannelLayout, CustomMixEntry, DelaySettings,
    DestinationMix, DeviceRef, Effect, EffectChain, InputKind, MixRef, NodeRef, Output,
    RoutingDocument, TapPoint,
};
use openrecord_domain::ids::DestinationId;
use support::reference_render::{blocks, max_difference, Reference};
use support::rig::Rig;

/// Desktop audio on "a", the game on "b", a microphone on "c".
const TONES: [support::rig::Tone; 3] = [("a", 1000.0, 0.5), ("b", 440.0, 0.25), ("c", 660.0, 0.4)];

/// Blocks compared after the warm-up.
const BLOCKS: usize = 100;

const FOLLOW: DestinationId = DestinationId::from_raw(1);
const CUSTOM: DestinationId = DestinationId::from_raw(2);

fn loopback(endpoint: &str) -> InputKind {
    InputKind::Loopback(DeviceRef {
        endpoint_id: endpoint.into(),
        name_hint: None,
        stable_id: None,
    })
}

fn connect(document: &mut RoutingDocument, from: NodeRef, to: NodeRef, tap: TapPoint, gain: f32) {
    let command = document.connect_command(from, to, tap);
    command.apply(document).unwrap();
    document.connections.last_mut().unwrap().gain = gain;
}

fn add_bus(document: &mut RoutingDocument, name: &str, kind: BusKind) -> BusId {
    let command = document.add_bus_command(name, kind, ChannelLayout::Stereo);
    command.apply(document).unwrap();
    document.buses.last().unwrap().id
}

/// The routing of the tests:
///
/// - Desktop (fader 0.8) into the Master bus, which feeds track 1 (fader
///   0.9), is streamed and is what destinations without a mix of their
///   own get;
/// - the game (fader 0.6) into track 2, the microphone (fader 0.3) into
///   track 3 before its fader, the game before its fader at 0.5 into
///   track 5, desktop and game before their faders into track 6;
/// - track 4, the VOD track: desktop and microphone, no game;
/// - an Aux bus (fader 0.7): the game at 0.25 and the microphone before
///   its fader; destination 1 follows it;
/// - destination 2's own mix: the microphone at 0.5, desktop before its
///   fader at 0.9, and the game muted;
/// - a Monitor bus (fader 0.5) hearing the Master bus and the
///   microphone.
fn document() -> RoutingDocument {
    let mut document = default_document();
    for (name, endpoint) in [("Game", "b"), ("Mic", "c")] {
        let command = document.add_input_command(name, loopback(endpoint));
        command.apply(&mut document).unwrap();
    }
    document.inputs[0].strip.gain = 0.8;
    document.inputs[1].strip.gain = 0.6;
    document.inputs[2].strip.gain = 0.3;
    let (desktop, game, mic) = (
        NodeRef::Input(document.inputs[0].id),
        NodeRef::Input(document.inputs[1].id),
        NodeRef::Input(document.inputs[2].id),
    );
    let master = NodeRef::Bus(document.master().unwrap().id);
    let track = |i: usize| NodeRef::Track(document.tracks[i].id);
    let (track2, track3, track4, track5, track6) =
        (track(1), track(2), track(3), track(4), track(5));
    document.tracks[0].strip.gain = 0.9;
    connect(&mut document, game, track2, TapPoint::PostFader, 1.0);
    connect(&mut document, mic, track3, TapPoint::PreFader, 1.0);
    connect(&mut document, desktop, track4, TapPoint::PostFader, 1.0);
    connect(&mut document, mic, track4, TapPoint::PostFader, 1.0);
    connect(&mut document, game, track5, TapPoint::PreFader, 0.5);
    connect(&mut document, desktop, track6, TapPoint::PreFader, 1.0);
    connect(&mut document, game, track6, TapPoint::PreFader, 1.0);

    let aux = add_bus(&mut document, "Stream mix", BusKind::Aux);
    document.buses.last_mut().unwrap().strip.gain = 0.7;
    connect(
        &mut document,
        game,
        NodeRef::Bus(aux),
        TapPoint::PostFader,
        0.25,
    );
    connect(
        &mut document,
        mic,
        NodeRef::Bus(aux),
        TapPoint::PreFader,
        1.0,
    );

    let monitor = add_bus(&mut document, "Monitor", BusKind::Monitor);
    document.buses.last_mut().unwrap().strip.gain = 0.5;
    connect(
        &mut document,
        master,
        NodeRef::Bus(monitor),
        TapPoint::PostFader,
        1.0,
    );
    connect(
        &mut document,
        mic,
        NodeRef::Bus(monitor),
        TapPoint::PostFader,
        1.0,
    );

    let routes = &mut document.routes;
    routes.monitoring.bus = Some(monitor);
    routes.vod = Some(document.tracks[3].id);
    routes.destination_mixes = vec![
        (FOLLOW, DestinationMix::Follow(MixRef::Bus(aux))),
        (
            CUSTOM,
            DestinationMix::Custom(vec![
                CustomMixEntry {
                    input: document.inputs[2].id,
                    gain: 0.5,
                    muted: false,
                    tap: TapPoint::PostFader,
                },
                CustomMixEntry {
                    input: document.inputs[0].id,
                    gain: 0.9,
                    muted: false,
                    tap: TapPoint::PreFader,
                },
                CustomMixEntry {
                    input: document.inputs[1].id,
                    gain: 1.0,
                    muted: true,
                    tap: TapPoint::PostFader,
                },
            ]),
        ),
    ];
    document
}

fn aux_of(document: &RoutingDocument) -> BusId {
    document
        .buses
        .iter()
        .find(|b| b.kind == BusKind::Aux)
        .unwrap()
        .id
}

fn monitor_of(document: &RoutingDocument) -> BusId {
    document.routes.monitoring.bus.unwrap()
}

fn plan(document: &RoutingDocument) -> MixPlan {
    build_plan(&validate(document).unwrap())
}

/// Every output of `document` and its tap; destination 1's own node is
/// added, which must carry the bus it follows.
fn outputs(document: &RoutingDocument) -> Vec<(String, TapId)> {
    let mut outputs: Vec<(String, TapId)> = output_taps(&validate(document).unwrap())
        .into_iter()
        .map(|(output, tap)| (output.to_string(), tap))
        .collect();
    outputs.push(("destination 1's node".into(), TapId::Destination(FOLLOW)));
    outputs
}

fn tap_node(tap: TapId) -> NodeKey {
    match tap {
        TapId::Bus(id) => NodeKey::Bus(id),
        TapId::Track(id) => NodeKey::Track(id),
        TapId::Destination(id) => NodeKey::Destination(id),
        other => unreachable!("the routing names no {other} tap"),
    }
}

/// `plan` with only `key` and the nodes that feed it, directly or not.
fn reduced(plan: &MixPlan, key: NodeKey) -> MixPlan {
    let graph = plan.graph.as_ref().unwrap();
    let mut kept = BTreeSet::from([key]);
    let mut stack = vec![key];
    while let Some(node) = stack.pop() {
        for c in graph.connections.iter().filter(|c| c.to == node) {
            if kept.insert(c.from) {
                stack.push(c.from);
            }
        }
    }
    MixPlan {
        sources: plan
            .sources
            .iter()
            .filter(|s| kept.contains(&NodeKey::Input(s.key)))
            .cloned()
            .collect(),
        graph: Some(GraphPlan {
            nodes: graph
                .nodes
                .iter()
                .filter(|n| kept.contains(&n.key))
                .cloned()
                .collect(),
            connections: graph
                .connections
                .iter()
                .filter(|c| kept.contains(&c.to))
                .cloned()
                .collect(),
        }),
        effects: plan.effects.as_ref().map(|chains| {
            chains
                .iter()
                .filter(|c| kept.contains(&c.key))
                .cloned()
                .collect()
        }),
    }
}

fn start(plan: MixPlan) -> Rig {
    let rig = Rig::new(&TONES);
    rig.engine.apply(plan).unwrap();
    rig
}

fn open(rig: &Rig, tap: TapId) -> AudioTapStream {
    // Room for every block of a test, read at its end.
    let config = TapConfig {
        queue_blocks: 2 * BLOCKS,
    };
    rig.engine.open_tap(tap, config).unwrap()
}

/// What a tap delivered so far: each frame's pts and samples.
fn drain(tap: &AudioTapStream) -> Vec<(i64, Vec<f32>)> {
    tap.frames
        .try_iter()
        .map(|f| {
            let samples = f
                .frame
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b))
                .collect();
            (f.frame.pts.ticks, samples)
        })
        .collect()
}

/// Interleaved samples of a tap's frames, one signal per channel.
fn channels(frames: &[(i64, Vec<f32>)], count: usize) -> Vec<Vec<f32>> {
    let mut out = vec![Vec::new(); count];
    for (_, samples) in frames {
        for (i, s) in samples.iter().enumerate() {
            out[i % count].push(*s);
        }
    }
    out
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |m, s| m.max(s.abs()))
}

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|s| s.to_bits()).collect()
}

#[test]
fn each_output_hears_exactly_its_own_mix() {
    let document = document();
    let plan = plan(&document);
    let outputs = outputs(&document);
    assert_eq!(outputs.len(), 1 + 6 + 1 + 1 + 2 + 1);

    let mut full = start(plan.clone());
    full.warm_up();
    let full_taps: Vec<AudioTapStream> = outputs.iter().map(|(_, tap)| open(&full, *tap)).collect();
    let mut alone: Vec<(Rig, AudioTapStream)> = outputs
        .iter()
        .map(|(_, tap)| {
            let mut rig = start(reduced(&plan, tap_node(*tap)));
            rig.warm_up();
            let stream = open(&rig, *tap);
            (rig, stream)
        })
        .collect();

    // The whole plan, rendered by the reference from here on.
    let graph = plan.graph.clone().unwrap();
    let mut reference = Reference::new(&graph);
    let mut worst = 0.0_f64;
    for _ in 0..BLOCKS {
        full.step();
        for (rig, _) in &mut alone {
            rig.step();
        }
        let expected = reference.render(&blocks(&full.source_blocks(&plan.sources)));
        for (_, tap) in &outputs {
            let key = tap_node(*tap);
            worst = worst.max(max_difference(&full.output(key), &expected[&key]));
        }
    }
    assert!(worst <= 1e-6, "the engine is {worst:e} off the reference");

    let mut heard = Vec::new();
    for (((name, tap), full_tap), (_, alone_tap)) in outputs.iter().zip(&full_taps).zip(&alone) {
        let (mixed, own) = (drain(full_tap), drain(alone_tap));
        assert!(mixed.len() >= BLOCKS, "{name}: {} frames", mixed.len());
        assert_eq!(mixed.len(), own.len(), "{name}");
        for ((pts, samples), (own_pts, own_samples)) in mixed.iter().zip(&own) {
            assert_eq!(pts, own_pts, "{name}");
            assert_eq!(
                bits(samples),
                bits(own_samples),
                "{name} ({tap}) at {pts}: not bit-identical to its mix alone"
            );
        }
        let signal = channels(&mixed, full_tap.layout.channel_count().into());
        let level = peak(&signal[0]);
        assert!(level > 0.01, "{name} is silent");
        println!(
            "{name} ({tap}): {} frames bit-exact, peak {level:.4}",
            mixed.len()
        );
        heard.push((name.clone(), *tap, signal));
    }
    println!(
        "{} outputs; largest difference from the f64 reference {worst:e}",
        outputs.len()
    );

    // Outputs that read different mixes carry different sound; the
    // destination that follows the Aux bus carries it bit for bit.
    let aux = TapId::Bus(aux_of(&document));
    let mix = |tap: TapId| {
        if tap == TapId::Destination(FOLLOW) {
            aux
        } else {
            tap
        }
    };
    for (i, (a, tap_a, signal_a)) in heard.iter().enumerate() {
        for (b, tap_b, signal_b) in &heard[i + 1..] {
            let same = mix(*tap_a) == mix(*tap_b);
            assert_eq!(signal_a == signal_b, same, "{a} and {b}");
        }
    }
}

/// Record every output tap of `document` over [`BLOCKS`] blocks.
fn record(document: &RoutingDocument) -> Vec<(String, TapId, Vec<Vec<f32>>)> {
    let outputs = outputs(document);
    let mut rig = start(plan(document));
    let taps: Vec<AudioTapStream> = outputs.iter().map(|(_, tap)| open(&rig, *tap)).collect();
    rig.warm_up();
    for tap in &taps {
        drain(tap);
    }
    rig.run(BLOCKS);
    outputs
        .into_iter()
        .zip(&taps)
        .map(|((name, tap), stream)| {
            let count = stream.layout.channel_count().into();
            (name, tap, channels(&drain(stream), count))
        })
        .collect()
}

/// Check that `changed` differs from `plain` exactly on the outputs that
/// read `bus` (the bus's own tap and destination 1 when it is the Aux
/// bus), with `check` on each of those, and nowhere else, bit for bit.
fn only_the_bus_changes(
    plain: &[(String, TapId, Vec<Vec<f32>>)],
    changed: &[(String, TapId, Vec<Vec<f32>>)],
    fed: &[TapId],
    check: impl Fn(&[f32], &[f32]),
) -> usize {
    let mut checked = 0;
    for ((name, tap, before), (_, _, after)) in plain.iter().zip(changed) {
        if fed.contains(tap) {
            for (b, a) in before.iter().zip(after) {
                check(b, a);
            }
            checked += 1;
        } else {
            for (b, a) in before.iter().zip(after) {
                assert_eq!(bits(b), bits(a), "{name} changed");
            }
        }
    }
    checked
}

#[test]
fn a_bus_gain_mute_and_effects_change_only_what_the_bus_feeds() {
    let plain_document = document();
    let aux = aux_of(&plain_document);
    let fed = [TapId::Bus(aux), TapId::Destination(FOLLOW)];
    let plain = record(&plain_document);

    // Gain: the bus and the destination that follows it, scaled from 0.7
    // to 0.35, to the f32 rounding of the fader.
    let mut halved = plain_document.clone();
    halved
        .buses
        .iter_mut()
        .find(|b| b.id == aux)
        .unwrap()
        .strip
        .gain = 0.35;
    let checked = only_the_bus_changes(&plain, &record(&halved), &fed, |before, after| {
        for (b, a) in before.iter().zip(after) {
            assert!((a - b * 0.5).abs() <= 1e-7, "{a} is not half of {b}");
        }
        assert!(peak(after) > 0.01);
    });
    assert_eq!(checked, 2);

    // Mute: silence, sample for sample.
    let mut muted = plain_document.clone();
    muted
        .buses
        .iter_mut()
        .find(|b| b.id == aux)
        .unwrap()
        .strip
        .muted = true;
    let checked = only_the_bus_changes(&plain, &record(&muted), &fed, |before, after| {
        assert!(peak(before) > 0.01);
        assert!(after.iter().all(|s| s.to_bits() == 0));
    });
    assert_eq!(checked, 2);

    // An effect chain: a 10 ms delay, fully wet, makes the bus and the
    // destination that follows it the plain signal 480 samples late, bit
    // for bit.
    let mut delayed = plain_document.clone();
    delayed.effects.insert(
        NodeRef::Bus(aux),
        EffectChain::of(&[Effect::Delay(DelaySettings {
            max_time_ms: 100.0,
            time_ms: 10.0,
            feedback: 0.0,
            mix: 1.0,
        })]),
    );
    validate(&delayed).unwrap();
    let checked = only_the_bus_changes(&plain, &record(&delayed), &fed, |before, after| {
        assert_eq!(before.len(), after.len());
        assert_eq!(bits(&after[480..]), bits(&before[..before.len() - 480]));
    });
    assert_eq!(checked, 2);
    println!(
        "Aux bus at half gain, muted and delayed 10 ms: its two outputs change as set, the other \
         {} outputs bit-identical over {BLOCKS} blocks",
        plain.len() - 2
    );
}

#[test]
fn monitoring_changes_never_reach_recording_streaming_vod_or_destinations() {
    let plain_document = document();
    let monitor = monitor_of(&plain_document);
    let fed = [TapId::Bus(monitor)];
    let plain = record(&plain_document);
    let level = |document: &RoutingDocument| {
        let position = plain
            .iter()
            .position(|(_, tap, _)| *tap == TapId::Bus(monitor))
            .unwrap();
        peak(&record(document)[position].2[0])
    };

    let mut quieter = plain_document.clone();
    let bus = quieter.buses.iter_mut().find(|b| b.id == monitor).unwrap();
    bus.strip.gain = 0.25;
    bus.strip.muted = false;
    quieter.effects.insert(
        NodeRef::Bus(monitor),
        EffectChain::of(&[Effect::Delay(DelaySettings {
            max_time_ms: 100.0,
            time_ms: 5.0,
            feedback: 0.3,
            mix: 0.5,
        })]),
    );
    validate(&quieter).unwrap();
    let checked = only_the_bus_changes(&plain, &record(&quieter), &fed, |before, after| {
        assert_ne!(bits(before), bits(after));
    });
    assert_eq!(checked, 1);
    assert!(level(&quieter) < level(&plain_document));

    let mut muted = plain_document;
    muted
        .buses
        .iter_mut()
        .find(|b| b.id == monitor)
        .unwrap()
        .strip
        .muted = true;
    let checked = only_the_bus_changes(&plain, &record(&muted), &fed, |_, after| {
        assert!(after.iter().all(|s| s.to_bits() == 0));
    });
    assert_eq!(checked, 1);
    let others: Vec<&str> = plain
        .iter()
        .filter(|(_, tap, _)| *tap != TapId::Bus(monitor))
        .map(|(name, _, _)| name.as_str())
        .collect();
    assert!(others.contains(&Output::Vod.to_string().as_str()));
    assert!(others.contains(&Output::Streaming.to_string().as_str()));
    println!(
        "monitor fader, delay and mute: {} other outputs bit-identical",
        others.len()
    );
}
