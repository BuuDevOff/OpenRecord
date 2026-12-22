//! The playback devices a device backend lists, for the choice of the
//! monitoring device in Settings > Audio (ADR-0254).

use std::sync::Arc;

use crate::ports::audio::{AudioDeviceBackend, AudioDeviceError, AudioFlow, EndpointState};
use crate::ports::audio_device_settings::{PlaybackDevice, PlaybackDevices};

/// The active render endpoints of a backend. Reads properties only.
#[derive(Debug, Clone)]
pub struct BackendPlaybackDevices {
    backend: Arc<dyn AudioDeviceBackend>,
}

impl BackendPlaybackDevices {
    /// The playback devices of `backend`.
    #[must_use]
    pub fn new(backend: Arc<dyn AudioDeviceBackend>) -> Self {
        Self { backend }
    }
}

impl PlaybackDevices for BackendPlaybackDevices {
    fn playback_devices(&self) -> Result<Vec<PlaybackDevice>, AudioDeviceError> {
        Ok(self
            .backend
            .enumerate()?
            .into_iter()
            .filter(|e| e.flow == AudioFlow::Render && e.state == EndpointState::Active)
            .map(|e| PlaybackDevice {
                endpoint_id: e.id.as_str().to_owned(),
                name: e.name,
                is_default: e.is_default_console,
            })
            .collect())
    }
}
