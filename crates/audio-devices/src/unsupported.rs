//! The backend of platforms without an audio device backend yet.

use crossbeam_channel::Sender;
use openrecord_application::ports::audio::{
    AudioDeviceBackend, AudioDeviceError, AudioDeviceEvent, AudioDeviceSubscription,
    AudioEndpointId, AudioEndpointInfo, PendingAudioStream,
};

/// Lists no endpoint and opens nothing.
#[derive(Debug, Clone, Copy, Default)]
pub struct UnsupportedBackend;

fn unsupported() -> AudioDeviceError {
    AudioDeviceError::Unsupported(format!(
        "no audio device backend for {} yet",
        std::env::consts::OS
    ))
}

impl AudioDeviceBackend for UnsupportedBackend {
    fn backend_id(&self) -> &'static str {
        "unsupported"
    }

    fn enumerate(&self) -> Result<Vec<AudioEndpointInfo>, AudioDeviceError> {
        Ok(Vec::new())
    }

    fn open_loopback(
        &self,
        _render: &AudioEndpointId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        Err(unsupported())
    }

    fn open_capture(
        &self,
        _capture: &AudioEndpointId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        Err(unsupported())
    }

    fn subscribe(
        &self,
        _events: Sender<AudioDeviceEvent>,
    ) -> Result<Box<dyn AudioDeviceSubscription>, AudioDeviceError> {
        Err(unsupported())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openrecord_application::ports::audio::{AudioFlow, EndpointSelector, RenderFormat};

    #[test]
    fn lists_nothing_and_opens_nothing() {
        let backend = UnsupportedBackend;
        assert_eq!(backend.enumerate().unwrap().len(), 0);
        assert_eq!(
            backend.resolve(&EndpointSelector::Default(AudioFlow::Render)),
            Err(AudioDeviceError::NoDefaultEndpoint(AudioFlow::Render))
        );
        assert!(backend.open_loopback(&AudioEndpointId::new("x")).is_err());
        assert!(backend.open_capture(&AudioEndpointId::new("x")).is_err());
        assert!(matches!(
            backend.open_render(&AudioEndpointId::new("x"), RenderFormat::new(48_000, 2)),
            Err(AudioDeviceError::Unsupported(_))
        ));
        assert!(backend.subscribe(crossbeam_channel::bounded(1).0).is_err());
    }
}
