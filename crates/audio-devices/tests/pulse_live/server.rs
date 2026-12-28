//! A server that stops and starts again.

use std::process::Command;

use openrecord_application::ports::audio::{
    AudioDeviceBackend, AudioDeviceError, AudioDeviceEvent, StreamEnd,
};

use crate::support::{backend_on, clock, output, wait_until, Module, Recorder, RATE};

fn shell(command: &str) {
    let status = Command::new("sh").args(["-c", command]).status().unwrap();
    assert!(status.success(), "{command}");
}

#[test]
#[ignore = "stops the sound server; needs OPENRECORD_PULSE_STOP and OPENRECORD_PULSE_START"]
fn a_server_that_stops_is_found_again_live() {
    let (Ok(stop), Ok(start)) = (
        std::env::var("OPENRECORD_PULSE_STOP"),
        std::env::var("OPENRECORD_PULSE_START"),
    ) else {
        println!("not run: no commands to stop and start the server");
        return;
    };
    let sink = Module::sink("or_before", RATE);
    let clock = clock();
    let backend = backend_on(clock.clone());
    let (events, received) = crossbeam_channel::bounded(256);
    let _subscription = backend.subscribe(events).unwrap();
    let (recorder, kept) = Recorder::new(&clock);
    let stream = backend
        .open_loopback(&output("or_before"))
        .unwrap()
        .start(recorder)
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    shell(&stop);
    assert!(wait_until(5, || stream.has_ended()));
    assert_eq!(kept.lock().unwrap().end, Some(StreamEnd::DeviceLost));
    assert!(wait_until(5, || received.try_iter().any(
        |event| event == AudioDeviceEvent::Removed(output("or_before"))
    )));
    let error = backend.enumerate().unwrap_err();
    println!("{error}");
    assert!(matches!(error, AudioDeviceError::Unsupported(_)));
    assert!(backend.check_server().is_err());
    drop(sink);
    shell(&start);
    assert!(wait_until(5, || backend.check_server().is_ok()));
    let _after = Module::sink("or_after", RATE);
    assert!(wait_until(8, || received.try_iter().any(
        |event| event == AudioDeviceEvent::Added(output("or_after"))
    )));
    let (recorder, _) = Recorder::new(&clock);
    backend
        .open_loopback(&output("or_after"))
        .unwrap()
        .start(recorder)
        .unwrap()
        .stop();
}
