//! The sound of a plugin as an input of the routing (ADR-0342).
//!
//! [`PluginSoundBackend`] wraps the device backend. A plugin
//! pseudo-endpoint ([`plugin_device`]) resolves once the plugin gave its
//! first block, and opens in the format of that block, which the engine
//! converts to its own as it does a device's. Until then, and again once
//! the plugin is off, removed or stopped by a fault, it is a device that
//! is not there, and the engine tries again every second. A plugin is
//! asked for sound while a source of the running routing plays it, never
//! before. Every other call goes to the wrapped backend.
//!
//! [`plugin_device`]: openrecord_application::ports::audio::plugin_device

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crossbeam_channel::Sender;
use openrecord_application::ports::audio::{
    is_plugin_endpoint, plugin_of_endpoint, AudioDeviceBackend, AudioDeviceError, AudioDeviceEvent,
    AudioDeviceSubscription, AudioEndpointId, AudioEndpointInfo, AudioFlow, EndpointDetails,
    EndpointSelector, EndpointState, PendingAudioRender, PendingAudioStream, RenderFormat,
    ResolvedEndpoint, RunningApplication, StreamMode, StreamRequest,
};
use openrecord_application::ports::capture::{AudioCaptureSourceDescriptor, CaptureSourceId};
use openrecord_application::ports::plugin_sounds::PluginSounds;
use openrecord_media_core::MediaClock;

use crate::fan_out::FanOut;

mod feed;

pub use feed::{BLOCK_MS, LEAD_BLOCKS};

/// Backend identifier in errors.
const BACKEND: &str = "audio-plugins";

/// The name every plugin endpoint reports.
pub const PLUGIN_ENDPOINT_NAME: &str = "Plugin";

/// A device backend that receives sound from plugins besides the devices
/// of the backend it wraps.
#[derive(Debug)]
pub struct PluginSoundBackend {
    devices: Arc<dyn AudioDeviceBackend>,
    plugins: Arc<dyn PluginSounds>,
    clock: Arc<dyn MediaClock>,
    /// One per plugin, while it is asked for sound.
    feeds: Mutex<Vec<Arc<FanOut>>>,
}

impl PluginSoundBackend {
    /// Wrap `devices`, with the sound of `plugins` stamped on `clock`,
    /// which must be the engine's.
    #[must_use]
    pub fn new(
        devices: Arc<dyn AudioDeviceBackend>,
        plugins: Arc<dyn PluginSounds>,
        clock: Arc<dyn MediaClock>,
    ) -> Self {
        Self {
            devices,
            plugins,
            clock,
            feeds: Mutex::default(),
        }
    }

    fn feeds(&self) -> MutexGuard<'_, Vec<Arc<FanOut>>> {
        self.feeds.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn open(&self, id: &AudioEndpointId) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        let found = self.feeds().iter().find(|f| f.endpoint() == id).cloned();
        found.ok_or(AudioDeviceError::NotFound)?.open()
    }

    /// Whether the sound of `id` comes now. Starts to ask its plugin when
    /// nothing does yet, unless it does not run.
    fn heard(&self, id: &AudioEndpointId) -> Result<bool, AudioDeviceError> {
        let mut feeds = self.feeds();
        feeds.retain(|feed| !feed.is_over());
        if let Some(feed) = feeds.iter().find(|feed| feed.endpoint() == id) {
            return Ok(feed.ask());
        }
        let plugin = plugin_of_endpoint(id).ok_or(AudioDeviceError::NotFound)?;
        let feed = feed::start(
            id.clone(),
            plugin,
            Arc::clone(&self.plugins),
            Arc::clone(&self.clock),
        )?;
        feeds.push(feed);
        Ok(false)
    }
}

impl Drop for PluginSoundBackend {
    fn drop(&mut self) {
        for feed in self.feeds().iter() {
            feed.close();
        }
    }
}

/// A plugin is captured, never played on or looped back.
fn wrong_flow() -> AudioDeviceError {
    AudioDeviceError::WrongFlow {
        expected: AudioFlow::Render,
        actual: AudioFlow::Capture,
    }
}

impl AudioDeviceBackend for PluginSoundBackend {
    fn backend_id(&self) -> &'static str {
        self.devices.backend_id()
    }

    fn enumerate(&self) -> Result<Vec<AudioEndpointInfo>, AudioDeviceError> {
        self.devices.enumerate()
    }

    fn resolve(&self, selector: &EndpointSelector) -> Result<ResolvedEndpoint, AudioDeviceError> {
        let device = match selector {
            EndpointSelector::Device(device) if is_plugin_endpoint(&device.id) => device,
            _ => return self.devices.resolve(selector),
        };
        if !self.heard(&device.id)? {
            return Err(AudioDeviceError::NotFound);
        }
        Ok(ResolvedEndpoint {
            info: AudioEndpointInfo {
                id: device.id.clone(),
                name: PLUGIN_ENDPOINT_NAME.to_owned(),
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
        if is_plugin_endpoint(render) {
            return Err(wrong_flow());
        }
        self.devices.open_loopback(render)
    }

    fn open_capture(
        &self,
        capture: &AudioEndpointId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        if is_plugin_endpoint(capture) {
            return self.open(capture);
        }
        self.devices.open_capture(capture)
    }

    /// A plugin has no device period to ask for. Devices get the request.
    fn open_stream(
        &self,
        endpoint: &AudioEndpointId,
        mode: StreamMode,
        request: StreamRequest,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        if is_plugin_endpoint(endpoint) {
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
        if is_plugin_endpoint(render) {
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
        if is_plugin_endpoint(id) {
            return Ok(EndpointDetails::default());
        }
        self.devices.endpoint_details(id)
    }
}
