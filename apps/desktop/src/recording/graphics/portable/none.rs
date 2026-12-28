//! A system whose encoders Open Record does not reach yet.

use std::future::{ready, Future};
use std::num::NonZeroU8;
use std::pin::Pin;

use openrecord_application::ports::encoding::{
    AudioEncoder, AudioEncoderConfig, BackendDescriptor, BackendId, EncoderError, EncodingPort,
    RateControlMode, VideoEncoder, VideoEncoderConfig,
};
use openrecord_application::services::encoder_settings::output::EncoderControls;
use openrecord_application::ApplicationError;

use super::AdapterInfo;

/// The encoder of a graphics card, reached through the system.
pub(in crate::recording) const HARDWARE_ENCODER_ID: &str = "system.hardware";

/// The cards that only encode; none is known.
pub(super) const fn cards_unseen(_drawing: &[AdapterInfo]) -> Vec<AdapterInfo> {
    Vec::new()
}

/// The card [`cards_unseen`] gave this identifier.
pub(super) const fn card_unseen(_id: i64) -> Option<AdapterInfo> {
    None
}

/// What Settings > Output offers on `descriptor`.
pub(in crate::recording) fn controls(descriptor: BackendDescriptor) -> EncoderControls {
    openrecord_encoding::media_foundation::controls(descriptor)
}

/// The H.264 encoder of the system. None is offered yet.
#[derive(Debug, Clone, Copy, Default)]
pub(in crate::recording) struct SystemEncoder;

impl SystemEncoder {
    pub(in crate::recording) const fn new() -> Self {
        Self
    }

    /// The encoders of the adapter with this identifier.
    pub(in crate::recording) const fn on_adapter(_adapter: i64) -> Self {
        Self
    }

    /// Run the system's software encoder on this many threads.
    #[must_use]
    pub(in crate::recording) const fn with_software_threads(
        self,
        _threads: Option<NonZeroU8>,
    ) -> Self {
        self
    }

    /// Whether `backend` encodes `config` here and can switch to `then`.
    ///
    /// # Errors
    ///
    /// Always, as no encoder is offered.
    #[allow(
        clippy::unused_self,
        clippy::needless_pass_by_value,
        clippy::trivially_copy_pass_by_ref
    )] // As on Windows.
    pub(in crate::recording) fn trial(
        &self,
        backend: &BackendId,
        _config: VideoEncoderConfig,
        _then: RateControlMode,
    ) -> Result<(), EncoderError> {
        Err(not_offered(backend))
    }
}

fn not_offered(backend: &BackendId) -> EncoderError {
    EncoderError::UnsupportedConfig(format!("{backend} is not offered on this system"))
}

/// The encoders `backend` lists.
#[allow(clippy::trivially_copy_pass_by_ref)] // As on Windows.
pub(in crate::recording) const fn listed(_backend: &SystemEncoder) -> Vec<BackendDescriptor> {
    Vec::new()
}

/// What an async method of the port returns.
type Reply<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

// `async_trait` written out: the app does not depend on the macro.
impl EncodingPort for SystemEncoder {
    fn describe_backends<'port, 'reply>(
        &'port self,
    ) -> Reply<'reply, Result<Vec<BackendDescriptor>, ApplicationError>>
    where
        'port: 'reply,
        Self: 'reply,
    {
        Box::pin(ready(Ok(listed(self))))
    }

    fn open_video_encoder<'port, 'id, 'reply>(
        &'port self,
        backend: &'id BackendId,
        _config: VideoEncoderConfig,
    ) -> Reply<'reply, Result<Box<dyn VideoEncoder + Send>, EncoderError>>
    where
        'port: 'reply,
        'id: 'reply,
        Self: 'reply,
    {
        Box::pin(ready(Err(not_offered(backend))))
    }

    fn open_audio_encoder<'port, 'id, 'reply>(
        &'port self,
        backend: &'id BackendId,
        _config: AudioEncoderConfig,
    ) -> Reply<'reply, Result<Box<dyn AudioEncoder + Send>, EncoderError>>
    where
        'port: 'reply,
        'id: 'reply,
        Self: 'reply,
    {
        Box::pin(ready(Err(not_offered(backend))))
    }
}
