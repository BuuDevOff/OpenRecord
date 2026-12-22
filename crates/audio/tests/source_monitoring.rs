//! Per-source monitoring (ADR-0154) through the offline engine over
//! simulated devices: no real device is opened.
//!
//! One routing feeds every kind of output: six recorded tracks, the
//! streaming mix (Master), a VOD track, a destination following an Aux
//! bus and a destination with a custom mix, plus a monitoring bus that
//! nothing feeds. The microphone reaches all of them, before and after
//! its fader. Each output is read from the tap the application names for
//! it, as an encoder reads it.
//!
//! - *Monitor and output* changes the monitoring bus only: every other
//!   output is bit-identical to the routing with monitoring off.
//! - *Monitor only* leaves every other output bit-identical to the
//!   routing with the microphone removed altogether: monitored audio
//!   reaches no recording and no stream.
//! - Desktop audio monitored on the device it records is muted on the
//!   monitoring bus by the feedback guard (ADR-0113) and stays in its
//!   tracks.

mod support;

use openrecord_application::ports::audio::{AudioEndpointId, AudioFlow, EndpointSelector};
use openrecord_application::ports::audio_engine::{
    AudioEnginePort, AudioTapStream, MixPlan, TapConfig, TapId,
};
use openrecord_application::services::audio_plan::build_plan;
use openrecord_application::services::audio_plan::monitoring::{
    guard_monitoring, resolve_monitor_output, FeedbackReason,
};
use openrecord_application::services::audio_plan::outputs::output_taps;
use openrecord_domain::audio_routing::{
    default_document, validate, BusId, BusKind, ChannelLayout, CustomMixEntry, DestinationMix,
    DeviceRef, InputId, InputKind, MixRef, MonitorMode, NodeRef, Output, RoutingCommand,
    RoutingDocument, TapPoint,
};
use openrecord_domain::ids::DestinationId;
use support::rig::Rig;

/// Desktop audio on "a" (the default render device), the game on "b",
/// the microphone on "c".
const TONES: [support::rig::Tone; 3] = [("a", 1000.0, 0.5), ("b", 440.0, 0.25), ("c", 660.0, 0.4)];

/// Blocks compared after the warm-up.
const BLOCKS: usize = 100;

const FOLLOW: DestinationId = DestinationId::from_raw(1);
const CUSTOM: DestinationId = DestinationId::from_raw(2);

/// The microphone's fader.
const MIC_FADER: f32 = 0.3;

fn device(endpoint: &str) -> DeviceRef {
    DeviceRef {
        endpoint_id: endpoint.into(),
        name_hint: None,
        stable_id: None,
    }
}

fn connect(document: &mut RoutingDocument, from: NodeRef, to: NodeRef, tap: TapPoint) {
    let command = document.connect_command(from, to, tap);
    command.apply(document).unwrap();
}

fn add_bus(document: &mut RoutingDocument, name: &str, kind: BusKind) -> BusId {
    let command = document.add_bus_command(name, kind, ChannelLayout::Stereo);
    command.apply(document).unwrap();
    document.buses.last().unwrap().id
}

/// The routing of the tests:
///
/// - Desktop into Master, which feeds track 1 and is streamed;
/// - the game into track 2 and the Aux bus;
/// - the microphone (fader 0.3) into Master, into track 3 before its
///   fader, into track 4 (the VOD track) with desktop, into the Aux bus
///   before its fader, and in destination 2's custom mix before its
///   fader with desktop;
/// - destination 1 follows the Aux bus;
/// - a monitoring bus that nothing feeds, the monitoring route; the
///   monitor plays on the game's device "b".
fn document() -> RoutingDocument {
    let mut document = default_document();
    for (name, endpoint) in [("Game", "b"), ("Mic", "c")] {
        let command = document.add_input_command(name, InputKind::Loopback(device(endpoint)));
        command.apply(&mut document).unwrap();
    }
    document.inputs[2].strip.gain = MIC_FADER;
    let (desktop, game, mic) = (
        NodeRef::Input(document.inputs[0].id),
        NodeRef::Input(document.inputs[1].id),
        NodeRef::Input(document.inputs[2].id),
    );
    let master = NodeRef::Bus(document.master().unwrap().id);
    let track = |i: usize| NodeRef::Track(document.tracks[i].id);
    let (track2, track3, track4) = (track(1), track(2), track(3));
    connect(&mut document, game, track2, TapPoint::PostFader);
    connect(&mut document, mic, master, TapPoint::PostFader);
    connect(&mut document, mic, track3, TapPoint::PreFader);
    connect(&mut document, desktop, track4, TapPoint::PostFader);
    connect(&mut document, mic, track4, TapPoint::PostFader);
    let aux = add_bus(&mut document, "Stream mix", BusKind::Aux);
    connect(&mut document, game, NodeRef::Bus(aux), TapPoint::PostFader);
    connect(&mut document, mic, NodeRef::Bus(aux), TapPoint::PreFader);
    let monitor = add_bus(&mut document, "Monitor", BusKind::Monitor);

    let routes = &mut document.routes;
    routes.monitoring.bus = Some(monitor);
    routes.monitoring.device = Some(device("b"));
    routes.vod = Some(document.tracks[3].id);
    routes.destination_mixes = vec![
        (FOLLOW, DestinationMix::Follow(MixRef::Bus(aux))),
        (
            CUSTOM,
            DestinationMix::Custom(vec![
                CustomMixEntry {
                    input: document.inputs[2].id,
                    gain: 1.0,
                    muted: false,
                    tap: TapPoint::PreFader,
                },
                CustomMixEntry {
                    input: document.inputs[0].id,
                    gain: 0.5,
                    muted: false,
                    tap: TapPoint::PostFader,
                },
            ]),
        ),
    ];
    validate(&document).unwrap();
    document
}

