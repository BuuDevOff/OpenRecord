//! WASAPI enumeration on the machine running the tests. Read-only:
//! endpoint properties are read, nothing is activated, no stream is
//! opened. Zero endpoints is a valid result (CI machines often have
//! none).

#![cfg(windows)]

use std::sync::Arc;

use openrecord_application::ports::audio::{
    AudioDeviceBackend, AudioDeviceError, AudioFlow, EndpointSelector, EndpointState,
};
use openrecord_audio_devices::wasapi::{MmcssThreads, WasapiBackend};
use openrecord_media_core::SystemMediaClock;

fn backend() -> WasapiBackend {
    WasapiBackend::new(Arc::new(SystemMediaClock::new()), Arc::new(MmcssThreads))
}

#[test]
fn enumerates_endpoints_with_stable_ids_and_one_default_per_flow() {
    let backend = backend();
    let endpoints = backend.enumerate().unwrap();
    println!("{} endpoints", endpoints.len());
    for endpoint in &endpoints {
        println!(
            "{:?} {:?} default={} format={:?}",
            endpoint.flow,
            endpoint.state,
            endpoint.is_default_console,
            endpoint
                .device_format
                .map(|f| (f.sample_rate, f.channels, f.encoding)),
        );
        assert_ne!(endpoint.id.as_str(), "");
        assert_ne!(endpoint.name, "");
    }
    // Ids are stable across enumerations.
    let again = backend.enumerate().unwrap();
    let ids = |list: &[openrecord_application::ports::audio::AudioEndpointInfo]| {
        let mut ids: Vec<String> = list.iter().map(|e| e.id.as_str().to_owned()).collect();
        ids.sort();
        ids
    };
    assert_eq!(ids(&endpoints), ids(&again));
    for flow in [AudioFlow::Render, AudioFlow::Capture] {
        let defaults = endpoints
            .iter()
            .filter(|e| e.flow == flow && e.is_default_console)
            .count();
        assert!(defaults <= 1, "{defaults} console defaults for {flow:?}");
        match backend.resolve(&EndpointSelector::Default(flow)) {
            Ok(resolved) => {
                assert_eq!(resolved.info.flow, flow);
                assert_eq!(resolved.info.state, EndpointState::Active);
            }
            Err(error) => assert_eq!(error, AudioDeviceError::NoDefaultEndpoint(flow)),
        }
    }
}

#[test]
fn loopback_of_a_capture_endpoint_is_refused_before_activation() {
    let backend = backend();
    let Some(capture) = backend
        .enumerate()
        .unwrap()
        .into_iter()
        .find(|e| e.flow == AudioFlow::Capture && e.state == EndpointState::Active)
    else {
        println!("no active capture endpoint: nothing to check");
        return;
    };
    // The direction is read from the endpoint before any activation, so
    // no microphone stream is ever created.
    let error = backend.open_loopback(&capture.id).unwrap_err();
    assert_eq!(
        error,
        AudioDeviceError::WrongFlow {
            expected: AudioFlow::Render,
            actual: AudioFlow::Capture
        }
    );
}

#[test]
fn unknown_ids_are_not_found_and_notifications_register_and_unregister() {
    let backend = backend();
    let error = backend
        .open_loopback(&openrecord_application::ports::audio::AudioEndpointId::new(
            "{0.0.0.00000000}.{00000000-0000-0000-0000-000000000000}",
        ))
        .unwrap_err();
    assert_eq!(error, AudioDeviceError::NotFound);
    let (events, _receiver) = crossbeam_channel::bounded(16);
    let subscription = backend.subscribe(events).unwrap();
    assert!(!subscription.take_missed_events());
    drop(subscription);
}
