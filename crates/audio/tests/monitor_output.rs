//! The monitor output (ADR-0199) through the offline engine, simulated
//! devices and the fake backend's render sink: no real device is opened.
//!
//! The test plays the device: after each engine block it asks the
//! render stream for frames, as a playback device would, and compares
//! what it gets with the Monitor bus the engine rendered.

mod support;

use std::time::Duration;

use openrecord_application::ports::audio::{
    AudioDeviceError, AudioEndpointId, AudioFlow, DeviceRef, EndpointSelector,
};
use openrecord_application::ports::audio_engine::{
    AudioEngineError, AudioEnginePort, MixPlan, MonitorOutputRequest, NodeKey, TapId,
};
use openrecord_application::services::audio_plan::build_plan;
use openrecord_application::services::audio_plan::monitoring::{
    guard_monitoring, monitor_output_request, resolve_monitor_output, FeedbackReason,
};
use openrecord_audio::testing::fake_backend::{default_format, FakeRender};
use openrecord_audio::MonitorOutput;
use openrecord_domain::audio_routing::{
    default_document, validate, BusId, BusKind, ChannelLayout, DeviceRef as RoutedDevice,
    InputKind, NodeRef, RoutingDocument, TapPoint,
};
use support::rig::Rig;

/// Desktop audio on "a" (the default render device), the game on "b".
const TONES: [support::rig::Tone; 2] = [("a", 1000.0, 0.5), ("b", 440.0, 0.25)];

/// The headphones the monitor plays on; nothing records them.
const PHONES: &str = "phones";

/// The Monitor bus's fader.
const MONITOR_FADER: f32 = 0.5;

fn routed(endpoint: &str) -> RoutedDevice {
    RoutedDevice {
        endpoint_id: endpoint.into(),
        name_hint: None,
        stable_id: None,
    }
}

fn render_device(endpoint: &str) -> EndpointSelector {
    EndpointSelector::Device(DeviceRef {
        flow: AudioFlow::Render,
        id: AudioEndpointId::new(endpoint),
        name_hint: None,
    })
}

/// Desktop audio into Master (track 1); the game into track 2 and into
/// a Monitor bus at half level, the monitoring route, played on `device`.
fn document(device: &str) -> RoutingDocument {
    let mut document = default_document();
    let add = document.add_input_command("Game", InputKind::Loopback(routed("b")));
    add.apply(&mut document).unwrap();
    let game = NodeRef::Input(document.inputs[1].id);
    let track2 = NodeRef::Track(document.tracks[1].id);
    document
        .connect_command(game, track2, TapPoint::PostFader)
        .apply(&mut document)
        .unwrap();
    let add = document.add_bus_command("Monitor", BusKind::Monitor, ChannelLayout::Stereo);
    add.apply(&mut document).unwrap();
    let monitor = document.buses.last().unwrap().id;
    document.buses.last_mut().unwrap().strip.gain = MONITOR_FADER;
    document
        .connect_command(game, NodeRef::Bus(monitor), TapPoint::PostFader)
        .apply(&mut document)
        .unwrap();
    document.routes.monitoring.bus = Some(monitor);
    document.routes.monitoring.device = Some(routed(device));
    validate(&document).unwrap();
    document
}

fn plan(document: &RoutingDocument) -> MixPlan {
    build_plan(&validate(document).unwrap())
}

/// An engine running `document`, with the headphones as a render
/// endpoint, warmed up.
fn rig(document: &RoutingDocument) -> Rig {
    let mut rig = Rig::new(&TONES);
    rig.backend.add_endpoint(
        PHONES,
        "Headphones",
        AudioFlow::Render,
        default_format(48_000, 2),
    );
    rig.engine.apply(plan(document)).unwrap();
    rig.warm_up();
    rig
}

fn monitor_bus(document: &RoutingDocument) -> BusId {
    document.routes.monitoring.bus.unwrap()
}

/// Open the routing's monitor output and return it with the fake
/// device's side of its stream.
fn open(rig: &Rig, document: &RoutingDocument) -> (MonitorOutput, FakeRender) {
    let request = monitor_output_request(document).unwrap();
    let output = rig.engine.open_monitor(&request).unwrap();
    let render = rig.backend.running_renders().pop().unwrap();
    (output, render)
}

/// Render one block and return the Monitor bus's samples, interleaved.
fn step(rig: &mut Rig, bus: BusId) -> Vec<f32> {
    rig.step();
    let planar = rig.output(NodeKey::Bus(bus));
    let frames = planar[0].len();
    (0..frames)
        .flat_map(|f| planar.iter().map(move |channel| channel[f]))
        .collect()
}

