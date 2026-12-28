//! The VideoToolbox backends behind the encoder port (macOS, ADR-0386).

// `VideoToolboxBackend` has the methods of `MediaFoundationBackend`, which
// holds a setting: both are called alike.
#![allow(clippy::trivially_copy_pass_by_ref)]

use async_trait::async_trait;
use openrecord_application::ports::encoding::{
    AudioEncoder, AudioEncoderConfig, BackendDescriptor, BackendId, EncoderError, EncodingPort,
    RateControlMode, VideoCodec, VideoEncoder, VideoEncoderConfig,
};
use openrecord_application::services::encoder_settings::check_video_settings;
use openrecord_application::ApplicationError;

use super::choice::{
    descriptor, entry_for, limits, preferred_choice, VtEntry, VT_HARDWARE_BACKEND_ID,
    VT_SOFTWARE_BACKEND_ID,
};
use super::encoder::{RateSwitch, VtVideoEncoder};
use super::enumerate::list;
use super::framework::backend_error;

/// Apple's encoders as two backends: [`VT_HARDWARE_BACKEND_ID`] runs the
/// Mac's hardware encoders, [`VT_SOFTWARE_BACKEND_ID`] Apple's software
/// H.264 one. [`describe_backends`] lists the hardware backend first, so a
/// caller that takes the first match uses it when the Mac has one and the
/// software one otherwise.
///
/// [`describe_backends`]: EncodingPort::describe_backends
#[derive(Debug, Clone, Copy, Default)]
pub struct VideoToolboxBackend;

impl VideoToolboxBackend {
    /// The backends of this Mac.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// The H.264 and HEVC encoders of this Mac, with what each can be told.
    /// No session is opened.
    ///
    /// # Errors
    ///
    /// [`EncoderError::BackendError`] when VideoToolbox does not list them.
    pub fn inventory(&self) -> Result<Vec<VtEntry>, EncoderError> {
        list().map_err(|status| backend_error(VT_HARDWARE_BACKEND_ID, "list the encoders", status))
    }

    /// The backend and encoder of `codec` in the order of
    /// [`describe_backends`](EncodingPort::describe_backends): the hardware
    /// one when the Mac has one, the software one otherwise.
    #[must_use]
    pub fn choice(&self, entries: &[VtEntry], codec: VideoCodec) -> Option<(BackendId, VtEntry)> {
        let entry = preferred_choice(entries, codec)?;
        let id = if entry.hardware {
            VT_HARDWARE_BACKEND_ID
        } else {
            VT_SOFTWARE_BACKEND_ID
        };
        Some((BackendId::new(id), entry.clone()))
    }

    /// The descriptors of `entries`: the hardware backend, then the
    /// software one, each when it has a codec.
    #[must_use]
    pub fn descriptors(&self, entries: &[VtEntry]) -> Vec<BackendDescriptor> {
        [true, false]
            .into_iter()
            .filter_map(|hardware| descriptor(entries, hardware))
            .collect()
    }

    /// Whether `backend` encodes `config` here and can switch to `then`
    /// while it runs: a session is opened, must turn `TRIAL_FRAMES` grey
    /// pictures into packets that start with a keyframe, and as many again
    /// after the switch. An encoder is listed whether or not it takes the
    /// config now, so the app asks before it records with one.
    ///
    /// # Errors
    ///
    /// Why the session did not open, encode or switch.
    pub fn trial(
        &self,
        backend: &BackendId,
        config: VideoEncoderConfig,
        then: RateControlMode,
    ) -> Result<(), EncoderError> {
        let id = own_id(backend)?;
        let mut encoder = self.open(id, config)?;
        let mut packets = Vec::new();
        encoder.feed_grey(0..TRIAL_FRAMES)?;
        encoder.switch_rate(then, true)?;
        encoder.feed_grey(TRIAL_FRAMES..2 * TRIAL_FRAMES)?;
        encoder.flush(&mut packets)?;
        let starts = packets.first().is_some_and(|packet| packet.is_keyframe);
        if starts && packets.len() > TRIAL_FRAMES as usize {
            return Ok(());
        }
        Err(EncoderError::InitializationFailed(format!(
            "{id}: {} grey frames gave {} packets, a keyframe first: {starts}",
            2 * TRIAL_FRAMES,
            packets.len(),
        )))
    }

    fn open(
        &self,
        backend: &'static str,
        config: VideoEncoderConfig,
    ) -> Result<VtVideoEncoder, EncoderError> {
        let hardware = backend == VT_HARDWARE_BACKEND_ID;
        let entries = self.inventory()?;
        let missing = || {
            EncoderError::UnsupportedConfig(format!(
                "{backend}: this Mac has no encoder for {:?}",
                config.codec
            ))
        };
        let descriptor = descriptor(&entries, hardware).ok_or_else(missing)?;
        check_video_settings(&descriptor, &limits(), &config)?;
        let entry = entry_for(&entries, config.codec, hardware).ok_or_else(missing)?;
        let mut encoder = VtVideoEncoder::open(backend, entry, config, None)?;
        encoder.set_rate_switch(RateSwitch { descriptor });
        Ok(encoder)
    }
}

/// Frames [`VideoToolboxBackend::trial`] encodes at each rate.
const TRIAL_FRAMES: u32 = 8;

/// This port's own name for `backend`.
fn own_id(backend: &BackendId) -> Result<&'static str, EncoderError> {
    match backend.as_str() {
        VT_HARDWARE_BACKEND_ID => Ok(VT_HARDWARE_BACKEND_ID),
        VT_SOFTWARE_BACKEND_ID => Ok(VT_SOFTWARE_BACKEND_ID),
        other => Err(EncoderError::UnsupportedConfig(format!(
            "this port opens {VT_HARDWARE_BACKEND_ID} and {VT_SOFTWARE_BACKEND_ID}, not {other}"
        ))),
    }
}

#[async_trait]
impl EncodingPort for VideoToolboxBackend {
    async fn describe_backends(&self) -> Result<Vec<BackendDescriptor>, ApplicationError> {
        match self.inventory() {
            Ok(found) => Ok(self.descriptors(&found)),
            Err(error) => {
                tracing::info!(%error, "VideoToolbox encoders are not offered");
                Ok(Vec::new())
            }
        }
    }

    async fn open_video_encoder(
        &self,
        backend: &BackendId,
        config: VideoEncoderConfig,
    ) -> Result<Box<dyn VideoEncoder + Send>, EncoderError> {
        let id = own_id(backend)?;
        Ok(Box::new(self.open(id, config)?))
    }

    async fn open_audio_encoder(
        &self,
        _backend: &BackendId,
        _config: AudioEncoderConfig,
    ) -> Result<Box<dyn AudioEncoder + Send>, EncoderError> {
        Err(EncoderError::UnsupportedConfig(
            "the VideoToolbox backends encode video only".into(),
        ))
    }
}
