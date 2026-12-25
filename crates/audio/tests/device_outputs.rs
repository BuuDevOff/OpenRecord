//! Device outputs (TASK.md 6.1x, ADR-0323): buses of the routing played
//! on playback devices of their own, from the routing service to the fake
//! backend's render sinks. No real device is opened.

mod support;

use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::in_memory::{InMemoryAudioRoutingRepository, UnavailablePresetCodec};
use openrecord_application::ports::audio::AudioFlow;
use openrecord_application::ports::audio_engine::{AudioEnginePort, NodeKey, SourceKey};
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_application::services::monitor_output::{MonitorOutputState, MonitorOutputs};
use openrecord_audio::testing::fake_backend::{default_format, FakeRender};
use openrecord_domain::audio_routing::{
    BusId, BusKind, ChannelLayout, DeviceRef, InputKind, MonitorMode, NodeRef, TapPoint,
};
use support::rig::Rig;

fn device(id: &str) -> DeviceRef {
    DeviceRef {
        endpoint_id: id.into(),
        name_hint: None,
        stable_id: None,
    }
}

fn interleaved(rig: &Rig, bus: BusId) -> Vec<f32> {
    let planar = rig.output(NodeKey::Bus(bus));
    (0..planar[0].len())
        .flat_map(|f| planar.iter().map(move |channel| channel[f]))
        .collect()
}

