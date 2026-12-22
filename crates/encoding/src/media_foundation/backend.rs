//! The Media Foundation backends behind the encoder port (Windows,
//! ADR-0062, ADR-0237).

use async_trait::async_trait;
use openrecord_application::ports::encoding::{
    AudioEncoder, AudioEncoderConfig, BackendDescriptor, BackendId, EncoderError, EncodingPort,
    VideoCodec, VideoEncoder, VideoEncoderConfig,
};
use openrecord_application::services::encoder_settings::check_video_settings;
use openrecord_application::ApplicationError;

use super::choice::{
    hardware_choice, hardware_descriptor, limits, preferred_choice, software_choice,
    software_descriptor, MftEntry, MF_HARDWARE_BACKEND_ID, MF_SOFTWARE_BACKEND_ID,
};
use super::com::{backend_error, in_mta, MfRuntime};
use super::encoder::MfVideoEncoder;
use super::enumerate::{entries, list};

/// Whether the Microsoft software encoders take B-frames: the H.264 one
/// does (`CODECAPI_AVEncMPVDefaultBPictureCount`, checked by the
/// `mf_video_software` tests, which decode its reordered pictures).
const SOFTWARE_B_FRAMES: bool = true;

/// Media Foundation's encoder MFTs as two backends:
/// [`MF_HARDWARE_BACKEND_ID`] runs the hardware MFT of the pipeline
/// adapter's vendor (else the first by merit), [`MF_SOFTWARE_BACKEND_ID`]
/// runs Microsoft's software encoders. [`describe_backends`] lists the
/// hardware backend first, so a caller that takes the first match uses a
/// hardware MFT when one is registered and the software H.264 encoder
/// otherwise.
///
/// [`describe_backends`]: EncodingPort::describe_backends
#[derive(Debug, Clone, Copy, Default)]
pub struct MediaFoundationBackend {
    preferred_vendor: Option<u16>,
}