fn mic_of(document: &RoutingDocument) -> InputId {
    document.inputs[2].id
}

fn with_mode(document: &RoutingDocument, input: InputId, mode: MonitorMode) -> RoutingDocument {
    let mut document = document.clone();
    let command = document
        .monitor_command(input, mode)
        .unwrap()
        .expect("a new mode");
    command.apply(&mut document).unwrap();
    document
}

fn plan(document: &RoutingDocument) -> MixPlan {
    build_plan(&validate(document).unwrap())
}

/// Every output of `document` and its tap.
fn outputs(document: &RoutingDocument) -> Vec<(Output, TapId)> {
    output_taps(&validate(document).unwrap())
}

fn open(rig: &Rig, tap: TapId) -> AudioTapStream {
    let config = TapConfig {
        queue_blocks: 2 * BLOCKS,
    };
    rig.engine.open_tap(tap, config).unwrap()
}

/// What a tap delivered so far, as interleaved samples.
fn drain(tap: &AudioTapStream) -> Vec<f32> {
    tap.frames
        .try_iter()
        .flat_map(|f| {
            f.frame
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Run `plan` and record every tap of `taps` over [`BLOCKS`] blocks.
fn record(plan: MixPlan, taps: &[(Output, TapId)]) -> Vec<(String, Vec<f32>)> {
    let mut rig = Rig::new(&TONES);
    rig.engine.apply(plan).unwrap();
    let streams: Vec<AudioTapStream> = taps.iter().map(|(_, tap)| open(&rig, *tap)).collect();
    rig.warm_up();
    for stream in &streams {
        drain(stream);
    }
    rig.run(BLOCKS);
    taps.iter()
        .zip(&streams)
        .map(|((output, _), stream)| (output.to_string(), drain(stream)))
        .collect()
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |m, s| m.max(s.abs()))
}

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|s| s.to_bits()).collect()
}

/// The outputs that leave the program: everything but monitoring.
fn program_outputs(document: &RoutingDocument) -> Vec<(Output, TapId)> {
    outputs(document)
        .into_iter()
        .filter(|(output, _)| *output != Output::Monitor)
        .collect()
}

fn assert_bit_identical(expected: &[(String, Vec<f32>)], actual: &[(String, Vec<f32>)]) {
    assert_eq!(expected.len(), actual.len());
    for ((name, want), (_, got)) in expected.iter().zip(actual) {
        assert!(want.len() >= BLOCKS * 960, "{name}: {} samples", want.len());
        assert_eq!(bits(want), bits(got), "{name} changed");
    }
}

/// The monitoring tap of `document`.
fn monitor_tap(document: &RoutingDocument) -> Vec<(Output, TapId)> {
    let bus = document.routes.monitoring.bus.unwrap();
    vec![(Output::Monitor, TapId::Bus(bus))]
}

