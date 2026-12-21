//! WASAPI endpoint details and audio sessions on the machine running the
//! tests (ADR-0137). Both activate interfaces on real endpoints (an
//! audio client that is never initialised, a session manager), so every
//! test here is ignored and runs only when asked for:
//! `cargo test -p openrecord-audio-devices --test wasapi_details_live -- --ignored`.
//! None opens or starts a stream.

#![cfg(windows)]

use std::sync::Arc;

use openrecord_application::ports::audio::{
    AudioDeviceBackend, AudioDeviceError, AudioEndpointId, EndpointState,
};
use openrecord_audio_devices::app_audio::{application_source, ApplicationSourceId};
use openrecord_audio_devices::wasapi::{MmcssThreads, WasapiBackend};
use openrecord_media_core::SystemMediaClock;

fn backend() -> WasapiBackend {
    WasapiBackend::new(Arc::new(SystemMediaClock::new()), Arc::new(MmcssThreads))
}

#[test]
#[ignore = "activates an audio client on every real endpoint"]
fn every_listed_endpoint_has_details_and_active_ones_a_usable_range() {
    let backend = backend();
    for endpoint in backend.enumerate().unwrap() {
        let details = backend.endpoint_details(&endpoint.id).unwrap();
        println!(
            "{:?} {:?} physical={} buffer={:?}",
            endpoint.flow,
            endpoint.state,
            details.physical_device.is_some(),
            details.buffer,
        );
        if let Some(range) = details.buffer {
            assert!(range.is_well_formed());
            assert_eq!(endpoint.state, EndpointState::Active);
        }
    }
    assert_eq!(
        backend.endpoint_details(&AudioEndpointId::new(
            "{0.0.0.00000000}.{00000000-0000-0000-0000-000000000000}"
        )),
        Err(AudioDeviceError::NotFound)
    );
}

#[test]
#[ignore = "activates the session manager of every real render endpoint"]
fn applications_with_sessions_are_listed_without_this_process() {
    let applications = backend().applications().unwrap();
    for application in &applications {
        assert_ne!(application.process_id, std::process::id());
        assert_ne!(application.process_id, 0);
        let source = application_source(application);
        assert_eq!(
            ApplicationSourceId::parse(&source.id)
                .and_then(|id| id.resolve(&applications))
                .map(|t| t.process_id),
            Some(application.process_id)
        );
        println!(
            "active={} endpoints={} executable={}",
            application.active,
            application.endpoints.len(),
            application.executable.is_some()
        );
    }
}