/// A frame count as an index.
fn frames(count: u64) -> usize {
    usize::try_from(count).unwrap()
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |m, s| m.max(s.abs()))
}

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|s| s.to_bits()).collect()
}

#[test]
fn the_monitor_bus_reaches_the_render_sink_sample_for_sample() {
    let document = document(PHONES);
    let bus = monitor_bus(&document);
    let mut rig = rig(&document);
    let (output, render) = open(&rig, &document);
    assert_eq!(render.endpoint().as_str(), PHONES);
    assert_eq!(render.format().sample_rate, 48_000);
    assert_eq!(render.format().channels, 2);
    assert_eq!(output.format().channels, 2);

    // The device asks for uneven amounts that cross block boundaries:
    // 441 and 519 frames, 960 every two blocks, as fast as the mixer
    // renders.
    let mut rendered = Vec::new();
    let mut played = Vec::new();
    for k in 0..200 {
        rendered.extend(step(&mut rig, bus));
        played.extend(render.pull(if k % 2 == 0 { 441 } else { 519 }));
    }
    let metrics = output.metrics();
    assert_eq!(metrics.underruns, 0);
    assert_eq!(metrics.skipped_frames, 0);
    assert_eq!(metrics.overflow_blocks, 0);
    assert_eq!(metrics.device.underruns, 0);
    assert_eq!(metrics.device.frames, 200 * 480);
    // The device played silence until two blocks were buffered, then the
    // bus, sample for sample.
    let priming = frames(metrics.priming_frames) * 2;
    assert!(priming > 0 && priming <= 2 * 960, "{priming}");
    assert!(played[..priming].iter().all(|s| s.to_bits() == 0));
    let heard = &played[priming..];
    assert_eq!(heard.len(), frames(metrics.played_frames) * 2);
    assert_eq!(bits(heard), bits(&rendered[..heard.len()]));
    // What it heard is the game after the Monitor bus's fader.
    let level = peak(heard);
    assert!(
        (level - 0.25 * MONITOR_FADER).abs() < 1e-3,
        "monitor peak {level}"
    );
    println!(
        "monitor output: {} frames played bit-identical to the Monitor bus, {} frames of \
         priming, peak {level:.4}",
        metrics.played_frames, metrics.priming_frames
    );
}

#[test]
fn an_empty_ring_plays_silence_counts_an_underrun_and_primes_again() {
    let document = document(PHONES);
    let bus = monitor_bus(&document);
    let mut rig = rig(&document);
    let (output, render) = open(&rig, &document);
    let mut rendered = Vec::new();
    for _ in 0..3 {
        rendered.extend(step(&mut rig, bus));
    }
    // Three blocks buffered; the device asks for four.
    let played = render.pull(4 * 480);
    assert_eq!(bits(&played[..3 * 960]), bits(&rendered));
    assert!(played[3 * 960..].iter().all(|s| s.to_bits() == 0));
    let metrics = output.metrics();
    assert_eq!(metrics.underruns, 1);
    assert_eq!(metrics.underrun_frames, 480);
    assert_eq!(metrics.device.underruns, 1);
    assert_eq!(metrics.device.underrun_frames, 480);

    // It primes again: one block is not enough, two are.
    let next = step(&mut rig, bus);
    let silent = render.pull(480);
    assert!(silent.iter().all(|s| s.to_bits() == 0));
    assert_eq!(output.metrics().priming_frames, 480);
    let after = step(&mut rig, bus);
    let played = render.pull(960);
    let mut expected = next;
    expected.extend(after);
    assert_eq!(bits(&played), bits(&expected));
    assert_eq!(output.metrics().underruns, 1);
}

#[test]
fn a_ring_ahead_of_the_device_skips_back_to_its_target_and_a_full_one_drops_blocks() {
    let document = document(PHONES);
    let bus = monitor_bus(&document);
    let mut rig = rig(&document);
    let (output, render) = open(&rig, &document);
    // Eight blocks (3840 frames) pile up: more than the 960 frames
    // targeted and the 2400 of slack.
    let mut rendered = Vec::new();
    for _ in 0..8 {
        rendered.extend(step(&mut rig, bus));
    }
    let played = render.pull(480);
    let metrics = output.metrics();
    assert_eq!(metrics.skipped_frames, 3840 - 960);
    // The oldest were skipped: the device hears the newest two blocks.
    assert_eq!(bits(&played), bits(&rendered[2880 * 2..3360 * 2]));
    assert_eq!(metrics.underruns, 0);

    // The ring holds ten blocks: past them, the mixer drops blocks.
    for _ in 0..12 {
        step(&mut rig, bus);
    }
    assert_eq!(output.metrics().overflow_blocks, 12 + 1 - 10);
}