impl MediaFoundationBackend {
    /// Backends that prefer no vendor's hardware MFT.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            preferred_vendor: None,
        }
    }

    /// Backends that prefer the hardware MFT of the pipeline adapter's
    /// PCI vendor.
    #[must_use]
    pub const fn for_vendor(vendor_id: u16) -> Self {
        Self {
            preferred_vendor: Some(vendor_id),
        }
    }

    /// Every H.264 and HEVC encoder MFT the system registers, read from
    /// the activation objects: no MFT is activated.
    ///
    /// # Errors
    ///
    /// [`EncoderError::BackendError`] when Media Foundation does not start
    /// or the enumeration fails.
    pub fn inventory(&self) -> Result<Vec<MftEntry>, EncoderError> {
        in_mta(|| {
            let _runtime = MfRuntime::acquire()
                .map_err(|e| backend_error(MF_HARDWARE_BACKEND_ID, "start Media Foundation", &e))?;
            entries().map_err(|e| backend_error(MF_HARDWARE_BACKEND_ID, "list encoder MFTs", &e))
        })
    }

    /// The backend and MFT that encode `codec` in the order of
    /// [`describe_backends`](EncodingPort::describe_backends): a hardware
    /// MFT when one is registered, Microsoft's software one otherwise.
    #[must_use]
    pub fn choice(&self, entries: &[MftEntry], codec: VideoCodec) -> Option<(BackendId, MftEntry)> {
        let entry = preferred_choice(entries, codec, self.preferred_vendor)?;
        let id = if entry.hardware {
            MF_HARDWARE_BACKEND_ID
        } else {
            MF_SOFTWARE_BACKEND_ID
        };
        Some((BackendId::new(id), entry.clone()))
    }

    /// The descriptors of `entries`: the hardware backend, then the
    /// software one, each when it has a codec.
    #[must_use]
    pub fn descriptors(&self, entries: &[MftEntry]) -> Vec<BackendDescriptor> {
        hardware_descriptor(entries, self.preferred_vendor)
            .into_iter()
            .chain(software_descriptor(entries, SOFTWARE_B_FRAMES))
            .collect()
    }

    fn open(
        self,
        backend: &'static str,
        config: VideoEncoderConfig,
    ) -> Result<MfVideoEncoder, EncoderError> {
        let preferred_vendor = self.preferred_vendor;
        in_mta(move || {
            let runtime = MfRuntime::acquire()
                .map_err(|e| backend_error(backend, "start Media Foundation", &e))?;
            let listed =
                list(config.codec).map_err(|e| backend_error(backend, "list encoder MFTs", &e))?;
            let found: Vec<MftEntry> = listed.iter().map(|item| item.entry.clone()).collect();
            let descriptor = if backend == MF_HARDWARE_BACKEND_ID {
                hardware_descriptor(&found, preferred_vendor)
            } else {
                software_descriptor(&found, SOFTWARE_B_FRAMES)
            }
            .ok_or_else(|| {
                EncoderError::UnsupportedConfig(format!(
                    "{backend}: no encoder MFT for {:?} on this system",
                    config.codec
                ))
            })?;
            check_video_settings(&descriptor, &limits(), &config)?;
            let chosen = if backend == MF_HARDWARE_BACKEND_ID {
                hardware_choice(&found, config.codec, preferred_vendor)
            } else {
                software_choice(&found, config.codec)
            }
            .cloned()
            .ok_or_else(|| {
                EncoderError::UnsupportedConfig(format!(
                    "{backend}: no encoder MFT for {:?} on this system",
                    config.codec
                ))
            })?;
            let item = listed
                .into_iter()
                .find(|item| item.entry == chosen)
                .ok_or_else(|| {
                    EncoderError::InitializationFailed(format!(
                        "{backend}: the chosen encoder MFT is no longer listed"
                    ))
                })?;
            let mut encoder = MfVideoEncoder::open(backend, item, config.clone(), runtime)?;
            if encoder.codec_config().is_none() {
                // No sequence header at open: a throwaway session of the
                // same MFT and config encodes one frame to give the record
                // that consumers read before the first packet.
                let probe_runtime = MfRuntime::acquire()
                    .map_err(|e| backend_error(backend, "start Media Foundation", &e))?;
                let again = list(config.codec)
                    .map_err(|e| backend_error(backend, "list encoder MFTs", &e))?
                    .into_iter()
                    .find(|item| item.entry == chosen);
                if let Some(again) = again {
                    let probe = MfVideoEncoder::open(backend, again, config, probe_runtime)?;
                    encoder.adopt_record(probe.probe_record()?);
                }
            }
            Ok(encoder)
        })
    }
}

#[async_trait]
impl EncodingPort for MediaFoundationBackend {
    async fn describe_backends(&self) -> Result<Vec<BackendDescriptor>, ApplicationError> {
        match self.inventory() {
            Ok(found) => Ok(self.descriptors(&found)),
            Err(error) => {
                tracing::info!(%error, "Media Foundation encoders are not offered");
                Ok(Vec::new())
            }
        }
    }

    async fn open_video_encoder(
        &self,
        backend: &BackendId,
        config: VideoEncoderConfig,
    ) -> Result<Box<dyn VideoEncoder + Send>, EncoderError> {
        let id = match backend.as_str() {
            MF_HARDWARE_BACKEND_ID => MF_HARDWARE_BACKEND_ID,
            MF_SOFTWARE_BACKEND_ID => MF_SOFTWARE_BACKEND_ID,
            other => {
                return Err(EncoderError::UnsupportedConfig(format!(
                    "this port opens {MF_HARDWARE_BACKEND_ID} and {MF_SOFTWARE_BACKEND_ID}, not {other}"
                )))
            }
        };
        Ok(Box::new(Self::open(*self, id, config)?))
    }

    async fn open_audio_encoder(
        &self,
        _backend: &BackendId,
        _config: AudioEncoderConfig,
    ) -> Result<Box<dyn AudioEncoder + Send>, EncoderError> {
        Err(EncoderError::UnsupportedConfig(
            "the Media Foundation video backends encode video only".into(),
        ))
    }
}
