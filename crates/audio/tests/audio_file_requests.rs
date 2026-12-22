//! The audio file backend passes a stream request and application
//! capture on to the devices it wraps, and opens a file as it always
//! did (ADR-0201). A recording backend stands for the devices.

use std::sync::{Arc, Mutex};

use crossbeam_channel::Sender;
use openrecord_application::ports::audio::{
    AudioDeviceBackend, AudioDeviceError, AudioDeviceEvent, AudioDeviceSubscription,
    AudioEndpointId, AudioEndpointInfo, AudioFlow, BufferSize, PendingAudioStream, StreamMode,
    StreamRequest,
};
use openrecord_application::ports::audio_engine::{audio_file_endpoint, SourceKey};
use openrecord_application::ports::capture::{AudioCaptureSourceDescriptor, CaptureSourceId};
use openrecord_audio::files::{AudioFileBackend, Pacing};
use openrecord_media_core::{ManualMediaClock, MediaClock};

/// What reached the wrapped backend.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Call {
    Stream(AudioEndpointId, StreamMode, StreamRequest),
    Sources,
    Application(CaptureSourceId),
}

/// A device backend that records the calls the trait's defaults would
/// not make and refuses each with its own message.
#[derive(Debug, Default)]
struct Recorder {
    calls: Mutex<Vec<Call>>,
}

impl Recorder {
    fn record(&self, call: Call) {
        self.calls.lock().unwrap().push(call);
    }

    fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }
}

fn refused(what: &str) -> AudioDeviceError {
    AudioDeviceError::Unsupported(format!("recorder {what}"))
}

impl AudioDeviceBackend for Recorder {
    fn backend_id(&self) -> &'static str {
        "recorder"
    }

    fn enumerate(&self) -> Result<Vec<AudioEndpointInfo>, AudioDeviceError> {
        Ok(Vec::new())
    }

    fn open_loopback(
        &self,
        _render: &AudioEndpointId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        Err(refused("loopback without a request"))
    }

    fn open_capture(
        &self,
        _capture: &AudioEndpointId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        Err(refused("capture without a request"))
    }

    fn open_stream(
        &self,
        endpoint: &AudioEndpointId,
        mode: StreamMode,
        request: StreamRequest,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        self.record(Call::Stream(endpoint.clone(), mode, request));
        Err(refused("stream"))
    }

    fn application_sources(&self) -> Result<Vec<AudioCaptureSourceDescriptor>, AudioDeviceError> {
        self.record(Call::Sources);
        Err(refused("sources"))
    }

    fn open_application(
        &self,
        source: &CaptureSourceId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        self.record(Call::Application(source.clone()));
        Err(refused("application"))
    }

    fn subscribe(
        &self,
        _events: Sender<AudioDeviceEvent>,
    ) -> Result<Box<dyn AudioDeviceSubscription>, AudioDeviceError> {
        Err(refused("events"))
    }
}

fn backend() -> (Arc<Recorder>, AudioFileBackend) {
    let devices = Arc::new(Recorder::default());
    let files = AudioFileBackend::new(
        Arc::clone(&devices) as Arc<dyn AudioDeviceBackend>,
        Arc::new(ManualMediaClock::new()) as Arc<dyn MediaClock>,
        Pacing::Manual,
    );
    (devices, files)
}

fn request() -> StreamRequest {
    StreamRequest::with_period(BufferSize {
        frames: 128,
        sample_rate: 48_000,
    })
}

#[test]
fn a_device_stream_s_request_reaches_the_wrapped_backend() {
    let (devices, files) = backend();
    let mic = AudioEndpointId::new("mic");
    let error = files
        .open_stream(&mic, StreamMode::Capture, request())
        .unwrap_err();
    assert_eq!(error, refused("stream"));
    assert_eq!(
        devices.calls(),
        [Call::Stream(mic, StreamMode::Capture, request())]
    );
}

#[test]
fn a_file_opens_on_its_own_and_never_as_a_loopback() {
    let (devices, files) = backend();
    let file = audio_file_endpoint(SourceKey(3), "bed.wav");
    // No file is set: the file backend refuses it itself.
    let capture = files
        .open_stream(&file, StreamMode::Capture, request())
        .unwrap_err();
    assert_eq!(capture, AudioDeviceError::NotFound);
    assert_eq!(
        files
            .open_stream(&file, StreamMode::Loopback, request())
            .unwrap_err(),
        AudioDeviceError::WrongFlow {
            expected: AudioFlow::Render,
            actual: AudioFlow::Capture,
        }
    );
    assert!(
        devices.calls().is_empty(),
        "a file never reaches the devices"
    );
}

#[test]
fn application_capture_is_the_wrapped_backend_s() {
    let (devices, files) = backend();
    let source = CaptureSourceId::new("wasapi-process:include:7:Game.exe");
    assert_eq!(files.application_sources().unwrap_err(), refused("sources"));
    assert_eq!(
        files.open_application(&source).unwrap_err(),
        refused("application")
    );
    assert_eq!(devices.calls(), [Call::Sources, Call::Application(source)]);
}