#[test]
fn monitor_and_output_changes_only_the_monitoring_bus() {
    let off = document();
    let both = with_mode(&off, mic_of(&off), MonitorMode::MonitorAndOutput);
    let taps = program_outputs(&off);
    assert_eq!(taps.len(), 6 + 1 + 1 + 2);
    assert_eq!(program_outputs(&both), taps);

    let plain = record(plan(&off), &taps);
    // Tracks 5 and 6 are empty; every other output carries sound.
    let sounding = plain.iter().filter(|(_, s)| peak(s) > 0.01).count();
    assert_eq!(sounding, taps.len() - 2);
    assert_bit_identical(&plain, &record(plan(&both), &taps));

    // The monitor is silent with monitoring off and carries the
    // microphone after its fader with it on.
    let silent = record(plan(&off), &monitor_tap(&off));
    assert!(silent[0].1.iter().all(|s| s.to_bits() == 0));
    let heard = record(plan(&both), &monitor_tap(&both));
    let level = peak(&heard[0].1);
    let expected = 0.4 * MIC_FADER;
    assert!(
        (level - expected).abs() < 1e-3,
        "monitor peak {level}, expected {expected}"
    );
    println!(
        "monitor and output: {} program outputs bit-identical over {BLOCKS} blocks, monitor \
         peak {level:.4}",
        taps.len()
    );
}

#[test]
fn monitor_only_reaches_no_recording_and_no_stream() {
    let off = document();
    let mic = mic_of(&off);
    let only = with_mode(&off, mic, MonitorMode::MonitorOnly);
    let mut removed = off.clone();
    RoutingCommand::Remove {
        node: NodeRef::Input(mic),
    }
    .apply(&mut removed)
    .unwrap();
    let taps = program_outputs(&off);
    assert_eq!(program_outputs(&only), taps);
    assert_eq!(program_outputs(&removed), taps);

    // With the microphone: every output it feeds differs from the
    // routing without it.
    let with_mic = record(plan(&off), &taps);
    let without = record(plan(&removed), &taps);
    let fed: Vec<&str> = with_mic
        .iter()
        .zip(&without)
        .filter(|((_, a), (_, b))| bits(a) != bits(b))
        .map(|((name, _), _)| name.as_str())
        .collect();
    assert!(fed.len() >= 5, "the microphone feeds {fed:?}");

    // Monitored only: every output is the routing without it, bit for
    // bit, pre-fader sends and the custom destination mix included.
    assert_bit_identical(&without, &record(plan(&only), &taps));

    let heard = record(plan(&only), &monitor_tap(&only));
    let level = peak(&heard[0].1);
    assert!(
        (level - 0.4 * MIC_FADER).abs() < 1e-3,
        "monitor peak {level}"
    );
    println!(
        "monitor only: the microphone fed {} outputs; monitored only, all {} are bit-identical \
         to the routing without it over {BLOCKS} blocks; monitor peak {level:.4}",
        fed.len(),
        taps.len()
    );
}

#[test]
fn desktop_audio_monitored_on_its_own_device_is_muted_on_the_monitor_only() {
    // The monitor plays on "a", the default render device, which Desktop
    // Audio (a default loopback) records. The document cannot tell, so
    // the mode is accepted; the guard, which resolves the devices, mutes
    // the send.
    let mut document = document();
    document.routes.monitoring.device = Some(device("a"));
    let desktop = document.inputs[0].id;
    let mic = mic_of(&document);
    let document = with_mode(&document, desktop, MonitorMode::MonitorAndOutput);
    let document = with_mode(&document, mic, MonitorMode::MonitorAndOutput);
    let mic_alone = with_mode(&document, desktop, MonitorMode::Off);
    let bus = document.routes.monitoring.bus.unwrap();

    let rig = Rig::new(&TONES);
    let mut guarded = plan(&document);
    let output = resolve_monitor_output(
        &rig.backend,
        &EndpointSelector::Device(openrecord_application::ports::audio::DeviceRef {
            flow: AudioFlow::Render,
            id: AudioEndpointId::new("a"),
            name_hint: None,
        }),
        None,
    )
    .unwrap();
    let muted = guard_monitoring(&rig.backend, &mut guarded, bus, &output).unwrap();
    assert_eq!(muted.len(), 1);
    assert_eq!(muted[0].causes.len(), 1);
    assert_eq!(
        muted[0].causes[0].reason,
        FeedbackReason::LoopbackOfMonitorOutput
    );
    assert_eq!(muted[0].also_silenced.len(), 0);
    drop(rig);

    // The monitor hears the microphone alone, as if desktop audio were
    // not monitored; the tracks still carry desktop audio.
    let monitor = monitor_tap(&document);
    assert_bit_identical(
        &record(plan(&mic_alone), &monitor),
        &record(guarded.clone(), &monitor),
    );
    let taps = program_outputs(&document);
    let unmonitored = with_mode(&mic_alone, mic, MonitorMode::Off);
    let plain = record(plan(&unmonitored), &taps);
    assert_bit_identical(&plain, &record(guarded, &taps));
    let first = &plain[0];
    assert!(peak(&first.1) > 0.4, "{}: {}", first.0, peak(&first.1));
}
