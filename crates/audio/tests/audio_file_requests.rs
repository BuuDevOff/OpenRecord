//! The audio file backend passes a stream request and application
//! capture on to the devices it wraps, and opens a file as it always
//! did (ADR-0201). Fakes only.

use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::audio::{
    AudioDeviceBackend, AudioDeviceError, AudioEndpointId, AudioFlow, BufferSize, StreamMode,
    StreamRequest,
};
use openrecord_application::ports::audio_engine::audio_file_endpoint;
use openrecord_application::ports::audio_engine::SourceKey;
use openrecord_application::ports::capture::CaptureSourceId;
use openrecord_audio::files::{AudioFileBackend, Pacing};
use openrecord_audio::testing::fake_backend::{default_format, FakeDeviceBackend};
use openrecord_media_core::{ManualMediaClock, MediaClock};

fn backend() -> (FakeDeviceBackend, AudioFileBackend) {
    let devices = FakeDeviceBackend::new();
    devices.add_endpoint(
        "speakers",
        "Speakers",
        AudioFlow::Render,
        default_format(48_000, 2),
    );
    let files = AudioFileBackend::new(
        Arc::new(devices.clone()),
        Arc::new(ManualMediaClock::new()) as Arc<dyn MediaClock>,
        Pacing::Manual,
    );
    (devices, files)
}

#[test]
fn a_device_stream_with_a_request_opens_on_the_wrapped_backend() {
    let (devices, files) = backend();
    let request = StreamRequest::with_period(BufferSize {
        frames: 128,
        sample_rate: 48_000,
    });
    let pending = files
        .open_stream(
            &AudioEndpointId::new("speakers"),
            StreamMode::Loopback,
            request,
        )
        .unwrap();
    // The fake applies no period: the format says what it got.
    assert_eq!(pending.format().device_period, Duration::from_millis(10));
    drop(pending);
    assert!(devices.running_streams().is_empty(), "never started");
}

#[test]
fn a_file_is_never_opened_as_a_loopback() {
    let (_, files) = backend();
    let file = audio_file_endpoint(SourceKey(3), "bed.wav");
    assert_eq!(
        files
            .open_stream(&file, StreamMode::Loopback, StreamRequest::DEFAULT)
            .unwrap_err(),
        AudioDeviceError::WrongFlow {
            expected: AudioFlow::Render,
            actual: AudioFlow::Capture,
        }
    );
}

#[test]
fn application_capture_is_the_wrapped_backend_s() {
    let (_, files) = backend();
    let refused =
        AudioDeviceError::Unsupported("the fake audio backend captures no application".into());
    assert_eq!(files.application_sources().unwrap_err(), refused);
    assert_eq!(
        files
            .open_application(&CaptureSourceId::new("wasapi-process:include:7"))
            .unwrap_err(),
        refused
    );
}