/// The render stream running on `id`, once the outputs' owner opened it.
fn render_on(rig: &Rig, id: &str) -> FakeRender {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let renders = rig.backend.running_renders();
        if let Some(render) = renders.into_iter().find(|r| r.endpoint().as_str() == id) {
            return render;
        }
        assert!(Instant::now() < deadline, "nothing plays on {id}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn each_device_output_plays_its_own_mix_on_its_own_device() {
    let mut rig = Rig::new(&[("speakers", 1000.0, 0.5)]);
    for id in ["headphones", "cable"] {
        rig.backend
            .add_endpoint(id, id, AudioFlow::Render, default_format(48_000, 2));
    }
    let routing = Arc::new(
        AudioRoutingService::open(
            Arc::new(InMemoryAudioRoutingRepository::default()),
            Arc::new(UnavailablePresetCodec),
        )
        .unwrap(),
    );
    let engine: Arc<dyn AudioEnginePort> = Arc::clone(&rig.engine) as _;
    let backend = Arc::new(rig.backend.clone());
    let outputs = MonitorOutputs::attach(Arc::clone(&routing), engine, backend).unwrap();
    assert!(rig.backend.renders().is_empty(), "none until one is asked");

    // Desktop Audio at full level on the headphones, halved on the cable.
    let desktop = NodeRef::Input(routing.document().inputs[0].id);
    let mut buses = Vec::new();
    for (id, gain) in [("headphones", 1.0), ("cable", 0.5)] {
        let mut draft = routing.draft();
        let add = draft.add_bus_command(id, BusKind::Output, ChannelLayout::Stereo);
        routing.edit(&add).unwrap();
        let mut bus = routing.document().buses.last().unwrap().clone();
        let to = NodeRef::Bus(bus.id);
        let mut draft = routing.draft();
        let connect = draft.connect_command(desktop, to, TapPoint::PostFader);
        routing.edit(&connect).unwrap();
        bus.strip.gain = gain;
        routing.set_strip(to, bus.strip, None).unwrap();
        routing
            .set_device_output(bus.id, Some(&device(id)))
            .unwrap();
        buses.push((bus.id, id));
    }
    let renders: Vec<FakeRender> = buses.iter().map(|(_, id)| render_on(&rig, id)).collect();
    // What the outputs buffered meanwhile is played: both sides of the
    // comparison start at the next block.
    rig.warm_up();
    for render in &renders {
        let _ = render.pull(48_000);
    }

    let mut mixed = [Vec::new(), Vec::new()];
    let mut played = [Vec::new(), Vec::new()];
    for _ in 0..60 {
        rig.step();
        for at in 0..2 {
            mixed[at].extend(interleaved(&rig, buses[at].0));
            played[at].extend(renders[at].pull(480));
        }
    }
    for (at, level) in [(0, 0.5_f32), (1, 0.25)] {
        // Priming is silence; what follows is the bus, sample for sample.
        let first = played[at].iter().position(|s| *s != 0.0).expect("sound");
        let from = mixed[at].iter().position(|s| *s != 0.0).expect("a mix");
        let count = (played[at].len() - first).min(mixed[at].len() - from);
        assert!(count > 960);
        let (heard, bus) = (&played[at][first..], &mixed[at][from..]);
        assert!(heard[..count]
            .iter()
            .zip(&bus[..count])
            .all(|(a, b)| a.to_bits() == b.to_bits()));
        let peak = heard.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
        assert!((peak - level).abs() < 1e-3, "{peak} on output {at}");
    }

    // Undone, the cable is closed and the headphones play on.
    routing.set_device_output(buses[1].0, None).unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    while outputs.state_of(buses[1].0) != MonitorOutputState::Off {
        assert!(Instant::now() < deadline, "the cable still plays");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!renders[1].is_running());
    assert!(renders[0].is_running());
    outputs.stop();
    assert!(!renders[0].is_running());
}

#[test]
fn two_headsets_play_the_same_monitor_mix_at_once() {
    let mut rig = Rig::new(&[("speakers", 1000.0, 0.5)]);
    for id in ["headphones", "guest"] {
        rig.backend
            .add_endpoint(id, id, AudioFlow::Render, default_format(48_000, 2));
    }
    let routing = Arc::new(
        AudioRoutingService::open(
            Arc::new(InMemoryAudioRoutingRepository::default()),
            Arc::new(UnavailablePresetCodec),
        )
        .unwrap(),
    );
    let engine: Arc<dyn AudioEnginePort> = Arc::clone(&rig.engine) as _;
    let backend = Arc::new(rig.backend.clone());
    let outputs = MonitorOutputs::attach(Arc::clone(&routing), engine, backend).unwrap();
    routing
        .set_monitoring_devices(Some(&device("headphones")), &[device("guest")])
        .unwrap();
    let desktop = routing.document().inputs[0].id;
    routing
        .set_input_monitoring(desktop, MonitorMode::MonitorAndOutput)
        .unwrap();
    let bus = routing.document().monitoring_bus().unwrap().id;
    let renders = ["headphones", "guest"].map(|id| render_on(&rig, id));
    rig.warm_up();
    for render in &renders {
        let _ = render.pull(48_000);
    }

    let mut mixed = Vec::new();
    let mut played = [Vec::new(), Vec::new()];
    for _ in 0..60 {
        rig.step();
        mixed.extend(interleaved(&rig, bus));
        for at in 0..2 {
            played[at].extend(renders[at].pull(480));
        }
    }
    for heard in &played {
        let first = heard.iter().position(|s| *s != 0.0).expect("sound");
        let from = mixed.iter().position(|s| *s != 0.0).expect("a mix");
        let count = (heard.len() - first).min(mixed.len() - from);
        assert!(count > 960);
        assert!(heard[first..first + count]
            .iter()
            .zip(&mixed[from..from + count])
            .all(|(a, b)| a.to_bits() == b.to_bits()));
    }

    // One headset taken away: the other plays on.
    routing
        .set_monitoring_devices(Some(&device("headphones")), &[])
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    while renders[1].is_running() {
        assert!(Instant::now() < deadline, "the second headset still plays");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(renders[0].is_running());
    outputs.stop();
}

#[test]
fn an_input_given_another_device_records_it_from_then_on() {
    let mut rig = Rig::new(&[("speakers", 1000.0, 0.5), ("cable", 500.0, 0.25)]);
    let routing = Arc::new(
        AudioRoutingService::open(
            Arc::new(InMemoryAudioRoutingRepository::default()),
            Arc::new(UnavailablePresetCodec),
        )
        .unwrap(),
    );
    let engine: Arc<dyn AudioEnginePort> = Arc::clone(&rig.engine) as _;
    let backend = Arc::new(rig.backend.clone());
    let outputs = MonitorOutputs::attach(Arc::clone(&routing), engine, backend).unwrap();
    rig.warm_up();
    let running = |rig: &Rig| -> Vec<String> {
        let streams = rig.backend.running_streams();
        streams.iter().map(|s| s.endpoint().to_string()).collect()
    };
    let input = routing.document().inputs[0].id;
    for id in ["cable", "speakers", "cable"] {
        routing
            .set_input_capture(input, InputKind::Loopback(device(id)))
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(60);
        while running(&rig) != [id] {
            assert!(Instant::now() < deadline, "still {:?}", running(&rig));
            rig.step();
            std::thread::sleep(Duration::from_millis(1));
        }
        rig.warm_up();
        let peak = rig.output(NodeKey::Input(SourceKey(input.get())))[0]
            .iter()
            .fold(0.0_f32, |m, s| m.max(s.abs()));
        assert!(peak > 0.1, "silent on {id}: {peak}");
    }
    outputs.stop();
}
