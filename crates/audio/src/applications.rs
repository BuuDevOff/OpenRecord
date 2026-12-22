//! The device backend that also reads the audio of one application
//! (ADR-0323).
//!
//! [`ApplicationBackend`] wraps the platform's backend. An application
//! pseudo-endpoint ([`application_endpoint`]) resolves to the running
//! process of the executable its reference names, and opens as a stream
//! of that process ([`AudioDeviceBackend::open_application`]); while the
//! application plays nothing it resolves to nothing, as a device that is
//! not plugged in, and the engine tries again. Every other call goes to
//! the wrapped backend. Applications are not listed by
//! [`enumerate`](AudioDeviceBackend::enumerate): they are not devices.
//!
//! [`application_endpoint`]: openrecord_application::ports::audio::application_endpoint

use std::sync::{Arc, Mutex, PoisonError};

use crossbeam_channel::Sender;
use openrecord_application::ports::audio::{
    find_running, is_application_endpoint, AudioDeviceBackend, AudioDeviceError, AudioDeviceEvent,
    AudioDeviceSubscription, AudioEndpointId, AudioEndpointInfo, AudioFlow, EndpointDetails,
    EndpointSelector, EndpointState, PendingAudioRender, PendingAudioStream, RenderFormat,
    ResolvedEndpoint, RunningApplication, StreamMode, StreamRequest,
};
use openrecord_application::ports::capture::{AudioCaptureSourceDescriptor, CaptureSourceId};

/// The name every application endpoint reports: never the application's,
/// which the engine would log.
pub const APPLICATION_ENDPOINT_NAME: &str = "Application";

/// A device backend that reads applications besides the devices of the
/// backend it wraps.
#[derive(Debug)]
pub struct ApplicationBackend {
    devices: Arc<dyn AudioDeviceBackend>,
    /// The process each endpoint resolved to last.
    resolved: Mutex<Vec<(AudioEndpointId, CaptureSourceId)>>,
}

impl ApplicationBackend {
    /// Wrap `devices`.
    #[must_use]
    pub fn new(devices: Arc<dyn AudioDeviceBackend>) -> Self {
        Self {
            devices,
            resolved: Mutex::new(Vec::new()),
        }
    }

    /// The process behind `id`, as it last resolved.
    fn source(&self, id: &AudioEndpointId) -> Option<CaptureSourceId> {
        self.resolved
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|(endpoint, _)| endpoint == id)
            .map(|(_, source)| source.clone())
    }

    fn open(&self, id: &AudioEndpointId) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        let source = self.source(id).ok_or(AudioDeviceError::NotFound)?;
        self.devices.open_application(&source)
    }
}

/// An application is captured, never played on or looped back.
fn wrong_flow() -> AudioDeviceError {
    AudioDeviceError::WrongFlow {
        expected: AudioFlow::Render,
        actual: AudioFlow::Capture,
    }
}

impl AudioDeviceBackend for ApplicationBackend {
    fn backend_id(&self) -> &'static str {
        self.devices.backend_id()
    }

    fn enumerate(&self) -> Result<Vec<AudioEndpointInfo>, AudioDeviceError> {
        self.devices.enumerate()
    }

    fn resolve(&self, selector: &EndpointSelector) -> Result<ResolvedEndpoint, AudioDeviceError> {
        let device = match selector {
            EndpointSelector::Device(device) if is_application_endpoint(&device.id) => device,
            _ => return self.devices.resolve(selector),
        };
        let executable = device
            .name_hint
            .as_deref()
            .ok_or(AudioDeviceError::NotFound)?;
        let running = self.devices.running_applications()?;
        let source = find_running(&running, executable)
            .map(|application| application.source.clone())
            .ok_or(AudioDeviceError::NotFound)?;
        let mut resolved = self.resolved.lock().unwrap_or_else(PoisonError::into_inner);
        resolved.retain(|(endpoint, _)| endpoint != &device.id);
        resolved.push((device.id.clone(), source));
        Ok(ResolvedEndpoint {
            info: AudioEndpointInfo {
                id: device.id.clone(),
                name: APPLICATION_ENDPOINT_NAME.to_owned(),
                flow: AudioFlow::Capture,
                state: EndpointState::Active,
                is_default_console: false,
                is_default_communications: false,
                device_format: None,
            },
            matched_by_name: false,
        })
    }

    fn open_loopback(
        &self,
        render: &AudioEndpointId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        if is_application_endpoint(render) {
            return Err(wrong_flow());
        }
        self.devices.open_loopback(render)
    }

    fn open_capture(
        &self,
        capture: &AudioEndpointId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        if is_application_endpoint(capture) {
            return self.open(capture);
        }
        self.devices.open_capture(capture)
    }

    /// An application has no device period to ask for. Devices get the
    /// request.
    fn open_stream(
        &self,
        endpoint: &AudioEndpointId,
        mode: StreamMode,
        request: StreamRequest,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        if is_application_endpoint(endpoint) {
            return match mode {
                StreamMode::Capture => self.open(endpoint),
                StreamMode::Loopback => Err(wrong_flow()),
            };
        }
        self.devices.open_stream(endpoint, mode, request)
    }

    fn application_sources(&self) -> Result<Vec<AudioCaptureSourceDescriptor>, AudioDeviceError> {
        self.devices.application_sources()
    }

    fn running_applications(&self) -> Result<Vec<RunningApplication>, AudioDeviceError> {
        self.devices.running_applications()
    }

    fn open_application(
        &self,
        source: &CaptureSourceId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        self.devices.open_application(source)
    }

    fn open_render(
        &self,
        render: &AudioEndpointId,
        format: RenderFormat,
    ) -> Result<Box<dyn PendingAudioRender>, AudioDeviceError> {
        if is_application_endpoint(render) {
            return Err(wrong_flow());
        }
        self.devices.open_render(render, format)
    }

    fn subscribe(
        &self,
        events: Sender<AudioDeviceEvent>,
    ) -> Result<Box<dyn AudioDeviceSubscription>, AudioDeviceError> {
        self.devices.subscribe(events)
    }

    fn endpoint_details(&self, id: &AudioEndpointId) -> Result<EndpointDetails, AudioDeviceError> {
        if is_application_endpoint(id) {
            return Ok(EndpointDetails::default());
        }
        self.devices.endpoint_details(id)
    }
}