#[test]
fn closing_the_output_stops_its_stream_and_frees_its_tap() {
    let document = document(PHONES);
    let bus = monitor_bus(&document);
    let mut rig = rig(&document);
    let taps = rig.engine.metrics().taps.len();
    let (mut output, render) = open(&rig, &document);
    assert_eq!(rig.engine.metrics().taps.len(), taps + 1);
    step(&mut rig, bus);
    assert!(!output.has_ended());
    output.close();
    assert!(render.is_stopped());
    assert_eq!(rig.engine.metrics().taps.len(), taps);
    // A second close does nothing; dropping a running output stops it.
    output.close();
    step(&mut rig, bus);
    let (output, render) = open(&rig, &document);
    drop(output);
    assert!(render.is_stopped());
    assert_eq!(rig.engine.metrics().taps.len(), taps);
    assert_eq!(rig.backend.running_renders().len(), 0);
}

#[test]
fn a_lost_device_ends_the_output_and_another_device_takes_over() {
    let document = document(PHONES);
    let bus = monitor_bus(&document);
    let mut rig = rig(&document);
    let (output, render) = open(&rig, &document);
    step(&mut rig, bus);
    rig.backend.remove_endpoint(PHONES);
    assert!(output.has_ended());
    assert!(!render.is_running());
    drop(output);

    // The owner opens a new output, on the default playback device this
    // time ("a", which only desktop audio records and nothing monitors).
    let request = MonitorOutputRequest::new(bus, EndpointSelector::Default(AudioFlow::Render));
    let output = rig.engine.open_monitor(&request).unwrap();
    assert_eq!(output.endpoint().as_str(), "a");
    let render = rig.backend.running_renders().pop().unwrap();
    let mut rendered = Vec::new();
    let mut played = Vec::new();
    for _ in 0..10 {
        rendered.extend(step(&mut rig, bus));
        played.extend(render.pull(480));
    }
    let priming = frames(output.metrics().priming_frames) * 2;
    assert_eq!(
        bits(&played[priming..]),
        bits(&rendered[..played.len() - priming])
    );
}

#[test]
fn only_a_render_device_and_a_bus_of_the_mix_play_and_a_refusal_leaves_no_tap() {
    let document = document(PHONES);
    let bus = monitor_bus(&document);
    let rig = rig(&document);
    rig.backend.add_endpoint(
        "mic",
        "Microphone",
        AudioFlow::Capture,
        default_format(48_000, 1),
    );
    let taps = rig.engine.metrics().taps.len();
    let microphone = EndpointSelector::Device(DeviceRef {
        flow: AudioFlow::Capture,
        id: AudioEndpointId::new("mic"),
        name_hint: None,
    });
    let refused = rig
        .engine
        .open_monitor(&MonitorOutputRequest::new(bus, microphone))
        .unwrap_err();
    assert!(matches!(
        refused,
        AudioEngineError::Device(AudioDeviceError::WrongFlow { .. })
    ));
    let unknown = BusId::from_raw(4242);
    assert_eq!(
        rig.engine
            .open_monitor(&MonitorOutputRequest::new(unknown, render_device(PHONES)))
            .unwrap_err(),
        AudioEngineError::UnknownTap(TapId::Bus(unknown))
    );
    rig.backend.fail_next_opens(1);
    assert!(matches!(
        rig.engine
            .open_monitor(&MonitorOutputRequest::new(bus, render_device(PHONES))),
        Err(AudioEngineError::Device(AudioDeviceError::Backend { .. }))
    ));
    assert_eq!(rig.engine.metrics().taps.len(), taps);
    assert!(rig.backend.renders().is_empty());

    // Through the engine port, as the application holds it.
    let port: &dyn AudioEnginePort = &*rig.engine;
    let handle = port
        .open_monitor_output(MonitorOutputRequest::new(bus, render_device(PHONES)))
        .unwrap();
    assert_eq!(handle.endpoint().as_str(), PHONES);
    assert!(!handle.has_ended());
    handle.stop();
    assert_eq!(rig.engine.metrics().taps.len(), taps);
}

