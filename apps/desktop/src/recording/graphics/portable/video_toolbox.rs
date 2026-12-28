//! macOS: Apple's H.264 encoders through VideoToolbox (ADR-0386), the
//! Mac's own first, then the one that runs on the processor.
//!
//! VideoToolbox does not tell which graphics card an encoder belongs to:
//! every card listed is offered the same ones.

use std::future::Future;
use std::num::NonZeroU8;
use std::pin::Pin;

use openrecord_application::ports::encoding::{
    AudioEncoder, AudioEncoderConfig, BackendDescriptor, BackendId, EncoderError, EncodingPort,
    RateControlMode, RateControlModeKind, VideoEncoder, VideoEncoderConfig,
};
use openrecord_application::ApplicationError;
pub(in crate::recording) use openrecord_encoding::video_toolbox::controls;
use openrecord_encoding::video_toolbox::{
    VideoToolboxBackend, VT_HARDWARE_BACKEND_ID, VT_SOFTWARE_BACKEND_ID,
};
use tracing::info;

use super::AdapterInfo;

/// The encoder of the Mac's chip, reached through the system.
pub(in crate::recording) const HARDWARE_ENCODER_ID: &str = VT_HARDWARE_BACKEND_ID;

/// The encoder of the system that runs on the processor.
pub(in crate::recording) const SOFTWARE_ENCODER_ID: &str = VT_SOFTWARE_BACKEND_ID;

/// The cards that encode and do not draw: Metal draws on all of a Mac's.
pub(super) const fn cards_unseen(_drawing: &[AdapterInfo]) -> Vec<AdapterInfo> {
    Vec::new()
}

/// The card [`cards_unseen`] gave this identifier.
pub(super) const fn card_unseen(_id: i64) -> Option<AdapterInfo> {
    None
}

/// Apple's encoders.
#[derive(Debug, Clone, Copy, Default)]
pub(in crate::recording) struct SystemEncoder(VideoToolboxBackend);

impl SystemEncoder {
    pub(in crate::recording) const fn new() -> Self {
        Self(VideoToolboxBackend::new())
    }

    /// The same encoders for every adapter.
    pub(in crate::recording) const fn on_adapter(_adapter: i64) -> Self {
        Self::new()
    }

    /// Apple's software encoder chooses its threads itself.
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
    /// Why it does not.
    #[allow(clippy::trivially_copy_pass_by_ref)] // As on Windows.
    pub(in crate::recording) fn trial(
        &self,
        backend: &BackendId,
        config: VideoEncoderConfig,
        then: RateControlMode,
    ) -> Result<(), EncoderError> {
        self.0.trial(backend, config, then)
    }
}

/// The encoders `backend` lists; none when they cannot be listed.
///
/// One without a quality setting is left out, as recordings need it: the
/// encoder that runs on the processor has none, and is all a virtual Mac
/// has. rav1e records there.
#[allow(clippy::trivially_copy_pass_by_ref)] // As on Windows.
pub(in crate::recording) fn listed(backend: &SystemEncoder) -> Vec<BackendDescriptor> {
    match backend.0.inventory() {
        Ok(entries) => {
            let mut found = backend.0.descriptors(&entries);
            found.retain(|encoder| encoder.supports_rate_control(RateControlModeKind::Cq));
            found
        }
        Err(error) => {
            info!(%error, "VideoToolbox does not list its encoders");
            Vec::new()
        }
    }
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
        self.0.describe_backends()
    }

    fn open_video_encoder<'port, 'id, 'reply>(
        &'port self,
        backend: &'id BackendId,
        config: VideoEncoderConfig,
    ) -> Reply<'reply, Result<Box<dyn VideoEncoder + Send>, EncoderError>>
    where
        'port: 'reply,
        'id: 'reply,
        Self: 'reply,
    {
        self.0.open_video_encoder(backend, config)
    }

    fn open_audio_encoder<'port, 'id, 'reply>(
        &'port self,
        backend: &'id BackendId,
        config: AudioEncoderConfig,
    ) -> Reply<'reply, Result<Box<dyn AudioEncoder + Send>, EncoderError>>
    where
        'port: 'reply,
        'id: 'reply,
        Self: 'reply,
    {
        self.0.open_audio_encoder(backend, config)
    }
}
