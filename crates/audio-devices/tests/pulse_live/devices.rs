//! The list of devices and what is said when it changes.

use std::time::Duration;

use openrecord_application::ports::audio::{
    AudioDeviceBackend, AudioDeviceEvent, AudioFlow, DeviceRole, EndpointState,
};

use crate::support::{backend, input, output, pactl, Module, RATE};

#[test]
#[ignore = "needs a sound server and pactl"]
fn outputs_and_inputs_are_listed_with_their_defaults_live() {
    let _sink = Module::load(&[
        "module-null-sink",
        "sink_name=or_listed",
        "rate=44100",
        "channels=2",
        "sink_properties=device.description=Listed",
    ]);
    let _mic = Module::load(&[
        "module-remap-source",
        "source_name=or_listed_mic",
        "master=or_listed.monitor",
    ]);
    pactl(&["set-default-sink", "or_listed"]);
    pactl(&["set-default-source", "or_listed_mic"]);
    std::thread::sleep(Duration::from_millis(300));
    let backend = backend();
    let endpoints = backend.enumerate().unwrap();
    for endpoint in &endpoints {
        println!("{endpoint:?}");
        println!("  {:?}", backend.endpoint_details(&endpoint.id).unwrap());
    }
    let listed = endpoints
        .iter()
        .find(|endpoint| endpoint.id == output("or_listed"))
        .unwrap();
    assert_eq!(listed.name, "Listed");
    assert_eq!(listed.flow, AudioFlow::Render);
    assert_eq!(listed.state, EndpointState::Active);
    assert!(listed.is_default_console && listed.is_default_communications);
    let mic = endpoints
        .iter()
        .find(|endpoint| endpoint.id == input("or_listed_mic"))
        .unwrap();
    assert_eq!(mic.flow, AudioFlow::Capture);
    assert!(mic.is_default_console);
    assert!(
        !endpoints
            .iter()
            .any(|endpoint| endpoint.id.as_str().ends_with(".monitor")),
        "a monitor is no input"
    );
    let range = backend
        .endpoint_details(&mic.id)
        .unwrap()
        .buffer
        .expect("periods to choose from");
    assert!(range.is_well_formed());
    assert!(backend.endpoint_details(&output("or_missing")).is_err());
}

#[test]
#[ignore = "needs a sound server and pactl"]
fn devices_that_come_and_go_are_reported_live() {
    let _first = Module::sink("or_first", RATE);
    pactl(&["set-default-sink", "or_first"]);
    std::thread::sleep(Duration::from_millis(300));
    let (events, received) = crossbeam_channel::bounded(64);
    let subscription = backend().subscribe(events).unwrap();
    let wait_for = |wanted: &AudioDeviceEvent| {
        let end = std::time::Instant::now() + Duration::from_secs(5);
        while let Ok(event) = received.recv_deadline(end) {
            println!("{event:?}");
            if event == *wanted {
                return;
            }
        }
        panic!("{wanted:?} was not reported");
    };
    let second = Module::sink("or_second", RATE);
    wait_for(&AudioDeviceEvent::Added(output("or_second")));
    pactl(&["set-default-sink", "or_second"]);
    wait_for(&AudioDeviceEvent::DefaultChanged {
        flow: AudioFlow::Render,
        role: DeviceRole::Console,
        id: Some(output("or_second")),
    });
    drop(second);
    wait_for(&AudioDeviceEvent::Removed(output("or_second")));
    assert!(!subscription.take_missed_events());
    drop(subscription);
}