#[test]
fn feedback_is_checked_against_the_chosen_monitoring_device() {
    // The monitor plays on "b", which the game records: the guard,
    // resolving the chosen device, mutes the game's send into the
    // Monitor bus, and the device plays silence while track 2 still
    // carries the game.
    let document = document("b");
    let bus = monitor_bus(&document);
    let request = monitor_output_request(&document).unwrap();
    assert_eq!(request.device, render_device("b"));
    let mut rig = Rig::new(&TONES);
    let resolved = resolve_monitor_output(&rig.backend, &request.device, None).unwrap();
    let mut guarded = plan(&document);
    let muted = guard_monitoring(&rig.backend, &mut guarded, bus, &resolved).unwrap();
    assert_eq!(muted.len(), 1);
    assert_eq!(
        muted[0].causes[0].reason,
        FeedbackReason::LoopbackOfMonitorOutput
    );
    rig.engine.apply(guarded).unwrap();
    rig.warm_up();
    let output = rig.engine.open_monitor(&request).unwrap();
    let render = rig.backend.running_renders().pop().unwrap();
    assert_eq!(render.endpoint().as_str(), "b");
    let track2 = NodeKey::Track(document.tracks[1].id);
    let mut played = Vec::new();
    let mut track = Vec::new();
    for _ in 0..20 {
        step(&mut rig, bus);
        track.extend(rig.output(track2).concat());
        played.extend(render.pull(480));
    }
    assert!(output.metrics().played_frames > 0);
    assert!(played.iter().all(|s| s.to_bits() == 0));
    assert!(peak(&track) > 0.2, "track 2 peak {}", peak(&track));

    // Played on "a" instead, which only desktop audio records and
    // desktop audio does not feed the Monitor bus, nothing is muted.
    let resolved = resolve_monitor_output(&rig.backend, &render_device("a"), None).unwrap();
    let mut open = plan(&document);
    let muted = guard_monitoring(&rig.backend, &mut open, bus, &resolved).unwrap();
    assert_eq!(muted, Vec::new());
}

#[test]
fn a_device_that_the_monitor_bus_hears_recorded_is_refused_until_the_guard_mutes_it() {
    // Master into the Monitor bus: desktop audio, the loopback of the
    // default device "a", reaches it with no monitor mode set.
    let mut document = document(PHONES);
    let bus = monitor_bus(&document);
    let master = NodeRef::Bus(document.master().unwrap().id);
    document
        .connect_command(master, NodeRef::Bus(bus), TapPoint::PostFader)
        .apply(&mut document)
        .unwrap();
    validate(&document).unwrap();
    let rig = rig(&document);
    let taps = rig.engine.metrics().taps.len();
    let default = MonitorOutputRequest::new(bus, EndpointSelector::Default(AudioFlow::Render));
    let refused = rig.engine.open_monitor(&default).unwrap_err();
    let AudioEngineError::Feedback(reason) = &refused else {
        panic!("{refused:?}");
    };
    assert!(reason.contains("Desktop Audio"), "{reason}");
    assert_eq!(rig.engine.metrics().taps.len(), taps);
    assert!(rig.backend.renders().is_empty());

    // The headphones are recorded by nothing: accepted as is.
    drop(
        rig.engine
            .open_monitor(&MonitorOutputRequest::new(bus, render_device(PHONES)))
            .unwrap(),
    );

    // Guarded for "a", the plan mutes Master into the Monitor bus, and
    // the output opens there.
    let resolved = resolve_monitor_output(&rig.backend, &default.device, None).unwrap();
    let mut guarded = plan(&document);
    let muted = guard_monitoring(&rig.backend, &mut guarded, bus, &resolved).unwrap();
    assert_eq!(muted.len(), 1);
    rig.engine.apply(guarded).unwrap();
    let output = rig.engine.open_monitor(&default).unwrap();
    assert_eq!(output.endpoint().as_str(), "a");
}

#[test]
fn a_device_still_recorded_after_a_failed_switch_is_refused_too() {
    // Master, so desktop audio, into the Monitor bus.
    let mut document = document(PHONES);
    let bus = monitor_bus(&document);
    let master = NodeRef::Bus(document.master().unwrap().id);
    document
        .connect_command(master, NodeRef::Bus(bus), TapPoint::PostFader)
        .apply(&mut document)
        .unwrap();
    let mut rig = rig(&document);

    // The default device changes, but the new one does not open: "a" is
    // still recorded, though no source names it any more.
    rig.backend.fail_next_opens(1);
    rig.backend.set_default(PHONES);
    rig.driver.control_tick();
    let on_a = MonitorOutputRequest::new(bus, render_device("a"));
    let refused = rig.engine.open_monitor(&on_a).unwrap_err();
    assert!(
        matches!(refused, AudioEngineError::Feedback(_)),
        "{refused:?}"
    );

    // Once the switch succeeds, nothing records "a".
    rig.clock.advance(Duration::from_secs(1));
    rig.driver.control_tick();
    drop(rig.engine.open_monitor(&on_a).unwrap());
}
