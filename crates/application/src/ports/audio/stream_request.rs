//! What a capture stream asks of its device beyond its endpoint, and
//! per-application capture through the device port (ADR-0201).
//!
//! [`AudioDeviceBackend::open_stream`](super::AudioDeviceBackend::open_stream)
//! takes a [`StreamRequest`]; a backend that cannot apply it opens the
//! stream as `open_loopback` or `open_capture` would, and the stream's
//! format says what it got (`StreamFormat::device_period`).
//! [`AudioDeviceBackend::application_sources`](super::AudioDeviceBackend::application_sources)
//! and [`AudioDeviceBackend::open_application`](super::AudioDeviceBackend::open_application)
//! list and open the audio of one application where the platform can.

use super::BufferSize;

/// What a stream asks of its device beyond its endpoint and mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct StreamRequest {
    /// The device period wanted (a buffer size, ADR-0113), `None` for the
    /// device's own. A backend gives the closest period the device takes,
    /// or the device's own when it cannot ask for one.
    pub period: Option<BufferSize>,
}

impl StreamRequest {
    /// A request for the device's own period.
    pub const DEFAULT: Self = Self { period: None };

    /// A request for `period`.
    #[must_use]
    pub const fn with_period(period: BufferSize) -> Self {
        Self {
            period: Some(period),
        }
    }
}

#[cfg(test)]
mod tests {
    use crossbeam_channel::Sender;

    use super::*;
    use crate::ports::audio::{
        AudioDeviceBackend, AudioDeviceError, AudioDeviceEvent, AudioDeviceSubscription,
        AudioEndpointId, AudioEndpointInfo, PendingAudioStream, StreamMode,
    };
    use crate::ports::capture::CaptureSourceId;

    /// A backend whose opens fail with the mode they were asked in, to
    /// see where the trait's defaults go.
    #[derive(Debug)]
    struct Echo;

    impl AudioDeviceBackend for Echo {
        fn backend_id(&self) -> &'static str {
            "echo"
        }

        fn enumerate(&self) -> Result<Vec<AudioEndpointInfo>, AudioDeviceError> {
            Ok(Vec::new())
        }

        fn open_loopback(
            &self,
            render: &AudioEndpointId,
        ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
            Err(AudioDeviceError::Unsupported(format!("loopback {render}")))
        }

        fn open_capture(
            &self,
            capture: &AudioEndpointId,
        ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
            Err(AudioDeviceError::Unsupported(format!("capture {capture}")))
        }

        fn subscribe(
            &self,
            _events: Sender<AudioDeviceEvent>,
        ) -> Result<Box<dyn AudioDeviceSubscription>, AudioDeviceError> {
            Err(AudioDeviceError::Unsupported("events".into()))
        }
    }

    fn unsupported(result: Result<Box<dyn PendingAudioStream>, AudioDeviceError>) -> String {
        match result {
            Err(AudioDeviceError::Unsupported(what)) => what,
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn by_default_a_request_opens_the_stream_as_before() {
        let mic = AudioEndpointId::new("mic");
        let request = StreamRequest::with_period(BufferSize {
            frames: 128,
            sample_rate: 48_000,
        });
        assert_eq!(request.period.map(|p| p.frames), Some(128));
        assert_eq!(
            unsupported(Echo.open_stream(&mic, StreamMode::Capture, request)),
            "capture mic"
        );
        assert_eq!(
            unsupported(Echo.open_stream(&mic, StreamMode::Loopback, StreamRequest::DEFAULT)),
            "loopback mic"
        );
        assert_eq!(StreamRequest::default(), StreamRequest::DEFAULT);
    }

    #[test]
    fn by_default_no_application_is_offered_or_opened() {
        assert_eq!(
            Echo.application_sources().unwrap_err(),
            AudioDeviceError::Unsupported("the echo audio backend captures no application".into())
        );
        assert_eq!(
            unsupported(Echo.open_application(&CaptureSourceId::new("any"))),
            "the echo audio backend captures no application"
        );
    }
}
