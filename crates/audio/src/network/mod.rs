//! Sound served on the network as an input of the routing (TASK.md 6.1x,
//! ADR-0323).
//!
//! [`NetworkBackend`] wraps the device backend. A network pseudo-endpoint
//! ([`network_device`]) resolves once the server answers with a live
//! sound, and opens in its format; until then, and again once the server
//! goes or falls silent, it is a device that is not there, and the engine
//! tries again every second. A connection is made when a source of the
//! running routing asks for it, never before, and closed with its last
//! stream. Every other call goes to the wrapped backend.
//!
//! The sound is WAV over plain HTTP ([`http`]), which common tools serve
//! (`ffmpeg -listen`, VLC). Open Record is the one that connects: it
//! listens on no port.
//!
//! [`network_device`]: openrecord_application::ports::audio::network_device

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crossbeam_channel::Sender;
use openrecord_application::ports::audio::{
    is_network_endpoint, network_source, AudioDeviceBackend, AudioDeviceError, AudioDeviceEvent,
    AudioDeviceSubscription, AudioEndpointId, AudioEndpointInfo, AudioFlow, DeviceRef,
    EndpointDetails, EndpointSelector, EndpointState, PendingAudioRender, PendingAudioStream,
    RenderFormat, ResolvedEndpoint, RunningApplication, StreamMode, StreamRequest,
};
use openrecord_application::ports::capture::{AudioCaptureSourceDescriptor, CaptureSourceId};
use openrecord_media_core::MediaClock;

mod connection;
pub mod http;
mod timed_read;
pub mod timeline;

use connection::Connection;
use http::Trouble;

/// Backend identifier in errors.
const BACKEND: &str = "audio-network";

/// The name every network endpoint reports: never the server's address,
/// which the engine would log.
pub const NETWORK_ENDPOINT_NAME: &str = "Network";

/// A device backend that receives sound from the network besides the
/// devices of the backend it wraps.
#[derive(Debug)]
pub struct NetworkBackend {
    devices: Arc<dyn AudioDeviceBackend>,
    clock: Arc<dyn MediaClock>,
    connections: Mutex<Vec<Arc<Connection>>>,
}

impl NetworkBackend {
    /// Wrap `devices`; sound is stamped on `clock`.
    #[must_use]
    pub fn new(devices: Arc<dyn AudioDeviceBackend>, clock: Arc<dyn MediaClock>) -> Self {
        Self {
            devices,
            clock,
            connections: Mutex::default(),
        }
    }

    fn connections(&self) -> MutexGuard<'_, Vec<Arc<Connection>>> {
        self.connections
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn open(&self, id: &AudioEndpointId) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        let found = self
            .connections()
            .iter()
            .find(|connection| connection.sound().endpoint() == id)
            .cloned();
        found.ok_or(AudioDeviceError::NotFound)?.sound().open()
    }

    /// Whether the sound of `device` comes now. Connects when nothing
    /// does yet, and again when the last connection is over.
    fn heard(&self, device: &DeviceRef) -> Result<bool, AudioDeviceError> {
        let source = network_source(device).ok_or(AudioDeviceError::NotFound)?;
        let mut connections = self.connections();
        if let Some(last) = connections
            .iter()
            .find(|c| *c.sound().endpoint() == device.id)
        {
            if !last.sound().is_over() {
                return Ok(last.sound().ask());
            }
            if let Some(trouble) = last.refusal() {
                return Err(refused(trouble));
            }
        }
        // The ones nobody asks for any more ended by themselves.
        connections.retain(|connection| {
            *connection.sound().endpoint() != device.id
                && (!connection.sound().is_over() || connection.refusal().is_some())
        });
        let clock = Arc::clone(&self.clock);
        connections.push(Connection::start(device.id.clone(), source, clock)?);
        Ok(false)
    }
}

/// What the server sent in place of a live sound, as an error that names
/// no address.
fn refused(trouble: Trouble) -> AudioDeviceError {
    AudioDeviceError::UnsupportedFormat(
        match trouble {
            Trouble::NotLive => "the server sends a file, not a live sound",
            _ => "the server does not send live WAV sound",
        }
        .into(),
    )
}

impl Drop for NetworkBackend {
    fn drop(&mut self) {
        for connection in self.connections().iter() {
            connection.sound().close();
        }
    }
}

/// The network is captured, never played on or looped back.
fn wrong_flow() -> AudioDeviceError {
    AudioDeviceError::WrongFlow {
        expected: AudioFlow::Render,
        actual: AudioFlow::Capture,
    }
}

impl AudioDeviceBackend for NetworkBackend {
    fn backend_id(&self) -> &'static str {
        self.devices.backend_id()
    }

    fn enumerate(&self) -> Result<Vec<AudioEndpointInfo>, AudioDeviceError> {
        self.devices.enumerate()
    }

    fn resolve(&self, selector: &EndpointSelector) -> Result<ResolvedEndpoint, AudioDeviceError> {
        let device = match selector {
            EndpointSelector::Device(device) if is_network_endpoint(&device.id) => device,
            _ => return self.devices.resolve(selector),
        };
        if !self.heard(device)? {
            return Err(AudioDeviceError::NotFound);
        }
        Ok(ResolvedEndpoint {
            info: AudioEndpointInfo {
                id: device.id.clone(),
                name: NETWORK_ENDPOINT_NAME.to_owned(),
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
        if is_network_endpoint(render) {
            return Err(wrong_flow());
        }
        self.devices.open_loopback(render)
    }

    fn open_capture(
        &self,
        capture: &AudioEndpointId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        if is_network_endpoint(capture) {
            return self.open(capture);
        }
        self.devices.open_capture(capture)
    }

    /// A network stream has no device period to ask for. Devices get the
    /// request.
    fn open_stream(
        &self,
        endpoint: &AudioEndpointId,
        mode: StreamMode,
        request: StreamRequest,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        if is_network_endpoint(endpoint) {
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
        if is_network_endpoint(render) {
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
        if is_network_endpoint(id) {
            return Ok(EndpointDetails::default());
        }
        self.devices.endpoint_details(id)
    }
}
